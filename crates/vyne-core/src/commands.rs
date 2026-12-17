//! The commands written in Rust, which Scheme declares and binds to keys.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use vyne_syntax::Tree;

use crate::argument::Argument;
use crate::buffer::{Applied, ApplyError};
use crate::change::{Assoc, ChangeSet, Edit};
use crate::command::{CommandError, CommandFn};
use crate::editor::{self, Chosen, CompletionOp, Context, Effect, SELF_INSERT, Snippet, Then};
use crate::history::{Author, Reach as UndoReach, UndoTarget};
use crate::key::KeyCode;
use crate::pairs;
use crate::prompt;
use crate::script::Leave;
use crate::search::SearchOp;
use crate::selection::{Selection, SelectionRange};
use crate::syntax;
use crate::text::Text;
use crate::wrap::{self, Hidden, Rows, Span, Spans, along, at_along, weight_of};

/// This file's text, which help shows to those who ask where a command is defined.
pub const SOURCE: &str = include_str!("commands.rs");

/// The commands Rust can run itself, by the name scripts ask for them with. Which
/// commands exist, what they are called and the keys that run them are decided in
/// Scheme (`vyne-script`'s `commands.scm`).
const HELPERS: [(&str, CommandFn); 57] = [
    ("apply-server-changes", apply_changes),
    ("discard-server-changes", discard_changes),
    ("complete", complete),
    ("completion-next", completion_next),
    ("completion-previous", completion_previous),
    ("completion-accept", completion_accept),
    (ACCEPT_CHOSEN, completion_accept),
    ("completion-close", completion_close),
    ("snippet-next-place", snippet_next_place),
    ("snippet-previous-place", snippet_previous_place),
    (SELF_INSERT, self_insert),
    ("newline", newline),
    ("newline-and-indent", newline_and_indent),
    ("indent-for-tab", indent_for_tab),
    ("delete-backward-char", delete_backward),
    ("delete-char", delete_forward),
    ("undo", undo),
    ("undo-redo", redo),
    ("forward-char", forward_char),
    ("backward-char", backward_char),
    ("next-line", next_line),
    ("previous-line", previous_line),
    ("move-beginning-of-line", line_start),
    ("move-end-of-line", line_end),
    ("beginning-of-buffer", buffer_start),
    ("end-of-buffer", buffer_end),
    ("forward-word", forward_word),
    ("backward-word", backward_word),
    ("scroll-up-command", page_down),
    ("scroll-down-command", page_up),
    ("insert-tab", insert_tab),
    ("add-cursor-below", add_cursor_below),
    ("add-cursor-above", add_cursor_above),
    ("add-cursor-on-each-line", add_cursor_on_each_line),
    ("save-buffer", save),
    ("save-buffer-anyway", save_anyway),
    ("keyboard-quit", quit),
    ("save-buffers-kill-client", leave),
    ("minibuffer-accept", accept),
    ("minibuffer-accept-input", accept_input),
    ("minibuffer-next-candidate", next_candidate),
    ("minibuffer-previous-candidate", previous_candidate),
    ("minibuffer-insert-candidate", insert_candidate),
    ("minibuffer-backward-delete", prompt_delete_backward),
    ("isearch-forward", search_forward),
    ("isearch-backward", search_backward),
    ("isearch-forward-regexp", search_forward_regexp),
    ("isearch-backward-regexp", search_backward_regexp),
    ("isearch-delete-char", search_delete),
    ("isearch-exit", search_exit),
    ("isearch-toggle-regexp", search_toggle_regexp),
    ("isearch-toggle-case-fold", search_toggle_case),
    ("isearch-ring-retreat", search_earlier),
    ("isearch-ring-advance", search_later),
    ("universal-argument", universal_argument),
    ("digit-argument", digit_argument),
    ("negative-argument", negative_argument),
];

/// The most text one command inserts by repeating what it was given.
const REPEATED_BYTES: usize = 1024 * 1024;

/// How many times the argument asks for: once without one.
fn times(context: &Context<'_>) -> i64 {
    context.argument.map_or(1, Argument::value)
}

fn argue(context: &mut Context<'_>, argument: Option<Argument>) -> Result<(), CommandError> {
    context.then = Some(Then::Argument(argument));
    Ok(())
}

fn universal_argument(context: &mut Context<'_>) -> Result<(), CommandError> {
    let argument = Argument::universal(context.argument);
    argue(context, Some(argument))
}

fn digit_argument(context: &mut Context<'_>) -> Result<(), CommandError> {
    let digit = match context.key.map(|key| key.code) {
        Some(KeyCode::Char(c)) => c.to_digit(10),
        _ => None,
    };
    let Some(digit) = digit else {
        return Err(CommandError("digit-argument needs a digit key".to_owned()));
    };
    let argument = Argument::digit(context.argument, digit);
    argue(context, Some(argument))
}

fn negative_argument(context: &mut Context<'_>) -> Result<(), CommandError> {
    // Typed plainly once there is a number, a minus sign is only that.
    let plain = context.key.is_some_and(|key| key.typed() == Some('-'));
    if plain && !matches!(context.argument, None | Some(Argument::Universal(_))) {
        context.input = Some("-");
        return self_insert(context);
    }
    let argument = Argument::negate(context.argument);
    argue(context, argument)
}

/// Goes to the mark, and makes the one kept before it the mark.
pub(crate) fn pop_mark(context: &mut Context<'_>) -> Result<(), CommandError> {
    let buffer = &mut context.open.buffer;
    let Some(mark) = context.window.pop_mark(context.buffer_id, buffer) else {
        return Err(CommandError("No mark is set in this buffer".to_owned()));
    };
    context.window.mark_active = false;
    context.select(mark)
}

/// Whether a helper acts on a search under way.
pub(crate) fn searches(helper: &str) -> bool {
    helper.starts_with("isearch-")
}

fn search(context: &mut Context<'_>, op: SearchOp) -> Result<(), CommandError> {
    if context.prompting {
        return Err(CommandError("Cannot search in a prompt".to_owned()));
    }
    context.then = Some(Then::Search(op));
    Ok(())
}

fn go(context: &mut Context<'_>, forward: bool, regex: bool) -> Result<(), CommandError> {
    search(context, SearchOp::Go { forward, regex })
}

fn search_forward(context: &mut Context<'_>) -> Result<(), CommandError> {
    go(context, true, false)
}

