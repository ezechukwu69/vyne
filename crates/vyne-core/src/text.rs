//! The text of a buffer: a rope addressed by byte offset.

use std::fmt;
use std::ops::Range;

use ropey::{LineType, Rope};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

/// Buffer text. Cloning is cheap and gives an independent snapshot.
///
/// Offsets are in bytes. Lines are separated by LF only; see [`crate::decode`] for
/// how other line endings are handled.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Text {
    rope: Rope,
}

impl Text {
    pub fn new() -> Self {
        Self::default()
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.rope.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether `offset` is within the text and does not split a character.
    pub fn is_char_boundary(&self, offset: usize) -> bool {
        offset <= self.len() && self.rope.is_char_boundary(offset)
    }

    /// The nearest character boundary at or before `offset`.
    pub fn floor_char_boundary(&self, offset: usize) -> usize {
        self.rope.floor_char_boundary(offset.min(self.len()))
    }

    /// The text in `range`, or `None` if the range is reversed, out of bounds or
    /// splits a character.
    pub fn slice(&self, range: Range<usize>) -> Option<String> {
        let valid = range.start <= range.end
            && self.is_char_boundary(range.start)
            && self.is_char_boundary(range.end);
        valid.then(|| self.rope.slice(range).to_string())
    }

    /// The text as consecutive pieces, without copying it.
    pub fn chunks(&self) -> impl Iterator<Item = &str> {
        self.rope.chunks()
    }

    /// Number of lines. Empty text has one, and so does the empty line after a
    /// final LF.
    pub fn line_count(&self) -> usize {
        self.rope.len_lines(LineType::LF)
    }

    /// The line, counted from zero, that contains `offset`.
    ///
    /// # Panics
    /// If `offset` is greater than [`Text::len`].
    pub fn line_of(&self, offset: usize) -> usize {
        self.rope.byte_to_line_idx(offset, LineType::LF)
    }

    /// The bytes of a line, without its LF.
    ///
    /// # Panics
    /// If `line` is not less than [`Text::line_count`].
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let count = self.line_count();
        assert!(line < count, "line {line} of {count}");
        let start = self.rope.line_to_byte_idx(line, LineType::LF);
        let end = if line + 1 < count {
            self.rope.line_to_byte_idx(line + 1, LineType::LF) - 1
        } else {
            self.len()
        };
        start..end
    }

    /// The number of UTF-16 code units before `offset`, as LSP counts them.
    ///
    /// # Panics
    /// If `offset` is greater than [`Text::len`].
    pub fn utf16_of(&self, offset: usize) -> usize {
        self.rope.byte_to_utf16_idx(offset)
    }

    /// The end of the grapheme cluster (user-visible character) that follows
    /// `offset`, or the end of the text.
    pub fn next_grapheme_boundary(&self, offset: usize) -> usize {
        let len = self.len();
        if offset >= len {
            return len;
        }
        let offset = self.floor_char_boundary(offset);
        let mut cursor = GraphemeCursor::new(offset, len, true);
        let (mut chunk, mut start) = self.rope.chunk(offset);
        loop {
            match cursor.next_boundary(chunk, start) {
                Ok(boundary) => return boundary.unwrap_or(len),
                Err(GraphemeIncomplete::NextChunk) => {
                    (chunk, start) = self.rope.chunk(start + chunk.len());
                }
                Err(GraphemeIncomplete::PreContext(end)) => self.give_context(&mut cursor, end),
                Err(error) => unreachable!("grapheme cursor: {error:?}"),
            }
        }
    }

    /// The start of the grapheme cluster that precedes `offset`, or zero.
    pub fn prev_grapheme_boundary(&self, offset: usize) -> usize {
        let offset = self.floor_char_boundary(offset);
        if offset == 0 {
            return 0;
        }
        let mut cursor = GraphemeCursor::new(offset, self.len(), true);
        let (mut chunk, mut start) = self.rope.chunk(offset);
        loop {
            match cursor.prev_boundary(chunk, start) {
                Ok(boundary) => return boundary.unwrap_or(0),
                Err(GraphemeIncomplete::PrevChunk) => {
                    (chunk, start) = self.rope.chunk(start - 1);
                }
                Err(GraphemeIncomplete::PreContext(end)) => self.give_context(&mut cursor, end),
                Err(error) => unreachable!("grapheme cursor: {error:?}"),
            }
        }
    }

    /// Hands the grapheme cursor the piece of text that ends at `end`.
    fn give_context(&self, cursor: &mut GraphemeCursor, end: usize) {
        let (chunk, start) = self.rope.chunk(end - 1);
        cursor.provide_context(&chunk[..end - start], start);
    }

    /// Replaces a range that the caller has already validated.
    pub(crate) fn replace(&mut self, range: Range<usize>, with: &str) {
        let start = range.start;
        if !range.is_empty() {
            self.rope.remove(range);
        }
        if !with.is_empty() {
            self.rope.insert(start, with);
        }
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
        }
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.chunks().try_for_each(|chunk| f.write_str(chunk))
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Text({:?})", self.to_string())
    }
}
