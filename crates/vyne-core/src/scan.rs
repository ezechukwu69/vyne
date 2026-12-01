//! Searching a buffer's text, for incremental search.
//!
//! [`scan`] finds the next or previous match and [`count`] lists where matches
//! start. Both read a bounded amount of text in each call, and poll a function that
//! can cancel them.
//!
//! Matches lie within one line, which is searched without its LF, so `^` and `$`
//! are its ends. Matches of no length are skipped. The matches of a line are those
//! found from its start, left to right, none overlapping the one before.
//!
//! # Long lines
//!
//! A line of more than twice [`REACH`] bytes may be searched in pieces. [`scan`] and
//! [`count`] cut one when what is left of the call's budget, or 1 MiB, does not hold
//! the rest of it. [`Direction::Backward`] and [`Direction::BackwardEnding`] also
//! start afresh every 16 KiB along a line, reading [`REACH`] bytes before that point
//! to fall into step. `^`, `$` and `\b` are still judged against the whole line. A
//! match of at most [`REACH`] bytes is found, which covers every literal one. What
//! can be missed:
//!
//! - A longer match may be missed, along with any match it covers, or come out
//!   shorter or in part. So `a.*` can find nothing in such a line.
//! - Searching backward, where matches follow one another without a gap for more
//!   than [`REACH`] bytes (`aa` in a long run of `a`), they may fall elsewhere than
//!   [`count`] puts them.
//!
//! # Cost
//!
//! A budget bounds the text read, not the time. Some regular expressions take far
//! longer per byte than others, or read to the end of a piece for every match in it,
//! and some take long to compile. Neither [`Matcher::new`] nor the search of a
//! regular expression belongs on a thread that must answer quickly.

use std::fmt;
use std::ops::{ControlFlow, Range};

use regex::{Regex, RegexBuilder};

use crate::text::Text;

/// The longest query, in bytes.
pub const QUERY_BYTES: usize = 1024;
/// The most matches [`count`] lists.
pub const MATCHES: usize = 10_000;
/// The longest match that is sure to be found in a line searched in pieces.
pub const REACH: usize = 4 * 1024;

/// The most memory a compiled pattern may take, and its search cache.
const PATTERN_BYTES: usize = 1 << 20;
/// How deeply a regular expression may nest.
pub(crate) const NESTING: u32 = 32;
/// How many matches are tried between two polls for cancellation.
const POLL: usize = 16;

/// How a query is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    /// As the text to find.
    Literal,
    /// As a regular expression, in the syntax of the `regex` crate.
    Regex,
}

/// Whether letters match their other case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// They do until the query has a capital letter of its own. In a regular
    /// expression the letters of escapes such as `\S`, of class names such as
    /// `\p{Lu}`, and of flags and group names do not count.
    Smart,
    Ignore,
    Exact,
}

/// Why a query cannot be searched for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatternError {
    /// It is longer than [`QUERY_BYTES`].
    TooLong,
    /// It would compile to more than the engine is allowed.
    TooLarge,
    /// It is not a regular expression, perhaps because it is not finished, or it
    /// nests too deeply. The message says which.
    Invalid(String),
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "search string is longer than {QUERY_BYTES} bytes"),
            Self::TooLarge => f.write_str("regular expression is too large"),
            Self::Invalid(reason) => write!(f, "invalid regular expression: {reason}"),
        }
    }
}

impl std::error::Error for PatternError {}

/// A compiled query. An empty one matches nothing.
#[derive(Clone, Debug)]
pub struct Matcher {
    /// `None` for an empty query.
    regex: Option<Regex>,
    folds: bool,
    /// Whether the query is a regular expression, whose groups a replacement may use.
    is_regex: bool,
}

impl Matcher {
    pub fn new(query: &str, syntax: Syntax, case: Case) -> Result<Self, PatternError> {
        if query.len() > QUERY_BYTES {
            return Err(PatternError::TooLong);
        }
        let folds = match case {
            Case::Smart => !has_capital(query, syntax),
            Case::Ignore => true,
            Case::Exact => false,
        };
        if query.is_empty() {
            return Ok(Self {
                regex: None,
                folds,
                is_regex: false,
            });
        }
        let pattern = match syntax {
            Syntax::Literal => regex::escape(query),
            Syntax::Regex => query.to_owned(),
        };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(folds)
            .size_limit(PATTERN_BYTES)
            .dfa_size_limit(PATTERN_BYTES)
            .nest_limit(NESTING)
            .build()
            .map_err(|error| match error {
                regex::Error::CompiledTooBig(_) => PatternError::TooLarge,
                // The last line says what is wrong; those before it point at where.
                error => {
                    let message = error.to_string();
                    let last = message.lines().last().unwrap_or_default();
                    PatternError::Invalid(last.trim_start_matches("error: ").to_owned())
                }
            })?;
        Ok(Self {
            regex: Some(regex),
            folds,
            is_regex: syntax == Syntax::Regex,
        })
    }

    /// Whether letters match their other case.
    pub fn folds_case(&self) -> bool {
        self.folds
    }

    /// Where the query matches in a text of one line, in bytes, in order. A match
    /// of nothing is passed over.
    pub fn find_all(&self, line: &str) -> Vec<Range<usize>> {
        let Some(regex) = &self.regex else {
            return Vec::new();
        };
        let found = regex.find_iter(line).map(|found| found.range());
        found.filter(|range| !range.is_empty()).collect()
    }

    /// What `template` makes of the match at `range` in `line`: with a regular
    /// expression `$1` and `${name}` stand for its groups and `$$` for a `$`; with
    /// literal text, the template is as it is.
    pub fn replacement(&self, line: &str, range: &Range<usize>, template: &str) -> String {
        let Some(regex) = self.regex.as_ref().filter(|_| self.is_regex) else {
            return template.to_owned();
        };
        let mut made = String::new();
        // The match is looked for again at its place, with the text around it, so that
        // `\b` and look-behind-like anchors mean what they did.
        match regex.captures_at(line, range.start) {
            Some(captures) if captures.get(0).is_some_and(|whole| whole.range() == *range) => {
                captures.expand(template, &mut made);
            }
            _ => made.push_str(template),
        }
        made
    }