fn search_backward(context: &mut Context<'_>) -> Result<(), CommandError> {
    go(context, false, false)
}

fn search_forward_regexp(context: &mut Context<'_>) -> Result<(), CommandError> {
    go(context, true, true)
}

fn search_backward_regexp(context: &mut Context<'_>) -> Result<(), CommandError> {
    go(context, false, true)
}

fn search_delete(context: &mut Context<'_>) -> Result<(), CommandError> {
    search(context, SearchOp::Delete)
}

fn search_exit(context: &mut Context<'_>) -> Result<(), CommandError> {
    search(context, SearchOp::Exit)
}

fn search_toggle_regexp(context: &mut Context<'_>) -> Result<(), CommandError> {
    search(context, SearchOp::ToggleRegex)
}

fn search_toggle_case(context: &mut Context<'_>) -> Result<(), CommandError> {
    search(context, SearchOp::ToggleCase)
}

fn search_earlier(context: &mut Context<'_>) -> Result<(), CommandError> {
    search(context, SearchOp::Recall(true))
}

fn search_later(context: &mut Context<'_>) -> Result<(), CommandError> {
    search(context, SearchOp::Recall(false))
}

/// The helper that takes a candidate only once one is meant, and whose key does
/// what it usually does otherwise.
pub(crate) const ACCEPT_CHOSEN: &str = "completion-accept-chosen";

fn apply_changes(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then = Some(Then::Changes { make: true });
    Ok(())
}

fn discard_changes(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then = Some(Then::Changes { make: false });
    Ok(())
}

fn completion(context: &mut Context<'_>, op: CompletionOp) -> Result<(), CommandError> {
    context.then = Some(Then::Completion(op));
    Ok(())
}

fn complete(context: &mut Context<'_>) -> Result<(), CommandError> {
    completion(context, CompletionOp::Ask)
}

fn completion_next(context: &mut Context<'_>) -> Result<(), CommandError> {
    completion_moved(context, 1)
}

fn completion_previous(context: &mut Context<'_>) -> Result<(), CommandError> {
    completion_moved(context, -1)
}

fn completion_moved(context: &mut Context<'_>, way: i64) -> Result<(), CommandError> {
    let by = times(context).saturating_mul(way);
    let by = isize::try_from(by).unwrap_or(0);
    completion(context, CompletionOp::Move(by))
}

fn completion_close(context: &mut Context<'_>) -> Result<(), CommandError> {
    completion(context, CompletionOp::Close)
}

/// Takes the chosen candidate, in place of the word at the cursor.
fn completion_accept(context: &mut Context<'_>) -> Result<(), CommandError> {
    let Some(chosen) = context.chosen.take() else {
        return Err(CommandError("Nothing is offered here".to_owned()));
    };
    let Chosen {
        range,
        text,
        mut stops,
        also,
    } = chosen;
    let length = text.len();
    // Where the cursor ends up, past whatever else changes before it.
    let mut after = range.start + text.len();
    for (before, new) in &also {
        after = (after + new.len()).saturating_sub(before.len());
    }
    let mut changes = also;
    changes.push((range, text));
    changes.sort_by_key(|(range, _)| (range.start, range.end));
    if changes.windows(2).any(|two| two[1].0.start < two[0].0.end) {
        return Err(CommandError("Its changes lie across each other".to_owned()));
    }
    for place in &mut stops {
        place.retain(|stop| stop.start <= stop.end && stop.end <= length);
    }
    stops.retain(|place| !place.is_empty());
    let start = after - length;
    for stop in stops.iter_mut().flatten() {
        *stop = start + stop.start..start + stop.end;
    }
    let selection = match stops.first() {
        Some(place) => selected(place),
        None => Selection::cursor(after),
    };
    replace_each(context, changes, selection)?;
    // One with nowhere further to go leaves the snippet around it, if any, as it is.
    if stops.len() > 1 {
        context.window.snippet = Some(Snippet {
            buffer: context.buffer_id,
            version: context.buffer().version(),
            stops,
            at: 0,
        });
    }
    completion(context, CompletionOp::Close)
}

/// The ranges of a snippet's place, all selected, the first of them primary.
fn selected(place: &[Range<usize>]) -> Selection {
    let ranges = place.iter();
    let ranges = ranges.map(|stop| SelectionRange::new(stop.start, stop.end));
    Selection::new(ranges.collect(), 0).expect("a place has a range")
}

fn snippet_next_place(context: &mut Context<'_>) -> Result<(), CommandError> {
    snippet_moved(context, true)
}

fn snippet_previous_place(context: &mut Context<'_>) -> Result<(), CommandError> {
    snippet_moved(context, false)
}

/// Selects the place of the snippet after the one gone to last, or before it. At
/// the last of them the snippet is filled in.
fn snippet_moved(context: &mut Context<'_>, onward: bool) -> Result<(), CommandError> {
    let cursor = context.selection().primary().head;
    let buffer = context.buffer_id;
    let kept = context.window.snippet.take();
    let mut kept = kept.filter(|snippet| snippet.buffer == buffer);
    let in_it = kept
        .as_mut()
        .is_some_and(|snippet| snippet.follow(context.buffer(), cursor));
    let Some(mut snippet) = kept.filter(|_| in_it) else {
        return Err(CommandError("No snippet is being filled in".to_owned()));
    };
    let to = match onward {
        true => Some(snippet.at + 1),
        false => snippet.at.checked_sub(1),
    };
    let Some(to) = to.filter(|&to| to < snippet.stops.len()) else {
        context.window.snippet = Some(snippet);
        return Err(CommandError("This is the snippet's first place".to_owned()));
    };
    snippet.at = to;
    let selection = selected(&snippet.stops[to]);
    if to + 1 < snippet.stops.len() {
        context.window.snippet = Some(snippet);
    }
    context.select(selection)
}

/// Whether running this helper leaves completion standing: those of completion, and
/// those that change the word being typed.
pub(crate) fn completes(helper: &str) -> bool {
    helper.starts_with("completion-") || helper == SELF_INSERT || helper == "delete-backward-char"
}

/// The helper of this name.
pub(crate) fn helper(name: &str) -> Option<CommandFn> {
    HELPERS
        .iter()
        .find_map(|&(helper, run)| (helper == name).then_some(run))
}

/// The names of the commands the core can run itself.
pub fn helper_names() -> impl Iterator<Item = &'static str> {
    HELPERS.iter().map(|&(name, _)| name)
}

