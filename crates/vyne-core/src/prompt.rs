//! A question a session is asked: text to enter, often with candidates to choose among.
//! It is plain data, and the commands that work on it are ordinary commands.

use std::sync::Arc;

use crate::argument::Argument;
use crate::buffer::Version;
use crate::editor::{OpenBuffer, RequestId, Window};

/// The keymap in effect while a prompt is open, above the global one.
pub const MINIBUFFER: &str = "minibuffer";
/// The most candidates kept for one prompt.
pub const CANDIDATES: usize = 10_000;
/// A longer query matches nothing: matching runs on every key, and so must stay short.
const QUERY_BYTES: usize = 1024;

/// One choice a prompt offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    /// What is chosen.
    pub text: String,
    /// What is shown beside it, if anything.
    pub note: String,
}

/// What a command run in a prompt is told of its candidates: those that matched the
/// input when it was run, in order. It shares the candidates with the prompt, so that
/// making it costs no more than copying their places.
#[derive(Clone, Debug)]
pub struct PromptSnapshot {
    candidates: Arc<[Candidate]>,
    matching: Arc<[usize]>,
    /// What an answer has before a candidate's text.
    directory: String,
    selected: Option<usize>,
}

/// A candidate as a command saw it, to select however the prompt has changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// What accepting it would have answered with.
    answer: String,
    /// Its place among all the candidates, which tells apart those that read alike.
    index: usize,
}

impl Choice {
    pub fn answer(&self) -> &str {
        &self.answer
    }
}

impl PromptSnapshot {
    /// How many candidates matched.
    pub fn matches(&self) -> usize {
        self.matching.len()
    }

    /// The selected candidate's place among them, if any matched.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// What accepting each of them would answer with, in order.
    pub fn answers(&self) -> impl Iterator<Item = String> {
        self.matching
            .iter()
            .map(|&index| answer(&self.directory, &self.candidates[index]))
    }

    /// The candidate at this place among them, if there is one.
    pub fn choice(&self, place: usize) -> Option<Choice> {
        let &index = self.matching.get(place)?;
        Some(Choice {
            answer: answer(&self.directory, &self.candidates[index]),
            index,
        })
    }
}

/// What accepting a candidate answers with, in a prompt that puts `directory` before
/// it.
fn answer(directory: &str, candidate: &Candidate) -> String {
    format!("{directory}{}", candidate.text)
}

/// Where among those matching the candidate chosen is now: its place in the list if
/// that still reads the same, and otherwise the first that does. `None` if none does.
fn place_of(
    choice: &Choice,
    directory: &str,
    candidates: &[Candidate],
    matching: &[usize],
) -> Option<usize> {
    let wanted = choice.answer.strip_prefix(directory)?;
    let reads_so = |&index: &usize| candidates[index].text == wanted;
    let itself = |index: &usize| *index == choice.index && reads_so(index);
    matching
        .iter()
        .position(itself)
        .or_else(|| matching.iter().position(reads_so))
}

/// Where a prompt's candidates come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Candidates {
    /// These, one of which must be chosen.
    Listed(Vec<Candidate>),
    /// The files in the directory the input names. Any path may be entered.
    Files,
    /// None: whatever is entered is the answer.
    Text,
}

/// A prompt a command asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptRequest {
    /// Shown before the input.
    pub label: String,
    /// The command to run with the answer.
    pub command: String,
    /// The input to begin with.
    pub initial: String,
    pub candidates: Candidates,
}

/// A directory a file prompt shows or waits for.
pub(crate) struct Listing {
    /// As the input names it, ending with `/`.
    pub(crate) directory: String,
    /// The read under way, if its answer has not come.
    pub(crate) pending: Option<RequestId>,
}

