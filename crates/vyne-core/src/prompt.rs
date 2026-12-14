//! A question a session is asked: text to enter, often with candidates to choose among.
//! It is plain data, and the commands that work on it are ordinary commands.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use regex::RegexBuilder;

use crate::argument::Argument;
use crate::buffer::Version;
use crate::editor::{OpenBuffer, ProjectSearch, RequestId, Window};
use crate::isearch::MatchCount;
use crate::scan::{NESTING, Syntax, has_capital};

/// The keymap in effect while a prompt is open, above the global one.
pub const MINIBUFFER: &str = "minibuffer";
/// The most candidates kept for one prompt.
pub const CANDIDATES: usize = 10_000;
/// A longer query matches nothing: matching runs on every key, and so must stay short.
const QUERY_BYTES: usize = 1024;
/// The most memory a regular expression typed in a prompt may compile to, which
/// bounds the time it takes: it is compiled again on every key.
const PATTERN_BYTES: usize = 64 * 1024;
/// The setting that says how prompts match unless a command says otherwise.
pub const MATCHING_SETTING: &str = "matching-style";
/// The setting that says whether prompts list what was chosen before first.
pub const HISTORY_ORDER_SETTING: &str = "history-order";
/// The most answers remembered for one command.
pub(crate) const ANSWERS: usize = 100;

/// How a prompt matches and orders unless a command says otherwise.
#[derive(Clone)]
pub(crate) struct Usual {
    pub(crate) matching: MatchStyle,
    pub(crate) recent: bool,
}

/// How a prompt's input is matched against its candidates. A query without capitals
/// matches either case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Matching {
    /// Every word of the input, anywhere, in any order.
    #[default]
    Words,
    /// The candidate begins with the input.
    Prefix,
    /// The candidate holds the input as it is.
    Substring,
    /// The input is a regular expression found somewhere in the candidate.
    Regexp,
    /// The input's characters, in order, with any others between.
    Flex,
}

impl Matching {
    /// All of them, in the order they are gone through.
    pub const ALL: [Matching; 5] = [
        Matching::Words,
        Matching::Prefix,
        Matching::Substring,
        Matching::Regexp,
        Matching::Flex,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Matching::Words => "words",
            Matching::Prefix => "prefix",
            Matching::Substring => "substring",
            Matching::Regexp => "regexp",
            Matching::Flex => "flex",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }
}

/// A way a prompt is matched: one of Vyne's, or one a script defines, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchStyle {
    Built(Matching),
    Own(Arc<str>),
}

impl MatchStyle {
    /// The style of a name: a script's, if it is none of Vyne's.
    pub fn named(name: &str) -> Self {
        Matching::named(name).map_or_else(|| Self::Own(name.into()), Self::Built)
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Built(style) => style.name(),
            Self::Own(name) => name,
        }
    }
}

impl Default for MatchStyle {
    fn default() -> Self {
        Self::Built(Matching::default())
    }
}

/// Where a style of a script's own stands in matching a prompt. It is asked beside
/// typing, so what it found may be for an earlier input.
pub(crate) struct Styled {
    name: Arc<str>,
    /// The question under way, and the version of the input it was asked about.
    asked: Option<(RequestId, Version)>,
    /// The version of the input that `found` is for, once it has answered.
    answered: Option<Version>,
    /// The places of the candidates it found, best first.
    found: Vec<usize>,
}

/// The places of the candidates that read as these texts, each taken once.
fn places(candidates: &[Candidate], texts: &[String]) -> Result<Vec<usize>, String> {
    let mut there: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (place, candidate) in candidates.iter().enumerate() {
        there.entry(&candidate.text).or_default().push_back(place);
    }
    let found = texts.iter().map(|text| {
        let place = there.get_mut(text.as_str()).and_then(VecDeque::pop_front);
        place.ok_or_else(|| format!("it offered {text}, which it was not given, or twice"))
    });
    found.collect()
}

