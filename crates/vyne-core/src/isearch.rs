//! What the editor does for incremental search: the search commands, and taking in
//! what the work they hand out comes to. See `docs/features/search.md`.

use std::collections::VecDeque;
use std::ops::Range;

use crate::buffer::{Version, ViewId};
use crate::editor::{BufferId, Editor, Effect, RequestId, SessionId};
use crate::scan::{Case, Direction, QUERY_BYTES};
use crate::search::{
    Count, From, Look, Pending, Query, SEARCHES, Search, SearchJob, SearchOp, SearchReport,
    SearchStatus, State, Work,
};
use crate::selection::{Selection, SelectionRange};

/// A prompt that counts what its input, read as a regular expression, matches in
/// the buffer it was asked from.
#[derive(Debug)]
pub(crate) struct MatchCount {
    buffer: BufferId,
    /// Where the cursor was, which says which match a search would go to.
    from: usize,
    forward: bool,
    /// The versions of the input and of the text last asked about.
    asked: Option<(Version, Version)>,
    /// The question under way.
    pending: Option<RequestId>,
    /// Which match a search would go to, and how many there are.
    pub(crate) found: (Option<usize>, usize),
}

impl Editor {
    /// Has a session's prompt count the matches of its input in a buffer.
    pub(crate) fn count_prompt_matches(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        forward: bool,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let at = (state.window.buffer == buffer)
            .then(|| open.buffer.selection(state.window.view))
            .flatten();
        let from = at.map_or(0, |selection| selection.primary().head);
        if let Some(prompt) = &mut state.prompt {
            prompt.counting = Some(MatchCount {
                buffer,
                from,
                forward,
                asked: None,
                pending: None,
                found: (None, 0),
            });
        }
    }

    /// Counts again for each prompt whose input or buffer has changed. The numbers
    /// of before stay until the new ones come.
    pub(crate) fn count_matches(&mut self, effects: &mut Vec<Effect>) {
        for (&session, state) in &mut self.sessions {
            let Some(prompt) = &mut state.prompt else {
                continue;
            };
            let typed = prompt.open.buffer.version();
            let text = prompt.input();
            let Some(count) = &mut prompt.counting else {
                continue;
            };
            let Some(open) = self.buffers.get(&count.buffer) else {
                continue;
            };
            let versions = (typed, open.buffer.version());
            if count.asked == Some(versions) {
                continue;
            }
            count.asked = Some(versions);
            cancel(count.pending.take(), effects);
            if text.is_empty() {
                count.found = (None, 0);
                continue;
            }
            self.next_request += 1;
            let request = RequestId(self.next_request);
            count.pending = Some(request);
            effects.push(Effect::Search(Box::new(SearchJob {
                session,
                request,
                snapshot: open.buffer.snapshot(),
                // Capitals count, as they do for the search that follows.
                query: Query {
                    text,
                    regex: true,
                    case: Case::Exact,
                },
                work: Work::Count,
                around: 0,
            })));
        }
    }

    /// Takes in a prompt's count, if that is what a job was for.
    fn counted(&mut self, session: SessionId, request: RequestId, report: &SearchReport) -> bool {
        let state = self.sessions.get_mut(&session);
        let prompt = state.and_then(|state| state.prompt.as_mut());
        let count = prompt.and_then(|prompt| prompt.counting.as_mut());
        let Some(count) = count.filter(|count| count.pending == Some(request)) else {
            return false;
        };
        count.pending = None;
        count.found = match report {
            SearchReport::Counted { starts, capped } => {
                let total = starts.len();
                let at = if count.forward {
                    let after = starts.partition_point(|&start| start <= count.from);
                    // Round to the first, unless there may be more than were kept.
                    (after < total)
                        .then_some(after)
                        .or((!capped && total > 0).then_some(0))
                } else {
                    let before = starts.partition_point(|&start| start < count.from);
                    before.checked_sub(1).or(total.checked_sub(1))
                };
                (at, total)
            }
            // Half of a pattern is often not one yet, which needs no saying.
            _ => (None, 0),
        };
        true
    }