/// A session's open prompt.
pub struct Prompt {
    pub(crate) label: String,
    pub(crate) command: String,
    /// The argument the asking command was given, which the answer's is given too.
    pub(crate) argument: Option<Argument>,
    /// The input, in a buffer of the prompt's own.
    pub(crate) open: OpenBuffer,
    pub(crate) window: Window,
    /// Whether the candidates are files.
    pub(crate) files: bool,
    /// What the command that asked wants back with the answer.
    pub(crate) data: Vec<String>,
    /// Whether any text answers it.
    pub(crate) free: bool,
    pub(crate) listing: Option<Listing>,
    /// All the candidates, in order. Shared with the scripts that were given them,
    /// and as a slice, so that matching on each key reads them no less directly.
    pub(crate) candidates: Arc<[Candidate]>,
    /// Which of them match the input, best first.
    pub(crate) matching: Vec<usize>,
    /// The selected one's place among those matching.
    pub(crate) selected: usize,
    /// The version of the input that `matching` is for.
    pub(crate) filtered: Option<Version>,
}

impl Prompt {
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The command that gets the answer.
    pub fn command(&self) -> &str {
        &self.command
    }

    pub fn input(&self) -> String {
        self.open.buffer.text().to_string()
    }

    /// The cursor's place in the input, in bytes.
    pub fn cursor(&self) -> usize {
        let selection = self.open.buffer.selection(self.window.view);
        let selection = selection.expect("a prompt's view is attached to its input");
        selection.primary().head
    }

    /// How many candidates match the input.
    pub fn matches(&self) -> usize {
        self.matching.len()
    }

    /// The selected candidate's place among those matching, if any match.
    pub fn selected(&self) -> Option<usize> {
        (!self.matching.is_empty()).then_some(self.selected)
    }

    /// The matching candidates from `first` on, best first.
    pub fn candidates_from(&self, first: usize) -> impl Iterator<Item = &Candidate> {
        let matching = self.matching.get(first..).unwrap_or_default();
        matching.iter().map(|&index| &self.candidates[index])
    }

    /// What accepting the selected candidate would answer with, if any match.
    pub(crate) fn chosen(&self) -> Option<String> {
        let candidate = self.candidates_from(self.selected).next()?;
        Some(answer(self.directory(), candidate))
    }

    /// What an answer has before a candidate's text: in a file prompt, the directory
    /// listed.
    fn directory(&self) -> &str {
        let listing = self.listing.as_ref().filter(|_| self.files);
        listing.map_or("", |listing| &listing.directory)
    }

    /// What a command run in the prompt is told of it. The candidates must have been
    /// matched against the input as it is.
    pub(crate) fn snapshot(&self) -> PromptSnapshot {
        PromptSnapshot {
            candidates: Arc::clone(&self.candidates),
            matching: self.matching.as_slice().into(),
            directory: self.directory().to_owned(),
            selected: self.selected(),
        }
    }

    /// Selects a candidate a command saw, if it is still among those matching.
    pub(crate) fn select(&mut self, choice: &Choice) -> bool {
        let directory = self.directory();
        let place = place_of(choice, directory, &self.candidates, &self.matching);
        if let Some(place) = place {
            self.selected = place;
        }
        place.is_some()
    }

    /// Whether candidates are still being read.
    pub fn is_loading(&self) -> bool {
        self.listing
            .as_ref()
            .is_some_and(|listing| listing.pending.is_some())
    }

    /// The part of the input that candidates are matched against.
    fn query(&self) -> String {
        let input = self.input();
        if !self.files {
            return input;
        }
        match input.rfind('/') {
            Some(slash) => input[slash + 1..].to_owned(),
            None => input,
        }
    }

    /// Finds the matching candidates again, and selects the first.
    pub(crate) fn filter(&mut self) {
        self.filtered = Some(self.open.buffer.version());
        let query = self.query();
        // Hidden files are offered to whoever begins a name with a dot.
        let hidden = self.files && !query.starts_with('.');
        let offered = self
            .candidates
            .iter()
            .map(|candidate| candidate.text.as_str());
        self.matching = matching(&query, offered, hidden);
        self.selected = 0;
    }
}

