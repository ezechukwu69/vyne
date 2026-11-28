//! The commands written in Rust, which Scheme declares and binds to keys.

use std::ops::Range;

use crate::buffer::{Applied, ApplyError};
use crate::change::{Assoc, ChangeSet, Edit};
use crate::command::{CommandError, CommandFn};
use crate::editor::{self, Context, Effect, SELF_INSERT, Then};
use crate::history::Author;
use crate::selection::{Selection, SelectionRange};
use crate::text::Text;

/// The commands Rust can run itself, by the name scripts ask for them with. Which
/// commands exist, what they are called and the keys that run them are decided in
/// Scheme (`vyne-script`'s `commands.scm`).
const HELPERS: [(&str, CommandFn); 23] = [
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
    ("save-buffer", save),
    ("save-buffer-anyway", save_anyway),
    ("keyboard-quit", quit),
    ("save-buffers-kill-client", leave),
    ("minibuffer-accept", accept),
    ("minibuffer-accept-input", accept_input),
    ("minibuffer-next-candidate", next_candidate),
    ("minibuffer-previous-candidate", previous_candidate),
    ("minibuffer-insert-candidate", insert_candidate),
];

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

fn self_insert(context: &mut Context<'_>) -> Result<(), CommandError> {
    let Some(input) = context.input else {
        return Err(CommandError("there is nothing to insert".to_owned()));
    };
    let text = editor::as_stored(input, context.buffer().format());
    insert(context, &text)
}

fn newline(context: &mut Context<'_>) -> Result<(), CommandError> {
    insert(context, "\n")
}

/// Deletes each selection, or from each cursor to where `reach` leads.
fn delete(
    context: &mut Context<'_>,
    reach: fn(&Text, usize) -> usize,
    at_edge: &str,
) -> Result<(), CommandError> {
    let selection = context.selection();
    let text = context.buffer().text();
    let ranges: Vec<Range<usize>> = selection
        .ranges()
        .iter()
        .map(|range| {
            if range.is_cursor() {
                let other = reach(text, range.head);
                range.head.min(other)..range.head.max(other)
            } else {
                range.start()..range.end()
            }
        })
        .collect();
    if ranges.iter().all(Range::is_empty) {
        return Err(CommandError(at_edge.to_owned()));
    }
    replace(context, ranges, selection.primary_index(), "")
}

fn delete_backward(context: &mut Context<'_>) -> Result<(), CommandError> {
    delete(context, Text::prev_grapheme_boundary, "Beginning of buffer")
}

fn delete_forward(context: &mut Context<'_>) -> Result<(), CommandError> {
    delete(context, Text::next_grapheme_boundary, "End of buffer")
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

pub(crate) fn undo(context: &mut Context<'_>) -> Result<(), CommandError> {
    revert(context, Revert::Undo)
}

pub(crate) fn redo(context: &mut Context<'_>) -> Result<(), CommandError> {
    revert(context, Revert::Redo)
}

/// Moves every cursor to where `to` says, dropping selections.
fn move_each(
    context: &mut Context<'_>,
    mut to: impl FnMut(&Text, usize, usize) -> usize,
) -> Result<Selection, CommandError> {
    let selection = context.selection();
    let text = context.buffer().text();
    let cursors = selection
        .ranges()
        .iter()
        .enumerate()
        .map(|(index, range)| SelectionRange::cursor(to(text, range.head, index)))
        .collect();
    let moved = Selection::new(cursors, selection.primary_index()).expect("one cursor per range");
    context.select(moved.clone())?;
    Ok(moved)
}

fn motion(
    context: &mut Context<'_>,
    to: fn(&Text, usize) -> usize,
    at_edge: Option<&str>,
) -> Result<(), CommandError> {
    let before = context.selection();
    let after = move_each(context, |text, head, _| to(text, head))?;
    match at_edge {
        Some(message) if before == after => Err(CommandError(message.to_owned())),
        _ => Ok(()),
    }
}

fn forward_char(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(context, Text::next_grapheme_boundary, Some("End of buffer"))
}

fn backward_char(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(
        context,
        Text::prev_grapheme_boundary,
        Some("Beginning of buffer"),
    )
}

fn line_start(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(
        context,
        |text, at| text.line_range(text.line_of(at)).start,
        None,
    )
}

fn line_end(context: &mut Context<'_>) -> Result<(), CommandError> {
    motion(
        context,
        |text, at| text.line_range(text.line_of(at)).end,
        None,
    )
}

fn buffer_start(context: &mut Context<'_>) -> Result<(), CommandError> {
    context.select(Selection::cursor(0))
}

fn buffer_end(context: &mut Context<'_>) -> Result<(), CommandError> {
    let end = context.buffer().text().len();
    context.select(Selection::cursor(end))
}

/// The number of characters between the start of the line and `at`.
fn column(text: &Text, at: usize) -> usize {
    let mut position = text.line_range(text.line_of(at)).start;
    let mut column = 0;
    while position < at {
        position = text.next_grapheme_boundary(position);
        column += 1;
    }
    column
}

/// The position `column` characters into a line, or its end if it is shorter.
fn at_column(text: &Text, line: usize, column: usize) -> usize {
    let range = text.line_range(line);
    let mut position = range.start;
    for _ in 0..column {
        let next = text.next_grapheme_boundary(position);
        if next > range.end {
            break;
        }
        position = next;
    }
    position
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
    let after = move_each(context, |text, head, index| {
        let line = text.line_of(head);
        let target = if down {
            (line + 1 < text.line_count()).then(|| line + 1)
        } else {
            line.checked_sub(1)
        };
        // On the first or last line there is nowhere to go.
        target.map_or(head, |line| at_column(text, line, columns[index]))
    })?;
    context.window.goal = Some(columns);
    if after == selection {
        let message = if down {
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
