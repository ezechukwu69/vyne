//! What typing does beside putting a character in: brackets and quotes in pairs, and
//! lines kept indented around brackets.
//!
//! shortcut: brackets are counted as text, those in strings and comments among them.

use std::ops::Range;

use crate::change::{ChangeSet, Edit};
use crate::command::CommandError;
use crate::editor::Context;
use crate::selection::{Selection, SelectionRange};
use crate::syntax;
use crate::text::Text;

/// The brackets lines are indented by, whatever is typed in pairs.
const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// How far back the bracket that one closes is looked for.
const BACK: usize = 100_000;

/// The pairs a setting names: its characters two by two.
fn pairs(written: &str) -> Vec<(char, char)> {
    let mut characters = written.chars().filter(|c| !c.is_whitespace());
    std::iter::from_fn(|| Some((characters.next()?, characters.next()?))).collect()
}

fn before(text: &Text, at: usize) -> Option<char> {
    let from = text.prev_grapheme_boundary(at);
    text.slice(from..at)?.chars().next_back()
}

fn after(text: &Text, at: usize) -> Option<char> {
    let to = text.next_grapheme_boundary(at);
    text.slice(at..to)?.chars().next()
}

/// Whether a pair typed between these is wanted: not where it would part a word, and
/// a quote not where it more likely closes or is part of one.
fn room(
    previous: Option<char>,
    next: Option<char>,
    pair: (char, char),
    all: &[(char, char)],
) -> bool {
    let ends = |c: char| c.is_whitespace() || ",;:.>".contains(c) || all.iter().any(|p| p.1 == c);
    let (open, close) = pair;
    let quoted = open == close
        && previous.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == open || c == '\\');
    next.is_none_or(ends) && !quoted
}

/// The indentation of the line that holds the bracket `close` typed at `at` closes.
fn opened_by(text: &Text, at: usize, close: char) -> Option<String> {
    let (open, _) = BRACKETS.into_iter().find(|pair| pair.1 == close)?;
    let from = text.floor_char_boundary(at.saturating_sub(BACK));
    let said = text.slice(from..at)?.to_string();
    let mut depth = 0_usize;
    let found = said.char_indices().rev().find(|&(_, c)| {
        let found = c == open && depth == 0;
        depth += usize::from(c == close);
        depth -= usize::from(c == open && depth > 0);
        found
    })?;
    let line = text.slice(text.line_range(text.line_of(from + found.0)))?;
    Some(syntax::leading(&line.to_string()).to_owned())
}

/// Where the next thing after the blanks and lines at `at` is the closing bracket
/// `close`, and the buffer already has as many of those as of the ones that open:
/// another would be one too many.
fn waiting(text: &Text, at: usize, close: char) -> Option<usize> {
    let (open, _) = BRACKETS.into_iter().find(|pair| pair.1 == close)?;
    let end = text.len();
    let rest = text.slice(at..text.floor_char_boundary(end.min(at.saturating_add(BACK))))?;
    let rest = rest.to_string();
    let after = rest.trim_start();
    let found = at + rest.len() - after.len();
    if found == at || !after.starts_with(close) || end > BACK * 10 {
        return None;
    }
    let all = text.slice(0..end)?.to_string();
    let count = |one| all.matches(one).count();
    (count(open) <= count(close)).then_some(found)
}

