//! Completion at the cursor: what is offered as a word is typed, which is chosen,
//! and what taking it changes.
//!
//! Candidates come from the words of open buffers, which are looked up here, and
//! from a language server, a directory and the sources of scripts, which are asked
//! and answer when they can. No key waits for any of them.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;

use super::names::SCHEME;
use super::{Editor, Effect, RequestId, Session, SessionId, indent_unit};
use crate::buffer::{Buffer, Version, ViewId};
use crate::change::Assoc;
use crate::file::DirEntry;
use crate::language::{CompletionItem, DocumentJob};
use crate::local::{COMPLETION_CHARACTERS_SETTING, COMPLETION_SETTING};
use crate::prompt::Candidate;
use crate::snippet::expand_snippet;
use crate::text::Text;
use crate::{BufferId, Setting};

/// The input mode a session is in while candidates are shown.
pub const COMPLETION_KEYS: &str = "completion";
/// Whether what is said of the chosen candidate is shown under the candidates.
const COMPLETION_DOCUMENTATION_SETTING: &str = "completion-documentation";

/// The bytes read around the cursor for the words of its buffer, and those of other
/// buffers between them.
const AROUND: usize = 128 * 1024;
const ELSEWHERE: usize = 256 * 1024;
/// The most words taken, and candidates offered.
const WORDS: usize = 100;
const OFFERED: usize = 200;
/// The most bytes before the cursor looked at for the word or path that ends there,
/// and before that word to tell that it is still where it was.
const BACK: usize = 4096;
const BEFORE: usize = 32;

/// Where candidates come from, in the order they are offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Of {
    Server,
    Name,
    Script,
    Word,
    File,
}

/// What a command asks of completion, which needs the whole editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompletionOp {
    /// Offer what can be at the cursor.
    Ask,
    /// Choose the candidate this many further on, going round at the ends.
    Move(isize),
    Close,
}

/// What taking the chosen candidate does to the text.
#[derive(Debug)]
pub(crate) struct Chosen {
    /// The bytes it replaces, up to the cursor.
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
    /// The places of the text to fill in, the first to be left selected.
    pub(crate) stops: Vec<Vec<Range<usize>>>,
    /// Other changes, all before those.
    pub(crate) also: Vec<(Range<usize>, String)>,
}

/// A snippet being filled in: the places of a window's buffer still to be gone to
/// with a key, kept where the changes to the text move them.
#[derive(Clone, Debug)]
pub(crate) struct Snippet {
    pub(crate) buffer: BufferId,
    pub(crate) version: Version,
    /// In the order they are gone to, the last being where it ends.
    pub(crate) stops: Vec<Vec<Range<usize>>>,
    /// The one gone to last.
    pub(crate) at: usize,
}

impl Snippet {
    /// Moves the places to where they are in the buffer now. Says whether it is
    /// still being filled in: `cursor` is in it, and what changed since is known.
    pub(crate) fn follow(&mut self, buffer: &Buffer, cursor: usize) -> bool {
        let Some(since) = buffer.since(self.version) else {
            return false;
        };
        for (_, changes) in since {
            for (index, place) in self.stops.iter_mut().enumerate() {
                // The one being filled in grows with what is typed at its ends.
                let (start, end) = match index == self.at {
                    true => (Assoc::Before, Assoc::After),
                    false => (Assoc::After, Assoc::Before),
                };
                for stop in place {
                    let from = changes.map_offset(stop.start, start);
                    let to = changes.map_offset(stop.end, end);
                    *stop = from..to.max(from);
                }
            }
        }
        self.version = buffer.version();
        let first = self.stops.iter().flatten().map(|stop| stop.start).min();
        let last = self.stops.iter().flatten().map(|stop| stop.end).max();
        first.is_some_and(|first| cursor >= first) && last.is_some_and(|last| cursor <= last)
    }
}

/// The kind of a script's candidate that is a snippet, whose body is its preview.
const SNIPPET: &str = "snippet";
/// The most bytes of text a script's snippet puts in.
const SNIPPET_BYTES: usize = 64 * 1024;

/// The keymap looked in while a snippet is being filled in.
pub(super) const SNIPPET_KEYS: &str = "snippet";

/// The candidates to show a session.
#[derive(Debug)]
pub struct Completions<'a> {
    /// Each with how many bytes of its label are what was typed.
    pub items: Vec<(&'a CompletionItem, usize)>,
    /// Which of them is chosen.
    pub selected: usize,
    /// The characters before the cursor of the word being completed.
    pub back: usize,
}

#[derive(Debug, Default)]
pub(super) struct Completer {
    /// The character typed since this was last looked at.
    pub(super) typed: Option<char>,
    open: Option<Completing>,
}

