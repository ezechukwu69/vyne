//! Incremental search: what a session's search has come to, and the work it hands
//! out.
//!
//! Nothing here searches on the thread that holds the editor. Compiling some
//! patterns takes a second and searching with others longer (`scan.rs`), so the
//! editor describes each piece of work as a [`SearchJob`], which another thread
//! runs, and takes its [`SearchReport`] as an event. See `docs/features/search.md`.

use std::collections::VecDeque;
use std::ops::Range;

use crate::buffer::{Snapshot, Version, ViewId};
use crate::editor::{BufferId, RequestId, SessionId};
use crate::scan::{self, Case, Counted, Direction, Matcher, Scan, Syntax, Tally, has_capital};
use crate::text::Text;

/// The keymap whose keys apply during a search, before the global ones.
pub const SEARCH_KEYS: &str = "isearch";
/// The face of the match the search is at.
pub const SEARCH_FACE: &str = "isearch";
/// The face of the other matches near it.
pub const MATCH_FACE: &str = "lazy-highlight";
/// The most search strings a session keeps.
pub const SEARCHES: usize = 100;
/// The most matches marked around the one the search is at.
pub const MARKED: usize = 1000;

/// The most steps of a search that can be taken back.
const STEPS: usize = 1000;
/// How much text each call of the scanner reads before cancellation is looked at.
const BUDGET: usize = 64 * 1024;
/// The most text read to mark the matches around one.
const MARKING: usize = 256 * 1024;

/// What to search for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Query {
    pub text: String,
    pub regex: bool,
    pub case: Case,
}

impl Query {
    fn syntax(&self) -> Syntax {
        if self.regex {
            Syntax::Regex
        } else {
            Syntax::Literal
        }
    }

    fn matcher(&self) -> Result<Matcher, String> {
        Matcher::new(&self.text, self.syntax(), self.case).map_err(|error| error.to_string())
    }

    /// Whether letters match their other case.
    pub fn folds(&self) -> bool {
        match self.case {
            Case::Smart => !has_capital(&self.text, self.syntax()),
            Case::Ignore => true,
            Case::Exact => false,
        }
    }
}

/// The first stretch of the text at or after `from` that holds `pattern`, as it is
/// written, or a regular expression that matches it. Capitals count. Searching takes
/// as long as the text and the pattern need: it is for threads that may wait.
pub fn find_in(
    text: &Text,
    pattern: &str,
    from: usize,
    regex: bool,
    forward: bool,
) -> Result<Option<Range<usize>>, String> {
    let query = Query {
        text: pattern.to_owned(),
        regex,
        case: Case::Exact,
    };
    let matcher = query.matcher()?;
    let mut place = text.floor_char_boundary(from).into();
    let direction = match forward {
        true => Direction::Forward,
        false => Direction::Backward,
    };
    loop {
        let step = scan::scan(text, &matcher, place, direction, BUDGET, &mut || false);
        match step {
            Scan::Found(found) => return Ok(Some(found)),
            Scan::NotFound | Scan::Cancelled => return Ok(None),
            Scan::Exhausted { resume } => place = resume,
        }
    }
}

/// A search command, as the editor is asked to carry it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SearchOp {
    /// Begin a search that way, or go on to the next match.
    Go {
        forward: bool,
        regex: bool,
    },
    Delete,
    Exit,
    ToggleRegex,
    ToggleCase,
    /// Take an earlier search string, or with `false` a later one.
    Recall(bool),
}

/// Where a search starts looking from, said so that it can be found again in a text
/// that has changed since.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum From {
    /// Where the cursor was when the search began.
    Origin,
    /// An end of the match the search is at, or the origin if it is at none.
    Start,
    End,
    /// An end of the text.
    First,
    Last,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub from: From,
    pub direction: Direction,
    /// Whether the match where it looks from is taken if there still is one.
    pub keep: bool,
}