    /// The match that starts at `at`, if one does.
    ///
    /// Typing searches backward with this first, so that the match at hand stays
    /// while it still matches. In a line of more than twice [`REACH`] bytes, a match
    /// longer than that may be missed or come out shorter.
    pub fn match_at(&self, text: &Text, at: usize) -> Option<Range<usize>> {
        if at >= text.len() || !text.is_char_boundary(at) {
            return None;
        }
        let regex = self.regex.as_ref()?;
        let mut found = None;
        Walk::new(text, regex, LIMITS, usize::MAX, || false).run(at, at + 1, |range| {
            found = Some(range);
            ControlFlow::Break(())
        });
        found
    }
}

/// Whether the query has a capital letter that stands for itself.
pub(crate) fn has_capital(query: &str, syntax: Syntax) -> bool {
    if syntax == Syntax::Literal {
        return query.chars().any(char::is_uppercase);
    }
    let mut chars = query.chars().peekable();
    // How many classes are open: in one, `(?` is two characters like any other.
    let mut classes = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                // A name in braces, or of one letter.
                Some('p' | 'P') => {
                    if chars.next() == Some('{') {
                        chars.by_ref().find(|&c| c == '}');
                    }
                }
                // A character by its number.
                Some(kind @ ('x' | 'u' | 'U')) => {
                    let digits: String = if chars.next_if_eq(&'{').is_some() {
                        chars.by_ref().take_while(|&c| c != '}').collect()
                    } else {
                        let count = match kind {
                            'x' => 2,
                            'u' => 4,
                            _ => 8,
                        };
                        chars.by_ref().take(count).collect()
                    };
                    let named = u32::from_str_radix(&digits, 16)
                        .ok()
                        .and_then(char::from_u32);
                    if named.is_some_and(char::is_uppercase) {
                        return true;
                    }
                }
                // `\b{start}` and its like.
                Some('b') if chars.next_if_eq(&'{').is_some() => {
                    chars.by_ref().find(|&c| c == '}');
                }
                _ => {}
            },
            '(' if classes == 0 && chars.next_if_eq(&'?').is_some() => {
                chars.next_if_eq(&'P');
                if chars.next_if_eq(&'<').is_some() {
                    chars.by_ref().find(|&c| c == '>');
                } else {
                    while chars
                        .next_if(|&c| c.is_ascii_alphabetic() || c == '-')
                        .is_some()
                    {}
                }
            }
            '[' => classes += 1,
            ']' => classes = classes.saturating_sub(1),
            c if c.is_uppercase() => return true,
            _ => {}
        }
    }
    false
}

/// Which match [`scan`] looks for, from the position it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// The first match that starts at or after the position. It is searched for
    /// from there, so it may start inside a match that began earlier.
    Forward,
    /// The last of the matches that start before the position.
    Backward,
    /// The last of the matches that end at or before the position.
    BackwardEnding,
}

/// Where a search starts: a byte offset, or where an earlier call stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Forward, matches start here or later; backward, before here.
    at: usize,
    /// The offset the search began at.
    from: usize,
    /// How far a backward search got through the piece of line before `at`.
    partial: Option<Partial>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Partial {
    next: usize,
    best: Option<Range<usize>>,
}

impl From<usize> for Place {
    fn from(offset: usize) -> Self {
        Self {
            at: offset,
            from: offset,
            partial: None,
        }
    }
}

/// What a call of [`scan`] came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scan {
    Found(Range<usize>),
    /// There is none between the start and that end of the text. Wrapping around
    /// is another search, from the other end.
    NotFound,
    /// The budget ran out. Calling again with `resume` and the same text, matcher
    /// and direction carries on.
    Exhausted {
        resume: Place,
    },
    Cancelled,
}

/// Looks for a match from `from`, which is an offset or the `resume` of an earlier
/// call. An offset past the end counts as the end.
///
/// A call reads about `budget` bytes of text, and always gets further than the one
/// before. It never copies more of a line than the budget, or twice [`REACH`] if
/// that is more, and the characters on either side. `cancelled` is polled before
/// each line or piece of one, and every few matches.
pub fn scan(
    text: &Text,
    matcher: &Matcher,
    from: impl Into<Place>,
    direction: Direction,
    budget: usize,
    cancelled: impl FnMut() -> bool,
) -> Scan {
    let from = from.into();
    scan_within(LIMITS, text, matcher, from, direction, budget, cancelled)
}

/// The matches counted so far, in order. A new one is empty; [`count`] fills it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    starts: Vec<usize>,
    /// Where counting carries on.
    next: usize,
}

impl Tally {
    /// Where the matches start. Their number is the match count, and the place of
    /// one among them is its number. A match that [`Direction::Forward`] finds inside
    /// another is not among them.
    pub fn starts(&self) -> &[usize] {
        &self.starts
    }
}

/// What a call of [`count`] came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    /// Every match is in the tally.
    Complete,
    /// There are more than [`MATCHES`], and the tally has that many.
    Capped,
    /// The budget ran out. Calling again carries on.
    Exhausted,
    /// Calling again carries on.
    Cancelled,
}

/// Adds to `tally` the matches of the whole text, as far as the budget goes. A tally
/// belongs to one text and matcher: start a new one when either changes.
///
/// The budget and `cancelled` are as in [`scan`].
pub fn count(
    text: &Text,
    matcher: &Matcher,
    tally: &mut Tally,
    budget: usize,
    cancelled: impl FnMut() -> bool,
) -> Counted {
    count_within(LIMITS, text, matcher, tally, budget, cancelled)
}

/// The sizes of the pieces that long lines are searched in. Tests make them small.
#[derive(Clone, Copy, Debug)]
struct Limits {
    /// How far past the start of a match a piece is sure to go.
    reach: usize,
    /// The longest piece of a line searched at once.
    piece: usize,
    /// How often a backward search starts afresh along a line.
    stretch: usize,
}

const LIMITS: Limits = Limits {
    reach: REACH,
    piece: 1 << 20,
    stretch: 16 * 1024,
};