impl Completer {
    /// Whether there are candidates on show, which keys then act on.
    pub(super) fn shown(&self) -> bool {
        self.open.as_ref().is_some_and(|one| !one.shown.is_empty())
    }
}

#[derive(Debug)]
struct Completing {
    buffer: BufferId,
    view: ViewId,
    /// Where the word being completed begins.
    start: usize,
    /// The text just before it.
    before: String,
    /// Whether it is the name of a file in a path.
    path: bool,
    /// The text and cursor last looked at.
    seen: (Version, usize),
    /// Whether a command asked for it.
    manual: bool,
    /// Whether the user has chosen a candidate by moving to it.
    moved: bool,
    /// The questions under way.
    server: Option<RequestId>,
    listing: Option<RequestId>,
    script: Option<RequestId>,
    /// The word the server was last asked about, and whether it has more to say once
    /// that changes.
    served: Option<String>,
    incomplete: bool,
    /// The word the words of buffers were looked up for.
    looked: Option<String>,
    /// Whether scripts have been asked.
    asked_scripts: bool,
    items: Vec<(Of, CompletionItem)>,
    /// The question under way about what a candidate is, and the candidate's key,
    /// and the keys of all that have been asked about.
    explaining: Option<(RequestId, u64)>,
    explained: BTreeSet<u64>,
    /// Those that match, by their place in `items`, with the bytes that do.
    shown: Vec<(usize, usize)>,
    selected: usize,
}

impl Completing {
    fn waiting(&self) -> bool {
        self.server.is_some() || self.listing.is_some() || self.script.is_some()
    }

    fn chosen(&self) -> Option<&CompletionItem> {
        let (at, _) = self.shown.get(self.selected)?;
        Some(&self.items.get(*at)?.1)
    }

    /// Takes in what a source offers, in place of what it offered before, and
    /// matches everything again with the text as it is, up to `head`.
    fn take(&mut self, of: Of, found: Vec<CompletionItem>, text: &Text, head: usize) {
        // The one moved to stays chosen if it is still offered.
        let chosen = self.chosen().filter(|_| self.moved);
        let chosen = chosen.map(|one| (one.label.clone(), one.insert.clone()));
        self.items.retain(|(from, _)| *from != of);
        self.items.extend(found.into_iter().map(|one| (of, one)));
        self.matched(text, head, chosen);
    }

    /// Finds the candidates that match what is before `head`: those that begin with
    /// it before those that only have its characters in order, which a server's may.
    fn matched(&mut self, text: &Text, head: usize, chosen: Option<(String, String)>) {
        let mut found = Vec::new();
        for (at, (of, item)) in self.items.iter().enumerate() {
            let from = item.start.unwrap_or(self.start).min(head);
            let Some(typed) = text.slice(from..head) else {
                continue;
            };
            let rank = if begins(&item.filter, &typed) {
                0
            } else if *of == Of::Server && holds(&item.filter, &typed) {
                1
            } else {
                continue;
            };
            let marked = begins(&item.label, &typed);
            let marked = if marked { typed.len() } else { 0 };
            found.push(((rank, *of, at), marked));
        }
        found.sort_unstable();
        let mut offered = BTreeSet::new();
        self.shown = found
            .into_iter()
            .map(|((_, _, at), marked)| (at, marked))
            .filter(|&(at, _)| offered.insert(self.items[at].1.insert.as_str()))
            .take(OFFERED)
            .collect();
        // What is typed in full is nothing to offer.
        if let [(only, _)] = self.shown[..] {
            let only = &self.items[only].1;
            let from = only.start.unwrap_or(self.start).min(head);
            if only.also.is_empty() && text.slice(from..head).as_ref() == Some(&only.insert) {
                self.shown.clear();
            }
        }
        let kept = chosen.and_then(|(label, insert)| {
            let same = |&(at, _): &(usize, usize)| {
                let item = &self.items[at].1;
                item.label == label && item.insert == insert
            };
            self.shown.iter().position(same)
        });
        self.moved = self.moved && kept.is_some();
        self.selected = kept.unwrap_or(0);
    }
}

/// Whether a name begins with what was typed, minding case only if a capital was.
fn begins(name: &str, typed: &str) -> bool {
    let exact = typed.chars().any(char::is_uppercase);
    let mut name = name.chars();
    typed.chars().all(|wanted| {
        name.next().is_some_and(|found| {
            found == wanted || (!exact && found.to_lowercase().eq(wanted.to_lowercase()))
        })
    })
}

/// Whether a name has the characters typed, in their order.
fn holds(name: &str, typed: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    let mut typed = typed.chars().flat_map(char::to_lowercase);
    typed.all(|wanted| name.any(|found| found == wanted))
}

