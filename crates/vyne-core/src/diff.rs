//! A diff of a text, written to be read: a heading with the file's name, then each
//! changed part under a heading of its own, among the lines around it, coloured by
//! the text's syntax. A line has a mark in a gutter, its number in each text, and
//! itself. See `docs/features/diffs.md`.

use std::ops::Range;
use std::time::{Duration, Instant};

use vyne_syntax::{Language, Tree};

use crate::change::Edit;
use crate::compare;
use crate::markdown::{Faces, Rendered};
use crate::text::Text;

/// The unchanged lines shown on either side of changed ones, unless asked otherwise.
pub const CONTEXT: usize = 3;

/// Longer texts are not coloured by their syntax.
///
/// shortcut: both texts are parsed whole where the diff is made, which this and
/// [`PARSING`] bound; parse them as buffers' texts are if people want more.
const COLOURED: usize = 1 << 20;

/// The longest the parsing of one text may take.
const PARSING: Duration = Duration::from_millis(50);

/// Lines that go, those that come in their place, and the number of the first.
struct Replaced {
    first: usize,
    old: Vec<String>,
    new: Vec<String>,
}

/// A text with its tree, for the faces of its lines.
struct Painted {
    text: Text,
    tree: Tree,
}

impl Painted {
    fn new(language: &'static Language, text: Text) -> Option<Self> {
        if text.len() > COLOURED {
            return None;
        }
        let until = Instant::now() + PARSING;
        let read = |byte| text.bytes_from(byte);
        let tree = Tree::parse(language, read, None, || Instant::now() > until)?;
        Some(Self { text, tree })
    }

    /// Adds the faces of a line, as they fall where it is written at `at`.
    fn line(&self, number: usize, at: usize, faces: &mut Faces) {
        if number >= self.text.line_count() {
            return;
        }
        let line = self.text.line_range(number);
        let read = |range: Range<usize>| self.text.slice(range).unwrap_or_default();
        for found in self.tree.highlights(line.clone(), read) {
            let start = found.range.start.max(line.start);
            let end = found.range.end.min(line.end);
            if let Some(face) = found.face.filter(|_| start < end) {
                faces.push((at + start - line.start..at + end - line.start, face));
            }
        }
    }
}

/// The lines of a changed part, as they are written.
struct Body {
    text: String,
    faces: Faces,
    /// The columns a line's number takes.
    wide: usize,
}

impl Body {
    /// Writes a line with its numbers, counted from zero, in the old text and the
    /// new: one that has only one of them is removed or added. `words` is the stretch
    /// of it to be marked.
    fn line(
        &mut self,
        numbers: [Option<usize>; 2],
        said: &str,
        painted: Option<&Painted>,
        words: Option<Range<usize>>,
    ) {
        let (bar, changed) = match numbers {
            [Some(_), None] => ("┆", Some(["diff-removed", "error", "diff-removed-word"])),
            [None, Some(_)] => ("▎", Some(["diff-added", "success", "diff-added-word"])),
            _ => (" ", None),
        };
        let from = self.text.len();
        self.text.push_str(bar);
        self.text.push(' ');
        let numbered = self.text.len();
        for number in numbers {
            let shown = number.map_or_else(String::new, |number| (number + 1).to_string());
            self.text
                .push_str(&format!("{shown:>wide$} ", wide = self.wide));
        }
        self.text.push(' ');
        let code = self.text.len();
        self.text.push_str(said);
        // Each over the one before: the line, its gutter, its syntax, the words.
        if let Some([line, gutter, _]) = changed {
            self.faces.push((from..self.text.len(), line));
            self.faces.push((from..from + bar.len(), gutter));
        }
        self.faces.push((numbered..code, "subtle"));
        let number = numbers[1].or(numbers[0]);
        if let Some((painted, number)) = painted.zip(number) {
            painted.line(number, code, &mut self.faces);
        }
        if let Some(([_, _, word], part)) = changed.zip(words.filter(|part| !part.is_empty())) {
            self.faces.push((code + part.start..code + part.end, word));
        }
        self.text.push('\n');
    }
}