/// Replaces each range with `text` as one change, leaving a cursor after each.
fn replace(
    context: &mut Context<'_>,
    ranges: Vec<Range<usize>>,
    primary: usize,
    text: &str,
) -> Result<(), CommandError> {
    // Join ranges that overlap, such as two deletions reaching the same character.
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    let mut primary_joined = 0;
    for (index, mut range) in ranges.into_iter().enumerate() {
        while let Some(last) = joined.pop_if(|last| range.start < last.end) {
            range = last.start.min(range.start)..last.end.max(range.end);
        }
        joined.push(range);
        if index >= primary {
            // Later ranges may swallow the primary one.
            primary_joined = primary_joined.min(joined.len() - 1);
        }
        if index == primary {
            primary_joined = joined.len() - 1;
        }
    }
    let mut removed = 0;
    let mut added = 0;
    let cursors = joined
        .iter()
        .map(|range| {
            added += text.len();
            let after = range.start + added - removed;
            removed += range.len();
            SelectionRange::cursor(after)
        })
        .collect();
    let selection = Selection::new(cursors, primary_joined).expect("one cursor per range");
    let changes = ChangeSet::new(joined.into_iter().map(|range| Edit::new(range, text)))
        .map_err(|error| CommandError(error.to_string()))?;
    if changes.is_empty() {
        return Ok(());
    }
    context.apply(changes, Some(selection))
}

fn insert(context: &mut Context<'_>, text: &str) -> Result<(), CommandError> {
    let selection = context.selection();
    let ranges = selection
        .ranges()
        .iter()
        .map(|range| range.start()..range.end())
        .collect();
    replace(context, ranges, selection.primary_index(), text)
}

/// Inserts text as many times as the argument asks for.
fn insert_times(context: &mut Context<'_>, text: &str) -> Result<(), CommandError> {
    let Ok(count) = usize::try_from(times(context)) else {
        return Err(CommandError("Cannot insert less than nothing".to_owned()));
    };
    if count == 0 {
        return Ok(());
    }
    if text.len().saturating_mul(count) > REPEATED_BYTES.max(text.len()) {
        return Err(CommandError("That is too much to insert".to_owned()));
    }
    insert(context, &text.repeat(count))
}

fn self_insert(context: &mut Context<'_>) -> Result<(), CommandError> {
    let Some(input) = context.input else {
        return Err(CommandError("there is nothing to insert".to_owned()));
    };
    let text = editor::as_stored(input, context.buffer().format());
    // Given an argument, even 1, `~` is only itself: the way to type one in a name.
    if context.argument.is_none()
        && let Some(home) = context.home
    {
        let before = context.buffer().text().to_string();
        let length = before.len();
        if text == ":"
            && let Some(name) = crate::remote::restart(&before, home)
        {
            return replace(context, std::iter::once(0..length).collect(), 0, &name);
        }
        // `~` in a name on another machine is the home there.
        if let Some(path) = prompt::from_home(&text, home)
            && crate::remote::Name::parse(&before).is_none()
        {
            return replace(context, std::iter::once(0..length).collect(), 0, &path);
        }
        // Whoever types `~/` out of habit already has the slash.
        let end = Selection::cursor(length);
        if text == "/" && before == home && context.selection() == end {
            return Ok(());
        }
        // A whole path typed or pasted after the directory offered is meant by itself.
        if text.starts_with('/')
            && before.ends_with('/')
            && context.selection() == end
            && crate::remote::Name::parse(&before).is_none()
        {
            return replace(context, std::iter::once(0..length).collect(), 0, &text);
        }
    }
    let mut characters = text.chars();
    let one = characters.next().filter(|_| characters.next().is_none());
    let plain = context.argument.is_none() && !context.prompting;
    if let Some(c) = one.filter(|_| plain)
        && pairs::typed(context, c)?
    {
        return Ok(());
    }
    insert_times(context, &text)
}

fn newline(context: &mut Context<'_>) -> Result<(), CommandError> {
    insert_times(context, "\n")
}

/// The syntax to indent by, unless the buffer has no rules for it or an argument
/// asks for the plain key.
fn indenting(context: &mut Context<'_>) -> Option<Tree> {
    let tree = context.open.current_tree().filter(Tree::indents)?;
    let plain = context.argument.is_some();
    (!plain).then(|| syntax::caught_up(tree, context.buffer().text()))
}

/// Replaces each stretch, in order and apart from each other, with its own text.
fn replace_each(
    context: &mut Context<'_>,
    changes: Vec<(Range<usize>, String)>,
    selection: Selection,
) -> Result<(), CommandError> {
    let text = context.buffer().text();
    let edits: Vec<Edit> = changes
        .into_iter()
        .filter(|(range, new)| text.slice(range.clone()).as_ref() != Some(new))
        .map(|(range, new)| Edit::new(range, new))
        .collect();
    if edits.is_empty() {
        return context.select(selection);
    }
    let changes = ChangeSet::new(edits).map_err(|error| CommandError(error.to_string()))?;
    context.apply(changes, Some(selection))
}

/// Where a position is once stretches have been replaced: one in a stretch, or at an
/// end of it, is at the end of what replaced it.
fn moved_by(changes: &[(Range<usize>, String)], at: usize) -> usize {
    let (mut added, mut removed) = (0, 0);
    for (range, new) in changes {
        if at < range.start {
            break;
        }
        if at <= range.end {
            return range.start + added + new.len() - removed;
        }
        added += new.len();
        removed += range.len();
    }
    at + added - removed
}

