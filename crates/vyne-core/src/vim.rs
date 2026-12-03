//! Where motions of Vim's kind go in a text: its words, and the brackets around a
//! place.

use std::ops::Range;

use regex::{Captures, RegexBuilder};

use crate::text::Text;

/// One of the ways to the edge of a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordMotion {
    /// To where the next word starts, as `w` goes.
    Next,
    /// To where this word or the one before starts, as `b` goes.
    Previous,
    /// To the last character of this word or the next, as `e` goes.
    End,
    /// To the last character of the word before, as `ge` goes.
    PreviousEnd,
}

/// What a character is part of: nothing, a word of letters, digits and `_`, or a
/// word of marks. With `big`, all that is not blank makes one kind of word.
fn kind(text: &Text, at: usize, big: bool) -> u8 {
    let end = text.next_grapheme_boundary(at);
    let first = text.slice(at..end).and_then(|one| one.chars().next());
    match first {
        None => 0,
        Some(c) if c.is_whitespace() => 0,
        Some(c) if big || c.is_alphanumeric() || c == '_' => 1,
        Some(_) => 2,
    }
}

/// Whether a position is a line with nothing on it, which counts as a word.
fn empty_line(text: &Text, at: usize) -> bool {
    let line = text.line_range(text.line_of(at));
    line.start == at && line.is_empty()
}

/// Where a motion from a position goes. It stays within the text.
pub fn word_motion(text: &Text, position: usize, motion: WordMotion, big: bool) -> usize {
    let len = text.len();
    let mut at = text.floor_char_boundary(position);
    let next = |at| text.next_grapheme_boundary(at);
    let before = |at| text.prev_grapheme_boundary(at);
    let kind = |at| kind(text, at, big);
    match motion {
        WordMotion::Next => {
            let from = at;
            let first = kind(at);
            while first != 0 && at < len && kind(at) == first {
                at = next(at);
            }
            while at < len && kind(at) == 0 && !(at > from && empty_line(text, at)) {
                at = next(at);
            }
            at
        }
        WordMotion::Previous => {
            if at == 0 {
                return 0;
            }
            at = before(at);
            while at > 0 && kind(at) == 0 && !empty_line(text, at) {
                at = before(at);
            }
            let found = kind(at);
            while found != 0 && at > 0 && kind(before(at)) == found {
                at = before(at);
            }
            at
        }
        WordMotion::End => {
            let from = at;
            at = next(at);
            while at < len && kind(at) == 0 {
                at = next(at);
            }
            // Only blanks follow.
            if at >= len {
                return from;
            }
            let found = kind(at);
            while next(at) < len && kind(next(at)) == found {
                at = next(at);
            }
            at
        }
        WordMotion::PreviousEnd => {
            // Back out of the word the position is in, then past the blanks.
            let found = if at < len { kind(at) } else { 0 };
            while found != 0 && at > 0 && kind(at) == found {
                at = before(at);
            }
            if found != 0 && at == 0 && kind(0) == found {
                return 0;
            }
            if found == 0 && at > 0 {
                at = before(at);
            }
            while at > 0 && kind(at) == 0 && !empty_line(text, at) {
                at = before(at);
            }
            at
        }
    }
}

/// The smallest pair of brackets that holds a position, either bracket included, as
/// the bytes from the one to after the other. Brackets are counted as text, those
/// in strings and comments among them.
pub fn enclosing_pair(text: &Text, position: usize, open: u8, close: u8) -> Option<Range<usize>> {
    let all = text.slice(0..text.len())?.into_bytes();
    let at = position.min(all.len());
    // On an opening bracket, that is the pair looked for.
    let upto = match all.get(at) {
        Some(&here) if here == open => at + 1,
        _ => at,
    };
    let mut depth = 0usize;
    let start = (0..upto).rev().find(|&place| {
        if all[place] == close {
            depth += 1;
        } else if all[place] == open {
            if depth == 0 {
                return true;
            }
            depth -= 1;
        }
        false
    })?;
    let mut depth = 0usize;
    let end = (start + 1..all.len()).find(|&place| {
        if all[place] == open {
            depth += 1;
        } else if all[place] == close {
            if depth == 0 {
                return true;
            }
            depth -= 1;
        }
        false
    })?;
    Some(start..end + 1)
}

/// A tag's name, whether it closes, and the bytes from its `<` to after its `>`.
/// `None` for what opens no element: a comment, `<x/>`, or a `<` that is only that.
fn tag(all: &[u8], start: usize) -> Option<(&[u8], bool, usize)> {
    let closes = all.get(start + 1) == Some(&b'/');
    let from = start + 1 + usize::from(closes);
    if !all.get(from)?.is_ascii_alphabetic() {
        return None;
    }
    let named = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte);
    let name_end = (from..all.len()).find(|&at| !named(all[at]))?;
    let mut quote = None;
    for at in name_end..all.len() {
        match (quote, all[at]) {
            (Some(open), byte) if byte == open => quote = None,
            (Some(_), _) => {}
            (None, byte @ (b'"' | b'\'')) => quote = Some(byte),
            // Another tag begins before this one ends.
            (None, b'<') => return None,
            (None, b'>') if all[at - 1] == b'/' => return None,
            (None, b'>') => return Some((&all[from..name_end], closes, at + 1)),
            (None, _) => {}
        }
    }
    None
}