/// Writes text in faces, each over the one before.
fn put(written: &mut String, faces: &mut Faces, said: &str, in_faces: &[&'static str]) {
    let range = written.len()..written.len() + said.len();
    faces.extend(in_faces.iter().map(|&face| (range.clone(), face)));
    written.push_str(said);
}

/// Ends a line that heads what is below it, with its face behind all of it.
fn headed(written: &mut String, faces: &mut Faces, from: usize, first: usize) {
    faces.insert(first, (from..written.len(), "diff-heading"));
    written.push('\n');
}

/// A diff of a text and what changes make of it. The changes are in order and apart.
/// `context` unchanged lines are shown around them, and `language`, if given, colours
/// the lines.
pub fn render(
    name: &str,
    text: &Text,
    edits: &[Edit],
    context: usize,
    language: Option<&'static Language>,
) -> Rendered {
    let replaced = replaced(text, edits);
    // The empty line after a last line break is none to show.
    let count = text.line_count();
    let lines = count - usize::from(text.line_range(count - 1).is_empty());
    let gone: usize = replaced.iter().map(|one| one.old.len()).sum();
    let come: usize = replaced.iter().map(|one| one.new.len()).sum();
    let (mut written, mut faces) = (String::new(), Faces::new());
    put(
        &mut written,
        &mut faces,
        &format!("▾ {name}"),
        &["text", "markdown-heading"],
    );
    for (bar, face, count) in [("▎", "success", come), ("┆", "error", gone)] {
        written.push_str("  ");
        put(&mut written, &mut faces, bar, &[face]);
        put(&mut written, &mut faces, &count.to_string(), &["muted"]);
    }
    headed(&mut written, &mut faces, 0, 0);
    let wide = (text.line_count() + come).to_string().len().max(4);
    let old = language.and_then(|language| Painted::new(language, text.clone()));
    let new = language.filter(|_| old.is_some()).and_then(|language| {
        let made = applied(text, 0..text.len(), edits);
        Painted::new(language, Text::from(made.as_str()))
    });
    let line = |number| text.slice(text.line_range(number)).unwrap_or_default();
    // How many lines further down the new text is.
    let mut down = 0_isize;
    let apart = |a: &Replaced, b: &Replaced| {
        b.first > (a.first + a.old.len()).saturating_add(context.saturating_mul(2))
    };
    for together in replaced.chunk_by(|a, b| !apart(a, b)) {
        let from = together[0].first.saturating_sub(context);
        let new_from = from.saturating_add_signed(down);
        let mut body = Body {
            text: String::new(),
            faces: Faces::new(),
            wide,
        };
        let (mut at, mut before, mut after) = (from, 0, 0);
        // A line neither added nor removed, coloured as it will be.
        let unchanged = |body: &mut Body, number, made| {
            body.line(
                [Some(number), Some(made)],
                &line(number),
                new.as_ref(),
                None,
            );
        };
        for one in together {
            for number in at..one.first {
                unchanged(&mut body, number, new_from + after);
                (before, after) = (before + 1, after + 1);
            }
            // Each line replaced, paired in order with the one in its place, shows which
            // of their words differ.
            let paired = one.old.iter().zip(&one.new);
            let words: Vec<_> = paired.map(|(old, new)| changed(old, new)).collect();
            let parts = |number: usize| words.get(number).cloned().flatten();
            for (number, said) in one.old.iter().enumerate() {
                let part = parts(number).map(|parts| parts.0);
                let numbers = [Some(one.first + number), None];
                body.line(numbers, said, old.as_ref(), part);
            }
            for (number, said) in one.new.iter().enumerate() {
                let part = parts(number).map(|parts| parts.1);
                let numbers = [None, Some(new_from + after + number)];
                body.line(numbers, said, new.as_ref(), part);
            }
            at = one.first + one.old.len();
            before += one.old.len();
            after += one.new.len();
        }
        for number in at..lines.min(at.saturating_add(context)) {
            unchanged(&mut body, number, new_from + after);
            (before, after) = (before + 1, after + 1);
        }
        // The lines of the new text shown; where none are, the one they would follow.
        let shown = match after {
            0 => format!("▾ line {new_from}"),
            1 => format!("▾ line {}", new_from + 1),
            _ => format!("▾ lines {}–{}", new_from + 1, new_from + after),
        };
        let (start, first) = (written.len(), faces.len());
        put(&mut written, &mut faces, &shown, &["text"]);
        // What the lines shown are part of, as `diff -p` says it.
        let opens = |c: char| c.is_alphabetic() || c == '_' || c == '$';
        let part_of = (0..from).rev().find(|&n| line(n).starts_with(opens));
        if let Some(number) = part_of {
            written.push_str("   ");
            put(&mut written, &mut faces, &line(number), &["muted"]);
        }
        headed(&mut written, &mut faces, start, first);
        let start = written.len();
        let within = body.faces.into_iter();
        faces.extend(within.map(|(range, face)| (range.start + start..range.end + start, face)));
        written.push_str(&body.text);
        down += after.cast_signed() - before.cast_signed();
    }
    Rendered {
        text: written,
        faces,
    }
}

/// A diff of two texts, as [`render`] writes it.
pub fn between(
    name: &str,
    old: &str,
    new: &str,
    context: usize,
    language: Option<&'static Language>,
) -> Rendered {
    let edits = line_edits(old, new);
    render(name, &Text::from(old), &edits, context, language)
}

/// The new text with only the hunks `keep` says yes to made, the others left as they are
/// in the old text, and how many hunks there are. Hunks are counted as [`render`] heads
/// them, from 0. With `keep` saying no to one hunk, it is reverted in the new text; with
/// yes to one only, it is the only change left.
pub fn with_hunks(
    old: &str,
    new: &str,
    context: usize,
    keep: &dyn Fn(usize) -> bool,
) -> (String, usize) {
    let text = Text::from(old);
    let edits = line_edits(old, new);
    let replaced = replaced(&text, &edits);
    // The hunk each stretch is in, which is how the stretches are grouped to be shown.
    let mut hunk_of = Vec::with_capacity(replaced.len());
    let mut hunks = 0;
    for (at, one) in replaced.iter().enumerate() {
        if at > 0 {
            let before = &replaced[at - 1];
            let apart = one.first
                > (before.first + before.old.len()).saturating_add(context.saturating_mul(2));
            hunks += usize::from(apart);
        }
        hunk_of.push(hunks);
    }
    let count = if replaced.is_empty() { 0 } else { hunks + 1 };
    let kept: Vec<&Edit> = edits
        .iter()
        .filter(|edit| {
            let line = text.line_of(edit.start);
            let at = replaced
                .partition_point(|one| one.first <= line)
                .saturating_sub(1);
            hunk_of.get(at).is_none_or(|hunk| keep(*hunk))
        })
        .collect();
    (applied(&text, 0..text.len(), kept), count)
}

/// The lines of one hunk of a unified diff, each as its own line of text, led by a gutter
/// (`+`, `−` or a space), with the faces of a diff: the line's colour, its syntax and the
/// words that differ between each replaced line and the one in its place. Faces are counted from the line's
/// start. A line is its sign, as the diff has it, then its text; `\` is a note.
pub fn hunk_lines(lines: &[String], language: Option<&'static Language>) -> Vec<(String, Faces)> {
    let (mut old, mut new) = (String::new(), String::new());
    let (mut gone, mut come) = (0, 0);
    // Each line's number in the old and the new text.
    let mut numbers = Vec::new();
    for line in lines {
        let (sign, said) = line.split_at(line.chars().next().map_or(0, char::len_utf8));
        let number = match sign {
            "-" => [Some(gone), None],
            "+" => [None, Some(come)],
            "\\" => [None, None],
            _ => [Some(gone), Some(come)],
        };
        if number[0].is_some() {
            old.push_str(said);
            old.push('\n');
            gone += 1;
        }
        if number[1].is_some() {
            new.push_str(said);
            new.push('\n');
            come += 1;
        }
        numbers.push(number);
    }
    let paint = |language: Option<&'static Language>, text: &str| {
        language.and_then(|language| Painted::new(language, Text::from(text)))
    };
    let (old_painted, new_painted) = (paint(language, &old), paint(language, &new));
    // The words of runs of removed lines and the added ones after them, paired in order.
    let sign = |at: usize| lines.get(at).and_then(|line| line.chars().next());
    let mut words: Vec<Option<Range<usize>>> = vec![None; lines.len()];
    let mut at = 0;
    while at < lines.len() {
        if sign(at) != Some('-') {
            at += 1;
            continue;
        }
        let removed = (at..lines.len())
            .take_while(|&n| sign(n) == Some('-'))
            .count();
        let added = (at + removed..lines.len())
            .take_while(|&n| sign(n) == Some('+'))
            .count();
        for n in at..at + removed.min(added) {
            let (a, b) = (&lines[n][1..], &lines[n + removed][1..]);
            if let Some((x, y)) = changed(a, b) {
                words[n] = Some(x);
                words[n + removed] = Some(y);
            }
        }
        at += removed + added;
    }
    let mut drawn = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let sign = sign(n).unwrap_or(' ');
        let said = &line[sign.len_utf8()..];
        let mark = match sign {
            '+' => "+",
            '-' => "−",
            _ => " ",
        };
        // A note keeps its backslash in the place of the gutter, right against its words.
        let mut text = if sign == '\\' {
            "  \\".to_owned()
        } else {
            format!("  {mark} ")
        };
        let code = text.len();
        text.push_str(said);
        let mut faces = Faces::new();
        let colours = match sign {
            '-' => Some(["diff-removed", "error", "diff-removed-word"]),
            '+' => Some(["diff-added", "success", "diff-added-word"]),
            _ => None,
        };
        if let Some([row, gutter, _]) = colours {
            faces.push((0..text.len(), row));
            faces.push((2..2 + mark.len(), gutter));
        }
        if sign == '\\' {
            faces.push((code..text.len(), "muted"));
        }
        let (painted, number) = if sign == '-' {
            (&old_painted, numbers[n][0])
        } else {
            (&new_painted, numbers[n][1])
        };
        if let Some((painted, number)) = painted.as_ref().zip(number) {
            painted.line(number, code, &mut faces);
        }
        if let Some(([_, _, word], part)) = colours.zip(words[n].clone()) {
            faces.push((code + part.start..code + part.end, word));
        }
        drawn.push((text, faces));
    }
    drawn
}