/// Breaks the line at every cursor and indents the new one: by the syntax, and else,
/// where the buffer's lines are indented as it is typed, as the line was, a step
/// further after a bracket left open. Between a pair of brackets the closing one is
/// given a line of its own.
fn newline_and_indent(context: &mut Context<'_>) -> Result<(), CommandError> {
    let tree = indenting(context);
    let smart = context.smart_indent && context.argument.is_none();
    if tree.is_none() && !smart {
        return newline(context);
    }
    let yaml = context.open.modes().major.as_deref() == Some("yaml-mode");
    let text = context.buffer().text().clone();
    let selection = context.selection();
    let mut changes: Vec<(Range<usize>, String)> = Vec::new();
    // How far before the end of each change its cursor goes.
    let mut back = Vec::new();
    for chosen in selection.ranges() {
        let (start, end) = (chosen.start(), chosen.end());
        // The spaces and tabs on each side go with the break.
        let line = text.line_range(text.line_of(start)).start;
        let before = text.slice(line..start).unwrap_or_default();
        let from = line + before.trim_end_matches([' ', '\t']).len();
        let rest = text.slice(end..text.line_range(text.line_of(end)).end);
        let to = end + syntax::leading(&rest.unwrap_or_default()).len();
        // Cursors close enough for their stretches to meet only break the line.
        if changes.last().is_some_and(|(last, _)| from <= last.end) {
            return newline(context);
        }
        let held = text.slice(line..from).unwrap_or_default();
        let after = text.slice(to..text.line_range(text.line_of(to)).end);
        let own = syntax::leading(&before);
        if smart && pairs::parts(&held, &after.unwrap_or_default()) {
            let inner = format!("{own}{}", context.indent_unit);
            back.push(own.len() + 1);
            changes.push((from..to, format!("\n{inner}\n{own}")));
            continue;
        }
        let indentation = match &tree {
            Some(tree) => {
                let made = BTreeMap::new();
                let by = (&made, context.indent_unit.as_str());
                let found = syntax::indentation(tree, &text, [start, to], true, by);
                let Some(found) = found.map_err(CommandError)? else {
                    return newline(context);
                };
                found
            }
            None if pairs::deepens(&held, yaml) => format!("{own}{}", context.indent_unit),
            None => own.to_owned(),
        };
        back.push(0);
        changes.push((from..to, format!("\n{indentation}")));
    }
    let cursors = selection.ranges().iter().zip(back);
    let cursors =
        cursors.map(|(range, back)| SelectionRange::cursor(moved_by(&changes, range.end()) - back));
    let selection = Selection::new(cursors.collect(), selection.primary_index());
    replace_each(context, changes, selection.expect("one cursor per range"))
}

/// The lines of the cursors, or of the region, and whether there is a region.
fn chosen_lines(context: &mut Context<'_>) -> (BTreeSet<usize>, bool) {
    let selection = context.selection();
    let mut ranges: Vec<Range<usize>> = selection
        .ranges()
        .iter()
        .map(|range| range.start()..range.end())
        .collect();
    let mut region = ranges.iter().any(|range| !range.is_empty());
    let marked = context.window.mark_active && !region;
    let mark = context.window.mark;
    if let Some(mark) = context.buffer().selection(mark).filter(|_| marked) {
        let ends = mark.ranges().iter().zip(&mut ranges);
        for (mark, range) in ends {
            let at = range.start;
            *range = at.min(mark.head)..at.max(mark.head);
        }
        region = true;
    }
    let text = context.buffer().text();
    let mut lines = BTreeSet::new();
    for range in ranges {
        let first = text.line_of(range.start);
        let mut last = text.line_of(range.end);
        // A region that ends where a line starts has nothing of that line.
        if last > first && range.end == text.line_range(last).start {
            last -= 1;
        }
        lines.extend(first..=last);
    }
    (lines, region)
}

/// Inserts spaces at every cursor, up to the next step of indentation.
fn insert_to_step(context: &mut Context<'_>) -> Result<(), CommandError> {
    let step = context.indent_unit.len();
    let text = context.buffer().text().clone();
    let selection = context.selection();
    // The line last typed on, and how far what it gained has moved what is further on.
    let mut moved = (0, 0_isize);
    let changes: Vec<(Range<usize>, String)> = selection
        .ranges()
        .iter()
        .map(|chosen| {
            let line = text.line_range(text.line_of(chosen.start())).start;
            if moved.0 != line {
                moved = (line, 0);
            }
            let columns = |to| {
                let before = text.slice(line..to).unwrap_or_default();
                wrap::columns_with(&before.to_string(), context.tab_width)
            };
            let column = columns(chosen.start());
            let spaces = step - column.saturating_add_signed(moved.1) % step;
            let replaced = columns(chosen.end()).saturating_sub(column);
            moved.1 += spaces as isize - replaced as isize;
            (chosen.start()..chosen.end(), " ".repeat(spaces))
        })
        .collect();
    let cursors = selection.ranges().iter();
    let cursors = cursors.map(|range| SelectionRange::cursor(moved_by(&changes, range.end())));
    let selection = Selection::new(cursors.collect(), selection.primary_index());
    replace_each(context, changes, selection.expect("one cursor per range"))
}

/// Indents the lines of the cursors, or of the region, by the syntax.
fn indent_for_tab(context: &mut Context<'_>) -> Result<(), CommandError> {
    let Some(tree) = indenting(context) else {
        // An argument asks for tabs themselves, as insert-tab does.
        let spaces = context.argument.is_none() && context.indent_unit.starts_with(' ');
        return match spaces {
            true => insert_to_step(context),
            false => insert_tab(context),
        };
    };
    let (lines, region) = chosen_lines(context);
    let text = context.buffer().text().clone();
    let unit = context.indent_unit.as_str();
    // The blank lines of a region are emptied.
    let changes = indented(&tree, &text, lines, unit, region).map_err(CommandError)?;
    if changes.is_empty() {
        if region {
            return Ok(());
        }
        // Nothing is certain: a step is added, as where there are no rules.
        let unit = context.indent_unit.clone();
        return insert(context, &unit);
    }
    let selection = context.selection();
    let ranges = selection.ranges().iter().map(|range| {
        let anchor = moved_by(&changes, range.anchor);
        SelectionRange::new(anchor, moved_by(&changes, range.head))
    });
    let selection = Selection::new(ranges.collect(), selection.primary_index());
    context.window.mark_active = false;
    replace_each(context, changes, selection.expect("one for each there was"))
}

/// Stretches of a text, each with what is to be in its place.
type Replacements = Vec<(Range<usize>, String)>;

/// The leading blanks the syntax gives some lines, each as the stretch to replace and
/// what with. A line the rules say nothing certain of is left out, unless it is blank
/// and blank lines are to be emptied.
fn indented(
    tree: &Tree,
    text: &Text,
    lines: impl IntoIterator<Item = usize>,
    unit: &str,
    empty_blank: bool,
) -> Result<Replacements, String> {
    let mut made = BTreeMap::new();
    let mut changes = Vec::new();
    for line in lines {
        let range = text.line_range(line);
        let held = text.slice(range.clone()).unwrap_or_default();
        let first = range.start + syntax::leading(&held).len();
        let places = [range.start, first];
        let found = syntax::indentation(tree, text, places, false, (&made, unit))?;
        if let Some(found) = &found {
            made.insert(line, found.clone());
        }
        let blank = empty_blank && first == range.end;
        if let Some(new) = blank.then(String::new).or(found) {
            changes.push((range.start..first, new));
        }
    }
    Ok(changes)
}