fn item(label: String, detail: &str, start: usize, kind: &'static str) -> CompletionItem {
    CompletionItem {
        insert: label.clone(),
        stops: Vec::new(),
        filter: label.clone(),
        label,
        detail: detail.to_owned(),
        start: Some(start),
        also: Vec::new(),
        kind,
        documentation: String::new(),
        key: 0,
    }
}

/// The words of a text that begin with `typed` and are more than it, each with how
/// far from `near` it is. The word that begins at `except` is the one being typed.
fn words_in(
    text: &str,
    base: usize,
    typed: &str,
    is_word: impl Fn(char) -> bool,
    near: usize,
    except: Option<usize>,
    found: &mut Vec<(usize, String)>,
) {
    let mut start = None;
    let ends = text.char_indices().chain([(text.len(), ' ')]);
    for (at, c) in ends {
        match (start, is_word(c)) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                start = None;
                let word = &text[from..at];
                let named = !word.starts_with(|c: char| c.is_numeric());
                let here = Some(base + from) == except;
                if named && !here && word.len() > typed.len() && begins(word, typed) {
                    found.push(((base + from).abs_diff(near), word.to_owned()));
                }
            }
            _ => {}
        }
    }
}

/// Whether a character may be part of a path written in a text.
fn in_path(c: char) -> bool {
    !c.is_whitespace() && !"\"'`()[]{}<>,;|=:".contains(c)
}

/// Where the word or the file name that ends at the cursor begins, and what there is
/// to ask about it.
struct Found {
    start: usize,
    word: String,
    /// The directory to list, if it is a file's name.
    directory: Option<PathBuf>,
}

