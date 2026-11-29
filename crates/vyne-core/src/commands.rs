//! The commands written in Rust, which Scheme declares and binds to keys.

use std::ops::Range;

use crate::argument::Argument;
use crate::buffer::{Applied, ApplyError};
use crate::change::{Assoc, ChangeSet, Edit};
use crate::command::{CommandError, CommandFn};
use crate::editor::{self, Context, Effect, SELF_INSERT, Then};
use crate::history::Author;
use crate::key::KeyCode;
use crate::prompt;
use crate::search::SearchOp;
use crate::selection::{Selection, SelectionRange};
use crate::text::Text;
use crate::wrap::Rows;

/// This file's text, which help shows to those who ask where a command is defined.
pub const SOURCE: &str = include_str!("commands.rs");

/// The commands Rust can run itself, by the name scripts ask for them with. Which
/// commands exist, what they are called and the keys that run them are decided in
/// Scheme (`vyne-script`'s `commands.scm`).
const HELPERS: [(&str, CommandFn); 42] = [
    (SELF_INSERT, self_insert),
    ("newline", newline),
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
        if let Some(path) = prompt::from_home(&text, home) {
            return replace(context, std::iter::once(0..length).collect(), 0, &path);
        }
        // Whoever types `~/` out of habit already has the slash.
        let end = Selection::cursor(length);
        if text == "/" && before == home && context.selection() == end {
            return Ok(());
        }
    }
    insert_times(context, &text)
}

fn newline(context: &mut Context<'_>) -> Result<(), CommandError> {
    insert_times(context, "\n")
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

enum Revert {
    Undo,
    Redo,
}

fn revert(context: &mut Context<'_>, which: Revert) -> Result<(), CommandError> {
    let before = context.selection();
    let result = context.revert(matches!(which, Revert::Redo));
    let word = match which {
        Revert::Undo => "undo",
        Revert::Redo => "redo",
    };
    match result {
        Ok(Some(applied)) => {
            // Where the earlier selection could not be restored, go to the change.
            if context.selection() == before.map(&applied.changes, Assoc::After)
                && let Some(at) = end_of_change(&applied)
            {
                context.select(Selection::cursor(at))?;
            }
            Ok(())
        }
        Ok(None) => Err(CommandError(format!("No further {word} information"))),
        Err(ApplyError::Blocked { by }) => Err(CommandError(format!(
            "Cannot {word}: changes by {} are in the way",
            name_of(&by)
        ))),
        Err(error) => Err(CommandError(error.to_string())),
    }
}

/// Where the last edit of a change ends, in the text after it.
fn end_of_change(applied: &Applied) -> Option<usize> {
    let (last, earlier) = applied.changes.edits().split_last()?;
    let added: usize = earlier.iter().map(|edit| edit.text.len()).sum();
    let removed: usize = earlier.iter().map(|edit| edit.end - edit.start).sum();
    Some(last.start + added - removed + last.text.len())
}

fn name_of(author: &Author) -> String {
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
fn line_from(text: &Text, line: usize, by: i64) -> usize {
    let by = isize::try_from(by).expect("an argument is small");
    line.saturating_add_signed(by).min(text.line_count() - 1)
}

/// Moves every cursor to an end of its line, or of the line one less than the
/// argument on from it.
fn line_edge(context: &mut Context<'_>, end: bool) -> Result<(), CommandError> {
    let by = times(context) - 1;
    move_each(context, |text, head, _| {
        let range = text.line_range(line_from(text, text.line_of(head), by));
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
    let (down, step) = match context.argument.map(Argument::value) {
        Some(0) => return Ok(()),
        Some(lines) => {
            let step = usize::try_from(lines.unsigned_abs()).expect("an argument is small");
            (down == (lines > 0), step)
        }
        None => (down, rows.saturating_sub(2).max(1)),
    };
    if let Some(columns) = context.wrap {
        return page_rows(context, columns, down, step);
    }
    let first = context.first_line();
    let text = context.buffer().text();
    let last = text.line_count() - 1;
    // With the end of the text in view there is nothing further down to show.
    let to = if !down {
        first.saturating_sub(step)
    } else if context.argument.is_none() && first + rows > last {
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
        at_column(text, line, column(text, head))
    })?;
    Ok(())
}

/// [`page`] in a window that wraps lines, where it is rows that are counted.
fn page_rows(
    context: &mut Context<'_>,
    columns: usize,
    down: bool,
    step: usize,
) -> Result<(), CommandError> {
    let rows = context.window.rows.max(1);
    let margin = context.margin.min(rows.saturating_sub(1) / 2);
    let whole = context.argument.is_none();
    let head = context.selection().primary().head;
    let top = context.top();
    let text = context.buffer().text();
    let wrapped = Rows { text, columns };
    let top = wrapped.start(top);
    let to = if !down {
        wrapped.back(top, step)
    } else if whole && wrapped.forward(top, rows).1 < rows {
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
        let wrapped = Rows { text, columns };
        let row = wrapped.start(head);
        let across = text.boundaries_after(row).take_while(|&next| next <= head);
        let across = across.count();
        let row = if target > line {
            wrapped.forward(row, apart).0
        } else {
            wrapped.back(row, apart)
        };
        // As far along the row it comes to, which ends before the next begins.
        let next = wrapped.forward(row, 1);
        let last = text.line_range(text.line_of(row)).end;
        let most = |at: usize| at <= last && (next.1 == 0 || at < next.0);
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
    let text = context.buffer().text();
    let columns = match previous {
        Some(goal) if goal.len() == selection.ranges().len() => goal,
        _ => selection
            .ranges()
            .iter()
            .map(|range| column(text, range.head))
            .collect(),
    };
    let count = times(context);
    let by = if down { count } else { -count };
    let after = move_each(context, |text, head, index| {
        let line = text.line_of(head);
        let target = line_from(text, line, by);
        // On the first or last line there is nowhere to go.
        if target == line {
            head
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
    context.effects.push(Effect::Disconnect { session });
    Ok(())
}