fn scan_within(
    limits: Limits,
    text: &Text,
    matcher: &Matcher,
    from: Place,
    direction: Direction,
    budget: usize,
    cancelled: impl FnMut() -> bool,
) -> Scan {
    let Some(regex) = &matcher.regex else {
        return Scan::NotFound;
    };
    let mut walk = Walk::new(text, regex, limits, budget, cancelled);
    if direction == Direction::Forward {
        let mut at = text.floor_char_boundary(from.at);
        if at < from.at.min(text.len()) {
            at = walk.reader.after(at);
        }
        let mut found = None;
        let halt = walk.run(at, text.len(), |range| {
            found = Some(range);
            ControlFlow::Break(())
        });
        return match halt {
            Halt::Exhausted(next) => Scan::Exhausted {
                resume: Place { at: next, ..from },
            },
            Halt::Cancelled(_) => Scan::Cancelled,
            Halt::End | Halt::Stopped => found.map_or(Scan::NotFound, Scan::Found),
        };
    }

    let end_by = match direction {
        Direction::BackwardEnding => from.from,
        _ => usize::MAX,
    };
    // Matches have a length, so one that ends by a position starts before it.
    let mut top = from.at.min(end_by).min(text.len());
    let mut partial = from.partial;
    // Each turn looks at the matches that start in one stretch before `top`.
    while top > 0 {
        if partial.is_none() {
            if (walk.cancelled)() {
                return Scan::Cancelled;
            }
            if walk.used >= walk.budget {
                let resume = Place {
                    at: top,
                    from: from.from,
                    partial: None,
                };
                return Scan::Exhausted { resume };
            }
        }
        if walk.reader.byte(top - 1) == b'\n' {
            top -= 1;
            walk.used += 1;
            continue;
        }
        let line = walk.reader.line_start(top - 1);
        let start = stretch_start(text, line, top, limits.stretch);
        let Partial { next, mut best } = partial.take().unwrap_or_else(|| {
            let lead = start.saturating_sub(limits.reach).max(line);
            Partial {
                next: if lead == line {
                    line
                } else {
                    text.floor_char_boundary(lead)
                },
                best: None,
            }
        });
        // A resume kept past an edit may point inside a character.
        let next = text.floor_char_boundary(next);
        let halt = walk.run(next, top, |range| {
            if range.start >= start && range.end <= end_by {
                best = Some(range);
            }
            ControlFlow::Continue(())
        });
        match halt {
            Halt::Exhausted(next) => {
                let resume = Place {
                    at: top,
                    from: from.from,
                    partial: Some(Partial { next, best }),
                };
                return Scan::Exhausted { resume };
            }
            Halt::Cancelled(_) => return Scan::Cancelled,
            Halt::End | Halt::Stopped => {}
        }
        if let Some(found) = best {
            return Scan::Found(found);
        }
        top = start;
    }
    Scan::NotFound
}

/// Where the stretch of the line at `line` starts that holds the byte before `top`.
fn stretch_start(text: &Text, line: usize, top: usize, stretch: usize) -> usize {
    // Most lines are one stretch, and need no look at the rope.
    if top - line <= stretch {
        return line;
    }
    let last = text.floor_char_boundary(top - 1);
    let mut index = (last - line) / stretch;
    // A character astride the next boundary starts the next stretch.
    if text.floor_char_boundary(line + (index + 1) * stretch) <= last {
        index += 1;
    }
    text.floor_char_boundary(line + index * stretch)
}

fn count_within(
    limits: Limits,
    text: &Text,
    matcher: &Matcher,
    tally: &mut Tally,
    budget: usize,
    cancelled: impl FnMut() -> bool,
) -> Counted {
    let Some(regex) = &matcher.regex else {
        return Counted::Complete;
    };
    let mut walk = Walk::new(text, regex, limits, budget, cancelled);
    let starts = &mut tally.starts;
    let mut over = None;
    // A tally kept past an edit may point inside a character.
    let next = text.floor_char_boundary(tally.next);
    let halt = walk.run(next, text.len(), |range| {
        if starts.len() < MATCHES {
            starts.push(range.start);
            ControlFlow::Continue(())
        } else {
            over = Some(range.start);
            ControlFlow::Break(())
        }
    });
    let (counted, next) = match halt {
        Halt::End => (Counted::Complete, text.len()),
        // The next call finds that match again, and says the same.
        Halt::Stopped => (Counted::Capped, over.unwrap_or(text.len())),
        Halt::Exhausted(next) => (Counted::Exhausted, next),
        Halt::Cancelled(next) => (Counted::Cancelled, next),
    };
    tally.next = next;
    counted
}

/// Why a walk over the matches ended.
enum Halt {
    /// No more matches start before where it was to stop.
    End,
    /// It was told to stop at a match.
    Stopped,
    /// The budget ran out; the walk carries on from here.
    Exhausted(usize),
    /// It was cancelled; the walk carries on from here.
    Cancelled(usize),
}

/// A walk forward over the matches of a text, a line or piece of one at a time.
struct Walk<'a, C> {
    reader: Reader<'a>,
    regex: &'a Regex,
    limits: Limits,
    budget: usize,
    /// The bytes of text gone past.
    used: usize,
    cancelled: C,
    /// Holds a piece of a line that the rope keeps in several.
    copy: String,
}

impl<'a, C: FnMut() -> bool> Walk<'a, C> {
    fn new(text: &'a Text, regex: &'a Regex, limits: Limits, budget: usize, cancelled: C) -> Self {
        Self {
            reader: Reader::new(text),
            regex,
            limits,
            // Nothing at all would never get anywhere.
            budget: budget.max(1),
            used: 0,
            cancelled,
            copy: String::new(),
        }
    }

