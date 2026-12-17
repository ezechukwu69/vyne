//! The syntax of buffers' texts: which grammar each has, and keeping its tree in
//! step with the text. Parsing is done by others, from copies, so that typing never
//! waits for it. See `docs/features/syntax.md`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use vyne_syntax::{Edit, Highlight, Language, Line, Place, Tree};

use crate::buffer::{Buffer, Version};
use crate::change;
use crate::editor::{BufferId, RequestId};
use crate::markdown_live::Live;
use crate::text::Text;

/// The grammar a buffer's text is parsed by, by name; none if empty.
pub const GRAMMAR_SETTING: &str = "grammar";

/// Longer texts are not parsed: a tree takes many times the memory of its text.
///
/// shortcut: a fixed limit; make it a setting if people meet it.
pub const PARSED_BYTES: usize = 16 << 20;

/// A text to be parsed.
#[derive(Clone, Debug)]
pub struct ParseJob {
    pub request: RequestId,
    pub buffer: BufferId,
    language: &'static Language,
    text: Text,
    /// The tree there was, moved along with the changes since.
    old: Option<Tree>,
    dropped: Arc<AtomicBool>,
}

impl ParseJob {
    /// Parses the text. Nothing if the tree is no longer wanted or cannot be made.
    pub fn run(&self) -> Option<Tree> {
        Tree::parse(
            self.language,
            |byte| self.text.bytes_from(byte),
            self.old.as_ref(),
            || self.dropped.load(Ordering::Relaxed),
        )
    }
}

/// A job under way, which is told to stop when this is dropped.
struct Pending {
    request: RequestId,
    version: Version,
    dropped: Arc<AtomicBool>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

/// How many lines beyond those asked for the highlight query is run over, so that
/// the next questions of a key press, and of line moves after it, are answered by it.
const AROUND: usize = 32;

/// No wider stretch than this is asked about for lines that were not asked for, as
/// long lines would make it cost more than it saves.
const WIDENED_BYTES: usize = 64 << 10;

/// What the highlight query said of a stretch of the text of a version. The tree it
/// asked is the one there is: this goes whenever the tree changes.
struct Highlighted {
    version: Version,
    span: Range<usize>,
    found: Arc<[Highlight]>,
}

/// What is known of the syntax of one buffer.
#[derive(Default)]
pub(crate) struct Parsing {
    language: Option<&'static Language>,
    /// The tree, and the version of the text it has been moved along to.
    tree: Option<(Tree, Version)>,
    /// The version last asked to be parsed.
    asked: Option<Version>,
    /// One at a time, and not stopped for being behind: while someone types, a
    /// large text would otherwise never be parsed.
    pending: Option<Pending>,
    /// The last answer kept of the highlight query.
    highlighted: Mutex<Option<Highlighted>>,
    /// What Markdown's structure says to draw, for the version it was worked out for.
    live: Mutex<Option<(Version, Arc<Live>)>>,
}

impl Parsing {
    /// What the tree says of the faces of a stretch of the buffer's text, and maybe of
    /// more about it: the caller leaves out what it did not ask for. `keep` runs the
    /// query over lines around the stretch too. The answer is held on to, and a second
    /// question of the same text that it does not answer, over most of the same stretch,
    /// is taken to be a window being scrolled over it, which gets the lines around too,
    /// so that the next steps of the scroll are answered from what was kept.
    pub(crate) fn highlights(
        &self,
        buffer: &Buffer,
        span: Range<usize>,
        keep: bool,
    ) -> Arc<[Highlight]> {
        let Some(tree) = self.tree() else {
            return Arc::default();
        };
        let (text, version) = (buffer.text(), buffer.version());
        let mut kept = self
            .highlighted
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = kept.as_ref()
            && kept.version == version
            && kept.span.start <= span.start
            && span.end <= kept.span.end
        {
            return Arc::clone(&kept.found);
        }
        let mut asked = span.clone();
        // A window moved over the same text by under half its height; a jump of a page is
        // not asked around, as it would pay for lines it will not show.
        let scrolled = kept.as_ref().is_some_and(|kept| {
            let overlap = kept
                .span
                .end
                .min(span.end)
                .saturating_sub(kept.span.start.max(span.start));
            kept.version == version && overlap * 2 >= span.len()
        });
        if keep || scrolled {
            let first = text.line_of(span.start).saturating_sub(AROUND);
            let last = (text.line_of(span.end) + AROUND).min(text.line_count() - 1);
            let wide = text.line_range(first).start..text.line_range(last).end.max(span.end);
            if wide.len() <= WIDENED_BYTES {
                asked = wide;
            }
        }
        // A tree not yet parsed again may part a character.
        let floor = |at: usize| text.floor_char_boundary(at);
        let read = |range: Range<usize>| {
            let read = text.slice(floor(range.start)..floor(range.end));
            read.unwrap_or_default()
        };
        let found: Arc<[Highlight]> = tree.highlights(asked.clone(), read).into();
        *kept = Some(Highlighted {
            version,
            span: asked,
            found: Arc::clone(&found),
        });
        found
    }