/// The leading blanks the syntax gives the lines from `first` to `last`, as
/// [`indented`] says them, or `None` if there are no rules to indent by.
pub fn reindented(
    tree: &Tree,
    text: &Text,
    first: usize,
    last: usize,
    unit: &str,
) -> Result<Option<Replacements>, String> {
    if !tree.indents() {
        return Ok(None);
    }
    let tree = syntax::caught_up(tree.clone(), text);
    let last = last.min(text.line_of(text.len()));
    indented(&tree, text, first..=last, unit, true).map(Some)
}

/// Takes `step` up to `count` times from a position, while it still leads somewhere.
fn repeated(text: &Text, mut at: usize, count: u64, step: Step) -> usize {
    for _ in 0..count {
        let next = step(text, at);
        if next == at {
            break;
        }
        at = next;
    }
    at
}

/// Deletes each selection, or from each cursor as many characters as the argument
/// asks for, the other way if it is negative.
fn delete(context: &mut Context<'_>, forward: bool) -> Result<(), CommandError> {
    let count = times(context);
    let forward = forward == (count >= 0);
    let (reach, at_edge): (Step, _) = if forward {
        (Text::next_grapheme_boundary, "End of buffer")
    } else {
        (Text::prev_grapheme_boundary, "Beginning of buffer")
    };
    let selection = context.selection();
    let text = context.buffer().text();
    let ranges: Vec<Range<usize>> = selection
        .ranges()
        .iter()
        .map(|range| {
            if range.is_cursor() {
                let other = repeated(text, range.head, count.unsigned_abs(), reach);
                range.head.min(other)..range.head.max(other)
            } else {
                range.start()..range.end()
            }
        })
        .collect();
    if ranges.iter().all(Range::is_empty) {
        if count == 0 {
            return Ok(());
        }
        return Err(CommandError(at_edge.to_owned()));
    }
    replace(context, ranges, selection.primary_index(), "")
}

fn delete_backward(context: &mut Context<'_>) -> Result<(), CommandError> {
    let plain = context.argument.is_none() && !context.prompting;
    let selection = context.selection();
    if let Some(ranges) = pairs::emptied(context, &selection).filter(|_| plain) {
        return replace(context, ranges, selection.primary_index(), "");
    }
    delete(context, false)
}

/// In a file prompt, right after a directory's `/`, removes that directory's name;
/// anywhere else, deletes as [`delete_backward`] does.
fn prompt_delete_backward(context: &mut Context<'_>) -> Result<(), CommandError> {
    let selection = context.selection();
    let single = match selection.ranges() {
        [range] if range.is_cursor() => Some(range.head),
        _ => None,
    };
    if let Some(end) = single.filter(|_| context.files && context.argument.is_none()) {
        let before = context.buffer().text().slice(0..end);
        let before = before.expect("a cursor is on a character boundary");
        if let Some(directory) = before.strip_suffix('/') {
            let start = directory.rfind('/').map_or(0, |slash| slash + 1);
            // The root, and a `/` typed to start again from it, go one at a time.
            if start < directory.len() {
                return replace(context, std::iter::once(start..end).collect(), 0, "");
            }
        }
    }
    delete_backward(context)
}

fn delete_forward(context: &mut Context<'_>) -> Result<(), CommandError> {
    delete(context, true)
}

/// What of the author's history to go to.
#[derive(Clone, Copy)]
pub(crate) enum Revert {
    Undo,
    Redo,
    To(UndoTarget),
}

fn revert(context: &mut Context<'_>, which: Revert) -> Result<(), CommandError> {
    let before = context.selection();
    let (cannot, nothing) = match which {
        Revert::Undo => ("undo", "No further undo information"),
        Revert::Redo => ("redo", "No further redo information"),
        Revert::To(UndoTarget::State(_)) => ("go there", "The text is as it was then"),
        Revert::To(UndoTarget::Steps(by) | UndoTarget::Seconds(by)) if by < 0 => {
            ("go back", "No earlier state of the text")
        }
        Revert::To(_) => ("go on", "No later state of the text"),
    };
    match context.revert(which) {
        Ok(Some(applied)) => {
            // Where the earlier selection could not be restored, go to the change. The
            // several cursors a change was made at are at it as they are.
            if context.selection().ranges().len() == 1
                && context.selection() == before.map(&applied.changes, Assoc::After)
                && let Some(at) = end_of_change(&applied)
            {
                context.select(Selection::cursor(at))?;
            }
            Ok(())
        }
        Ok(None) => Err(CommandError(nothing.to_owned())),
        Err(ApplyError::Blocked { by }) => Err(CommandError(format!(
            "Cannot {cannot}: changes by {} are in the way",
            name_of(&by)
        ))),
        Err(error) => Err(CommandError(error.to_string())),
    }
}

/// Goes to a state the author's changes have brought the text through, and says which.
pub(crate) fn undo_to(context: &mut Context<'_>, target: UndoTarget) -> Result<(), CommandError> {
    revert(context, Revert::To(target))?;
    let states = context.buffer().undo_states(&context.author);
    let now = states
        .iter()
        .position(|state| state.reach == UndoReach::Undo(0))
        .map_or(0, |at| at + 1);
    context.message(format!("State {now} of {}", states.len()));
    Ok(())
}

/// Where the last edit of a change ends, in the text after it.
fn end_of_change(applied: &Applied) -> Option<usize> {
    let (last, earlier) = applied.changes.edits().split_last()?;
    let added: usize = earlier.iter().map(|edit| edit.text.len()).sum();
    let removed: usize = earlier.iter().map(|edit| edit.end - edit.start).sum();
    Some(last.start + added - removed + last.text.len())
}

pub(crate) fn name_of(author: &Author) -> String {
    match author {
        Author::User(id) => format!("user {id}"),
        Author::Agent(name) => format!("agent {name}"),
        Author::Task(name) => format!("task {name}"),
    }
}