/// One choice a prompt offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    /// What is chosen.
    pub text: String,
    /// What is shown beside it, if anything.
    pub note: String,
    /// What sort of thing it is, such as `command`, `file`, `directory` or
    /// `buffer`, for a client to mark it with. Empty if that is not said.
    pub kind: String,
    /// The keys that do what choosing it does, if any. Empty without.
    pub key: String,
    /// More about it, in lines, to show beside the list while it is selected. Empty
    /// without.
    pub preview: String,
    /// Where in the buffer asked from the preview begins, if it is text of that
    /// buffer, which is then shown in the colours of its syntax.
    pub preview_at: Option<usize>,
    /// A heading it is listed under, with the others that have the same. Empty
    /// without.
    pub group: String,
    /// What it is narrowed to by, in a list that shows no headings: see
    /// [`Prompt::narrowed`]. The heading serves if this is empty.
    pub narrow: String,
}

impl Candidate {
    fn narrows_to(&self, letter: char) -> bool {
        let words = [&self.narrow, &self.group];
        let word = words.into_iter().find(|word| !word.is_empty());
        let first = word.and_then(|word| word.chars().next());
        first.is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
    }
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
    /// The command that the answer is for.
    command: String,
    style: MatchStyle,
    recent: bool,
    files: bool,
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

    /// The command that is run with the answer.
    pub fn command(&self) -> &str {
        &self.command
    }

    /// Whether it asks for a file.
    pub fn files(&self) -> bool {
        self.files
    }

    /// The name of the way the input was matched.
    pub fn style(&self) -> &str {
        self.style.name()
    }

