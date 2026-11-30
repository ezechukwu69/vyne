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

    /// The chunk that holds the byte at `offset`, which is at most [`Text::len`],
    /// and where it starts.
    pub(crate) fn chunk_at(&self, offset: usize) -> (&str, usize) {
        self.rope.chunk(offset)
    }

    /// Bytes of the text from `offset` on, as many as are to hand without copying:
    /// none only at its end or past it.
    pub fn bytes_from(&self, offset: usize) -> &[u8] {
        if offset >= self.len() {
            return &[];
        }
        let (chunk, start) = self.rope.chunk(offset);
        &chunk.as_bytes()[offset - start..]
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

    /// The offset a language server's position names: a line, counted from zero, and
    /// characters into it, which are bytes or else UTF-16 units. One past the end of
    /// a line or of the text means that end, and one within a character its start.
    pub fn offset_at(&self, line: usize, character: usize, utf8: bool) -> usize {
        if line >= self.line_count() {
            return self.len();
        }
        let range = self.line_range(line);
        if utf8 {
            let end = range.start.saturating_add(character).min(range.end);
            return self.floor_char_boundary(end);
        }
        let mut units = 0;
        let mut at = range.start;
        let Some(within) = self.slice(range) else {
            return at;
        };
        for next in within.chars() {
            units += next.len_utf16();
            if units > character {
                break;
            }
            at += next.len_utf8();
        }
        at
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

    /// The end of the word that follows `offset`, or the end of the text.
    ///
    /// A word is a run of grapheme clusters that each begin with an
    /// alphanumeric character.
    pub fn next_word_end(&self, offset: usize) -> usize {
        let len = self.len();
        if offset >= len {
            return len;
        }
        // The walk starts with the whole cluster that holds `offset`.
        let mut position = self.prev_grapheme_boundary(self.next_grapheme_boundary(offset));
        let mut ends = self.boundaries_after(position);
        let mut in_word = false;
        while position < len {
            let is_word = self.rope.char(position).is_alphanumeric();
            if in_word && !is_word {
                break;
            }
            in_word = is_word;
            position = ends.next().unwrap_or(len);
        }
        position
    }

    /// The start of the word that precedes `offset`, or zero.
    ///
    /// Words are as in [`Text::next_word_end`].
    pub fn prev_word_start(&self, offset: usize) -> usize {
        let mut position = self.floor_char_boundary(offset);
        let mut run = None;
        let mut in_word = false;
        while position > 0 {
            let start = self.boundary_preceding(position, &mut run);
            let is_word = self.rope.char(start).is_alphanumeric();
            if in_word && !is_word {
                break;
            }
            in_word = is_word;
            position = start;
        }
        position
    }

    /// The grapheme boundaries after `offset`, which is one itself, in order.
    ///
    /// A walk over many clusters uses this: asking for one boundary after another
    /// would count a long run of flag characters afresh every time.
    pub(crate) fn boundaries_after(&self, offset: usize) -> impl Iterator<Item = usize> + '_ {
        let mut at = self.floor_char_boundary(offset);
        std::iter::from_fn(move || {
            (at < self.len()).then(|| {
                at = self.boundary_following(at);
                at
            })
        })
    }

    /// The boundary after `base`, which is one itself and not the end. Nothing before
    /// a boundary bears on where the next one is, so the text is taken to start there.
    fn boundary_following(&self, base: usize) -> usize {
        let len = self.len() - base;
        let mut cursor = GraphemeCursor::new(0, len, true);
        // The part of a piece of the rope from `base` on, and where that starts.
        let from_base = |at: usize| {
            let (chunk, start) = self.rope.chunk(at);
            let skip = base.saturating_sub(start);
            (&chunk[skip..], start + skip - base)
        };
        let (mut chunk, mut start) = from_base(base);
        loop {
            match cursor.next_boundary(chunk, start) {
                Ok(boundary) => return base + boundary.unwrap_or(len),
                Err(GraphemeIncomplete::NextChunk) => {
                    (chunk, start) = from_base(base + start + chunk.len());
                }
                Err(GraphemeIncomplete::PreContext(end)) => {
                    let (context, start) = from_base(base + end - 1);
                    cursor.provide_context(&context[..end - start], start);
                }
                Err(error) => unreachable!("grapheme cursor: {error:?}"),
            }
        }
    }

    /// The boundary before `at`, as a step of a walk backwards. A run of flag
    /// characters pairs up from its start, which `run` remembers between steps.
    fn boundary_preceding(&self, at: usize, run: &mut Option<usize>) -> usize {
        const FLAG: usize = '\u{1F1E6}'.len_utf8();
        let flag = |end: usize| {
            end >= FLAG
                && matches!(
                    self.rope.char(self.floor_char_boundary(end - 1)),
                    '\u{1F1E6}'..='\u{1F1FF}'
                )
        };
        if flag(at) {
            let start = run.filter(|&start| start < at).unwrap_or_else(|| {
                let mut start = at;
                while flag(start) {
                    start -= FLAG;
                }
                start
            });
            *run = Some(start);
            let flags = (at - start) / FLAG;
            // Near the start of the run, what comes before it may matter.
            if flags > 2 {
                return at - FLAG * (2 - flags % 2);
            }
        }
        self.prev_grapheme_boundary(at)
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use unicode_segmentation::UnicodeSegmentation;

    use super::*;

    #[test]
    fn walks_find_the_boundaries_the_whole_text_has() {
        let mixed = "ab \u{1F1EA}\u{1F1F8}\u{1F1EA} e\u{301}\r\n\u{1F469}\u{200D}\u{1F4BB} \u{915}\u{94D}\u{937}";
        // Runs of flag characters, odd and even, with things that join either end.
        let flags = |count| "\u{1F1EB}".repeat(count);
        let runs = format!(
            "x{}\u{301}{} \u{600}{}\u{200D}\u{1F4BB}{}",
            flags(999),
            flags(1200),
            flags(3),
            flags(2)
        );
        for content in [mixed.repeat(500), runs.repeat(3), flags(2001)] {
            // Each is long enough to be held in several pieces. Shifting it moves
            // where those meet.
            for lead in ["", "a", "ab", "abc"] {
                let content = format!("{lead}{content}");
                let text = Text::from(content.as_str());
                let pieces: Vec<(usize, &str)> = content.grapheme_indices(true).collect();
                let ends: Vec<usize> = pieces.iter().map(|(at, piece)| at + piece.len()).collect();
                assert_eq!(text.boundaries_after(0).collect::<Vec<_>>(), ends);
                let middle = ends.len() / 2;
                assert_eq!(
                    text.boundaries_after(ends[middle]).collect::<Vec<_>>(),
                    ends[middle + 1..]
                );

                let (mut at, mut run) = (text.len(), None);
                for &(start, _) in pieces.iter().rev() {
                    at = text.boundary_preceding(at, &mut run);
                    assert_eq!(at, start);
                }
            }
        }
    }

    /// A walk must not count a run of flags afresh at every step, which would take
    /// minutes here.
    #[test]
    fn a_long_run_of_flags_is_crossed_quickly() {
        let text = Text::from("\u{1F1EA}".repeat(256 * 1024).as_str());
        let start = Instant::now();
        assert_eq!(text.next_word_end(0), text.len());
        assert_eq!(text.prev_word_start(text.len()), 0);
        assert_eq!(text.boundaries_after(0).count(), 128 * 1024);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );
    }

    /// Where moving forward by words stops, starting at the beginning.
    fn forward_stops(text: &str) -> Vec<usize> {
        let text = Text::from(text);
        let mut stops = vec![0];
        let mut at = 0;
        while at < text.len() {
            at = text.next_word_end(at);
            stops.push(at);
        }
        stops
    }

    /// Where moving backward by words stops, starting at the end.
    fn backward_stops(text: &str) -> Vec<usize> {
        let text = Text::from(text);
        let mut stops = vec![text.len()];
        let mut at = text.len();
        while at > 0 {
            at = text.prev_word_start(at);
            stops.push(at);
        }
        stops
    }

    #[test]
    fn words_are_separated_by_punctuation_underscores_and_hyphens() {
        let text = "  ab_c-12 d.  ";
        assert_eq!(forward_stops(text), [0, 4, 6, 9, 11, 14]);
        assert_eq!(backward_stops(text), [14, 10, 7, 5, 2, 0]);
    }

    #[test]
    fn accented_and_combining_characters_stay_in_their_word() {
        // "été", precomposed and then with combining accents.
        let text = "\u{e9}t\u{e9} e\u{301}te\u{301}";
        assert_eq!(forward_stops(text), [0, 5, 13]);
        assert_eq!(backward_stops(text), [13, 6, 0]);
    }

    #[test]
    fn a_cluster_is_judged_by_its_first_character() {
        // An alphabetic mark on a space is part of a separator.
        assert_eq!(forward_stops("a \u{345}b"), [0, 1, 5]);
        // A digit behind a prepended sign is too.
        assert_eq!(forward_stops("a\u{600}1"), [0, 1, 4]);
        assert_eq!(backward_stops("a\u{600}1"), [4, 0]);
    }

    #[test]
    fn cjk_characters_form_words_and_cjk_punctuation_separates_them() {
        let text = "漢字、かな\u{3000}한";
        assert_eq!(forward_stops(text), [0, 6, 15, 21]);
        assert_eq!(backward_stops(text), [21, 18, 9, 0]);
    }

    #[test]
    fn emoji_separate_words() {
        let text = "a🦀b👨\u{200d}👩\u{200d}👧c🇳🇬";
        assert_eq!(forward_stops(text), [0, 1, 6, 25, 33]);
        assert_eq!(backward_stops(text), [33, 24, 5, 0]);
    }

    #[test]
    fn line_breaks_separate_words() {
        let text = "ab\r\ncd\ne";
        assert_eq!(forward_stops(text), [0, 2, 6, 8]);
        assert_eq!(backward_stops(text), [8, 7, 4, 0]);
        // Between the CR and the LF.
        assert_eq!(Text::from(text).next_word_end(3), 6);
        assert_eq!(Text::from(text).prev_word_start(3), 0);
    }

    #[test]
    fn empty_text_has_nowhere_to_go() {
        let text = Text::new();
        assert_eq!(text.next_word_end(0), 0);
        assert_eq!(text.prev_word_start(0), 0);
    }

    #[test]
    fn text_without_words_is_crossed_to_either_end() {
        let text = Text::from(" -\n_ ");
        assert_eq!(text.next_word_end(0), 5);
        assert_eq!(text.prev_word_start(5), 0);
    }

    #[test]
    fn the_ends_of_the_text_stop_the_movement() {
        let text = Text::from("one two");
        assert_eq!(text.next_word_end(7), 7);
        assert_eq!(text.next_word_end(100), 7);
        assert_eq!(text.prev_word_start(0), 0);
        assert_eq!(text.prev_word_start(100), 4);
    }

    #[test]
    fn an_offset_inside_a_word_moves_to_its_edges() {
        let text = Text::from("one two");
        assert_eq!(text.next_word_end(5), 7);
        assert_eq!(text.prev_word_start(5), 4);
        // Between a letter and its accent.
        let text = Text::from("e\u{301} f");
        assert_eq!(text.next_word_end(1), 3);
        assert_eq!(text.prev_word_start(1), 0);
        // Inside a character.
        assert_eq!(text.next_word_end(2), 3);
        assert_eq!(text.prev_word_start(2), 0);
    }

    /// Deterministic pseudo-random numbers (xorshift).
    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Self {
            Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }

        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    const PIECES: [&str; 20] = [
        "a",
        "xyz",
        "7",
        " ",
        "_",
        "-",
        "\n",
        "\r\n",
        "\r",
        "é",
        "e\u{301}",
        "\u{301}",
        "\u{345}",
        "\u{600}",
        "漢字",
        "、",
        "🦀",
        "\u{200d}",
        "👨\u{200d}👩\u{200d}👧",
        "🇳🇬",
    ];

    /// The same movements over a plain list of clusters: their ranges, and
    /// whether each belongs to a word.
    fn clusters(text: &str) -> Vec<(Range<usize>, bool)> {
        text.grapheme_indices(true)
            .map(|(start, cluster)| {
                let is_word = cluster.starts_with(char::is_alphanumeric);
                (start..start + cluster.len(), is_word)
            })
            .collect()
    }

    fn model_next(clusters: &[(Range<usize>, bool)], len: usize, offset: usize) -> usize {
        let from = clusters.partition_point(|(range, _)| range.end <= offset);
        clusters[from..]
            .iter()
            .skip_while(|(_, is_word)| !is_word)
            .take_while(|(_, is_word)| *is_word)
            .last()
            .map_or(len, |(range, _)| range.end)
    }

    fn model_prev(clusters: &[(Range<usize>, bool)], offset: usize) -> usize {
        let to = clusters.partition_point(|(range, _)| range.start < offset);
        clusters[..to]
            .iter()
            .rev()
            .skip_while(|(_, is_word)| !is_word)
            .take_while(|(_, is_word)| *is_word)
            .last()
            .map_or(0, |(range, _)| range.start)
    }

    #[test]
    fn word_movement_matches_a_model_of_a_string() {
        for seed in 0..8 {
            let mut rng = Rng::new(seed);
            // Odd seeds favour a few pieces, which makes long words and long gaps.
            let favoured = [rng.below(PIECES.len()), rng.below(PIECES.len())];
            let mut model = String::new();
            let mut text = Text::new();
            while model.len() < 4000 {
                let piece = if seed % 2 == 1 && rng.below(30) != 0 {
                    PIECES[favoured[rng.below(favoured.len())]]
                } else {
                    PIECES[rng.below(PIECES.len())]
                };
                // Inserting in places gives other chunk seams than loading does.
                let mut at = rng.below(model.len() + 1);
                while !model.is_char_boundary(at) {
                    at -= 1;
                }
                model.insert_str(at, piece);
                text.replace(at..at, piece);
            }
            let clusters = clusters(&model);
            for text in [text, Text::from(model.as_str())] {
                assert!(text.chunks().count() > 3, "seed {seed}");
                for offset in (0..=model.len()).filter(|&at| model.is_char_boundary(at)) {
                    assert_eq!(
                        text.next_word_end(offset),
                        model_next(&clusters, model.len(), offset),
                        "seed {seed}, forward from {offset}"
                    );
                    assert_eq!(
                        text.prev_word_start(offset),
                        model_prev(&clusters, offset),
                        "seed {seed}, backward from {offset}"
                    );
                }
            }
        }
    }
}