/// Which candidates match, by their places: those holding every word of the query.
/// One that is the query itself, a directory's `/` aside, comes first, then those
/// that begin with the first word, then the rest, each part in the order given. A
/// word without capitals matches either case.
fn matching<'a>(
    query: &str,
    candidates: impl Iterator<Item = &'a str>,
    skip_hidden: bool,
) -> Vec<usize> {
    if query.len() > QUERY_BYTES {
        return Vec::new();
    }
    let mut words: Vec<(&str, bool)> = Vec::new();
    for word in query.split_whitespace() {
        let word = (word, !word.chars().any(char::is_uppercase));
        // Looking for a word twice finds nothing more.
        if !words.contains(&word) {
            words.push(word);
        }
    }
    let (mut exact, mut first, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for (index, text) in candidates.enumerate() {
        if skip_hidden && text.starts_with('.') {
            continue;
        }
        let folded = text.to_lowercase();
        let within = |&(word, fold): &(&str, bool)| {
            if fold {
                folded.contains(word)
            } else {
                text.contains(word)
            }
        };
        if !words.iter().all(within) {
            continue;
        }
        let begins = words.first().is_some_and(|&(word, fold)| {
            if fold {
                folded.starts_with(word)
            } else {
                text.starts_with(word)
            }
        });
        if text.strip_suffix('/').unwrap_or(text) == query {
            exact.push(index);
        } else if begins {
            first.push(index);
        } else {
            rest.push(index);
        }
    }
    exact.extend(first);
    exact.extend(rest);
    exact
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_hold_every_word_and_those_beginning_with_the_first_come_first() {
        let all = ["undo-redo", "redo", "Redraw", "save-buffer", ".hidden"];
        let of = |query: &str, skip: bool| -> Vec<&str> {
            matching(query, all.into_iter(), skip)
                .into_iter()
                .map(|index| all[index])
                .collect()
        };
        assert_eq!(of("", false), all);
        assert_eq!(of("", true), all[..4]);
        assert_eq!(of("red", false), ["redo", "Redraw", "undo-redo"]);
        assert_eq!(of("Red", false), ["Redraw"]);
        assert_eq!(of("do un", false), ["undo-redo"]);
        assert_eq!(of("buffer save", false), ["save-buffer"]);
        assert!(of("redo zz", false).is_empty());
        assert_eq!(of("redo redo", false), of("redo", false));
    }

    #[test]
    fn a_candidate_typed_in_full_comes_first() {
        let all = [
            "README.md",
            "main.rs.bak",
            "main.rs",
            "readme",
            "sub-x",
            "sub/",
        ];
        let first = |query: &str| {
            let found = matching(query, all.into_iter(), false);
            found.first().map(|&index| all[index])
        };
        assert_eq!(first("readme"), Some("readme"));
        assert_eq!(first("main.rs"), Some("main.rs"));
        assert_eq!(first("sub"), Some("sub/"));
        assert_eq!(first("main"), Some("main.rs.bak"));
    }

    #[test]
    fn a_choice_is_found_again_by_what_it_answers_and_then_by_its_place() {
        let list = |texts: &[&str]| -> Vec<Candidate> {
            let candidate = |&text: &&str| Candidate {
                text: text.to_owned(),
                note: String::new(),
            };
            texts.iter().map(candidate).collect()
        };
        let choice = |answer: &str, index| Choice {
            answer: answer.to_owned(),
            index,
        };
        let all = list(&["a", "b", "a", "c"]);
        // The one at its own place, among those that read alike.
        assert_eq!(place_of(&choice("a", 2), "", &all, &[0, 1, 2]), Some(2));
        assert_eq!(place_of(&choice("a", 0), "", &all, &[2, 0]), Some(1));
        // Moved in the list: the same text, never another.
        assert_eq!(place_of(&choice("c", 0), "", &all, &[0, 1, 3]), Some(2));
        assert_eq!(place_of(&choice("c", 3), "", &all, &[0, 1]), None);
        assert_eq!(place_of(&choice("d", 1), "", &all, &[0, 1, 2, 3]), None);
        // A file of the same name in another directory is another file.
        let listed = choice("/one/b", 1);
        assert_eq!(place_of(&listed, "/one/", &all, &[1]), Some(0));
        assert_eq!(place_of(&listed, "/two/", &all, &[1]), None);
        assert_eq!(place_of(&listed, "/", &all, &[1]), None);
    }

    #[test]
    fn a_very_long_query_matches_nothing() {
        let long = "a ".repeat(QUERY_BYTES / 2);
        assert_eq!(matching(&long, ["a"].into_iter(), false), [0]);
        let longer = long + "a";
        assert!(matching(&longer, ["a"].into_iter(), false).is_empty());
    }
}