/// Undoes or redoes as many changes as the argument asks for, as far as there are.
fn revert_times(context: &mut Context<'_>, redo: bool) -> Result<(), CommandError> {
    for done in 0..times(context).unsigned_abs() {
        let which = if redo { Revert::Redo } else { Revert::Undo };
        match revert(context, which) {
            Err(error) if done == 0 => return Err(error),
            Err(_) => break,
            Ok(()) => {}
        }
    }
    Ok(())
}

pub(crate) fn undo(context: &mut Context<'_>) -> Result<(), CommandError> {
    revert_times(context, false)
}

pub(crate) fn redo(context: &mut Context<'_>) -> Result<(), CommandError> {
    revert_times(context, true)
}

/// The range from where a motion takes a cursor to `head`: while selecting from the
/// mark the other end stays.
fn moved(context_extends: bool, range: &SelectionRange, head: usize) -> SelectionRange {
    if context_extends {
        SelectionRange::new(range.anchor, head)
    } else {
        SelectionRange::cursor(head)
    }
}

/// Moves every cursor to where `to` says, dropping selections unless they are being
/// made from the mark.
fn move_each(
    context: &mut Context<'_>,
    mut to: impl FnMut(&Text, usize, usize) -> usize,
) -> Result<Selection, CommandError> {
    let selection = context.selection();
    let extends = context.window.mark_active;
    let text = context.buffer().text();
    let ranges = selection
        .ranges()
        .iter()
        .enumerate()
        .map(|(index, range)| moved(extends, range, to(text, range.head, index)))
        .collect();
    let after = Selection::new(ranges, selection.primary_index()).expect("one range per range");
    context.select(after.clone())?;
    Ok(after)
}

/// Moves the primary cursor to `to`, dropping the others.
fn jump(context: &mut Context<'_>, to: usize) -> Result<(), CommandError> {
    let range = context.selection().primary();
    let range = moved(context.window.mark_active, &range, to);
    context.select(Selection::new(vec![range], 0).expect("one range"))
}

/// A place a step from another: a character, a word.
type Step = fn(&Text, usize) -> usize;

/// Moves every cursor as many steps `ahead` as the argument asks for, or `behind` if
/// it is negative. Each comes with what to say when no cursor can move.
fn motion(
    context: &mut Context<'_>,
    ahead: (Step, &str),
    behind: (Step, &str),
) -> Result<(), CommandError> {
    let count = times(context);
    let (step, at_edge) = if count < 0 { behind } else { ahead };
    let before = context.selection();
    let after = move_each(context, |text, head, _| {
        repeated(text, head, count.unsigned_abs(), step)
    })?;
    if before == after && count != 0 {
        return Err(CommandError(at_edge.to_owned()));
    }
    Ok(())
}

const NEXT_CHAR: (Step, &str) = (Text::next_grapheme_boundary, "End of buffer");
const PREVIOUS_CHAR: (Step, &str) = (Text::prev_grapheme_boundary, "Beginning of buffer");
const NEXT_WORD: (Step, &str) = (Text::next_word_end, "End of buffer");
const PREVIOUS_WORD: (Step, &str) = (Text::prev_word_start, "Beginning of buffer");

/// The line `by` lines on from another, as far as the text goes.
fn line_from(text: &Text, hidden: &Hidden, line: usize, by: i64) -> usize {
    let often = usize::try_from(by.unsigned_abs()).expect("an argument is small");
    match by < 0 {
        true => hidden.back(line, often),
        false => hidden.forward(line, often, text.line_count()),
    }
}

/// Moves every cursor to an end of its line, or of the line one less than the
/// argument on from it.
fn line_edge(context: &mut Context<'_>, end: bool) -> Result<(), CommandError> {
    let by = times(context) - 1;
    let hidden = context.hidden.clone();
    move_each(context, |text, head, _| {
        let range = text.line_range(line_from(text, &hidden, text.line_of(head), by));
        if end { range.end } else { range.start }
    })?;
    Ok(())
}

fn forward_char(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(context, NEXT_CHAR, PREVIOUS_CHAR)
}

fn backward_char(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(context, PREVIOUS_CHAR, NEXT_CHAR)
}

fn line_start(context: &mut Context<'_>) -> Result<(), CommandError> {
    line_edge(context, false)
}

fn line_end(context: &mut Context<'_>) -> Result<(), CommandError> {
    line_edge(context, true)
}

/// Goes to an end of the text, marking where the cursors were unless selecting.
fn leap(context: &mut Context<'_>, to: usize) -> Result<(), CommandError> {
    if !context.window.mark_active {
        context.push_mark()?;
    }
    jump(context, to)
}

fn buffer_start(context: &mut Context<'_>) -> Result<(), CommandError> {
    leap(context, 0)
}

fn buffer_end(context: &mut Context<'_>) -> Result<(), CommandError> {
    let end = context.buffer().text().len();
    leap(context, end)
}

fn forward_word(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(context, NEXT_WORD, PREVIOUS_WORD)
}

fn backward_word(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(context, PREVIOUS_WORD, NEXT_WORD)
}

fn insert_tab(context: &mut Context<'_>) -> Result<(), CommandError> {
    insert_times(context, "\t")
}