    /// What Markdown's structure says to draw of the text, if its grammar is
    /// Markdown: worked out once for each version of the text.
    pub(crate) fn live(&self, buffer: &Buffer) -> Option<Arc<Live>> {
        let tree = self
            .tree()
            .filter(|tree| tree.language().name() == "markdown")?;
        let version = buffer.version();
        let mut kept = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((of, live)) = kept.as_ref()
            && *of == version
        {
            return Some(Arc::clone(live));
        }
        let live = Arc::new(Live::of(
            buffer.text(),
            &tree.parts(),
            crate::wrap::TAB_WIDTH,
        ));
        *kept = Some((version, Arc::clone(&live)));
        Some(live)
    }

    /// Drops what was kept of a tree that is no longer the one there is.
    fn forget_highlighted(&mut self) {
        *self.live.get_mut().unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .highlighted
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// The tree, which says of the text as it is now.
    pub(crate) fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref().map(|(tree, _)| tree)
    }

    /// Takes the grammar the buffer is to have, moves the tree along with the
    /// changes to the text, and returns the job to be done next, if one is.
    pub(crate) fn settle(
        &mut self,
        buffer: &Buffer,
        language: Option<&'static Language>,
        request: RequestId,
        id: BufferId,
    ) -> Option<ParseJob> {
        let language = language.filter(|_| buffer.text().len() <= PARSED_BYTES);
        // By itself rather than its name, which another grammar may be loaded as.
        let same = match (language, self.language) {
            (Some(new), Some(old)) => std::ptr::eq(new, old),
            (None, None) => true,
            _ => false,
        };
        if !same {
            *self = Parsing {
                language,
                ..Parsing::default()
            };
        }
        let language = language?;
        self.catch_up(buffer);
        let version = buffer.version();
        // One that failed is not tried again until the text changes.
        if self.pending.is_some() || self.asked == Some(version) {
            return None;
        }
        self.asked = Some(version);
        let dropped = Arc::new(AtomicBool::new(false));
        self.pending = Some(Pending {
            request,
            version,
            dropped: Arc::clone(&dropped),
        });
        Some(ParseJob {
            request,
            buffer: id,
            language,
            text: buffer.text().clone(),
            old: self.tree().cloned(),
            dropped,
        })
    }

    /// Takes what a job came to.
    pub(crate) fn arrived(&mut self, buffer: &Buffer, request: RequestId, tree: Option<Tree>) {
        let Some(pending) = self.pending.take_if(|pending| pending.request == request) else {
            return;
        };
        if let Some(tree) = tree {
            self.tree = Some((tree, pending.version));
            self.forget_highlighted();
            self.catch_up(buffer);
        }
    }