    /// Gives `visit` each match that starts at or after `at`, a character boundary,
    /// and before `stop`.
    fn run(
        &mut self,
        mut at: usize,
        stop: usize,
        mut visit: impl FnMut(Range<usize>) -> ControlFlow<()>,
    ) -> Halt {
        let text = self.reader.text;
        let len = text.len();
        let reach = self.limits.reach;
        while at < stop && at < len {
            if (self.cancelled)() {
                return Halt::Cancelled(at);
            }
            let left = self.budget.saturating_sub(self.used);
            if left == 0 {
                return Halt::Exhausted(at);
            }
            // Far enough past `stop` to see its last matches, and to take whole any
            // line of twice `reach`.
            let wanted = stop.saturating_add(2 * reach).min(len);
            let mut room = left.min(self.limits.piece);
            // Where the piece ends, and whether the line goes on after it.
            let (end, cut) = loop {
                let near = wanted.min(at.saturating_add(room));
                match self.reader.newline(at..near.saturating_add(1).min(len)) {
                    Some(newline) => break (newline, false),
                    None if near == len => break (len, false),
                    // Too little room is left to see a match whole.
                    None if near < wanted && room < 2 * reach => {
                        if self.used > 0 {
                            return Halt::Exhausted(at);
                        }
                        room = 2 * reach;
                    }
                    None => break (text.floor_char_boundary(near), true),
                }
            };
            // Matches that start before this are seen as far as `reach`.
            let zone = if cut {
                let zone = text.floor_char_boundary(end.saturating_sub(reach));
                if zone > at {
                    zone
                } else {
                    self.reader.after(at)
                }
            } else {
                end
            };
            let mut next = zone;
            if end > at {
                // The characters around the piece settle `^`, `$` and `\b`.
                let low = if at > 0 && self.reader.byte(at - 1) != b'\n' {
                    text.floor_char_boundary(at - 1)
                } else {
                    at
                };
                let high = if cut { self.reader.after(end) } else { end };
                let piece = self.reader.slice(low..high, &mut self.copy);
                let accept = zone.min(stop) - low;
                let mut position = at - low;
                let mut tries = 0;
                while position < accept {
                    tries += 1;
                    if tries % POLL == 0 && (self.cancelled)() {
                        return Halt::Cancelled(low + position);
                    }
                    let Some(found) = self.regex.find_at(piece, position) else {
                        break;
                    };
                    // One that runs past the piece is not known to be a match.
                    if found.start() >= accept || found.end() > end - low {
                        break;
                    }
                    if found.is_empty() {
                        let skipped = piece[found.start()..].chars().next();
                        position = found.start() + skipped.map_or(1, char::len_utf8);
                        continue;
                    }
                    if visit(low + found.start()..low + found.end()).is_break() {
                        return Halt::Stopped;
                    }
                    position = found.end();
                    next = next.max(low + position);
                }
            }
            if !cut {
                // Past the LF, if there is one.
                next = (end + 1).min(len);
            }
            // Backward, the LF after the last line is gone past already.
            self.used += next.min(stop) - at;
            at = next;
        }
        Halt::End
    }
}