/// The text of a range as the changes within it leave it.
fn applied<'a>(
    text: &Text,
    range: Range<usize>,
    edits: impl IntoIterator<Item = &'a Edit>,
) -> String {
    let mut made = String::new();
    let mut at = range.start;
    for edit in edits {
        made.push_str(&text.slice(at..edit.start).unwrap_or_default());
        made.push_str(&edit.text);
        at = edit.end;
    }
    made.push_str(&text.slice(at..range.end).unwrap_or_default());
    made
}

/// The stretches of lines that changes replace, apart from one another.
fn replaced(text: &Text, edits: &[Edit]) -> Vec<Replaced> {
    // The runs of lines the changes touch, from one to another.
    let mut touched: Vec<(usize, usize, Vec<&Edit>)> = Vec::new();
    for edit in edits {
        let (first, last) = (text.line_of(edit.start), text.line_of(edit.end));
        match touched.last_mut() {
            Some(run) if first <= run.1 => {
                run.1 = run.1.max(last);
                run.2.push(edit);
            }
            _ => touched.push((first, last, vec![edit])),
        }
    }
    let mut all: Vec<Replaced> = Vec::new();
    for (first, last, edits) in touched {
        let range = text.line_range(first).start..text.line_range(last).end;
        let Some(old) = text.slice(range.clone()) else {
            continue;
        };
        let new = applied(text, range, edits);
        let mut old: Vec<String> = old.split('\n').map(str::to_owned).collect();
        let mut new: Vec<String> = new.split('\n').map(str::to_owned).collect();
        let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        old.drain(..same);
        new.drain(..same);
        let ends = old.iter().rev().zip(new.iter().rev());
        let ends = ends.take_while(|(a, b)| a == b).count();
        old.truncate(old.len() - ends);
        new.truncate(new.len() - ends);
        if old.is_empty() && new.is_empty() {
            continue;
        }
        let first = first + same;
        // Lines next to one another are shown as one stretch, the old before the new.
        match all.last_mut() {
            Some(last) if last.first + last.old.len() == first => {
                last.old.extend(old);
                last.new.extend(new);
            }
            _ => all.push(Replaced { first, old, new }),
        }
    }
    all
}