    /// Whether what was chosen before is listed first.
    pub fn recent(&self) -> bool {
        self.recent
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

/// What a file prompt's whole input becomes when `typed` is entered in it, if that
/// goes to the home directory, which ends in `/`: `typed` is `~` or begins with `~/`.
/// Another user's `~name` is not looked for.
pub(crate) fn from_home(typed: &str, home: &str) -> Option<String> {
    if typed == "~" {
        return Some(home.to_owned());
    }
    let rest = typed.strip_prefix("~/")?;
    Some(format!("{home}{rest}"))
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
    /// Those a script's source of this number gives for the input, asked again as
    /// the input changes. One of them must be chosen.
    Source(u64),
    /// None: whatever is entered is the answer.
    Text,
    /// As `Text`, for a secret: the input is shown as dots, and neither it nor the
    /// answer is kept in the history of answers.
    Secret,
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

/// What Git says has changed of the paths a prompt offers, which are said from one
/// directory. It is asked beside the candidates and hold none of them back.
pub(crate) struct Marks {
    pub(crate) directory: String,
    /// Whether paths deeper than the directory's own names are offered.
    pub(crate) deep: bool,
    /// The question asked, once it has been.
    pub(crate) request: Option<RequestId>,
    pub(crate) answered: bool,
    /// By path from the directory. One ending in `/` stands for all under it.
    pub(crate) changed: BTreeMap<String, String>,
}

impl Marks {
    pub(crate) fn new(directory: String, deep: bool) -> Self {
        Self {
            directory,
            deep,
            request: None,
            answered: false,
            changed: BTreeMap::new(),
        }
    }

    /// The question there still is no answer to.
    pub(crate) fn pending(&self) -> Option<RequestId> {
        self.request.filter(|_| !self.answered)
    }

    /// Says beside each candidate, before anything else said of it, what has changed
    /// of the path it reads as. To be done once to each.
    pub(crate) fn mark(&self, candidates: &mut [Candidate]) {
        if self.changed.is_empty() {
            return;
        }
        let folders = self.changed.iter();
        let folders: Vec<_> = folders.filter(|(path, _)| path.ends_with('/')).collect();
        for candidate in candidates {
            let text = candidate.text.as_str();
            let own = self.changed.get(text);
            let own = own.or_else(|| self.changed.get(text.strip_suffix('/')?));
            let under = || {
                let mut holding = folders.iter();
                let found = holding.find(|(folder, _)| text.starts_with(folder.as_str()));
                found.map(|&(_, state)| state)
            };
            if let Some(state) = own.or_else(under) {
                candidate.note = match candidate.note.as_str() {
                    "" => state.clone(),
                    note => format!("{state}  {note}"),
                };
            }
        }
    }
}

/// A script that computes a prompt's candidates, and where it stands.
pub(crate) struct Source {
    pub(crate) number: u64,
    /// The question under way, and the version of the input it was asked about.
    pub(crate) asked: Option<(RequestId, Version)>,
    /// The version of the input the candidates are for, once any have come.
    pub(crate) answered: Option<Version>,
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
    /// Whether no candidate is selected until the user moves to one.
    pub(crate) suggests: bool,
    /// Whether the input is a secret, shown as dots and never remembered.
    pub(crate) secret: bool,
    pub(crate) listing: Option<Listing>,
    /// What Git says of the paths offered, if they are paths it is asked about.
    pub(crate) marks: Option<Marks>,
    /// What computes the candidates, if a script does. They are all shown, in the
    /// order given: it has done the matching.
    pub(crate) source: Option<Source>,
    /// All the candidates, in order. Shared with the scripts that were given them,
    /// and as a slice, so that matching on each key reads them no less directly.
    pub(crate) candidates: Arc<[Candidate]>,
    /// Which of them match the input, best first.
    pub(crate) matching: Vec<usize>,
    /// The selected one's place among those matching, or none to take the input.
    pub(crate) selected: Option<usize>,
    /// The version of the input that `matching` is for.
    pub(crate) filtered: Option<Version>,
    /// How a command said to match, in place of the setting.
    pub(crate) chosen_style: Option<MatchStyle>,
    /// How `matching` was found.
    pub(crate) style: MatchStyle,
    /// What a style of a script's own has found, if that is the style.
    pub(crate) styled: Option<Styled>,
    /// What a command said of listing earlier choices first, in place of the
    /// setting.
    pub(crate) chosen_recent: Option<bool>,
    /// Whether the editor is drawn with the theme the selected candidate names.
    pub(crate) themes: bool,
    /// Whether `matching` lists them first.
    pub(crate) recent: bool,
    /// The search of the project that adds candidates for the input, if one does.
    pub(crate) search: Option<ProjectSearch>,
    /// The count of what the input matches in a buffer, if the prompt has one.
    pub(crate) counting: Option<MatchCount>,
}

impl Prompt {
    /// Which match of the input a search would go to and how many there are, for a
    /// prompt that counts them.
    pub fn counted(&self) -> Option<(Option<usize>, usize)> {
        self.counting.as_ref().map(|count| count.found)
    }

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

    /// Whether the input is a secret, which a client shows as dots.
    pub fn is_secret(&self) -> bool {
        self.secret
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

    /// The selected candidate's place among those matching, if one is.
    pub fn selected(&self) -> Option<usize> {
        self.selected.filter(|_| !self.matching.is_empty())
    }

    /// The matching candidates from `first` on, best first.
    pub fn candidates_from(&self, first: usize) -> impl Iterator<Item = &Candidate> {
        let matching = self.matching.get(first..).unwrap_or_default();
        matching.iter().map(|&index| &self.candidates[index])
    }

    /// What accepting the selected candidate would answer with, if one is.
    pub(crate) fn chosen(&self) -> Option<String> {
        let candidate = self.candidates_from(self.selected()?).next()?;
        Some(answer(self.directory(), candidate))
    }

    /// What accepting the first matching candidate would answer with, if any match.
    pub(crate) fn first(&self) -> Option<String> {
        let candidate = self.candidates_from(0).next()?;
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
            command: self.command.clone(),
            style: self.style.clone(),
            recent: self.recent,
            files: self.files,
        }
    }

    /// Selects a candidate a command saw, if it is still among those matching.
    pub(crate) fn select(&mut self, choice: &Choice) -> bool {
        let directory = self.directory();
        let place = place_of(choice, directory, &self.candidates, &self.matching);
        if let Some(place) = place {
            self.selected = Some(place);
        }
        place.is_some()
    }

    /// Selects the candidate a client shows at this place among those matching, if
    /// it reads as the client has it, or else the first that does.
    pub(crate) fn select_shown(&mut self, number: usize, text: &str) -> bool {
        let reads_so = |&index: &usize| self.candidates[index].text == text;
        let there = self.matching.get(number).is_some_and(reads_so);
        let place = there.then_some(number);
        let place = place.or_else(|| self.matching.iter().position(reads_so));
        if place.is_some() {
            self.selected = place;
        }
        place.is_some()
    }

    /// Whether candidates are still being read.
    pub fn is_loading(&self) -> bool {
        let listing = self.listing.as_ref();
        let source = self.source.as_ref();
        let search = self.search.as_ref();
        listing.is_some_and(|listing| listing.pending.is_some())
            || source.is_some_and(|source| source.asked.is_some())
            || search.is_some_and(|search| search.asked.is_some())
            || self.styled.as_ref().is_some_and(|own| own.asked.is_some())
    }

    /// Whether the candidates a script gives, or those its style of matching finds,
    /// are not yet those for the input as it is.
    pub(crate) fn awaits_source(&self) -> bool {
        let version = Some(self.open.buffer.version());
        let source = self.source.as_ref();
        let own = self.styled.as_ref();
        let search = self.search.as_ref();
        source.is_some_and(|source| source.answered != version)
            || own.is_some_and(|own| own.answered != version)
            // With nothing to take, what a search may find is waited for.
            || self.matching.is_empty() && search.is_some_and(|one| one.asked.is_some())
    }

    /// What a style of a script's own is to be asked now, if anything: its name, what
    /// to match, and the texts to match it against.
    pub(crate) fn style_question(
        &mut self,
        request: RequestId,
    ) -> Option<(String, String, Vec<String>)> {
        let version = self.open.buffer.version();
        let mut query = self.query();
        query.drain(..self.narrowed());
        let hidden = self.files && !query.starts_with('.');
        let listed = self.own();
        let own = self.styled.as_mut()?;
        if own.asked.is_some() || own.answered == Some(version) {
            return None;
        }
        own.asked = Some((request, version));
        let texts = self.candidates.iter().take(listed);
        let texts = texts.map(|candidate| &candidate.text);
        let texts = texts.filter(|text| !(hidden && text.starts_with('.')));
        Some((own.name.to_string(), query, texts.cloned().collect()))
    }

    /// How many candidates, the first of them, are matched against the input. What a
    /// search found has been matched by who found it.
    fn own(&self) -> usize {
        let all = self.candidates.len();
        let search = self.search.as_ref();
        search.map_or(all, |search| search.listed.min(all))
    }

    /// Whether a style was asked this and has yet to answer.
    pub(crate) fn asked_style(&self, request: RequestId) -> bool {
        let asked = self.styled.as_ref().and_then(|own| own.asked);
        asked.is_some_and(|(pending, _)| pending == request)
    }

    /// Takes in what the style found for the question it was asked. One that failed
    /// is given up for [`Matching::Words`], so that the prompt can still be answered,
    /// and why is given. The candidates must be matched again afterwards.
    pub(crate) fn style_answered(
        &mut self,
        result: Result<Vec<String>, String>,
    ) -> Result<(), String> {
        let Some(own) = self.styled.as_mut() else {
            return Ok(());
        };
        let Some((_, version)) = own.asked.take() else {
            return Ok(());
        };
        match result.and_then(|texts| places(&self.candidates, &texts)) {
            Ok(found) => {
                own.found = found;
                own.answered = Some(version);
                Ok(())
            }
            Err(why) => {
                let name = Arc::clone(&own.name);
                self.styled = None;
                self.chosen_style = Some(MatchStyle::Built(Matching::Words));
                Err(format!("matching style {name} failed: {why}"))
            }
        }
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

    /// The letter the input narrows the list to, if it begins with one and a space
    /// and some candidate's heading begins with that letter, and how many bytes of
    /// the input that takes. A source is given all of the input instead.
    fn narrowing(&self, query: &str) -> Option<(char, usize)> {
        if self.source.is_some() {
            return None;
        }
        let mut chars = query.chars();
        let letter = chars.next().filter(|letter| letter.is_alphabetic())?;
        let there =
            chars.next() == Some(' ') && self.candidates.iter().any(|one| one.narrows_to(letter));
        there.then_some((letter, letter.len_utf8() + 1))
    }

    /// How many bytes at the start of the input narrow the list, and are not matched
    /// against candidates.
    pub fn narrowed(&self) -> usize {
        self.narrowing(&self.query()).map_or(0, |(_, taken)| taken)
    }

    /// Finds the matching candidates again, as a command chose or else as is usual,
    /// and selects the first, or none where they are only suggested or in a file prompt
    /// whose input is a directory, so that accepting takes the directory itself. `answers` are those given to the
    /// prompt's command before, the latest first.
    pub(crate) fn filter(&mut self, usual: &Usual, answers: &[String]) {
        let usual_style = || usual.matching.clone();
        self.style = self.chosen_style.clone().unwrap_or_else(usual_style);
        self.recent = self.chosen_recent.unwrap_or(usual.recent);
        self.filtered = Some(self.open.buffer.version());
        let directory = self.files && self.input().ends_with('/');
        self.selected = (!directory && !self.suggests).then_some(0);
        if self.source.is_some() {
            self.styled = None;
            self.matching = (0..self.candidates.len()).collect();
            self.order(answers, None);
            return;
        }
        let mut query = self.query();
        let narrowed = self.narrowing(&query);
        if let Some((_, taken)) = narrowed {
            query.drain(..taken);
        }
        match &self.style {
            &MatchStyle::Built(style) => {
                self.styled = None;
                // Hidden files are offered to whoever begins a name with a dot.
                let hidden = self.files && !query.starts_with('.');
                let offered = self.candidates.iter().take(self.own());
                let offered = offered.map(|candidate| candidate.text.as_str());
                self.matching = matching(style, &query, offered, hidden);
            }
            // With nothing to match, there is nothing to ask.
            MatchStyle::Own(_) if self.candidates.is_empty() => {
                self.styled = None;
                self.matching = Vec::new();
            }
            MatchStyle::Own(name) => {
                if self.styled.as_ref().is_none_or(|own| own.name != *name) {
                    self.styled = Some(Styled {
                        name: Arc::clone(name),
                        asked: None,
                        answered: None,
                        found: Vec::new(),
                    });
                }
                // Until it answers, what it found last stays.
                let found = self.styled.as_ref().map(|own| own.found.clone());
                self.matching = found.unwrap_or_default();
            }
        }
        let found = self.own()..self.candidates.len();
        self.matching.extend(found);
        if let Some((letter, _)) = narrowed {
            let candidates = &self.candidates;
            self.matching
                .retain(|&index| candidates[index].narrows_to(letter));
        }
        self.order(answers, Some(&query));
    }

    /// Puts the matches in the order they are listed: those that were answers before
    /// first if that is wanted, and then those under one heading together, the
    /// headings as their first candidates were given.
    fn order(&mut self, answers: &[String], query: Option<&str>) {
        self.put_recent_first(answers, query);
        let candidates = &self.candidates;
        if candidates
            .iter()
            .all(|candidate| candidate.group.is_empty())
        {
            return;
        }
        let mut firsts = HashMap::new();
        for (index, candidate) in candidates.iter().enumerate() {
            firsts.entry(candidate.group.as_str()).or_insert(index);
        }
        let first = |&index: &usize| firsts[candidates[index].group.as_str()];
        self.matching.sort_by_key(first);
    }

    /// If wanted, moves the candidates that were answers before ahead of the others,
    /// the latest first. One that is the query itself stays before them.
    fn put_recent_first(&mut self, answers: &[String], query: Option<&str>) {
        if !self.recent || answers.is_empty() {
            return;
        }
        // The text of each candidate that was chosen, with how long ago. In a file
        // prompt a directory counts as chosen when something below it was.
        let directory = self.directory();
        let mut ages = HashMap::new();
        for (age, answer) in answers.iter().enumerate() {
            let Some(text) = answer.strip_prefix(directory) else {
                continue;
            };
            ages.entry(text).or_insert(age);
            if self.files
                && let Some(slash) = text.find('/')
            {
                ages.entry(&text[..=slash]).or_insert(age);
            }
        }
        let candidates = &self.candidates;
        let mut ordered = std::mem::take(&mut self.matching);
        ordered.sort_by_cached_key(|&index| {
            let text = candidates[index].text.as_str();
            let exact = query == Some(text.strip_suffix('/').unwrap_or(text));
            (!exact, ages.get(text).copied().unwrap_or(usize::MAX))
        });
        self.matching = ordered;
    }
}

/// Which texts match an input in a style, by their places, the best first, as the
/// candidates of a prompt do. For those who find a prompt's candidates themselves.
pub fn match_texts<'a>(
    style: Matching,
    input: &str,
    texts: impl Iterator<Item = &'a str>,
) -> Vec<usize> {
    matching(style, input, texts, false)
}

/// Which candidates match in a style, by their places. One that is the query itself,
/// a directory's `/` aside, comes first, then those that begin with it, or for
/// [`Matching::Words`] with its first word, then the rest, each part in the order
/// given. [`Matching::Flex`] puts those whose characters lie closest before the
/// others of their part.
fn matching<'a>(
    style: Matching,
    query: &str,
    candidates: impl Iterator<Item = &'a str>,
    skip_hidden: bool,
) -> Vec<usize> {
    if query.len() > QUERY_BYTES {
        return Vec::new();
    }
    let Some(sought) = Sought::new(style, query) else {
        return Vec::new();
    };
    let (mut exact, mut first, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for (index, text) in candidates.enumerate() {
        if skip_hidden && text.starts_with('.') {
            continue;
        }
        let Some(found) = sought.find(text) else {
            continue;
        };
        let part = if text.strip_suffix('/').unwrap_or(text) == query {
            &mut exact
        } else if found.begins {
            &mut first
        } else {
            &mut rest
        };
        part.push((found.spread, index));
    }
    for part in [&mut exact, &mut first, &mut rest] {
        // Sorting keeps the order given among those spread alike, as all are
        // unless the style is flex.
        part.sort_by_key(|&(spread, _)| spread);
    }
    let all = exact.into_iter().chain(first).chain(rest);
    all.map(|(_, index)| index).collect()
}

/// A query made ready to look for in candidates.
enum Sought<'a> {
    /// Words that must all be there, each with whether it matches either case.
    Words(Vec<(&'a str, bool)>),
    Prefix(&'a str, bool),
    Substring(&'a str, bool),
    Regexp(regex::Regex),
    Flex(&'a str, bool),
}

/// How a candidate matched.
struct Found {
    /// Whether it begins with what was sought.
    begins: bool,
    /// How many bytes the characters found reach over: less is better.
    spread: usize,
}

impl<'a> Sought<'a> {
    /// `None` if nothing can match: a regular expression that does not compile, as
    /// while it is half typed.
    fn new(style: Matching, query: &'a str) -> Option<Self> {
        let folds = |text: &str| !text.chars().any(char::is_uppercase);
        Some(match style {
            Matching::Words => {
                let mut words: Vec<(&str, bool)> = Vec::new();
                for word in query.split_whitespace() {
                    let word = (word, folds(word));
                    // Looking for a word twice finds nothing more.
                    if !words.contains(&word) {
                        words.push(word);
                    }
                }
                Sought::Words(words)
            }
            Matching::Prefix => Sought::Prefix(query, folds(query)),
            Matching::Substring => Sought::Substring(query, folds(query)),
            Matching::Flex => Sought::Flex(query, folds(query)),
            Matching::Regexp => {
                let regex = RegexBuilder::new(query)
                    .case_insensitive(!has_capital(query, Syntax::Regex))
                    .size_limit(PATTERN_BYTES)
                    .dfa_size_limit(PATTERN_BYTES)
                    .nest_limit(NESTING)
                    .build();
                Sought::Regexp(regex.ok()?)
            }
        })
    }

    fn find(&self, text: &str) -> Option<Found> {
        let found = |begins| Found { begins, spread: 0 };
        let cased = |fold: bool| match fold {
            true => Cow::Owned(text.to_lowercase()),
            false => Cow::Borrowed(text),
        };
        match self {
            Sought::Words(words) => {
                let folded = text.to_lowercase();
                let within = |&(word, fold): &(&str, bool)| {
                    if fold {
                        folded.contains(word)
                    } else {
                        text.contains(word)
                    }
                };
                let begins = words.first().is_some_and(|&(word, fold)| {
                    if fold {
                        folded.starts_with(word)
                    } else {
                        text.starts_with(word)
                    }
                });
                words.iter().all(within).then(|| found(begins))
            }
            &Sought::Prefix(query, fold) => cased(fold).starts_with(query).then(|| found(true)),
            &Sought::Substring(query, fold) => {
                let at = cased(fold).find(query)?;
                Some(found(at == 0))
            }
            Sought::Regexp(regex) => {
                let at = regex.find(text)?;
                Some(found(at.start() == 0))
            }
            &Sought::Flex(query, fold) => {
                let text = cased(fold);
                let (start, end) = closest(&text, query)?;
                Some(Found {
                    begins: start == 0 && text.starts_with(query),
                    spread: end - start,
                })
            }
        }
    }
}

/// Where the characters of `query` lie in `text`, in order: from the first place
/// they can all be found, narrowed to the latest start that still ends there.
fn closest(text: &str, query: &str) -> Option<(usize, usize)> {
    let mut rest = text.char_indices();
    let mut end = 0;
    for wanted in query.chars() {
        let (at, found) = rest.find(|&(_, c)| c == wanted)?;
        end = at + found.len_utf8();
    }
    let mut start = end;
    let mut back = text[..end].char_indices().rev();
    for wanted in query.chars().rev() {
        let (at, _) = back.find(|&(_, c)| c == wanted)?;
        start = at;
    }
    Some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_hold_every_word_and_those_beginning_with_the_first_come_first() {
        let all = ["undo-redo", "redo", "Redraw", "save-buffer", ".hidden"];
        let of = |query: &str, skip: bool| -> Vec<&str> {
            matching(Matching::Words, query, all.into_iter(), skip)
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
    fn each_style_matches_in_its_own_way() {
        let all = ["save-buffer", "buffer-save", "Save-All", "s-a-v-e", "slave"];
        let of = |style, query: &str| -> Vec<&str> {
            matching(style, query, all.into_iter(), false)
                .into_iter()
                .map(|index| all[index])
                .collect()
        };
        for style in Matching::ALL {
            assert_eq!(of(style, ""), all, "{style:?}");
        }
        assert_eq!(of(Matching::Prefix, "save"), ["save-buffer", "Save-All"]);
        assert_eq!(of(Matching::Prefix, "Save"), ["Save-All"]);
        assert_eq!(
            of(Matching::Substring, "save"),
            ["save-buffer", "Save-All", "buffer-save"]
        );
        assert!(of(Matching::Substring, "save buffer").is_empty());
        assert_eq!(
            of(Matching::Regexp, "^buf|all$"),
            ["buffer-save", "Save-All"]
        );
        assert_eq!(of(Matching::Regexp, "ALL"), [] as [&str; 0]);
        // Half typed.
        assert!(of(Matching::Regexp, "(sa").is_empty());
        // Those that begin with it, then the closest.
        assert_eq!(
            of(Matching::Flex, "save"),
            ["save-buffer", "Save-All", "buffer-save", "slave", "s-a-v-e"]
        );
        assert_eq!(of(Matching::Flex, "sb"), ["save-buffer"]);
    }

    #[test]
    fn flex_finds_the_closest_characters_that_end_first() {
        assert_eq!(closest("a-abc", "abc"), Some((2, 5)));
        assert_eq!(closest("ünï", "üï"), Some((0, 5)));
        assert_eq!(closest("abc", "ca"), None);
        assert_eq!(closest("abc", ""), Some((0, 0)));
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
            let found = matching(Matching::Words, query, all.into_iter(), false);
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
                ..Default::default()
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
    fn only_a_tilde_alone_or_before_a_slash_means_home() {
        let of = |typed| from_home(typed, "/home/me/");
        assert_eq!(of("~").as_deref(), Some("/home/me/"));
        assert_eq!(of("~/").as_deref(), Some("/home/me/"));
        assert_eq!(of("~/a/~b").as_deref(), Some("/home/me/a/~b"));
        for other in ["", "a", "~~", "~other", "a~", "/~/x", " ~"] {
            assert_eq!(of(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_very_long_query_matches_nothing() {
        let long = "a ".repeat(QUERY_BYTES / 2);
        assert_eq!(
            matching(Matching::Words, &long, ["a"].into_iter(), false),
            [0]
        );
        let longer = long + "a";
        assert!(matching(Matching::Words, &longer, ["a"].into_iter(), false).is_empty());
    }
}