    /// What a session's search has come to, if it is searching.
    pub fn search(&self, session: SessionId) -> Option<SearchStatus<'_>> {
        let search = self.sessions.get(&session)?.search.as_deref()?;
        let buffer = &self.buffers.get(&search.buffer)?.buffer;
        let current = search.state.current.as_ref();
        let current = current.and_then(|_| held(buffer.selection(search.point)));
        // What was marked and counted is where it says only in the text it saw.
        let marked = match search.marked_in {
            Some(version) if version == buffer.version() => &search.marked[..],
            _ => &[],
        };
        let count = search
            .count
            .as_ref()
            .filter(|count| count.version == buffer.version() && count.query == search.state.query);
        let number = count.zip(current.as_ref()).and_then(|(count, current)| {
            let at = count.starts.binary_search(&current.start).ok()?;
            Some(at + 1)
        });
        let state = &search.state;
        Some(SearchStatus {
            query: &state.query.text,
            forward: state.forward,
            regex: state.query.regex,
            folds: state.query.folds(),
            wrapped: state.wrapped,
            failing: state.failing,
            pending: search.pending.is_some(),
            error: state.error.as_deref(),
            current,
            marked,
            number,
            total: count.map(|count| count.starts.len()),
            more: count.is_some_and(|count| count.capped),
        })
    }

    /// Carries out a search command.
    pub(crate) fn search_command(
        &mut self,
        session: SessionId,
        op: SearchOp,
        effects: &mut Vec<Effect>,
    ) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        if state.search.is_none() {
            let SearchOp::Go { forward, regex } = op else {
                let text = "No search is under way".to_owned();
                effects.push(Effect::Message { session, text });
                return;
            };
            self.begin_search(session, forward, regex);
            return;
        }
        match op {
            SearchOp::Go { forward, .. } => self.search_on(session, forward, effects),
            SearchOp::Delete => self.search_back(session, effects),
            SearchOp::Exit => self.finish_search(session, effects),
            SearchOp::ToggleRegex => self.search_with(session, effects, |query| {
                query.regex = !query.regex;
            }),
            SearchOp::ToggleCase => self.search_with(session, effects, |query| {
                query.case = if query.folds() {
                    Case::Exact
                } else {
                    Case::Ignore
                };
            }),
            SearchOp::Recall(earlier) => self.recall_search(session, earlier, effects),
        }
    }

    fn begin_search(&mut self, session: SessionId, forward: bool, regex: bool) {
        let [origin, top, point] = [1, 2, 3].map(|n| ViewId(self.next_view + n));
        self.next_view += 3;
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        let offset = window.offsets.get(&window.buffer).copied().unwrap_or(0);
        let open = self.buffers.get_mut(&window.buffer);
        let buffer = &mut open.expect("a window shows an open buffer").buffer;
        let attached = "a window's views are attached to its buffer";
        let selection = buffer.selection(window.view).expect(attached).clone();
        let first = buffer.selection(window.anchor).expect(attached).clone();
        let head = selection.primary().head;
        let version = buffer.version();
        for (view, selection) in [
            (origin, selection),
            (top, first),
            (point, Selection::cursor(head)),
        ] {
            buffer.attach_view(view);
            buffer
                .set_selection(view, version, selection)
                .expect("a selection of the current text");
        }
        window.goal = None;
        state.typing = None;
        state.last = None;
        state.search = Some(Box::new(Search {
            buffer: window.buffer,
            origin,
            top,
            offset,
            point,
            state: State {
                query: Query {
                    text: String::new(),
                    regex,
                    case: Case::Smart,
                },
                forward,
                wrapped: false,
                failing: false,
                error: None,
                current: None,
            },
            steps: VecDeque::new(),
            pending: None,
            marking: None,
            counting: None,
            marked: Vec::new(),
            marked_in: None,
            count: None,
            seen: version,
            recalled: None,
        }));
        // Only the primary cursor searches.
        self.move_to_match(session);
    }

    /// The match the search is at, where it is now.
    fn current_match(&self, session: SessionId) -> Option<Range<usize>> {
        let search = self.sessions.get(&session)?.search.as_deref()?;
        search.state.current.as_ref()?;
        held(
            self.buffers
                .get(&search.buffer)?
                .buffer
                .selection(search.point),
        )
    }

    /// Keeps the state of the search to step back to.
    fn keep_step(&mut self, session: SessionId) {
        let current = self.current_match(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        if let Some(search) = &mut state.search {
            let version = self.buffers[&search.buffer].buffer.version();
            search.keep(current, version);
        }
    }

    fn searching(&mut self, session: SessionId) -> Option<&mut Search> {
        self.sessions.get_mut(&session)?.search.as_deref_mut()
    }

    /// Adds typed text to the search string.
    pub(crate) fn search_for(&mut self, session: SessionId, text: &str, effects: &mut Vec<Effect>) {
        // Matches lie within a line.
        let text = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
        let Some(search) = self.searching(session) else {
            return;
        };
        if search.state.query.text.len() + text.len() > QUERY_BYTES {
            let text = format!("A search string is at most {QUERY_BYTES} bytes");
            effects.push(Effect::Message { session, text });
            return;
        }
        self.search_with(session, effects, |query| query.text.push_str(&text));
    }

    /// Changes what is searched for, and looks again from where the search is.
    fn search_with(
        &mut self,
        session: SessionId,
        effects: &mut Vec<Effect>,
        change: impl FnOnce(&mut Query),
    ) {
        self.keep_step(session);
        let at_match = self.current_match(session).is_some();
        let Some(search) = self.searching(session) else {
            return;
        };
        change(&mut search.state.query);
        search.recalled = None;
        search.state.error = None;
        search.state.failing = false;
        search.forget_matches();
        if search.state.query.text.is_empty() {
            return;
        }
        let forward = search.state.forward;
        let (from, direction) = match (at_match, search.state.wrapped, forward) {
            // The match at hand stays while it still matches.
            (true, _, true) => (From::Start, Direction::Forward),
            (true, _, false) => (From::Start, Direction::Backward),
            (false, false, true) => (From::Origin, Direction::Forward),
            (false, false, false) => (From::Origin, Direction::BackwardEnding),
            (false, true, true) => (From::First, Direction::Forward),
            (false, true, false) => (From::Last, Direction::Backward),
        };
        let keep = at_match && !forward;
        self.look(
            session,
            Look {
                from,
                direction,
                keep,
            },
            effects,
        );
    }

    /// Goes on to the next match that way, wrapping around if the last look found
    /// none.
    fn search_on(&mut self, session: SessionId, forward: bool, effects: &mut Vec<Effect>) {
        let current = self.current_match(session);
        let earlier = self
            .sessions
            .get(&session)
            .and_then(|state| state.searches.last().cloned());
        let Some(search) = self.searching(session) else {
            return;
        };
        if search.state.query.text.is_empty() {
            search.state.forward = forward;
            if let Some(earlier) = earlier {
                self.search_with(session, effects, |query| query.text = earlier);
            }
            return;
        }
        // A query that cannot be searched for has nowhere to go on to.
        if search.state.error.is_some() {
            return;
        }
        let turned = search.state.forward != forward;
        let failing = search.state.failing;
        self.keep_step(session);
        let Some(search) = self.searching(session) else {
            return;
        };
        search.state.forward = forward;
        search.state.failing = false;
        let direction = if forward {
            Direction::Forward
        } else {
            Direction::Backward
        };
        let from = match (turned, failing, current) {
            // Turning round at a match only takes the cursor to its other end.
            (true, false, Some(_)) => {
                self.move_to_match(session);
                return;
            }
            (true, _, Some(_)) => From::Start,
            (true, _, None) => From::Origin,
            (false, true, _) => {
                search.state.wrapped = true;
                if forward { From::First } else { From::Last }
            }
            (false, false, Some(_)) => {
                if forward {
                    From::End
                } else {
                    From::Start
                }
            }
            (false, false, None) => From::Origin,
        };
        let keep = false;
        self.look(
            session,
            Look {
                from,
                direction,
                keep,
            },
            effects,
        );
    }

    /// Returns to the state before the latest change to the search.
    fn search_back(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(search) = self.searching(session) else {
            return;
        };
        let Some((state, version)) = search.steps.pop_back() else {
            return;
        };
        self.restore_step(session, state, version, effects);
    }

    fn restore_step(
        &mut self,
        session: SessionId,
        state: State,
        version: Version,
        effects: &mut Vec<Effect>,
    ) {
        let Some(search) = self
            .sessions
            .get_mut(&session)
            .and_then(|s| s.search.as_mut())
        else {
            return;
        };
        let buffer = &mut self
            .buffers
            .get_mut(&search.buffer)
            .expect("a search's buffer is open")
            .buffer;
        if search.state.query != state.query {
            search.forget_matches();
        }
        let stale = version != buffer.version();
        // The match is moved past what has changed since. One too old for that is
        // looked for again where the search is.
        if let Some(found) = &state.current {
            let found = single(SelectionRange::new(found.start, found.end));
            let moved = buffer.set_selection(search.point, version, found);
            debug_assert!(stale || moved.is_ok());
        }
        search.state = state;
        search.recalled = None;
        let query = !search.state.query.text.is_empty() && search.state.error.is_none();
        let again = stale && query && search.state.current.is_some();
        self.move_to_match(session);
        if again {
            // Whether it still matches there has to be looked at.
            let direction = if self.searching(session).is_some_and(|s| s.state.forward) {
                Direction::Forward
            } else {
                Direction::Backward
            };
            let look = Look {
                from: From::Start,
                direction,
                keep: true,
            };
            self.look(session, look, effects);
        } else if query {
            self.mark_and_count(session, effects);
        }
    }

    /// Takes an earlier search string, or a later one.
    fn recall_search(&mut self, session: SessionId, earlier: bool, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let Some(search) = &state.search else {
            return;
        };
        // The latest is the first back.
        let count = state.searches.len();
        let at = match (search.recalled, earlier) {
            (None, true) => count.checked_sub(1),
            (None, false) => None,
            (Some(at), true) => Some(at.saturating_sub(1)),
            (Some(at), false) => (at + 1 < count).then_some(at + 1),
        };
        let Some(text) = at.and_then(|at| state.searches.get(at).cloned()) else {
            return;
        };
        self.keep_step(session);
        let Some(search) = self.searching(session) else {
            return;
        };
        search.state = State {
            query: Query {
                text,
                ..search.state.query.clone()
            },
            forward: search.state.forward,
            wrapped: false,
            failing: false,
            error: None,
            current: None,
        };
        search.recalled = at;
        search.forget_matches();
        let direction = if search.state.forward {
            Direction::Forward
        } else {
            Direction::BackwardEnding
        };
        self.move_to_match(session);
        let look = Look {
            from: From::Origin,
            direction,
            keep: false,
        };
        self.look(session, look, effects);
    }

    /// Hands out the work of looking for a match. The search's input waits for it.
    fn look(&mut self, session: SessionId, look: Look, effects: &mut Vec<Effect>) {
        self.cancel_search_jobs(session, effects);
        let Some(search) = self
            .sessions
            .get(&session)
            .and_then(|s| s.search.as_deref())
        else {
            return;
        };
        let buffer = &self.buffers[&search.buffer].buffer;
        let current = search
            .state
            .current
            .as_ref()
            .and_then(|_| held(buffer.selection(search.point)));
        let origin = buffer
            .selection(search.origin)
            .expect("a search's views are attached to its buffer")
            .primary()
            .head;
        let from = match look.from {
            From::Origin => origin,
            From::Start => current.as_ref().map_or(origin, |found| found.start),
            From::End => current.as_ref().map_or(origin, |found| found.end),
            From::First => 0,
            From::Last => buffer.text().len(),
        };
        let find = crate::search::Find {
            from,
            direction: look.direction,
            keep: look.keep.then_some(from),
        };
        let version = buffer.version();
        let request = self.search_job(session, Work::Find(find), effects);
        if let Some(search) = self.searching(session) {
            search.pending = Some(Pending {
                request,
                version,
                look,
            });
            search.seen = version;
        }
    }

    fn search_job(
        &mut self,
        session: SessionId,
        work: Work,
        effects: &mut Vec<Effect>,
    ) -> RequestId {
        self.next_request += 1;
        let request = RequestId(self.next_request);
        let state = &self.sessions[&session];
        let search = state.search.as_ref().expect("the session is searching");
        effects.push(Effect::Search(Box::new(SearchJob {
            session,
            request,
            snapshot: self.buffers[&search.buffer].buffer.snapshot(),
            query: search.state.query.clone(),
            work,
            around: state.window.rows,
        })));
        request
    }

    /// Asks for the matches near the search's place, and for their number, unless
    /// that is known or being counted.
    fn mark_and_count(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let Some(search) = &state.search else {
            return;
        };
        if search.state.query.text.is_empty() || search.state.error.is_some() {
            return;
        }
        let buffer = &self.buffers[&search.buffer].buffer;
        let version = buffer.version();
        let at = buffer
            .selection(state.window.view)
            .expect("a window's view is attached to its buffer")
            .primary()
            .head;
        let query = &search.state.query;
        let marked = search.marked_in == Some(version);
        let counted = search
            .count
            .as_ref()
            .is_some_and(|count| count.version == version && count.query == *query);
        let counting = search
            .counting
            .as_ref()
            .is_some_and(|(_, in_version, of)| *in_version == version && of == query);
        let (stale, query) = (!counted && !counting, query.clone());
        if !marked {
            let old = self
                .searching(session)
                .and_then(|search| search.marking.take());
            cancel(old, effects);
            let request = self.search_job(session, Work::Mark(at), effects);
            if let Some(search) = self.searching(session) {
                search.marking = Some(request);
            }
        }
        if stale {
            let old = self
                .searching(session)
                .and_then(|search| search.counting.take());
            cancel(old.map(|(request, ..)| request), effects);
            let request = self.search_job(session, Work::Count, effects);
            if let Some(search) = self.searching(session) {
                search.counting = Some((request, version, query));
            }
        }
        if let Some(search) = self.searching(session) {
            search.seen = version;
        }
    }

    /// Gives up on the jobs of a search whose results would no longer be wanted.
    fn cancel_search_jobs(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(search) = self.searching(session) else {
            return;
        };
        let pending = search.pending.take().map(|pending| pending.request);
        let marking = search.marking.take();
        // A count goes on while the query and the text it counts stay the same.
        let query = &search.state.query;
        let counting = search.counting.take_if(|(_, _, of)| of != query);
        cancel(pending, effects);
        cancel(marking, effects);
        cancel(counting.map(|(request, ..)| request), effects);
    }

    /// Puts the window's cursor at the search's match, or where it began.
    fn move_to_match(&mut self, session: SessionId) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(search) = &state.search else {
            return;
        };
        let window = &state.window;
        let buffer = &mut self
            .buffers
            .get_mut(&search.buffer)
            .expect("a search's buffer is open")
            .buffer;
        let attached = "a search's views are attached to its buffer";
        let origin = buffer.selection(search.origin).expect(attached).primary();
        let current = search.state.current.as_ref();
        let current = current.and_then(|_| held(buffer.selection(search.point)));
        let head = current.map_or(origin.head, |found| {
            if search.state.forward {
                found.end
            } else {
                found.start
            }
        });
        // While selecting, the search extends the selection.
        let anchor = if window.mark_active {
            origin.anchor
        } else {
            head
        };
        let selection = single(SelectionRange::new(anchor, head));
        buffer
            .set_selection(window.view, buffer.version(), selection)
            .expect("the match is in the current text");
        self.follow(session);
    }

    /// Takes in what a search's job came to.
    pub(crate) fn searched(
        &mut self,
        session: SessionId,
        request: RequestId,
        report: SearchReport,
        effects: &mut Vec<Effect>,
    ) {
        if self.counted(session, request, &report) {
            return;
        }
        let Some(search) = self
            .sessions
            .get_mut(&session)
            .and_then(|s| s.search.as_mut())
        else {
            return;
        };
        let version = self.buffers[&search.buffer].buffer.version();
        if let Some(pending) = search.pending.filter(|pending| pending.request == request) {
            search.pending = None;
            // The text changed while it looked: look again in the new one.
            if pending.version != version {
                self.look(session, pending.look, effects);
                return;
            }
            match report {
                SearchReport::Found { found, marked } => {
                    search.state.failing = found.is_none();
                    if let Some(found) = found {
                        let buffer = &mut self
                            .buffers
                            .get_mut(&search.buffer)
                            .expect("a search's buffer is open")
                            .buffer;
                        let range = SelectionRange::new(found.start, found.end);
                        buffer
                            .set_selection(search.point, version, single(range))
                            .expect("the match is in the text searched");
                        search.state.current = Some(found);
                    }
                    search.marked = marked;
                    search.marked_in = Some(version);
                }
                SearchReport::Invalid(error) => {
                    search.state.error = Some(error);
                    search.forget_matches();
                }
                SearchReport::Marked(_) | SearchReport::Counted { .. } => return,
            }
            self.move_to_match(session);
            self.mark_and_count(session, effects);
            self.take_waiting(session, effects);
            return;
        }
        if search.marking == Some(request) {
            search.marking = None;
            if let SearchReport::Marked(marked) = report
                && search.seen == version
            {
                search.marked = marked;
                search.marked_in = Some(version);
            }
        } else if let Some((_, in_version, query)) = search
            .counting
            .take_if(|(counting, ..)| *counting == request)
            && let SearchReport::Counted { starts, capped } = report
        {
            search.count = Some(Count {
                version: in_version,
                query,
                starts,
                capped,
            });
        }
    }

    /// Marks and counts again for searches whose text has changed.
    pub(crate) fn refresh_searches(&mut self, effects: &mut Vec<Effect>) {
        let changed: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| {
                state.search.as_ref().is_some_and(|search| {
                    let buffer = &self.buffers[&search.buffer].buffer;
                    search.pending.is_none() && search.seen != buffer.version()
                })
            })
            .map(|(&session, _)| session)
            .collect();
        for session in changed {
            self.mark_and_count(session, effects);
        }
    }

    /// Ends a search leaving the cursor where it is, marking where it began, and
    /// keeping its string.
    pub(crate) fn finish_search(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(search) = &state.search else {
            return;
        };
        let text = search.state.query.text.clone();
        if !text.is_empty() {
            state.searches.retain(|earlier| *earlier != text);
            if state.searches.len() == SEARCHES {
                state.searches.remove(0);
            }
            state.searches.push(text);
        }
        let window = &mut state.window;
        let buffer = &mut self
            .buffers
            .get_mut(&search.buffer)
            .expect("a search's buffer is open")
            .buffer;
        let attached = "a search's views are attached to its buffer";
        let origin = buffer.selection(search.origin).expect(attached).primary();
        let now = buffer.selection(window.view).expect(attached).primary();
        // A selection under way keeps its mark.
        if now.head != origin.head && !window.mark_active {
            if let Some(mark) = buffer.selection(window.mark).cloned() {
                window.keep_mark(search.buffer, buffer, mark, &mut self.next_view);
            }
            buffer.attach_view(window.mark);
            buffer
                .set_selection(
                    window.mark,
                    buffer.version(),
                    Selection::cursor(origin.head),
                )
                .expect("the origin is in the current text");
        }
        self.end_search(session, effects);
    }

    /// Gives up: back to the last state that found something if the search has failed
    /// or is still looking, and otherwise to where it began.
    pub(crate) fn quit_search(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        state.waiting.clear();
        state.pending.clear();
        let Some(search) = &mut state.search else {
            return;
        };
        if search.pending.is_some() || !search.state.successful() {
            while let Some((state, version)) = search.steps.pop_back() {
                if state.successful() {
                    self.cancel_search_jobs(session, effects);
                    self.restore_step(session, state, version, effects);
                    return;
                }
            }
        }
        let window = &state.window;
        let buffer = &mut self
            .buffers
            .get_mut(&search.buffer)
            .expect("a search's buffer is open")
            .buffer;
        let attached = "a search's views are attached to its buffer";
        let selection = buffer.selection(search.origin).expect(attached).clone();
        let first = buffer.selection(search.top).expect(attached).clone();
        let version = buffer.version();
        for (view, selection) in [(window.view, selection), (window.anchor, first)] {
            buffer
                .set_selection(view, version, selection)
                .expect("a selection of the current text");
        }
        let offset = search.offset;
        let id = search.buffer;
        if offset > 0 {
            state.window.offsets.insert(id, offset);
        } else {
            state.window.offsets.remove(&id);
        }
        self.end_search(session, effects);
        effects.push(Effect::Message {
            session,
            text: "Quit".to_owned(),
        });
    }

    /// Drops a session's search, leaving the window as it is.
    pub(crate) fn end_search(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        self.cancel_search_jobs(session, effects);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(search) = state.search.take() else {
            return;
        };
        cancel(search.counting.map(|(request, ..)| request), effects);
        if let Some(open) = self.buffers.get_mut(&search.buffer) {
            for view in [search.origin, search.top, search.point] {
                open.buffer.detach_view(view);
            }
        }
    }
}

fn cancel(request: Option<RequestId>, effects: &mut Vec<Effect>) {
    if let Some(request) = request {
        effects.push(Effect::CancelSearch { request });
    }
}

/// The range a search's view holds.
fn held(selection: Option<&Selection>) -> Option<Range<usize>> {
    let range = selection?.primary();
    Some(range.start()..range.end())
}

fn single(range: SelectionRange) -> Selection {
    Selection::new(vec![range], 0).expect("one range is a selection")
}