/// The smallest element, from its opening tag to its closing one, that holds a
/// position: all of it, or with `inner` what is between the tags. A tag never closed,
/// as HTML's `<br>`, is passed over.
pub fn enclosing_tag(text: &Text, position: usize, inner: bool) -> Option<Range<usize>> {
    let all = text.slice(0..text.len())?.into_bytes();
    // The elements open so far: name, where each starts and where its inside does.
    let mut open: Vec<(&[u8], usize, usize)> = Vec::new();
    let mut at = 0;
    while at < all.len() {
        if all[at..].starts_with(b"<!--") {
            let rest = &all[at + 4..];
            at += 4 + rest.windows(3).position(|three| three == b"-->")? + 3;
            continue;
        }
        let found = (all[at] == b'<').then(|| tag(&all, at)).flatten();
        let Some((name, closes, end)) = found else {
            at += 1;
            continue;
        };
        if !closes {
            open.push((name, at, end));
        } else if let Some(depth) = open.iter().rposition(|(opened, ..)| *opened == name) {
            let (_, start, inside) = open[depth];
            open.truncate(depth);
            // Inner elements close first, so the first that holds it is the smallest.
            if start <= position && position < end {
                return Some(if inner { inside..at } else { start..end });
            }
        }
        at = end;
    }
    None
}

/// The most memory a pattern typed to replace may compile to.
const PATTERN_BYTES: usize = 1 << 20;

/// What a replacement of `:s` stands for: `&` and `\0` for what was matched, `\1` to
/// `\9` for its groups, `\r` and `\n` for a new line, `\t` for a tab, and `\`
/// before anything else for that character.
fn expanded(replacement: &str, found: &Captures<'_>, out: &mut String) {
    let group = |at: usize| found.get(at).map_or("", |one| one.as_str());
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str(group(0)),
            '\\' => match chars.next() {
                Some(digit @ '0'..='9') => out.push_str(group(usize::from(digit as u8 - b'0'))),
                Some('r' | 'n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            },
            other => out.push(other),
        }
    }
}

/// Lines with what a regular expression matches in each replaced, the first match of
/// a line or with `every` all of them, and how many were.
pub fn replace_in_lines(
    text: &str,
    pattern: &str,
    replacement: &str,
    every: bool,
) -> Result<(String, usize), String> {
    let pattern = RegexBuilder::new(pattern)
        .size_limit(PATTERN_BYTES)
        .build()
        .map_err(|error| error.to_string())?;
    let mut count = 0;
    let lines = text.split('\n').map(|line| {
        let limit = if every { 0 } else { 1 };
        let replaced = pattern.replacen(line, limit, |found: &Captures<'_>| {
            count += 1;
            let mut out = String::new();
            expanded(replacement, found, &mut out);
            out
        });
        replaced.into_owned()
    });
    let lines: Vec<String> = lines.collect();
    Ok((lines.join("\n"), count))
}

/// What a replacement of `query-replace-regexp` stands for: `\&` for what was matched,
/// `\1` to `\9` for its groups, `\\` for a backslash; `\` before anything else is
/// that character.
fn emacs_expanded(replacement: &str, found: &Captures<'_>) -> String {
    let group = |at: usize| found.get(at).map_or("", |one| one.as_str());
    let mut out = String::new();
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        match (c, if c == '\\' { chars.next() } else { None }) {
            ('\\', Some('&')) => out.push_str(group(0)),
            ('\\', Some(digit @ '0'..='9')) => out.push_str(group(usize::from(digit as u8 - b'0'))),
            ('\\', Some(other)) => out.push(other),
            (c, _) => out.push(c),
        }
    }
    out
}

