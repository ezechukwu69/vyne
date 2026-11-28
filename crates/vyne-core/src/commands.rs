//! The built-in commands and their Emacs keys.

use std::ops::Range;

use crate::buffer::{Applied, ApplyError};
use crate::change::{Assoc, ChangeSet, Edit};
use crate::command::{Command, CommandError, CommandFn, Registry, Run};
use crate::editor::{self, Context, Effect, SELF_INSERT};
use crate::history::Author;
use crate::keymap::Keymap;
use crate::selection::{Selection, SelectionRange};
use crate::text::Text;

/// Name, category, description, example, code and keys.
type BuiltIn = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    CommandFn,
    &'static [&'static str],
);

/// Each built-in command.
/// The example is a key sequence that shows the command at work.
const BUILT_IN: [BuiltIn; 17] = [
    (
        SELF_INSERT,
        "editing",
        "Insert the typed text at every cursor, replacing selections.",
        "a",
        self_insert,
        &[],
    ),
    (
        "newline",
        "editing",
        "Break the line at every cursor.",
        "a RET b",
        newline,
        &["RET"],
    ),
    (
        "delete-backward-char",
        "editing",
        "Delete the character before every cursor, or the selections.",
        "a b DEL",
        delete_backward,
        &["DEL"],
    ),
    (
        "delete-char",
        "editing",
        "Delete the character after every cursor, or the selections.",
        "a b C-b C-d",
        delete_forward,
        &["C-d", "<delete>"],
    ),
    (
        "undo",
        "editing",
        "Undo your latest change in this buffer.",
        "a C-/",
        undo,
        &["C-/", "C-_", "C-x u"],
    ),
    (
        "undo-redo",
        "editing",
        "Redo the change you last undid in this buffer.",
        "a C-/ C-M-_",
        redo,
        &["C-M-_"],
    ),
    (
        "forward-char",
        "movement",
        "Move every cursor forward one character.",
        "a C-b C-f",
        forward_char,
        &["C-f", "<right>"],
    ),
    (
        "backward-char",
        "movement",
        "Move every cursor back one character.",
        "a b C-b",
        backward_char,
        &["C-b", "<left>"],
    ),
    (
        "next-line",
        "movement",
        "Move every cursor down one line.",
        "a RET b M-< C-n",
        next_line,
        &["C-n", "<down>"],
    ),
    (
        "previous-line",
        "movement",
        "Move every cursor up one line.",
        "a RET b C-p",
        previous_line,
        &["C-p", "<up>"],
    ),
    (
        "move-beginning-of-line",
        "movement",
        "Move every cursor to the start of its line.",
        "a b C-a",
        line_start,
        &["C-a", "<home>"],
    ),
    (
        "move-end-of-line",
        "movement",
        "Move every cursor to the end of its line.",
        "a b C-a C-e",
        line_end,
        &["C-e", "<end>"],
    ),
    (
        "beginning-of-buffer",
        "movement",
        "Move to the start of the buffer.",
        "a b M-<",
        buffer_start,
        &["M-<"],
    ),
    (
        "end-of-buffer",
        "movement",
        "Move to the end of the buffer.",
        "a M-< M->",
        buffer_end,
        &["M->"],
    ),
    (
        "save-buffer",
        "files",
        "Save the buffer to its file.",
        "a C-x C-s",
        editor::save,
        &["C-x C-s"],
    ),
    (
        "keyboard-quit",
        "session",
        "Cancel: drop extra cursors and selections.",
        "C-g",
        quit,
        &["C-g"],
    ),
    (
        "save-buffers-kill-client",
        "session",
        "Disconnect this client. The server keeps running.",
        "C-x C-c",
        leave,
        &["C-x C-c"],
    ),
];

pub(crate) fn registry() -> Registry {
    let mut registry = Registry::default();
    for (name, category, description, example, run, _) in BUILT_IN {
        let command = Command {
            name: name.to_owned(),
            description: description.to_owned(),
            category: category.to_owned(),
            example: example.to_owned(),
            // Typing runs this one; picking it from a list would insert nothing.
            interactive: name != SELF_INSERT,
            run: Run::Rust(run),
        };
        registry.register(command).expect("built-in names differ");
    }
    registry
}

pub(crate) fn emacs_keymap() -> Keymap {
    let mut keymap = Keymap::default();
    for (name, _, _, _, _, keys) in BUILT_IN {
        for keys in keys {
            keymap
                .bind(keys, name)
                .expect("built-in keys do not overlap");
        }
    }
    keymap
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

fn quit(context: &mut Context<'_>) -> Result<(), CommandError> {
    let head = context.selection().primary().head;
    context.select(Selection::cursor(head))?;
    context.message("Quit");
    Ok(())
}

fn leave(context: &mut Context<'_>) -> Result<(), CommandError> {
    let session = context.session;
    context.effects.push(Effect::Disconnect { session });
    Ok(())
}