/// Scrolls by a window's height, two lines of which stay in view. The cursors move
/// by as many lines as keeps the primary one in view.
fn page(context: &mut Context<'_>, down: bool) -> Result<(), CommandError> {
    let selection = context.selection();
    let rows = context.window.rows.max(1);
    // An argument says how many lines, the other way if it is negative.
    let (down, asked) = match context.argument.map(Argument::value) {
        Some(0) => return Ok(()),
        Some(lines) => {
            let step = usize::try_from(lines.unsigned_abs()).expect("an argument is small");
            (down == (lines > 0), Some(step))
        }
        None => (down, None),
    };
    let spans = context.spans.take();
    if let Some(columns) = context.wrap {
        return page_rows(context, columns, down, asked, spans.as_ref());
    }
    let first = context.first_line();
    let text = context.buffer().text();
    let last = text.line_count() - 1;
    let weight = |line| spans.as_ref().map_or(100, |spans| weight_of(spans, line));
    // How many lines the window holds from one down, by their heights.
    let shown = |line: usize| held(rows, (line..=last).map(weight));
    let step = asked.unwrap_or_else(|| {
        let held = match down {
            true => shown(first),
            false => held(rows, (0..=(first + 1).min(last)).rev().map(weight)),
        };
        held.saturating_sub(2).max(1)
    });
    // With the end of the text in view there is nothing further down to show.
    let to = if !down {
        first.saturating_sub(step)
    } else if context.argument.is_none() && first + shown(first) > last {
        first
    } else {
        (first + step).min(last)
    };
    if to == first {
        let edge = if down {
            "End of buffer"
        } else {
            "Beginning of buffer"
        };
        return Err(CommandError(edge.to_owned()));
    }
    let at = text.line_range(to).start;
    // Where the primary cursor has to go to be in view, clear of the margin, so that
    // the window is not pulled back to it. The ends of the text need none.
    let line = text.line_of(selection.primary().head);
    let rows = shown(to);
    let margin = context.margin.min(rows.saturating_sub(1) / 2);
    let lowest = if to == 0 { 0 } else { to + margin };
    let end = to + rows - 1;
    let highest = if end >= last { last } else { end - margin };
    let target = line.clamp(lowest.min(highest), highest);
    context.scroll_to(at)?;
    if target == line {
        return Ok(());
    }
    let down_by = target.saturating_sub(line);
    let up_by = line.saturating_sub(target);
    move_each(context, |text, head, _| {
        let line = (text.line_of(head) + down_by).saturating_sub(up_by);
        let line = line.min(text.line_count() - 1);
        match &spans {
            Some(spans) => at_along(text, of(spans, line), line, x_of(text, spans, head)),
            None => at_column(text, line, column(text, head)),
        }
    })?;
    Ok(())
}

/// The spans of one line.
fn of(spans: &Spans, line: usize) -> &[Span] {
    spans.get(&line).map_or(&[], Vec::as_slice)
}

/// How far along its line an offset is, by what is drawn.
fn x_of(text: &Text, spans: &Spans, at: usize) -> usize {
    along(text, of(spans, text.line_of(at)), at)
}

/// How many of the rows of these weights a window of `rows` lines holds, at least
/// one: all of `rows` where they run out before it is full.
fn held(rows: usize, weights: impl Iterator<Item = u16>) -> usize {
    let mut used = 0;
    for (count, weight) in weights.enumerate() {
        used += usize::from(weight);
        if used > rows * 100 {
            return count.max(1);
        }
    }
    rows
}

/// [`page`] in a window that wraps lines, where it is rows that are counted.
fn page_rows(
    context: &mut Context<'_>,
    columns: usize,
    down: bool,
    asked: Option<usize>,
    spans: Option<&Spans>,
) -> Result<(), CommandError> {
    let rows = context.window.rows.max(1);
    let whole = context.argument.is_none();
    let head = context.selection().primary().head;
    let top = context.top();
    let hidden = context.hidden.clone();
    let tab = context.tab_width;
    let keep = context.keep.clone();
    let text = context.buffer().text();
    let wrapped = Rows {
        text,
        columns,
        hidden: &hidden,
        tab,
        spans,
        keep: keep.as_deref(),
    };
    let top = wrapped.start(top);
    let weight = |row| spans.map_or(100, |spans| weight_of(spans, text.line_of(row)));
    // How many rows the window holds from one down, by their heights.
    let shown = |from: usize| {
        let next = |&row: &usize| Some(wrapped.forward(row, 1).0).filter(|&next| next > row);
        let down = std::iter::successors(Some(from), next).take(rows + 1);
        held(rows, down.map(weight))
    };
    let step = asked.unwrap_or_else(|| {
        let held = match down {
            true => shown(top),
            false => {
                let before = |&row: &usize| Some(wrapped.back(row, 1)).filter(|&back| back < row);
                let last = wrapped.forward(top, 1).0;
                held(
                    rows,
                    std::iter::successors(Some(last), before)
                        .take(rows + 1)
                        .map(weight),
                )
            }
        };
        held.saturating_sub(2).max(1)
    });
    let to = if !down {
        wrapped.back(top, step)
    } else if whole && wrapped.forward(top, shown(top)).1 < shown(top) {
        top
    } else {
        wrapped.forward(top, step).0
    };
    if to == top {
        let edge = if down {
            "End of buffer"
        } else {
            "Beginning of buffer"
        };
        return Err(CommandError(edge.to_owned()));
    }
    let rows = shown(to);
    let margin = context.margin.min(rows.saturating_sub(1) / 2);
    // The rows the cursor may be on, clear of the margin except at the ends.
    let lowest = if to == 0 {
        0
    } else {
        wrapped.forward(to, margin).0
    };
    let (end, shown) = wrapped.forward(to, rows - 1);
    let ends = shown < rows - 1 || wrapped.forward(end, 1).1 == 0;
    let highest = if ends { end } else { wrapped.back(end, margin) };
    let line = wrapped.start(head);
    let target = line.clamp(lowest.min(highest), highest);
    // How many rows apart they are, which every cursor moves by.
    let mut apart = 0;
    let mut at = line.min(target);
    while at < line.max(target) {
        at = wrapped.forward(at, 1).0;
        apart += 1;
    }
    context.scroll_to(to)?;
    if target == line {
        return Ok(());
    }
    move_each(context, |text, head, _| {
        let wrapped = Rows {
            text,
            columns,
            hidden: &hidden,
            tab,
            spans,
            keep: keep.as_deref(),
        };
        let row = wrapped.start(head);
        let across = text.boundaries_after(row).take_while(|&next| next <= head);
        let across = across.count();
        // As far along, by what is drawn.
        let x = spans.map(|spans| x_of(text, spans, head) - x_of(text, spans, row));
        // The blanks a row keeps before its text count as columns along it.
        let lead = |row: usize| {
            let line = text.line_of(row);
            let continued = row > text.line_range(line).start;
            if continued { wrapped.lead(line) } else { 0 }
        };
        let from = lead(row);
        let row = if target > line {
            wrapped.forward(row, apart).0
        } else {
            wrapped.back(row, apart)
        };
        let to = lead(row);
        let across = (across + from).saturating_sub(to);
        let x = x.map(|x| (x + from * 100).saturating_sub(to * 100));
        // As far along the row it comes to, which ends before the next begins.
        let next = wrapped.forward(row, 1);
        let last = text.line_range(text.line_of(row)).end;
        let most = |at: usize| at <= last && (next.1 == 0 || at < next.0);
        let across = match (spans, x) {
            (Some(spans), Some(x)) => {
                let line = text.line_of(row);
                let to = at_along(text, of(spans, line), line, x_of(text, spans, row) + x);
                text.boundaries_after(row)
                    .take_while(|&next| next <= to)
                    .count()
            }
            _ => across,
        };
        text.boundaries_after(row)
            .take(across)
            .take_while(|&at| most(at))
            .last()
            .unwrap_or(row)
    })?;
    Ok(())
}