impl Editor {
    /// The candidates to show a session.
    pub fn completion(&self, session: SessionId) -> Option<Completions<'_>> {
        let state = self.sessions.get(&session)?;
        let one = state.completing.open.as_ref()?;
        if one.shown.is_empty() {
            return None;
        }
        let open = self.buffers.get(&one.buffer)?;
        let head = open.buffer.selection(one.view)?.primary().head;
        let word = open.buffer.text().slice(one.start.min(head)..head)?;
        let items = one.shown.iter();
        Some(Completions {
            items: items
                .map(|&(at, marked)| (&one.items[at].1, marked))
                .collect(),
            selected: one.selected,
            back: word.chars().count(),
        })
    }

    /// Whether a session's completion waits for a directory to be listed.
    pub fn completion_is_listing(&self, session: SessionId) -> bool {
        let state = self.sessions.get(&session);
        let one = state.and_then(|state| state.completing.open.as_ref());
        one.is_some_and(|one| one.listing.is_some())
    }

    /// Whether a character is part of a word of a buffer.
    fn word_character(&self, buffer: BufferId) -> impl Fn(char) -> bool + use<> {
        let more = self.setting_in(buffer, COMPLETION_CHARACTERS_SETTING);
        let more = match more {
            Some(Setting::Text(more)) => more.clone(),
            _ => "_".to_owned(),
        };
        move |c: char| c.is_alphanumeric() || more.contains(c)
    }

    /// The buffer, view and cursor of a session, if completion can be there.
    fn completion_place(&self, state: &Session) -> Option<(BufferId, ViewId, Version, usize)> {
        if state.prompt.is_some() || state.search.is_some() {
            return None;
        }
        let (buffer, view) = (state.window.buffer, state.window.view);
        let open = self.buffers.get(&buffer)?;
        let selection = open.buffer.selection(view)?;
        // shortcut: not at several cursors, which would each have a word of its own.
        if open.read_only || selection.ranges().len() != 1 {
            return None;
        }
        let range = selection.primary();
        let head = (range.start() == range.end()).then_some(range.head)?;
        Some((buffer, view, open.buffer.version(), head))
    }

    /// What ends at a place: the name of a file, if what is there is a path, and
    /// otherwise a word, which may be empty.
    fn ending_at(&self, buffer: BufferId, head: usize, manual: bool) -> Option<Found> {
        let open = self.buffers.get(&buffer)?;
        let text = open.buffer.text();
        let line = text.line_range(text.line_of(head)).start;
        let from = text.floor_char_boundary(line.max(head.saturating_sub(BACK)));
        let before = text.slice(from..head)?;
        let start_of = |keep: &dyn Fn(char) -> bool| {
            let ending = before.char_indices().rev().take_while(|&(_, c)| keep(c));
            ending.last().map_or(before.len(), |(at, _)| at)
        };
        let path = &before[start_of(&in_path)..];
        let relative = ["./", "../", "~/"];
        let relative = relative.iter().any(|begin| path.starts_with(begin));
        // A single slash is as likely to divide as to begin a path, and two to
        // begin a comment.
        let rooted =
            path.starts_with('/') && !path.starts_with("//") && (manual || path[1..].contains('/'));
        if relative || rooted {
            let slash = path.rfind('/').expect("each way in has one");
            let (directory, name) = path.split_at(slash + 1);
            let directory = match directory.strip_prefix("~/") {
                Some(rest) => self
                    .home
                    .as_deref()
                    .map(|home| PathBuf::from(home).join(rest)),
                None if directory.starts_with('/') => Some(PathBuf::from(directory)),
                None => {
                    let beside = open.path.as_deref().and_then(std::path::Path::parent);
                    beside.map(|beside| beside.join(directory))
                }
            };
            if let Some(directory) = directory {
                return Some(Found {
                    start: head - name.len(),
                    word: name.to_owned(),
                    directory: Some(directory),
                });
            }
        }
        let word = &before[start_of(&self.word_character(buffer))..];
        Some(Found {
            start: head - word.len(),
            word: word.to_owned(),
            directory: None,
        })
    }

    /// The names Vyne's Scheme takes where a word begins at `start`.
    fn name_items(&self, buffer: BufferId, start: usize) -> Vec<CompletionItem> {
        let scheme = |open: &&super::OpenBuffer| open.modes.major.as_deref() == Some(SCHEME);
        let Some(open) = self.buffers.get(&buffer).filter(scheme) else {
            return Vec::new();
        };
        let text = open.buffer.text();
        let from = text.floor_char_boundary(start.saturating_sub(BACK));
        let Some(code) = text.slice(from..start) else {
            return Vec::new();
        };
        // What is read begins where a line opens a form, if one does.
        let form = code.rfind("\n(").map_or(0, |at| at + 1);
        let named = self.names(&code[form..]).into_iter();
        let named = named.map(|(name, what)| {
            let kind = match what {
                "command" => "function",
                "mode" => "module",
                "hook" => "event",
                "face" => "color",
                _ => "property",
            };
            item(name, what, start, kind)
        });
        named.collect()
    }

    /// Words of the buffer around a place, nearest first, and then of the others.
    fn buffer_words(&self, buffer: BufferId, start: usize, word: &str) -> Vec<CompletionItem> {
        let is_word = self.word_character(buffer);
        let mut near = Vec::new();
        if let Some(open) = self.buffers.get(&buffer) {
            let text = open.buffer.text();
            let from = text.floor_char_boundary(start.saturating_sub(AROUND));
            let to = text.floor_char_boundary(start.saturating_add(AROUND).min(text.len()));
            if let Some(around) = text.slice(from..to) {
                words_in(&around, from, word, &is_word, start, Some(start), &mut near);
            }
        }
        near.sort();
        let mut far = Vec::new();
        let mut left = ELSEWHERE;
        // The editor's own, such as its messages, are named between stars: their words
        // are not the user's.
        let others = self.buffers.iter().filter(|(id, open)| {
            let own = open.name.starts_with('*') && open.name.ends_with('*');
            **id != buffer && !open.private && !own
        });
        for (_, open) in others {
            let text = open.buffer.text();
            let to = text.floor_char_boundary(left.min(text.len()));
            if let Some(some) = text.slice(0..to) {
                left -= to;
                words_in(&some, 0, word, &is_word, 0, None, &mut far);
            }
        }
        far.sort_by(|a, b| a.1.cmp(&b.1));
        let mut taken = BTreeSet::new();
        let words = near.into_iter().chain(far).map(|(_, word)| word);
        let words = words.filter(|word| taken.insert(word.clone()));
        let words = words.take(WORDS);
        words.map(|word| item(word, "", start, "text")).collect()
    }

    /// Looks at what a session has typed and where its cursor is, and begins,
    /// narrows or ends its completion.
    pub(super) fn settle_completion(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let typed = state.completing.typed;
        if typed.is_none() && state.completing.open.is_none() {
            return;
        }
        // A command run for the user is let finish first.
        if state.blocked() {
            return;
        }
        let place = self.completion_place(state);
        let still = place.is_some_and(|place| {
            let one = state.completing.open.as_ref();
            one.is_some_and(|one| self.still(one, place))
        });
        if !still {
            self.end_completion(session, effects);
        }
        if let Some(state) = self.sessions.get_mut(&session) {
            state.completing.typed = None;
        }
        let Some(place) = place else {
            return;
        };
        let (buffer, ..) = place;
        let wanted = self.setting_in(buffer, COMPLETION_SETTING);
        let automatic = !matches!(wanted, Some(Setting::Bool(false)));
        if still {
            self.narrow(session, place, typed, effects);
        } else if let Some(typed) = typed.filter(|_| automatic) {
            self.begin_completion(session, place, Some(typed), effects);
        }
        self.explain_completion(session, effects);
    }

    /// Asks what more there is to say of the chosen candidate: further changes it
    /// makes that did not come with it, and its documentation where that is shown.
    // shortcut: one taken before the answer is here goes without them. Making them
    // afterwards would need them checked against the text as it then is.
    fn explain_completion(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let shown = self.style.setting(COMPLETION_DOCUMENTATION_SETTING);
        let shown = shown == Some(&Setting::Bool(true));
        let state = self.sessions.get_mut(&session);
        let Some(one) = state.and_then(|state| state.completing.open.as_mut()) else {
            return;
        };
        let unsaid = one
            .chosen()
            .filter(|item| item.also.is_empty() || shown && item.documentation.is_empty());
        let key = unsaid.map(|item| item.key).filter(|&key| key != 0);
        let Some(key) = key.filter(|key| !one.explained.contains(key)) else {
            return;
        };
        self.next_request += 1;
        let request = RequestId(self.next_request);
        // The one passed over is not waited for, and may be asked about again.
        if let Some((old, passed)) = one.explaining.replace((request, key)) {
            one.explained.remove(&passed);
            let job = DocumentJob::Forget { request: old };
            effects.push(Effect::Document(Box::new(job)));
        }
        one.explained.insert(key);
        let job = DocumentJob::Explain { request, key };
        effects.push(Effect::Document(Box::new(job)));
    }

    /// Takes in what a language server says of a candidate.
    pub(super) fn explained(
        &mut self,
        request: RequestId,
        documentation: String,
        also: Vec<(Range<usize>, String)>,
    ) {
        for state in self.sessions.values_mut() {
            let Some(one) = &mut state.completing.open else {
                continue;
            };
            let Some((_, key)) = one.explaining.filter(|&(asked, _)| asked == request) else {
                continue;
            };
            one.explaining = None;
            for (_, item) in &mut one.items {
                // What an answer leaves out stays as it came with the candidate.
                if item.key == key {
                    if !documentation.is_empty() {
                        item.documentation.clone_from(&documentation);
                    }
                    if !also.is_empty() {
                        item.also.clone_from(&also);
                    }
                }
            }
        }
    }

    /// Whether the cursor is still at the end of the word a completion is of.
    fn still(&self, one: &Completing, place: (BufferId, ViewId, Version, usize)) -> bool {
        let (buffer, view, _, head) = place;
        if (one.buffer, one.view) != (buffer, view) || head < one.start {
            return false;
        }
        let Some(open) = self.buffers.get(&buffer) else {
            return false;
        };
        let text = open.buffer.text();
        let before = text.floor_char_boundary(one.start.saturating_sub(BEFORE));
        if text.slice(before..one.start).as_ref() != Some(&one.before) {
            return false;
        }
        let is_word = self.word_character(buffer);
        text.slice(one.start..head)
            .is_some_and(|word| match one.path {
                true => word.chars().all(|c| c != '/' && in_path(c)),
                false => word.chars().all(is_word),
            })
    }

    /// Begins completion at a place, after typing a character or for a command.
    fn begin_completion(
        &mut self,
        session: SessionId,
        place: (BufferId, ViewId, Version, usize),
        typed: Option<char>,
        effects: &mut Vec<Effect>,
    ) {
        let (buffer, view, version, head) = place;
        let manual = typed.is_none();
        let Some(found) = self.ending_at(buffer, head, manual) else {
            return;
        };
        let path = found.directory.is_some();
        let first = found.word.chars().next();
        let long = found.word.chars().count() >= 2 && !first.is_some_and(char::is_numeric);
        // A server may have something to say right after a mark, such as a dot.
        let served = self.languages.is_document(buffer);
        let mark = typed.is_some_and(|c| !c.is_whitespace()) && found.word.is_empty();
        if !(manual || path || long || (served && mark)) {
            return;
        }
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let text = open.buffer.text();
        let before = text.floor_char_boundary(found.start.saturating_sub(BEFORE));
        let Some(before) = text.slice(before..found.start) else {
            return;
        };
        let mut one = Completing {
            buffer,
            view,
            start: found.start,
            before,
            path,
            seen: (version, head),
            manual,
            moved: false,
            explaining: None,
            explained: BTreeSet::new(),
            server: None,
            listing: None,
            script: None,
            served: None,
            incomplete: false,
            looked: None,
            asked_scripts: false,
            items: Vec::new(),
            shown: Vec::new(),
            selected: 0,
        };
        if let Some(path) = found.directory {
            self.next_request += 1;
            let request = RequestId(self.next_request);
            one.listing = Some(request);
            effects.push(Effect::ListDirectory { request, path });
        }
        if served && (manual || long || path || mark) {
            self.ask_completion(&mut one, &found.word, typed, effects);
        }
        if let Some(state) = self.sessions.get_mut(&session) {
            state.completing.open = Some(one);
        }
        self.look_up(session, effects);
        self.tell_completion(session, effects);
    }

    /// Asks the language server of a completion's buffer about its word.
    fn ask_completion(
        &mut self,
        one: &mut Completing,
        word: &str,
        typed: Option<char>,
        effects: &mut Vec<Effect>,
    ) {
        self.next_request += 1;
        let request = RequestId(self.next_request);
        let job = DocumentJob::Complete {
            request,
            buffer: one.buffer,
            version: one.seen.0,
            offset: one.seen.1,
            typed,
            // A mark alone asks only what the server asks to be asked for.
            word: one.manual || one.path || !word.is_empty(),
            more: one.incomplete,
            replaces: one.server,
        };
        one.server = Some(request);
        one.served = Some(word.to_owned());
        effects.push(Effect::Document(Box::new(job)));
    }

    /// Looks up the words of buffers and asks scripts, once there is word enough.
    fn look_up(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let Some(one) = &state.completing.open else {
            return;
        };
        if one.path {
            return;
        }
        let (buffer, start, head) = (one.buffer, one.start, one.seen.1);
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let Some(word) = open.buffer.text().slice(start..head) else {
            return;
        };
        let first = word.chars().next();
        let long = word.chars().count() >= 2 && !first.is_some_and(char::is_numeric);
        if !(long || one.manual) {
            return;
        }
        // Those found for a shorter beginning of the word hold all there are.
        let held = one.looked.as_ref();
        let held = held.is_some_and(|looked| word.starts_with(looked.as_str()));
        let words = (!held).then(|| self.buffer_words(buffer, start, &word));
        let names = (!held).then(|| self.name_items(buffer, start));
        let script = self.scripts_complete_words && !one.asked_scripts;
        let request = script.then(|| {
            self.next_request += 1;
            RequestId(self.next_request)
        });
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let mode = open.modes.major.clone().unwrap_or_default();
        let state = self.sessions.get_mut(&session);
        let Some(one) = state.and_then(|state| state.completing.open.as_mut()) else {
            return;
        };
        if let Some(names) = names {
            one.take(Of::Name, names, open.buffer.text(), head);
        }
        if let Some(words) = words {
            one.looked = Some(word.clone());
            one.take(Of::Word, words, open.buffer.text(), head);
        }
        if let Some(request) = request {
            one.asked_scripts = true;
            one.script = Some(request);
            effects.push(Effect::CompleteWord {
                request,
                word,
                mode,
            });
        }
    }

    /// Matches a completion that still stands against the text as it now is.
    fn narrow(
        &mut self,
        session: SessionId,
        place: (BufferId, ViewId, Version, usize),
        typed: Option<char>,
        effects: &mut Vec<Effect>,
    ) {
        let (buffer, _, version, head) = place;
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(mut one) = state.completing.open.take() else {
            return;
        };
        if let Some(open) = self.buffers.get(&buffer) {
            let text = open.buffer.text();
            let word = text.slice(one.start..head).unwrap_or_default();
            if one.seen != (version, head) {
                one.seen = (version, head);
                let chosen = one.chosen().filter(|_| one.moved);
                let chosen = chosen.map(|one| (one.label.clone(), one.insert.clone()));
                one.matched(text, head, chosen);
            }
            // A server that had more to say, or was asked about more than is there
            // now, is asked again once it has answered. So is one that was not
            // asked at the mark the completion began at.
            let again = match &one.served {
                Some(served) => {
                    *served != word && (one.incomplete || !word.starts_with(served.as_str()))
                }
                None => word.chars().count() >= 2 && self.languages.is_document(buffer),
            };
            if one.server.is_none() && again {
                self.ask_completion(&mut one, &word, typed, effects);
            }
        }
        if let Some(state) = self.sessions.get_mut(&session) {
            state.completing.open = Some(one);
        }
        self.look_up(session, effects);
        self.tell_completion(session, effects);
    }

    /// Gives up a completion that has nothing to offer and nothing to wait for,
    /// saying so if a command asked for it.
    fn tell_completion(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(one) = &state.completing.open else {
            return;
        };
        if !one.shown.is_empty() || one.waiting() {
            return;
        }
        if one.manual {
            let text = "No completions".to_owned();
            effects.push(Effect::Message { session, text });
            state.completing.open = None;
        } else if one.seen.1 == one.start {
            // One begun at a mark that nobody answers for. One with a word stays,
            // so that typing on does not ask everyone again.
            state.completing.open = None;
        }
    }

    /// Ends a session's completion, and what it has asked.
    pub(super) fn end_completion(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let Some(one) = state.completing.open.take() else {
            return;
        };
        if let Some(request) = one.server {
            let job = DocumentJob::Forget { request };
            effects.push(Effect::Document(Box::new(job)));
        }
        if let Some(request) = one.listing {
            effects.push(Effect::CancelRead { request });
        }
        if let Some((request, _)) = one.explaining {
            let job = DocumentJob::Forget { request };
            effects.push(Effect::Document(Box::new(job)));
        }
    }

    /// Does what a command asks of completion.
    pub(super) fn completion_command(
        &mut self,
        session: SessionId,
        op: CompletionOp,
        effects: &mut Vec<Effect>,
    ) {
        match op {
            CompletionOp::Ask => {
                self.end_completion(session, effects);
                let state = self.sessions.get(&session);
                match state.and_then(|state| self.completion_place(state)) {
                    Some(place) => self.begin_completion(session, place, None, effects),
                    None => {
                        let state = state.filter(|state| state.prompt.is_none());
                        let open = state.and_then(|state| {
                            let open = self.buffers.get(&state.window.buffer)?;
                            open.buffer.selection(state.window.view)
                        });
                        let text = match open.map_or(0, |selection| selection.ranges().len()) {
                            0 | 1 => "Nothing can be completed here",
                            _ => "Completion works at one cursor: C-g leaves only the main one",
                        };
                        let text = text.to_owned();
                        effects.push(Effect::Message { session, text });
                    }
                }
            }
            CompletionOp::Move(by) => {
                let state = self.sessions.get_mut(&session);
                let one = state.and_then(|state| state.completing.open.as_mut());
                if let Some(one) = one
                    && !one.shown.is_empty()
                {
                    let count = one.shown.len().cast_signed();
                    let at = one.selected.cast_signed() + by;
                    one.selected = at.rem_euclid(count).cast_unsigned();
                    one.moved = true;
                }
            }
            CompletionOp::Close => self.end_completion(session, effects),
        }
    }

    /// Forgets the snippet of a session's window once its cursor has left it, so
    /// that its keys are the buffer's again.
    pub(super) fn follow_snippet(&mut self, session: SessionId) {
        let Some(window) = self.sessions.get_mut(&session).map(|s| &mut s.window) else {
            return;
        };
        let Some(mut snippet) = window.snippet.take() else {
            return;
        };
        let open = self.buffers.get(&window.buffer);
        let buffer = open.map(|open| &open.buffer);
        let followed = buffer
            .filter(|_| snippet.buffer == window.buffer)
            .is_some_and(|buffer| {
                let cursor = buffer.selection(window.view);
                cursor.is_some_and(|cursor| snippet.follow(buffer, cursor.primary().head))
            });
        window.snippet = followed.then_some(snippet);
    }

    /// What taking the chosen candidate of a session would do.
    pub(super) fn chosen_completion(&self, session: SessionId) -> Option<Chosen> {
        let state = self.sessions.get(&session)?;
        let (buffer, view, _, head) = self.completion_place(state)?;
        let one = state.completing.open.as_ref()?;
        if !self.still(one, (buffer, view, one.seen.0, head)) {
            return None;
        }
        let item = one.chosen()?;
        let text = self.buffers.get(&buffer)?.buffer.text();
        let from = item.start.unwrap_or(one.start);
        let from = if from <= head && text.is_char_boundary(from) {
            from
        } else {
            one.start
        };
        // Changes elsewhere are taken only before the word, which typing since they
        // were offered has not moved.
        let before = from.min(one.start);
        let fits = |range: &Range<usize>| {
            range.start <= range.end
                && range.end <= before
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end)
        };
        let also = item.also.iter().filter(|(range, _)| fits(range));
        Some(Chosen {
            range: from..head,
            text: item.insert.clone(),
            stops: item.stops.clone(),
            also: also.cloned().collect(),
        })
    }

    /// Whether the chosen candidate of a session is what is typed already, or can no
    /// longer be taken.
    pub(super) fn completion_is_typed(&self, session: SessionId) -> bool {
        let Some(chosen) = self.chosen_completion(session) else {
            return true;
        };
        let state = self.sessions.get(&session);
        let open = state.and_then(|state| self.buffers.get(&state.window.buffer));
        let typed = open.and_then(|open| open.buffer.text().slice(chosen.range));
        chosen.also.is_empty() && typed.as_ref() == Some(&chosen.text)
    }

    /// Takes in what a language server offers: its candidates and whether it has
    /// more to say, or nothing if it was not asked.
    pub(super) fn server_completes(
        &mut self,
        request: RequestId,
        answer: Option<(Vec<CompletionItem>, bool)>,
        effects: &mut Vec<Effect>,
    ) {
        let asked = |one: &Completing| one.server;
        self.completes(request, asked, Of::Server, effects, |one| {
            one.server = None;
            // One that would not be asked at a mark may yet be asked about a word.
            if answer.is_none() && one.served.as_deref() == Some("") {
                one.served = None;
            }
            let (items, incomplete) = answer.unwrap_or_default();
            one.incomplete = incomplete;
            items
        });
    }

    /// Takes in what scripts' sources offer. Says whether the request was theirs.
    pub(super) fn scripts_complete(
        &mut self,
        request: RequestId,
        result: &Result<Vec<Candidate>, String>,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let asked = |one: &Completing| one.script;
        // A snippet's further lines go as far in as the line it is taken on, and its
        // tabs are the buffer's step of indentation.
        let waiting = self.sessions.values().find_map(|state| {
            let one = state.completing.open.as_ref();
            one.filter(|one| asked(one) == Some(request))
        });
        let laid = waiting.and_then(|one| {
            let open = self.buffers.get(&one.buffer)?;
            let text = open.buffer.text();
            let line = text
                .line_range(text.line_of(one.start.min(text.len())))
                .start;
            let before = text.slice(line..one.start).unwrap_or_default();
            let blank = |c: &char| matches!(c, ' ' | '\t');
            let indent: String = before.chars().take_while(blank).collect();
            Some((indent, indent_unit(&self.locals, &self.style, open)))
        });
        let (indent, step) = laid.unwrap_or_default();
        self.completes(request, asked, Of::Script, effects, |one| {
            one.script = None;
            // A source that fails is not worth a message at each word.
            let found = result.iter().flatten();
            let found = found.filter_map(|found| {
                if found.kind != SNIPPET {
                    return Some(item(found.text.clone(), &found.note, one.start, ""));
                }
                let body = found.preview.replace('\t', &step);
                let (insert, stops) = expand_snippet(&body, &indent, SNIPPET_BYTES)?;
                let label = found.text.clone();
                let mut snippet = item(label, &found.note, one.start, SNIPPET);
                (snippet.insert, snippet.stops) = (insert, stops);
                Some(snippet)
            });
            found.collect()
        })
    }

    /// Takes in the listing of a directory. Says whether the request was one of
    /// completion's.
    pub(super) fn listing_completes(
        &mut self,
        request: RequestId,
        result: &Result<Vec<DirEntry>, String>,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let asked = |one: &Completing| one.listing;
        self.completes(request, asked, Of::File, effects, |one| {
            one.listing = None;
            let found = result.iter().flatten();
            let mut found: Vec<_> = found
                .map(|entry| {
                    let slash = if entry.directory { "/" } else { "" };
                    let kind = if entry.directory { "directory" } else { "file" };
                    let label = format!("{}{slash}", entry.name);
                    let drawn = if entry.directory { "folder" } else { "file" };
                    item(label, kind, one.start, drawn)
                })
                .collect();
            found.sort_by(|a, b| a.label.cmp(&b.label));
            found
        })
    }

    /// Hands an answer to the session whose completion waits for it.
    fn completes(
        &mut self,
        request: RequestId,
        asked: impl Fn(&Completing) -> Option<RequestId>,
        of: Of,
        effects: &mut Vec<Effect>,
        answer: impl FnOnce(&mut Completing) -> Vec<CompletionItem>,
    ) -> bool {
        let waits = |state: &Session| {
            let one = state.completing.open.as_ref();
            one.and_then(&asked) == Some(request)
        };
        let found = self.sessions.iter().find(|(_, state)| waits(state));
        let Some((&session, state)) = found else {
            return false;
        };
        let place = self.completion_place(state);
        let Some(mut one) = self
            .sessions
            .get_mut(&session)
            .and_then(|state| state.completing.open.take())
        else {
            return false;
        };
        let found = answer(&mut one);
        // Matched against the text as it is, if the cursor is still at the word;
        // if it is not, this is about to be ended.
        let head = place.map(|(.., head)| head);
        if let (Some(head), Some(open)) = (head, self.buffers.get(&one.buffer))
            && head >= one.start
        {
            one.take(of, found, open.buffer.text(), head);
        }
        if let Some(state) = self.sessions.get_mut(&session) {
            state.completing.open = Some(one);
        }
        self.tell_completion(session, effects);
        true
    }
}