/// The matches of a text that `query-replace` steps through, each as where it starts,
/// where it ends and what replaces it, from byte `from` while they end by `to`:
/// `pattern` is a regular expression where `regexp` is set, else the text itself, and
/// then the replacement is too. A match of nothing is passed over. With `every` false
/// only the first is found.
pub fn query_replace_matches(
    text: &str,
    pattern: &str,
    replacement: &str,
    (from, to): (usize, usize),
    regexp: bool,
    every: bool,
) -> Result<Vec<(usize, usize, String)>, String> {
    let source = if regexp {
        pattern.to_owned()
    } else {
        regex::escape(pattern)
    };
    let found = RegexBuilder::new(&source)
        .multi_line(true)
        .size_limit(PATTERN_BYTES)
        .build()
        .map_err(|error| error.to_string())?;
    if from > text.len() || !text.is_char_boundary(from) {
        return Err("the place to search from is not in the text".to_owned());
    }
    let mut matches = Vec::new();
    let mut at = from;
    while let Some(held) = found.captures_at(text, at) {
        let whole = held.get(0).expect("a match has its whole");
        if whole.end() > to {
            break;
        }
        at = whole.end();
        if whole.is_empty() {
            match text[at..].chars().next() {
                Some(next) => at += next.len_utf8(),
                None => break,
            }
            continue;
        }
        let with = if regexp {
            emacs_expanded(replacement, &held)
        } else {
            replacement.to_owned()
        };
        matches.push((whole.start(), whole.end(), with));
        if !every {
            break;
        }
    }
    Ok(matches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_the_smallest_element_about_a_place() {
        let text = Text::from("<ul a='>'><!-- <li> --><li>x<br>y<img/></li></ul> a<b");
        let found = |at, inner| enclosing_tag(&text, at, inner).and_then(|r| text.slice(r));
        let item = "x<br>y<img/>";
        assert_eq!(found(27, true).as_deref(), Some(item));
        assert_eq!(found(27, false), Some(format!("<li>{item}</li>")));
        let list = found(1, false).expect("the list holds its own tag");
        assert!(list.starts_with("<ul") && list.ends_with("</ul>"));
        assert_eq!(found(text.len() - 1, false), None);
    }

    #[test]
    fn words_and_brackets_are_found_as_vim_finds_them() {
        let text = Text::from("one two.x\n\n  (a (b) c)\n");
        let walk = |motion, big, mut at| {
            let mut places = Vec::new();
            loop {
                let to = word_motion(&text, at, motion, big);
                if to == at {
                    break places;
                }
                at = to;
                places.push(at);
            }
        };
        let words = [4, 7, 8, 10, 13, 14, 16, 17, 18, 20, 21, 23];
        assert_eq!(walk(WordMotion::Next, false, 0), words);
        assert_eq!(walk(WordMotion::Next, true, 0), [4, 10, 13, 16, 20, 23]);
        assert_eq!(walk(WordMotion::Previous, false, 14), [13, 10, 8, 7, 4, 0]);
        let ends = [2, 6, 7, 8, 13, 14, 16, 17, 18, 20, 21];
        assert_eq!(walk(WordMotion::End, false, 0), ends);
        assert_eq!(word_motion(&text, 8, WordMotion::PreviousEnd, false), 7);
        assert_eq!(word_motion(&text, 4, WordMotion::PreviousEnd, false), 2);
        assert_eq!(word_motion(&text, 1, WordMotion::PreviousEnd, false), 0);
        let pair = |at| enclosing_pair(&text, at, b'(', b')');
        assert_eq!(pair(14), Some(13..22));
        assert_eq!(pair(13), Some(13..22));
        assert_eq!(pair(17), Some(16..19));
        assert_eq!(pair(18), Some(16..19));
        assert_eq!(pair(20), Some(13..22));
        assert_eq!(pair(21), Some(13..22));
        assert_eq!(pair(2), None);
    }

    #[test]
    fn lines_are_replaced_as_vims_substitute_does() {
        let done = |pattern, with, every| replace_in_lines("a1 a2\nb a3", pattern, with, every);
        assert_eq!(
            done("a(.)", "\\1&", false),
            Ok(("1a1 a2\nb 3a3".to_owned(), 2))
        );
        assert_eq!(
            done("a", "\\&$1", true),
            Ok(("&$11 &$12\nb &$13".to_owned(), 3))
        );
        assert_eq!(done("^b ", "\\r", true), Ok(("a1 a2\n\na3".to_owned(), 1)));
        assert!(done("(", "", true).is_err());
    }

    #[test]
    fn query_replace_finds_matches_and_expands_groups() {
        let find = |pattern, with, regexp, every| {
            query_replace_matches("ab1 ab2\nab3", pattern, with, (0, 11), regexp, every)
        };
        let all = find("ab", "X", false, true).unwrap();
        assert_eq!(all.iter().map(|m| m.0).collect::<Vec<_>>(), [0, 4, 8]);
        assert_eq!(find("ab", "X", false, false).unwrap().len(), 1);
        // A pattern that is not a regular expression has nothing special in it.
        assert_eq!(find("b.", "X", false, true).unwrap(), []);
        let swapped = find("([a-z]+)([0-9])", "\\2\\1 \\& \\\\ &", true, true).unwrap();
        assert_eq!(swapped[0], (0, 3, "1ab ab1 \\ &".to_owned()));
        assert_eq!(swapped.len(), 3);
        // The region ends the matches, and ^ is a line's start.
        let limited = query_replace_matches("ab ab ab", "ab", "", (3, 5), false, true);
        assert_eq!(limited.unwrap().len(), 1);
        assert_eq!(find("^ab", "", true, true).unwrap().len(), 2);
        assert_eq!(find("x*", "", true, true).unwrap(), []);
        assert!(find("(", "", true, true).is_err());
    }
}