fn page_down(context: &mut Context<'_>) -> Result<(), CommandError> {
    page(context, true)
}

fn page_up(context: &mut Context<'_>) -> Result<(), CommandError> {
    page(context, false)
}

/// The number of characters between the start of the line and `at`.
fn column(text: &Text, at: usize) -> usize {
    let start = text.line_range(text.line_of(at)).start;
    if start >= at {
        return 0;
    }
    let before = text.boundaries_after(start).take_while(|&next| next < at);
    before.count() + 1
}

/// The position `column` characters into a line, or its end if it is shorter.
fn at_column(text: &Text, line: usize, column: usize) -> usize {
    let range = text.line_range(line);
    text.boundaries_after(range.start)
        .take(column)
        .take_while(|&next| next <= range.end)
        .last()
        .unwrap_or(range.start)
}

fn vertical(context: &mut Context<'_>, down: bool) -> Result<(), CommandError> {
    let selection = context.selection();
    let previous = context.previous_goal.take();
    // Where scaled faces are drawn the goal is a place across, in hundredths of a
    // cell, and otherwise a number of characters.
    let spans = context.spans.take();
    let text = context.buffer().text();
    let columns = match previous {
        Some(goal) if goal.len() == selection.ranges().len() => goal,
        _ => selection
            .ranges()
            .iter()
            .map(|range| match &spans {
                Some(spans) => x_of(text, spans, range.head),
                None => column(text, range.head),
            })
            .collect(),
    };
    let count = times(context);
    let by = if down { count } else { -count };
    let hidden = context.hidden.clone();
    let after = move_each(context, |text, head, index| {
        let line = text.line_of(head);
        let target = line_from(text, &hidden, line, by);
        // On the first or last line there is nowhere to go.
        if target == line {
            head
        } else if let Some(spans) = &spans {
            at_along(text, of(spans, target), target, columns[index])
        } else {
            at_column(text, target, columns[index])
        }
    })?;
    context.window.goal = Some(columns);
    if after == selection && by != 0 {
        let message = if by > 0 {
            "End of buffer"
        } else {
            "Beginning of buffer"
        };
        return Err(CommandError(message.to_owned()));
    }
    Ok(())
}

fn next_line(context: &mut Context<'_>) -> Result<(), CommandError> {
    vertical(context, true)
}

fn previous_line(context: &mut Context<'_>) -> Result<(), CommandError> {
    vertical(context, false)
}

/// Adds a cursor on as many lines as the argument asks for past the last one, or the
/// first, each at the column the cursors are in. The furthest is the main one.
fn add_cursors(context: &mut Context<'_>, down: bool) -> Result<(), CommandError> {
    let count = times(context);
    let down = down == (count >= 0);
    let hidden = context.hidden.clone();
    let selection = context.selection();
    let mut heads: Vec<usize> = selection.ranges().iter().map(|range| range.head).collect();
    let furthest = if down { heads.last() } else { heads.first() };
    let mut furthest = *furthest.expect("at least one range");
    let text = context.buffer().text();
    let mut across = column(text, furthest);
    // On a line too short for the column the others are in, theirs counts.
    if furthest == text.line_range(text.line_of(furthest)).end {
        let others = heads.iter().map(|&head| column(text, head));
        across = others.max().expect("at least one range").max(across);
    }
    for _ in 0..count.unsigned_abs() {
        let line = text.line_of(furthest);
        let target = line_from(text, &hidden, line, if down { 1 } else { -1 });
        if target == line {
            break;
        }
        furthest = at_column(text, target, across);
        heads.push(furthest);
    }
    if heads.len() == selection.ranges().len() && count != 0 {
        let edge = if down {
            "End of buffer"
        } else {
            "Beginning of buffer"
        };
        return Err(CommandError(edge.to_owned()));
    }
    let main = heads.len() - 1;
    select_cursors(context, heads, main)
}

/// Leaves only a cursor at each place, none of them selecting.
fn select_cursors(
    context: &mut Context<'_>,
    heads: Vec<usize>,
    main: usize,
) -> Result<(), CommandError> {
    context.window.mark_active = false;
    let cursors = heads.into_iter().map(SelectionRange::cursor).collect();
    context.select(Selection::new(cursors, main).expect("the main one is among them"))
}

fn add_cursor_below(context: &mut Context<'_>) -> Result<(), CommandError> {
    add_cursors(context, true)
}

fn add_cursor_above(context: &mut Context<'_>) -> Result<(), CommandError> {
    add_cursors(context, false)
}

/// Puts a cursor on every line of the region, at the main cursor's column.
fn add_cursor_on_each_line(context: &mut Context<'_>) -> Result<(), CommandError> {
    let (lines, region) = chosen_lines(context);
    if !region {
        return Err(CommandError("Select the lines first".to_owned()));
    }
    let head = context.selection().primary().head;
    let text = context.buffer().text();
    let across = column(text, head);
    let heads: Vec<usize> = lines
        .iter()
        .map(|&line| at_column(text, line, across))
        .collect();
    let here = text.line_of(head);
    let main = lines.iter().take_while(|&&line| line < here).count();
    let main = main.min(heads.len() - 1);
    select_cursors(context, heads, main)
}

fn accept(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then(Then::Accept { input: false })
}

fn accept_input(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then(Then::Accept { input: true })
}

fn next_candidate(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then(Then::Select(1))
}

fn previous_candidate(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then(Then::Select(-1))
}

fn insert_candidate(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.then(Then::Insert)
}

fn quit(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.window.mark_active = false;
    let head = context.selection().primary().head;
    context.select(Selection::cursor(head))?;
    context.message("Quit");
    Ok(())
}

fn save(context: &mut Context<'_>) -> Result<(), CommandError> {
    editor::save(context, false)
}

fn save_anyway(context: &mut Context<'_>) -> Result<(), CommandError> {
    editor::save(context, true)
}

fn leave(context: &mut Context<'_>) -> Result<(), CommandError> {
    let session = context.session;
    let leave = Leave::Asking;
    context.effects.push(Effect::Disconnect { session, leave });
    Ok(())
}
