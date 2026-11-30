//! Where motions of Vim's kind go in a text: its words, and the brackets around a
//! place.

use std::ops::Range;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