    /// Moves the tree along with the changes made since it was last, or drops it if
    /// they are no longer all known, as it would say of other text.
    pub(crate) fn catch_up(&mut self, buffer: &Buffer) {
        let Some((mut tree, version)) = self.tree.take() else {
            return;
        };
        let Some(past) = buffer.since(version) else {
            // Ask again, even if this version has been asked about.
            self.asked = None;
            self.forget_highlighted();
            return;
        };
        if version != buffer.version() {
            self.forget_highlighted();
        }
        for (before, changes) in past {
            // From the last, so that the places of those before it still hold.
            for edit in changes.edits().iter().rev() {
                tree.edit(&moved(before, edit));
            }
        }
        self.tree = Some((tree, buffer.version()));
    }
}

/// An edit of a text as a tree is told of it.
fn moved(before: &Text, edit: &change::Edit) -> Edit {
    let place = |at: usize| {
        let line = before.line_of(at);
        let column = at - before.line_range(line).start;
        Place { line, column }
    };
    let start_place = place(edit.start);
    let new_end_place = match edit.text.rfind('\n') {
        Some(last) => Place {
            line: start_place.line + edit.text.matches('\n').count(),
            column: edit.text.len() - last - 1,
        },
        None => Place {
            line: start_place.line,
            column: start_place.column + edit.text.len(),
        },
    };
    Edit {
        start: edit.start,
        old_end: edit.end,
        new_end: edit.start + edit.text.len(),
        start_place,
        old_end_place: place(edit.end),
        new_end_place,
    }
}

/// How long a command waits for a tree to be parsed again.
const CATCH_UP: Duration = Duration::from_millis(20);

/// No command waits for a longer text to be parsed again. Parsing even a small
/// change takes longer the longer the text is, and typing is not to wait for it.
const CAUGHT_UP_BYTES: usize = 256 << 10;

/// The tree parsed again if it is behind its text, as one is that keys have come
/// faster than parses for, and says little of what was just typed. Parsing again is
/// given up after a moment.
pub(crate) fn caught_up(tree: Tree, text: &Text) -> Tree {
    if text.len() > CAUGHT_UP_BYTES {
        return tree;
    }
    let until = Instant::now() + CATCH_UP;
    let fresh = tree.caught_up(|byte| text.bytes_from(byte), || Instant::now() > until);
    fresh.unwrap_or(tree)
}

/// The lines that parts of a text may be folded to: for each line a part of
/// several lines starts on, in order, that line and the last one to fold under it.
/// A last line that closes the part, such as with a `}`, is left showing.
pub fn fold_lines(text: &Text, parts: &[Range<usize>]) -> Vec<(usize, usize)> {
    let line_of = |at| text.line_of(text.floor_char_boundary(at));
    let mut folds = BTreeMap::new();
    for part in parts {
        let under = line_of(part.start);
        let mut last = line_of(part.end.saturating_sub(1));
        if last > under && closes(&text.slice(text.line_range(last)).unwrap_or_default()) {
            last -= 1;
        }
        if last > under {
            let furthest = folds.entry(under).or_insert(last);
            *furthest = last.max(*furthest);
        }
    }
    folds.into_iter().collect()
}

/// The lines that may be folded by their indentation, for text without a grammar: for
/// each line followed by more indented ones, in order, that line and the last of them.
/// Blank lines belong to what they are between, and not to the end of it.
// shortcut: a tab counts as eight columns of indentation, whatever the buffer's
// tab-width; carry that in if mixed indentation is seen to fold wrongly.
pub fn indent_folds(text: &Text) -> Vec<(usize, usize)> {
    let mut folds = Vec::new();
    // The lines still open, by their indentation, and the last line with text seen.
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut last_text = 0;
    for line in 0..text.line_count() {
        let held = text.slice(text.line_range(line)).unwrap_or_default();
        let held = held.to_string();
        if held.trim().is_empty() {
            continue;
        }
        let indent = crate::wrap::columns(&held[..held.len() - held.trim_start().len()]);
        while let Some(&(under, _)) = open.last().filter(|&&(_, deep)| deep >= indent) {
            open.pop();
            if last_text > under {
                folds.push((under, last_text));
            }
        }
        open.push((line, indent));
        last_text = line;
    }
    for (under, _) in open.into_iter().rev() {
        if last_text > under {
            folds.push((under, last_text));
        }
    }
    folds.sort_unstable();
    folds
}

/// Whether a line starts by closing what an earlier one opened.
fn closes(line: &str) -> bool {
    let line = line.trim_start();
    let word = line.split([' ', '\t', ';']).next().unwrap_or_default();
    ["}", ")", "]", "</"]
        .iter()
        .any(|closer| line.starts_with(closer))
        || (["fi", "done", "esac"].contains(&word) && !line.contains('='))
}

/// The spaces and tabs a line starts with.
pub(crate) fn leading(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// What the line whose first character is at `first` is to be indented by, or nothing
/// if it is to be left. `at` is where it starts, or where it is being broken off,
/// `made` holds lines that are to be indented otherwise than they are, and one step
/// further is `unit`.
pub(crate) fn indentation(
    tree: &Tree,
    text: &Text,
    [at, first]: [usize; 2],
    new: bool,
    (made, unit): (&BTreeMap<usize, String>, &str),
) -> Result<Option<String>, String> {
    // A tree that was not parsed again may part a character.
    let read = |range: Range<usize>| {
        let range = text.floor_char_boundary(range.start)..text.floor_char_boundary(range.end);
        text.slice(range).unwrap_or_default()
    };
    let rest = read(first..text.line_range(text.line_of(first)).end);
    let mut before = None;
    let mut row = text.line_of(at) + 1;
    while before.is_none() && row > 0 {
        row -= 1;
        let range = text.line_range(row);
        if range.start < at {
            let held = read(range.start..range.end.min(at));
            before = Some((range.start, held)).filter(|(_, held)| !held.trim().is_empty());
        }
    }
    let line = Line {
        at,
        first,
        text: &rest,
        new,
        before: before.as_ref().map(|(start, held)| (*start, held.as_str())),
    };
    let Some(found) = tree.indent(line, read)? else {
        return Ok(None);
    };
    let mut indentation = match found.like {
        Some(like) => {
            let row = text.line_of(like);
            match made.get(&row) {
                Some(made) => made.clone(),
                None => leading(&read(text.line_range(row))).to_owned(),
            }
        }
        None => String::new(),
    };
    if found.deeper {
        indentation.push_str(unit);
    }
    Ok(Some(indentation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{Origin, Transaction};
    use crate::change::ChangeSet;
    use crate::format::FileFormat;

    fn change(buffer: &mut Buffer, edits: Vec<change::Edit>) {
        let changes = ChangeSet::new(edits).unwrap();
        let transaction = Transaction::new(buffer.version(), changes, Origin::user(1));
        buffer.apply(transaction).unwrap();
    }

    fn strings(parsing: &Parsing, buffer: &Buffer) -> Vec<String> {
        let text = buffer.text();
        let tree = parsing.tree().unwrap();
        let found = tree.highlights(0..text.len(), |range| text.slice(range).unwrap());
        let strings = found
            .into_iter()
            .filter(|found| found.face == Some("string"));
        strings
            .map(|found| text.slice(found.range).unwrap())
            .collect()
    }

    #[test]
    fn highlights_kept_are_not_served_of_an_edited_or_parsed_again_text() {
        let text = Text::from("let a = 1;\n".repeat(200).as_str());
        let mut buffer = Buffer::new(text, FileFormat::default());
        let mut parsing = Parsing::default();
        let rust = vyne_syntax::language("rust");
        let (id, one, two) = (BufferId(1), RequestId(1), RequestId(2));
        let job = parsing.settle(&buffer, rust, one, id).unwrap();
        parsing.arrived(&buffer, one, job.run());
        let strings = |parsing: &Parsing, buffer: &Buffer| {
            let found = parsing.highlights(buffer, 0..22, true);
            let strings = found.iter().filter(|found| found.face == Some("string"));
            strings.filter(|found| found.range.start < 22).count()
        };
        assert_eq!(strings(&parsing, &buffer), 0);
        // The same question again, and a narrower one, are answered from what was kept.
        let kept = parsing.highlights(&buffer, 0..22, true);
        assert!(Arc::ptr_eq(
            &kept,
            &parsing.highlights(&buffer, 11..22, false)
        ));
        // An edit, before the tree is told of it and after, and the parse of it.
        change(&mut buffer, vec![change::Edit::new(8..9, "\"s\"")]);
        assert!(!Arc::ptr_eq(
            &kept,
            &parsing.highlights(&buffer, 0..22, true)
        ));
        parsing.catch_up(&buffer);
        let job = parsing.settle(&buffer, rust, two, id).unwrap();
        let behind = parsing.highlights(&buffer, 0..22, true);
        parsing.arrived(&buffer, two, job.run());
        assert!(!Arc::ptr_eq(
            &behind,
            &parsing.highlights(&buffer, 0..22, true)
        ));
        assert_eq!(strings(&parsing, &buffer), 1);
    }

    #[test]
    fn a_window_scrolled_over_a_text_is_answered_from_the_lines_asked_around_the_second_time() {
        let text = Text::from("let a = 1;\n".repeat(400).as_str());
        let mut buffer = Buffer::new(text, FileFormat::default());
        let mut parsing = Parsing::default();
        let rust = vyne_syntax::language("rust");
        let (id, one) = (BufferId(1), RequestId(1));
        let job = parsing.settle(&buffer, rust, one, id).unwrap();
        parsing.arrived(&buffer, one, job.run());
        let at = |buffer: &Buffer, n: usize| {
            let text = buffer.text();
            text.line_range(n).start..text.line_range(n + 20).end
        };
        let first = parsing.highlights(&buffer, at(&buffer, 100), false);
        // The next window is not in what was kept, and is asked over its neighbours.
        let second = parsing.highlights(&buffer, at(&buffer, 105), false);
        assert!(!Arc::ptr_eq(&first, &second));
        // The steps after it, as far as the neighbours go, are not asked again.
        assert!(Arc::ptr_eq(
            &second,
            &parsing.highlights(&buffer, at(&buffer, 110), false)
        ));
        assert!(Arc::ptr_eq(
            &second,
            &parsing.highlights(&buffer, at(&buffer, 95), false)
        ));
        // A change of the text begins again with the window alone.
        change(&mut buffer, vec![change::Edit::new(0..0, "x")]);
        parsing.catch_up(&buffer);
        let after = parsing.highlights(&buffer, at(&buffer, 105), false);
        assert!(!Arc::ptr_eq(&second, &after));
        assert!(!Arc::ptr_eq(
            &after,
            &parsing.highlights(&buffer, at(&buffer, 110), false)
        ));
    }

    #[test]
    fn a_tree_follows_the_text_while_it_is_parsed_again() {
        let text = Text::from("let a = \"x\";\nlet b = \"y\";\n");
        let mut buffer = Buffer::new(text, FileFormat::default());
        let mut parsing = Parsing::default();
        let rust = vyne_syntax::language("rust");
        let (id, one, two) = (BufferId(1), RequestId(1), RequestId(2));
        let job = parsing.settle(&buffer, rust, one, id).unwrap();
        assert!(parsing.settle(&buffer, rust, two, id).is_none());
        // Typed while the job is under way: two edits at once, with new lines.
        let edits = vec![
            change::Edit::new(0..0, "// c\n"),
            change::Edit::new(13..13, "\n\n"),
        ];
        change(&mut buffer, edits);
        assert!(parsing.settle(&buffer, rust, two, id).is_none());
        parsing.arrived(&buffer, one, job.run());
        assert_eq!(strings(&parsing, &buffer), ["\"x\"", "\"y\""]);
        let job = parsing.settle(&buffer, rust, two, id).unwrap();
        parsing.arrived(&buffer, two, job.run());
        assert_eq!(strings(&parsing, &buffer), ["\"x\"", "\"y\""]);
        assert!(parsing.settle(&buffer, rust, one, id).is_none());
        // Another grammar starts afresh, and stops what was under way.
        change(&mut buffer, vec![change::Edit::new(0..0, " ")]);
        let job = parsing.settle(&buffer, rust, one, id).unwrap();
        let scheme = vyne_syntax::language("scheme");
        assert!(parsing.settle(&buffer, scheme, two, id).is_some());
        assert!(job.dropped.load(Ordering::Relaxed));
        assert!(parsing.tree().is_none());
    }

    #[test]
    fn lines_fold_under_the_one_they_are_indented_beyond() {
        let text = Text::from("a:\n  b:\n    c\n\n    d\n  e\nf\n  g\n\n");
        // Blank lines at the end of a part are left out of it.
        assert_eq!(indent_folds(&text), [(0, 5), (1, 4), (6, 7)]);
        assert_eq!(indent_folds(&Text::from("a\nb")), []);
    }
}