/// The runs of whole lines of `old` that others, or none, take the place of in `new`:
/// how a three-way merge reads what each side changed.
#[must_use]
pub fn line_changes(old: &str, new: &str) -> Vec<crate::Change> {
    compare::changes(old, new, &|| false).unwrap_or_default()
}

/// How many lines [`about`] gives at most, and how many of them are before the change.
const ABOUT: usize = 80;
const ABOVE: usize = 8;

/// `new` about the first place where it differs from `old`, or from its beginning if it does
/// not: the first line given, from zero, and the lines, each led by ` `, by `+` if `old`
/// lacks it, or by `-` if it is one of `old`'s that went from there.
pub(crate) fn about(old: &str, new: &str) -> (usize, Vec<String>) {
    let changes = line_changes(old, new);
    let first = changes.first().map_or(0, |change| change.new.start);
    let first = first.saturating_sub(ABOVE);
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut lines = Vec::new();
    let mut changes = changes.iter().peekable();
    let mut at = first;
    while lines.len() < ABOUT {
        if let Some(change) = changes.next_if(|change| change.new.start <= at) {
            let gone = old[change.old.clone()]
                .iter()
                .map(|line| format!("-{line}"));
            let come = new[change.new.clone()]
                .iter()
                .map(|line| format!("+{line}"));
            lines.extend(gone.chain(come));
            at = change.new.end;
        } else if let Some(line) = new.get(at) {
            lines.push(format!(" {line}"));
            at += 1;
        } else {
            break;
        }
    }
    lines.truncate(ABOUT);
    (first, lines)
}