/// How far a search has come: what a step back returns to.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub query: Query,
    pub forward: bool,
    pub wrapped: bool,
    /// Whether nothing more was found the last time it looked.
    pub failing: bool,
    /// Why the query cannot be searched for, if it cannot.
    pub error: Option<String>,
    /// The match it is at.
    pub current: Option<Range<usize>>,
}

impl State {
    pub fn successful(&self) -> bool {
        !self.failing && self.error.is_none()
    }
}

/// Work under way that the search's input waits for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pending {
    pub request: RequestId,
    pub version: Version,
    pub look: Look,
}

#[derive(Clone, Debug)]
pub(crate) struct Count {
    pub version: Version,
    pub query: Query,
    pub starts: Vec<usize>,
    pub capped: bool,
}

/// A session's search.
#[derive(Debug)]
pub(crate) struct Search {
    pub buffer: BufferId,
    /// A view holding the selection the search began with.
    pub origin: ViewId,
    /// A view whose cursor marks the line the window showed first then.
    pub top: ViewId,
    /// How far into that line it started.
    pub offset: u16,
    /// A view holding the match the search is at, so that edits move it.
    pub point: ViewId,
    /// Everything but `state.current`, which is read from `point`.
    pub state: State,
    /// The states before this one, each with the version its match is in.
    pub steps: VecDeque<(State, Version)>,
    pub pending: Option<Pending>,
    /// The jobs marking and counting, whose results nothing waits for.
    pub marking: Option<RequestId>,
    pub counting: Option<(RequestId, Version, Query)>,
    /// The matches near the one it is at, in this version of the text.
    pub marked: Vec<Range<usize>>,
    pub marked_in: Option<Version>,
    pub count: Option<Count>,
    /// The version of the text last asked about.
    pub seen: Version,
    /// Which earlier search string is being looked through.
    pub recalled: Option<usize>,
}

impl Search {
    /// Keeps the state to come back to, taken with `current` as it is now.
    pub fn keep(&mut self, current: Option<Range<usize>>, version: Version) {
        if self.steps.len() == STEPS {
            self.steps.pop_front();
        }
        let state = State {
            current,
            ..self.state.clone()
        };
        self.steps.push_back((state, version));
    }

    /// Forgets what was marked and counted, which was for another query or text.
    pub fn forget_matches(&mut self) {
        self.marked.clear();
        self.marked_in = None;
        self.count = None;
    }
}

/// What a client is shown of a search.
#[derive(Debug)]
pub struct SearchStatus<'a> {
    pub query: &'a str,
    pub forward: bool,
    pub regex: bool,
    /// Whether letters match their other case.
    pub folds: bool,
    /// Whether it has gone past an end of the text and started over.
    pub wrapped: bool,
    pub failing: bool,
    /// Whether it is still looking.
    pub pending: bool,
    pub error: Option<&'a str>,
    /// The match it is at.
    pub current: Option<Range<usize>>,
    /// The matches near that one, in order, which may include it.
    pub marked: &'a [Range<usize>],
    /// The number, from one, of the match it is at among all of them.
    pub number: Option<usize>,
    /// How many matches there are, once they have been counted.
    pub total: Option<usize>,
    /// Whether there are more than `total`.
    pub more: bool,
}

/// Where to look for the match a search moves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Find {
    pub from: usize,
    pub direction: Direction,
    /// A place whose match, if it still has one, is taken before looking further.
    pub keep: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) enum Work {
    /// Find a match, and mark those around it.
    Find(Find),
    /// Mark the matches around a position.
    Mark(usize),
    Count,
}

/// Work on a search, for a thread that may take its time over it.
#[derive(Clone, Debug)]
pub struct SearchJob {
    pub session: SessionId,
    pub request: RequestId,
    pub(crate) snapshot: Snapshot,
    pub(crate) query: Query,
    pub(crate) work: Work,
    /// How many lines on each side of the match to mark.
    pub(crate) around: usize,
}