/// Reads a text a chunk at a time, keeping the one last used.
struct Reader<'a> {
    text: &'a Text,
    chunk: &'a str,
    start: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a Text) -> Self {
        Self {
            text,
            chunk: "",
            start: 0,
        }
    }

    /// Makes the chunk that holds the byte at `at`, before the end, the current one.
    fn seek(&mut self, at: usize) {
        if at < self.start || at >= self.start + self.chunk.len() {
            (self.chunk, self.start) = self.text.chunk_at(at);
        }
    }

    fn byte(&mut self, at: usize) -> u8 {
        self.seek(at);
        self.chunk.as_bytes()[at - self.start]
    }

    /// The end of the character at `at`, which is before the end.
    fn after(&mut self, at: usize) -> usize {
        self.seek(at);
        let next = self.chunk[at - self.start..].chars().next();
        at + next.map_or(1, char::len_utf8)
    }

    /// The first LF in `range`.
    fn newline(&mut self, range: Range<usize>) -> Option<usize> {
        let mut at = range.start;
        while at < range.end {
            self.seek(at);
            let rest = &self.chunk.as_bytes()[at - self.start..];
            let rest = &rest[..rest.len().min(range.end - at)];
            if let Some(found) = rest.iter().position(|&byte| byte == b'\n') {
                return Some(at + found);
            }
            at += rest.len();
        }
        None
    }

    /// The start of the line that holds the byte at `at`.
    fn line_start(&mut self, at: usize) -> usize {
        self.seek(at);
        let before = &self.chunk.as_bytes()[..at - self.start];
        match before.iter().rposition(|&byte| byte == b'\n') {
            Some(newline) => self.start + newline + 1,
            // Further back, the rope's index is quicker than reading.
            None => self.text.line_range(self.text.line_of(at)).start,
        }
    }

    /// The text in `range`, whose ends are character boundaries. It is copied into
    /// `copy` only if more than one chunk holds it.
    fn slice<'b>(&mut self, range: Range<usize>, copy: &'b mut String) -> &'b str
    where
        'a: 'b,
    {
        self.seek(range.start);
        if range.end <= self.start + self.chunk.len() {
            let chunk: &'a str = self.chunk;
            return &chunk[range.start - self.start..range.end - self.start];
        }
        copy.clear();
        let mut at = range.start;
        while at < range.end {
            self.seek(at);
            let rest = &self.chunk[at - self.start..];
            // The range ends on a character boundary, so this cut falls on one.
            let rest = &rest[..rest.len().min(range.end - at)];
            copy.push_str(rest);
            at += rest.len();
        }
        copy
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Small enough that short texts have lines searched in pieces.
    const SMALL: Limits = Limits {
        reach: 16,
        piece: 64,
        stretch: 32,
    };

    const DIRECTIONS: [Direction; 3] = [
        Direction::Forward,
        Direction::Backward,
        Direction::BackwardEnding,
    ];

    fn literal(query: &str) -> Matcher {
        Matcher::new(query, Syntax::Literal, Case::Smart).unwrap()
    }

    fn pattern(query: &str) -> Matcher {
        Matcher::new(query, Syntax::Regex, Case::Smart).unwrap()
    }

    /// The end of the text to search from.
    fn edge(text: &Text, direction: Direction) -> usize {
        match direction {
            Direction::Forward => 0,
            _ => text.len(),
        }
    }

    /// Calls until the search ends, and says how many calls it took.
    fn search(
        limits: Limits,
        text: &Text,
        matcher: &Matcher,
        from: usize,
        direction: Direction,
        budget: usize,
    ) -> (Option<Range<usize>>, usize) {
        let mut place = Place::from(from);
        for calls in 1..=2 * text.len() + 2 {
            let before = place.clone();
            match scan_within(limits, text, matcher, place, direction, budget, || false) {
                Scan::Found(range) => return (Some(range), calls),
                Scan::NotFound => return (None, calls),
                Scan::Exhausted { resume } => {
                    assert_ne!(resume, before, "no progress");
                    place = resume;
                }
                Scan::Cancelled => panic!("nothing cancelled"),
            }
        }
        panic!("the search from {from} does not end");
    }

    fn find(
        content: &str,
        matcher: &Matcher,
        from: usize,
        direction: Direction,
    ) -> Option<Range<usize>> {
        let text = Text::from(content);
        search(LIMITS, &text, matcher, from, direction, usize::MAX).0
    }

    fn all(limits: Limits, text: &Text, matcher: &Matcher, budget: usize) -> (Vec<usize>, Counted) {
        let mut tally = Tally::default();
        loop {
            match count_within(limits, text, matcher, &mut tally, budget, || false) {
                Counted::Exhausted => {}
                done => return (tally.starts, done),
            }
        }
    }

    #[test]
    fn smart_case_folds_until_the_query_has_a_capital() {
        assert!(literal("abc 1é").folds_case());
        assert!(!literal("aBc").folds_case());
        assert!(!literal("é É").folds_case());
        // In a literal, a backslash does not hide a capital.
        assert!(!literal(r"\S").folds_case());
        for query in [
            r"\S\W\D\B",
            r"\pL\PL",
            r"\p{Lu}\P{Greek}x",
            r"\b{start}a",
            r"(?U)a(?R:b)",
            r"(?P<Name>a)(?<Other>b)",
            r"\x61\u0062\U00000063\x{64}",
            r"[\S&&\W]",
        ] {
            assert!(!has_capital(query, Syntax::Regex), "{query}");
        }
        for query in [
            "aB",
            r"\SA",
            r"\pLA",
            r"\p{L}A",
            r"\x41",
            r"\u00C9",
            r"\U00000041",
            r"\x{41}",
            r"(?i:A)",
            r"(?<n>A)",
            "[a-Z]",
            "[(?A]",
            "(A)",
            r"\\A",
        ] {
            assert!(has_capital(query, Syntax::Regex), "{query}");
        }
        assert!(pattern(r"\Sa").folds_case());
        assert!(!pattern(r"\sA").folds_case());
    }

    #[test]
    fn the_case_flag_overrides_the_query() {
        let exact = Matcher::new("a", Syntax::Literal, Case::Exact).unwrap();
        assert_eq!(find("A a", &exact, 0, Direction::Forward), Some(2..3));
        let ignore = Matcher::new("A", Syntax::Literal, Case::Ignore).unwrap();
        assert_eq!(find("a A", &ignore, 0, Direction::Forward), Some(0..1));
        assert_eq!(
            find("a A", &literal("A"), 0, Direction::Forward),
            Some(2..3)
        );
    }

    #[test]
    fn folding_covers_letters_beyond_ascii() {
        for (query, content) in [
            ("é", "É"),
            ("σ", "Σ"),
            ("σ", "ς"),
            // The Kelvin sign and the long s fold to ASCII letters, and are longer.
            ("k", "\u{212A}"),
            ("s", "ſ"),
        ] {
            for matcher in [literal(query), pattern(query)] {
                let found = find(content, &matcher, 0, Direction::Forward);
                assert_eq!(found, Some(0..content.len()), "{query} in {content}");
            }
        }
    }

    #[test]
    fn a_literal_is_not_read_as_a_pattern() {
        let content = r"a.c abc (x[ \d+ $^";
        for query in [".", "(x[", r"\d+", "$^"] {
            let at = content.find(query).unwrap();
            let found = find(content, &literal(query), 0, Direction::Forward);
            assert_eq!(found, Some(at..at + query.len()), "{query}");
        }
    }

    #[test]
    fn a_query_that_cannot_be_compiled_is_an_error() {
        let error = |query: &str| Matcher::new(query, Syntax::Regex, Case::Smart).unwrap_err();
        for query in [
            "(",
            "[a",
            "a{",
            "a{2,1}",
            "\\",
            "*",
            r"\p{No_such}",
            "(?=a)",
        ] {
            let error = error(query);
            assert!(
                matches!(error, PatternError::Invalid(_)),
                "{query}: {error:?}"
            );
            assert!(!error.to_string().contains('\n'), "{error}");
        }
        assert_eq!(error(r"\w{100}"), PatternError::TooLarge);
        assert_eq!(error("a{1000}{1000}"), PatternError::TooLarge);
        let deep = "(".repeat(40) + &")".repeat(40);
        assert!(matches!(error(&deep), PatternError::Invalid(_)));
        let long = "a".repeat(QUERY_BYTES + 1);
        assert_eq!(error(&long), PatternError::TooLong);
        for syntax in [Syntax::Literal, Syntax::Regex] {
            assert!(Matcher::new(&long[1..], syntax, Case::Smart).is_ok());
        }
    }

    #[test]
    fn the_longest_literals_compile_and_match() {
        for unit in ["a", "k", "s", ".", "é", "漢", "🦀", "\u{212A}", "ᾳ"] {
            let query = unit.repeat(QUERY_BYTES / unit.len());
            for case in [Case::Ignore, Case::Exact] {
                let matcher = Matcher::new(&query, Syntax::Literal, case).unwrap();
                let found = find(&query, &matcher, 0, Direction::Forward);
                assert_eq!(found, Some(0..query.len()), "{unit}");
            }
        }
        // Folded, a literal can match three times its own length, still within reach.
        let query = "k".repeat(QUERY_BYTES);
        let content = "\u{212A}".repeat(QUERY_BYTES);
        assert!(content.len() <= REACH);
        let found = find(&content, &literal(&query), 0, Direction::Forward);
        assert_eq!(found, Some(0..content.len()));
    }

    #[test]
    fn an_empty_query_matches_nothing() {
        let text = Text::from("abc");
        for matcher in [literal(""), pattern("")] {
            for direction in DIRECTIONS {
                assert_eq!(search(LIMITS, &text, &matcher, 1, direction, 1), (None, 1));
            }
            assert_eq!(all(LIMITS, &text, &matcher, 1), (vec![], Counted::Complete));
            assert_eq!(matcher.match_at(&text, 0), None);
        }
    }

    #[test]
    fn forward_takes_the_first_match_from_a_position() {
        let aa = literal("aa");
        let forward = |from| find("aaaa", &aa, from, Direction::Forward);
        assert_eq!(forward(0), Some(0..2));
        // A match that overlaps the counted ones is found from its start.
        assert_eq!(forward(1), Some(1..3));
        assert_eq!(forward(2), Some(2..4));
        assert_eq!(forward(3), None);
    }

    #[test]
    fn backward_takes_the_last_match_before_a_position_or_ending_by_it() {
        let ab = literal("ab");
        let before = |from| find("ab ab ab", &ab, from, Direction::Backward);
        let ending = |from| find("ab ab ab", &ab, from, Direction::BackwardEnding);
        assert_eq!(before(8), Some(6..8));
        assert_eq!(before(7), Some(6..8));
        assert_eq!(before(6), Some(3..5));
        assert_eq!(ending(8), Some(6..8));
        assert_eq!(ending(7), Some(3..5));
        assert_eq!(ending(5), Some(3..5));
        assert_eq!(before(0), None);
        assert_eq!(ending(1), None);
        // The matches are the ones found from the start of the line.
        let aa = literal("aa");
        assert_eq!(find("aaaaa", &aa, 4, Direction::Backward), Some(2..4));
    }

    #[test]
    fn matches_stay_within_a_line() {
        let content = "ab\ncd\n\nab";
        let forward = |query: &str| find(content, &pattern(query), 0, Direction::Forward);
        assert_eq!(forward(r"b\nc"), None);
        assert_eq!(forward(r"b\sc"), None);
        assert_eq!(forward("b[^x]c"), None);
        assert_eq!(forward("^cd$"), Some(3..5));
        let across = literal("b\nc");
        assert_eq!(find(content, &across, 0, Direction::Forward), None);
        let start = pattern("^ab");
        assert_eq!(find(content, &start, 1, Direction::Forward), Some(7..9));
        let end = pattern("ab$");
        assert_eq!(find(content, &end, 7, Direction::Backward), Some(0..2));
    }

    #[test]
    fn matches_of_no_length_are_skipped() {
        let text = Text::from("é aa\n\nb");
        for query in ["^", "$", r"\b", "x*", "|a"] {
            let matcher = pattern(query);
            for direction in DIRECTIONS {
                let found = search(LIMITS, &text, &matcher, 3, direction, 1).0;
                assert_eq!(found, None, "{query}");
            }
            assert_eq!(all(LIMITS, &text, &matcher, 1).0, Vec::<usize>::new());
        }
        assert_eq!(all(LIMITS, &text, &pattern("a*"), 1).0, [3]);
    }

    #[test]
    fn a_position_inside_a_character_or_past_the_end_is_accepted() {
        let content = "éé";
        let e = literal("é");
        let forward = |from| find(content, &e, from, Direction::Forward);
        assert_eq!(forward(1), Some(2..4));
        assert_eq!(forward(99), None);
        let before = |from| find(content, &e, from, Direction::Backward);
        assert_eq!(before(3), Some(2..4));
        assert_eq!(before(usize::MAX), Some(2..4));
        let ending = find(content, &e, 3, Direction::BackwardEnding);
        assert_eq!(ending, Some(0..2));
    }

    #[test]
    fn a_match_at_a_position_starts_there() {
        let text = Text::from("aaaaa\nab");
        let aa = literal("aa");
        // Backward from 4 would give 2..4; the match at the anchor is still there.
        assert_eq!(aa.match_at(&text, 3), Some(3..5));
        assert_eq!(aa.match_at(&text, 4), None);
        assert_eq!(literal("ab").match_at(&text, 6), Some(6..8));
        assert_eq!(literal("ab").match_at(&text, 5), None);
        assert_eq!(pattern("^a").match_at(&text, 1), None);
        assert_eq!(aa.match_at(&text, 8), None);
        assert_eq!(literal("é").match_at(&Text::from("é"), 1), None);
    }

    #[test]
    fn a_spent_budget_leaves_a_place_to_carry_on_from() {
        let content = "x\n".repeat(100) + "needle";
        let text = Text::from(content.as_str());
        let needle = literal("needle");
        let first = scan(&text, &needle, 0, Direction::Forward, 20, || false);
        assert!(matches!(first, Scan::Exhausted { .. }), "{first:?}");
        let (found, calls) = search(LIMITS, &text, &needle, 0, Direction::Forward, 20);
        assert_eq!(found, Some(200..206));
        assert!((10..=12).contains(&calls), "{calls}");
        let zz = literal("zz");
        let (found, calls) = search(LIMITS, &text, &zz, 206, Direction::Backward, 20);
        assert_eq!(found, None);
        assert!((10..=12).contains(&calls), "{calls}");
    }

    #[test]
    fn a_budget_of_nothing_still_gets_somewhere() {
        let text = Text::from("\n\né ab\n");
        for direction in DIRECTIONS {
            let from = edge(&text, direction);
            let found = search(LIMITS, &text, &literal("ab"), from, direction, 0).0;
            assert_eq!(found, Some(5..7), "{direction:?}");
        }
    }

    #[test]
    fn a_resume_kept_past_an_edit_does_no_harm() {
        let text = Text::from("x".repeat(40_000).as_str());
        let other = Text::from("é".repeat(20_000).as_str());
        let z = literal("z");
        for direction in DIRECTIONS {
            for budget in [1, 9000, 20_001] {
                let from = edge(&text, direction);
                if let Scan::Exhausted { resume } =
                    scan(&text, &z, from, direction, budget, || false)
                {
                    scan(&other, &z, resume.clone(), direction, budget, || false);
                    scan(&Text::new(), &z, resume, direction, budget, || false);
                }
            }
        }
        let mut tally = Tally::default();
        count(&text, &z, &mut tally, 9001, || false);
        count(&other, &z, &mut tally, 9001, || false);
        count(&Text::new(), &z, &mut tally, 9001, || false);
    }

    #[test]
    fn a_cancelled_search_stops() {
        let text = Text::from("a\n".repeat(1000).as_str());
        let z = literal("z");
        for direction in DIRECTIONS {
            let from = edge(&text, direction);
            let mut polls = 0;
            let outcome = scan(&text, &z, from, direction, usize::MAX, || {
                polls += 1;
                polls == 5
            });
            assert_eq!((outcome, polls), (Scan::Cancelled, 5), "{direction:?}");
        }
        // Within one line, between matches.
        let text = Text::from("a".repeat(1000).as_str());
        let mut polls = 0;
        let mut tally = Tally::default();
        let outcome = count(&text, &literal("a"), &mut tally, usize::MAX, || {
            polls += 1;
            polls == 3
        });
        assert_eq!(outcome, Counted::Cancelled);
        assert_eq!(tally.starts().len(), 2 * POLL - 1);
        let outcome = count(&text, &literal("a"), &mut tally, usize::MAX, || false);
        assert_eq!(outcome, Counted::Complete);
        assert_eq!(tally.starts(), (0..1000).collect::<Vec<_>>());
    }

    #[test]
    fn counting_stops_at_the_cap() {
        let a = literal("a");
        for (matches, outcome) in [(MATCHES, Counted::Complete), (MATCHES + 1, Counted::Capped)] {
            let text = Text::from("a\n".repeat(matches).as_str());
            let mut tally = Tally::default();
            // Asking again says the same.
            for _ in 0..2 {
                let counted = loop {
                    match count(&text, &a, &mut tally, 4096, || false) {
                        Counted::Exhausted => {}
                        done => break done,
                    }
                };
                assert_eq!(counted, outcome);
                assert_eq!(tally.starts().len(), MATCHES);
                assert_eq!(tally.starts().last(), Some(&(2 * MATCHES - 2)));
            }
        }
    }

    #[test]
    fn a_literal_is_found_across_every_seam_of_a_long_line() {
        let needle = literal("needle");
        // Around the ends of pieces and stretches, at the sizes really used.
        for seam in [
            LIMITS.stretch,
            4 * LIMITS.stretch,
            64 * 1024 - REACH,
            64 * 1024,
            LIMITS.piece - REACH,
            LIMITS.piece,
        ] {
            for at in [seam - 7, seam - 6, seam - 3, seam - 1, seam, seam + 1] {
                let content = "-".repeat(at) + "needle" + &"-".repeat(40_000);
                let text = Text::from(content.as_str());
                for budget in [64 * 1024, usize::MAX] {
                    for direction in DIRECTIONS {
                        let from = edge(&text, direction);
                        let found = search(LIMITS, &text, &needle, from, direction, budget).0;
                        assert_eq!(found, Some(at..at + 6), "{at} {direction:?} {budget}");
                    }
                    assert_eq!(all(LIMITS, &text, &needle, budget).0, [at]);
                }
            }
        }
    }

    #[test]
    fn a_match_astride_the_start_of_a_stretch_is_kept_whole() {
        // Runs at every place across the stretches, with gaps shorter than the reach.
        let content: String = (0..40)
            .map(|gap| "-".repeat(1 + gap % 11) + "xxxxx")
            .collect();
        let text = Text::from(content.as_str());
        for matcher in [pattern("x+"), literal("xx")] {
            let regex = matcher.regex.as_ref().unwrap();
            for from in 0..=content.len() {
                for direction in DIRECTIONS {
                    let found = search(SMALL, &text, &matcher, from, direction, 9).0;
                    let expected = model(&content, regex, from, direction);
                    assert_eq!(found, expected, "{direction:?} from {from}");
                }
            }
        }
    }

    #[test]
    fn the_end_of_a_piece_is_not_the_end_of_the_line() {
        let content = format!("a{}!", "x".repeat(200));
        let text = Text::from(content.as_str());
        // Each would match a piece of the line, if the line stopped where it does.
        for query in ["ax*$", r"ax*\b"] {
            for budget in [1, 40, 64, 4096] {
                let found = search(SMALL, &text, &pattern(query), 0, Direction::Forward, budget);
                assert_eq!(found.0, None, "{query}, budget {budget}");
            }
        }
    }

    #[test]
    fn a_line_of_twice_the_reach_is_never_cut() {
        let content = format!("a{}b", "-".repeat(2 * REACH - 2));
        let text = Text::from(content.as_str());
        let long = pattern("a.*b");
        let whole = Some(0..content.len());
        assert_eq!(long.match_at(&text, 0), whole);
        for budget in [1, usize::MAX] {
            let forward = search(LIMITS, &text, &long, 0, Direction::Forward, budget);
            assert_eq!(forward.0, whole);
            let before = search(LIMITS, &text, &long, 1, Direction::Backward, budget);
            assert_eq!(before.0, whole);
            let from = content.len();
            let ending = search(
                LIMITS,
                &text,
                &long,
                from,
                Direction::BackwardEnding,
                budget,
            );
            assert_eq!(ending.0, whole);
        }
    }

    #[test]
    fn a_match_longer_than_the_reach_can_be_missed_in_a_long_line() {
        let content = format!("a{}b", "-".repeat(100));
        let text = Text::from(content.as_str());
        let long = pattern("a.*b");
        let whole = search(LIMITS, &text, &long, 0, Direction::Forward, 4096);
        assert_eq!(whole.0, Some(0..102));
        for direction in DIRECTIONS {
            let from = edge(&text, direction);
            let found = search(SMALL, &text, &long, from, direction, 4096).0;
            assert_eq!(found, None, "{direction:?}");
        }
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

    /// A string, and the same text put together by many inserts, which leaves the
    /// rope's chunks meeting in other places than loading it would.
    fn random_text(rng: &mut Rng, len: usize, line_ends: usize) -> (String, Text) {
        const PIECES: [&str; 14] = [
            "a", "a", "b", "b", "ab", "A", "B", " ", "_", "é", "É", "k", "\u{212A}", "漢🦀",
        ];
        let mut model = String::new();
        let mut text = Text::new();
        while model.len() < len {
            let piece = if rng.below(line_ends) == 0 {
                "\n"
            } else {
                PIECES[rng.below(PIECES.len())]
            };
            let mut at = rng.below(model.len() + 1);
            while !model.is_char_boundary(at) {
                at -= 1;
            }
            model.insert_str(at, piece);
            text.replace(at..at, piece);
        }
        assert!(text.chunks().count() > 3);
        (model, text)
    }

    /// The matches of a line from `at` on, found in a plain string.
    fn in_line(regex: &Regex, line: &str, mut at: usize) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        while let Some(next) = regex.find_at(line, at) {
            if !next.is_empty() {
                found.push(next.range());
                at = next.end();
            } else if let Some(c) = line[next.start()..].chars().next() {
                at = next.start() + c.len_utf8();
            } else {
                break;
            }
        }
        found
    }

    /// The matches of every line.
    fn in_text(regex: &Regex, content: &str) -> Vec<Range<usize>> {
        let mut start = 0;
        let mut found = Vec::new();
        for line in content.split('\n') {
            let matches = in_line(regex, line, 0).into_iter();
            found.extend(matches.map(|range| start + range.start..start + range.end));
            start += line.len() + 1;
        }
        found
    }

    /// What a search should find, from the lines of the whole string.
    fn model(
        content: &str,
        regex: &Regex,
        from: usize,
        direction: Direction,
    ) -> Option<Range<usize>> {
        match direction {
            Direction::Backward => in_text(regex, content)
                .into_iter()
                .rfind(|found| found.start < from),
            Direction::BackwardEnding => in_text(regex, content)
                .into_iter()
                .rfind(|found| found.end <= from),
            Direction::Forward => {
                let mut start = 0;
                for line in content.split('\n') {
                    if from <= start + line.len() {
                        let mut at = from.saturating_sub(start);
                        while !line.is_char_boundary(at) {
                            at += 1;
                        }
                        if let Some(found) = in_line(regex, line, at).first() {
                            return Some(start + found.start..start + found.end);
                        }
                    }
                    start += line.len() + 1;
                }
                None
            }
        }
    }

    fn check_against_the_model(limits: Limits, line_ends: usize, queries: &[(&str, Syntax)]) {
        for seed in 0..4 {
            let mut rng = Rng::new(seed);
            let (content, text) = random_text(&mut rng, 3000, line_ends);
            for &(query, syntax) in queries {
                let matcher = Matcher::new(query, syntax, Case::Smart).unwrap();
                let regex = matcher.regex.as_ref().unwrap();
                let context = format!("seed {seed}, {query:?}");

                let expected = in_text(regex, &content);
                let expected = expected.iter().map(|range| range.start).collect();
                let budget = 1 + rng.below(80);
                let counted = all(limits, &text, &matcher, budget);
                assert_eq!(
                    counted,
                    (expected, Counted::Complete),
                    "{context}, budget {budget}"
                );

                for turn in 0..24 {
                    let from = match turn {
                        0 => 0,
                        1 => content.len(),
                        _ => rng.below(content.len() + 2),
                    };
                    // Mostly tiny, and sometimes more than a line.
                    let budget = if turn % 7 == 0 { 500 } else { rng.below(40) };
                    for direction in DIRECTIONS {
                        let found = search(limits, &text, &matcher, from, direction, budget).0;
                        assert_eq!(
                            found,
                            model(&content, regex, from, direction),
                            "{context}, {direction:?} from {from}, budget {budget}"
                        );
                    }
                    let there = model(&content, regex, from, Direction::Forward)
                        .filter(|range| range.start == from && content.is_char_boundary(from));
                    let found = matcher.match_at(&text, from);
                    assert_eq!(found, there, "{context}, at {from}");
                }
            }
        }
    }

    #[test]
    fn searches_of_short_lines_match_a_model_of_a_string() {
        use Syntax::{Literal, Regex};
        let queries = [
            ("a", Literal),
            ("aa", Literal),
            ("aB", Literal),
            ("é", Literal),
            ("k", Literal),
            ("b a", Literal),
            ("a+", Regex),
            ("a|ab", Regex),
            (r"\bab", Regex),
            (r"ab\b", Regex),
            ("^a", Regex),
            ("b$", Regex),
            (r"\w+", Regex),
            ("b*", Regex),
            ("a.b", Regex),
            ("(?:ab)+|é.", Regex),
            ("a.*b", Regex),
        ];
        check_against_the_model(LIMITS, 25, &queries);
    }

    #[test]
    fn searches_of_lines_in_pieces_match_a_model_of_a_string() {
        use Syntax::{Literal, Regex};
        // None is longer than the reach or overlaps itself, so pieces miss nothing.
        let queries = [
            ("ab", Literal),
            ("é", Literal),
            ("a b", Literal),
            ("ak", Literal),
            (r"\bab\b", Regex),
            (r"\Bab", Regex),
            ("^ab", Regex),
            ("ab$", Regex),
            ("^a|b$", Regex),
            ("ab|é_", Regex),
            ("a[ _]{0,3}b", Regex),
        ];
        // Lines of some hundreds of bytes, and one of thousands.
        for line_ends in [150, usize::MAX] {
            check_against_the_model(SMALL, line_ends, &queries);
        }
    }

    #[test]
    fn walking_back_along_one_long_line_is_not_quadratic() {
        const LEN: usize = 4 << 20;
        let content = format!("{}ab", "-".repeat(62)).repeat(LEN / 64);
        let text = Text::from(content.as_str());
        let ab = literal("ab");
        let start = Instant::now();
        let mut from = text.len();
        for step in 1..=2000 {
            // The match is near, so one call finds it, however long the line is.
            let direction = Direction::BackwardEnding;
            let outcome = scan(&text, &ab, from, direction, 64 * 1024, || false);
            let at = LEN - 64 * step + 62;
            assert_eq!(outcome, Scan::Found(at..at + 2), "step {step}");
            from = at;
        }
        // The whole line, once: as many calls as it holds budgets, and some more for
        // the bytes read again where stretches start.
        let zz = literal("zz");
        let (found, calls) = search(LIMITS, &text, &zz, LEN, Direction::Backward, 64 * 1024);
        assert_eq!(found, None);
        assert!((64..=96).contains(&calls), "{calls}");
        let took = start.elapsed();
        assert!(took < Duration::from_secs(20), "{took:?}");
    }
}