/// The changes of whole lines that make `old` into `new`, keeping the most lines.
fn line_edits(old: &str, new: &str) -> Vec<Edit> {
    let lines: Vec<&str> = new.split_inclusive('\n').collect();
    // Where each line of the old text starts, and where the last ends.
    let ends = old.split_inclusive('\n').scan(0, |at, line| {
        *at += line.len();
        Some(*at)
    });
    let starts: Vec<usize> = std::iter::once(0).chain(ends).collect();
    let changes = compare::changes(old, new, &|| false).unwrap_or_default();
    let edits = changes.into_iter().map(|change| {
        let range = starts[change.old.start]..starts[change.old.end];
        Edit::new(range, lines[change.new].concat())
    });
    edits.collect()
}

/// A stretch of a line that differs from the line it takes the place of, with the
/// words it begins and ends in taken whole, in each of the two. None where the lines
/// have nothing in common.
fn changed(old: &str, new: &str) -> Option<(Range<usize>, Range<usize>)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let in_word = |text: &str| text.chars().next().is_some_and(word);
    let pairs = old.chars().zip(new.chars()).take_while(|(a, b)| a == b);
    let mut before: usize = pairs.map(|(c, _)| c.len_utf8()).sum();
    while let Some(c) = old[..before].chars().next_back()
        && word(c)
        && (in_word(&old[before..]) || in_word(&new[before..]))
    {
        before -= c.len_utf8();
    }
    let (old_rest, new_rest) = (&old[before..], &new[before..]);
    let pairs = old_rest.chars().rev().zip(new_rest.chars().rev());
    let pairs = pairs.take_while(|(a, b)| a == b);
    let mut after: usize = pairs.map(|(c, _)| c.len_utf8()).sum();
    let ends_word = |text: &str| text.chars().next_back().is_some_and(word);
    while let Some(c) = old_rest[old_rest.len() - after..].chars().next()
        && word(c)
        && (ends_word(&old_rest[..old_rest.len() - after])
            || ends_word(&new_rest[..new_rest.len() - after]))
    {
        after -= c.len_utf8();
    }
    let part = |text: &str| before..text.len() - after;
    (before + after > 0).then(|| (part(old), part(new)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_written_as_a_diff() {
        // Words that differ are taken whole.
        let parts = changed("call add_up(1)", "call add_upx(1)");
        assert_eq!(parts, Some((5..11, 5..12)));
        assert_eq!(changed("a", "b"), None);

        let text = Text::from("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n");
        let edit = |start, end, new: &str| Edit::new(start..end, new);
        let diff = |edits: &[Edit]| render("f", &text, edits, CONTEXT, None).text;
        // `b` replaced, a line taken out far below, and one added at the end.
        let edits = [edit(2, 3, "B"), edit(18, 20, ""), edit(22, 22, "l\n")];
        // A line's gutter, its numbers in the two texts, and itself.
        assert!(diff(&edits).contains("\n┆    2       b\n▎         2  B\n"));
        let expected = [
            "▾ f ▎2 ┆2",
            "▾ lines 1–5",
            "1 1 a",
            "┆ 2 b",
            "▎ 2 B",
            "3 3 c",
            "4 4 d",
            "5 5 e",
            "▾ lines 7–11 f",
            "7 7 g",
            "8 8 h",
            "9 9 i",
            "┆ 10 j",
            "11 10 k",
            "▎ 11 l",
        ];
        assert_eq!(words(&diff(&edits)), expected);
        // Changes of lines next to one another stay together.
        let edits = [edit(0, 1, "A"), edit(2, 3, "B")];
        let expected = ["┆ 1 a", "┆ 2 b", "▎ 1 A", "▎ 2 B", "3 3 c"];
        assert_eq!(words(&diff(&edits))[2..7], expected);
    }

    /// The lines of a diff with one space between what they hold.
    fn words(diff: &str) -> Vec<String> {
        let squeezed = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
        diff.lines().map(squeezed).collect()
    }

    #[test]
    fn an_uneven_run_marks_the_words_of_the_lines_it_pairs() {
        let lines = ["-call(status)", "+call(porcelain)", "+more()"].map(String::from);
        let marked: Vec<_> = hunk_lines(&lines, None)
            .into_iter()
            .flat_map(|(text, faces)| {
                let words = faces
                    .into_iter()
                    .filter(|(_, face)| face.ends_with("-word"));
                words
                    .map(move |(range, _)| text[range].to_owned())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(marked, ["status", "porcelain"]);
    }

    #[test]
    fn two_texts_are_compared_line_by_line() {
        let old = "a\nb\nc\nd\ne";
        let new = "a\nc\nd\nx\ne\ny";
        let said = between("f", old, new, 0, None).text;
        // `b` goes, `x` comes, and the last line changes as it gets a line break.
        let expected = [
            "▾ f ▎3 ┆2",
            "▾ line 1 a",
            "┆ 2 b",
            "▾ lines 4–6 d",
            "┆ 5 e",
            "▎ 4 x",
            "▎ 5 e",
            "▎ 6 y",
        ];
        assert_eq!(words(&said), expected);
        assert_eq!(between("f", old, old, 3, None).text, "▾ f  ▎0  ┆0\n");
    }

    #[test]
    fn a_diff_is_coloured_by_its_syntax() {
        let rust = vyne_syntax::language("rust");
        let old = "fn f() {\n    let a = 1;\n    let b = 2;\n}\n";
        let new = "fn f() {\n    let a = 1;\n    let b = \"é\";\n}\n";
        let Rendered { text, faces } = between("f.rs", old, new, 1, rust);
        // What is written with each face, and the mark of its line.
        let faced = |wanted: &str| {
            let found = faces.iter().filter(|(_, face)| *face == wanted);
            let said = found.map(|(range, _)| {
                let from = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
                (text[from..].chars().next().unwrap(), &text[range.clone()])
            });
            said.collect::<Vec<_>>()
        };
        // In the unchanged lines and both sides, not in the headings.
        let keywords = faced("keyword");
        for expected in [(' ', "let"), ('┆', "let"), ('▎', "let")] {
            assert!(keywords.contains(&expected), "{expected:?} in {keywords:?}");
        }
        assert!(keywords.iter().all(|&(mark, _)| mark != '▾'));
        assert_eq!(faced("string"), [('▎', "\"é\"")]);
        // Punctuation is muted too.
        let mut headings = faced("muted").into_iter().filter(|&(mark, _)| mark == '▾');
        assert_eq!(headings.next_back(), Some(('▾', "fn f() {")));
        // The line's face is under its syntax, and the words' over it.
        let place = |wanted| faces.iter().position(|(_, face)| *face == wanted).unwrap();
        assert!(place("diff-added") < place("string"));
        assert!(place("string") < place("diff-added-word"));
    }
}