/// Types a character at every cursor: the pair of one that opens, over one that
/// closes, around a region, and with the line of a closing bracket indented as its
/// opening one is. Says whether any of that applied; if not, nothing was done.
pub(crate) fn typed(context: &mut Context<'_>, c: char) -> Result<bool, CommandError> {
    let all = pairs(&context.pairs);
    let opens = all.iter().copied().find(|pair| pair.0 == c);
    let closes = all.iter().any(|pair| pair.1 == c);
    let outdents = context.smart_indent && BRACKETS.iter().any(|pair| pair.1 == c);
    if opens.is_none() && !closes && !outdents {
        return Ok(false);
    }
    let text = context.buffer().text().clone();
    let selection = context.selection();
    // A region the mark makes is wrapped as a selection is.
    let mark = context.window.mark;
    let marked = context.window.mark_active && opens.is_some() && selection.ranges().len() == 1;
    let marked = context
        .buffer()
        .selection(mark)
        .filter(|_| marked)
        .map(|mark| mark.primary().head);
    let mut edits = Vec::new();
    let mut cursors = Vec::new();
    // How many bytes the edits so far add and take, and where the last ends.
    let (mut added, mut removed, mut last) = (0, 0, 0);
    let moved = |at: usize, added: usize, removed: usize| at + added - removed;
    let mut special = false;
    for range in selection.ranges() {
        let (mut start, mut end) = (range.start(), range.end());
        if let Some(mark) = marked {
            (start, end) = (start.min(mark), end.max(mark));
        }
        if let Some((open, close)) = opens.filter(|_| start < end) {
            let inside = |at: usize| moved(at, added, removed) + open.len_utf8();
            cursors.push(SelectionRange::new(
                inside(range.anchor),
                inside(range.head),
            ));
            edits.push(Edit::new(start..start, open.to_string()));
            edits.push(Edit::new(end..end, close.to_string()));
            added += open.len_utf8() + close.len_utf8();
            last = end;
            special = true;
            continue;
        }
        let empty = start == end;
        if empty && closes && after(&text, end) == Some(c) {
            let past = moved(end, added, removed) + c.len_utf8();
            cursors.push(SelectionRange::cursor(past));
            special = true;
            continue;
        }
        let pair = opens
            .filter(|&pair| empty && room(before(&text, start), after(&text, end), pair, &all));
        let mut from = start;
        let mut new = c.to_string();
        if outdents {
            let line = text.line_range(text.line_of(start)).start;
            let held = text.slice(line..start).unwrap_or_default().to_string();
            let blank = held.trim_start_matches([' ', '\t']).is_empty();
            // The one that is there already is gone to, in place of another.
            let found = waiting(&text, start, c).filter(|_| closes && empty && blank);
            if let Some(found) = found.filter(|_| line >= last) {
                let by = opened_by(&text, line, c).unwrap_or_default();
                cursors.push(SelectionRange::cursor(
                    moved(line, added, removed) + by.len() + c.len_utf8(),
                ));
                added += by.len();
                removed += found - line;
                last = found;
                edits.push(Edit::new(line..found, by));
                special = true;
                continue;
            }
            if let Some(by) = opened_by(&text, line, c).filter(|_| blank && line >= last) {
                special |= by != held;
                new.insert_str(0, &by);
                from = line;
            }
        }
        let cursor = moved(from, added, removed) + new.len();
        if let Some((_, close)) = pair {
            new.push(close);
            special = true;
        }
        cursors.push(SelectionRange::cursor(cursor));
        added += new.len();
        removed += end - from;
        last = end;
        edits.push(Edit::new(from..end, new));
    }
    if !special {
        return Ok(false);
    }
    let selection = Selection::new(cursors, selection.primary_index())
        .ok_or_else(|| CommandError("there is no cursor".to_owned()))?;
    context.window.mark_active = false;
    if edits.is_empty() {
        context.select(selection)?;
    } else {
        let changes = ChangeSet::new(edits).map_err(|error| CommandError(error.to_string()))?;
        context.apply(changes, Some(selection))?;
    }
    Ok(true)
}

/// What deleting backwards takes where some cursor is within a pair with nothing
/// between: both of that, and the character before each of the other cursors.
pub(crate) fn emptied(context: &Context<'_>, selection: &Selection) -> Option<Vec<Range<usize>>> {
    let all = pairs(&context.pairs);
    let text = context.buffer().text();
    let within = |range: &SelectionRange| {
        let at = range.is_cursor().then_some(range.head)?;
        let pair = (before(text, at)?, after(text, at)?);
        all.contains(&pair)
            .then(|| at - pair.0.len_utf8()..at + pair.1.len_utf8())
    };
    let found: Vec<_> = selection.ranges().iter().map(within).collect();
    let each = found.iter().zip(selection.ranges());
    found.iter().any(Option::is_some).then(|| {
        each.map(|(pair, range)| match pair {
            Some(pair) => pair.clone(),
            None if range.is_cursor() => text.prev_grapheme_boundary(range.head)..range.head,
            None => range.start()..range.end(),
        })
        .collect()
    })
}

/// Whether a line broken between these leaves a bracket on each side.
pub(crate) fn parts(before: &str, after: &str) -> bool {
    let (open, close) = (before.chars().next_back(), after.chars().next());
    BRACKETS
        .iter()
        .any(|&(o, c)| open == Some(o) && close == Some(c))
}

/// Whether what follows a line that ends so is a step further in, going by the line
/// alone. In YAML a colon opens a part too.
pub(crate) fn deepens(before: &str, yaml: bool) -> bool {
    let opened = BRACKETS.iter().any(|pair| before.ends_with(pair.0));
    opened || (yaml && before.ends_with(':'))
}