/// What a [`SearchJob`] came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchReport {
    /// The match found, if there is one, and the matches near it or near where the
    /// search began.
    Found {
        found: Option<Range<usize>>,
        marked: Vec<Range<usize>>,
    },
    Marked(Vec<Range<usize>>),
    /// Where the matches start, up to [`crate::MATCHES`] of them.
    Counted {
        starts: Vec<usize>,
        capped: bool,
    },
    /// The query cannot be searched for, in words for the user.
    Invalid(String),
}

impl SearchJob {
    /// Whether this counts the matches, which nothing waits for and which can take as
    /// long as reading the whole text: other jobs should not be left behind it.
    pub fn is_count(&self) -> bool {
        matches!(self.work, Work::Count)
    }

    /// Does the work, or gives up and returns `None` once `cancelled` says so, which
    /// it is asked between pieces of text.
    pub fn run(&self, mut cancelled: impl FnMut() -> bool) -> Option<SearchReport> {
        if cancelled() {
            return None;
        }
        let matcher = match self.query.matcher() {
            Ok(matcher) => matcher,
            Err(error) => return Some(SearchReport::Invalid(error)),
        };
        let text = &self.snapshot.text;
        match self.work {
            Work::Find(find) => {
                let kept = find.keep.and_then(|at| matcher.match_at(text, at));
                let found = match kept {
                    Some(found) => Some(found),
                    None => {
                        let mut place = find.from.into();
                        loop {
                            let step = scan::scan(
                                text,
                                &matcher,
                                place,
                                find.direction,
                                BUDGET,
                                &mut cancelled,
                            );
                            match step {
                                Scan::Found(found) => break Some(found),
                                Scan::NotFound => break None,
                                Scan::Exhausted { resume } => place = resume,
                                Scan::Cancelled => return None,
                            }
                        }
                    }
                };
                let at = found.as_ref().map_or(find.from, |found| found.start);
                let marked = self.mark(&matcher, at, &mut cancelled)?;
                Some(SearchReport::Found { found, marked })
            }
            Work::Mark(at) => {
                let marked = self.mark(&matcher, at, &mut cancelled)?;
                Some(SearchReport::Marked(marked))
            }
            Work::Count => {
                let mut tally = Tally::default();
                loop {
                    let capped =
                        match scan::count(text, &matcher, &mut tally, BUDGET, &mut cancelled) {
                            Counted::Complete => false,
                            Counted::Capped => true,
                            Counted::Exhausted => continue,
                            Counted::Cancelled => return None,
                        };
                    return Some(SearchReport::Counted {
                        starts: tally.starts().to_vec(),
                        capped,
                    });
                }
            }
        }
    }

    /// The matches on the lines around a position.
    fn mark(
        &self,
        matcher: &Matcher,
        at: usize,
        cancelled: &mut impl FnMut() -> bool,
    ) -> Option<Vec<Range<usize>>> {
        let text = &self.snapshot.text;
        let line = text.line_of(at.min(text.len()));
        let first = line.saturating_sub(self.around);
        let last = line.saturating_add(self.around).min(text.line_count() - 1);
        let end = text.line_range(last).end;
        // Of very long lines, the part around the position.
        let start = text.line_range(first).start;
        let start = text.floor_char_boundary(start.max(at.saturating_sub(MARKING / 2)));
        let mut marked = Vec::new();
        let mut from = start;
        while marked.len() < MARKED && from < end && from - start < MARKING {
            let step = scan::scan(
                text,
                matcher,
                from,
                Direction::Forward,
                MARKING,
                &mut *cancelled,
            );
            match step {
                Scan::Found(found) if found.start < end => {
                    from = found.end;
                    marked.push(found);
                }
                Scan::Found(_) | Scan::NotFound => break,
                // So much text with no match: the rest is left unmarked.
                Scan::Exhausted { .. } => break,
                Scan::Cancelled => return None,
            }
        }
        Some(marked)
    }
}
