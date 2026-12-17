//! Language servers, as the core knows them: which buffers are documents of which,
//! and what the servers say of them. The processes are run outside, from the effects
//! given here; changes to a document's text reach them as every change does, in
//! [`crate::Effect::Changed`].

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

use regex::Regex;

use crate::buffer::{Buffer, Snapshot, Version};
use crate::change::Assoc;
use crate::editor::{BufferId, RequestId, SessionId};
use crate::file::FileStamp;
use crate::markdown::StyledLine;

/// The setting that lets language servers run.
pub const LANGUAGE_SERVERS_SETTING: &str = "language-servers";

/// A language server a script has declared.
#[derive(Clone, Debug)]
pub struct LanguageServer {
    pub name: String,
    /// The program and its arguments. With none, there is no server of this name.
    pub command: Vec<String>,
    /// The major modes it serves, each with what the protocol calls its language.
    pub modes: Vec<(String, String)>,
    /// It serves only the files whose whole path this matches.
    files: Option<Regex>,
    /// Files or directories that mark the root of a project.
    pub roots: Vec<String>,
    /// Its initialization options, as JSON. Empty without.
    pub options: String,
    /// What of its own it needs another server to answer.
    pub forward: Option<Forward>,
    /// What a user has set for it, as JSON. Empty without.
    pub settings: String,
    /// What a user has set over that, as JSON. Empty without.
    pub overrides: String,
    /// The parts of the protocol a user has it go without.
    pub disabled: Vec<String>,
    /// How much of its working it is asked to report, as the protocol calls it.
    /// Empty asks for none.
    pub trace: String,
}

/// The parts of the protocol a server can be spared, by what a user calls them.
pub const SERVER_FEATURES: [&str; 33] = [
    "experimental",
    "progress",
    "configuration",
    "workspace-folders",
    "diagnostics",
    "code-lens",
    "completion",
    "signature-help",
    "hover",
    "highlights",
    "code-action",
    "rename",
    "format",
    "commands",
    "definition",
    "declaration",
    "type-definition",
    "implementation",
    "references",
    "symbols",
    "did-save",
    "call-hierarchy",
    "type-hierarchy",
    "document-links",
    "monikers",
    "pull-diagnostics",
    "will-save",
    "semantic-tokens",
    "folding-ranges",
    "selection-ranges",
    "on-type-formatting",
    "linked-editing",
    "inlay-hints",
];

/// What a user sets about a declared server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerSetting {
    /// What it is told is set, as JSON.
    Settings(String),
    /// What is set over that, as JSON.
    Override(String),
    /// The parts of the protocol it goes without.
    Disabled(Vec<String>),
    /// How much of its working it reports.
    Trace(String),
}

/// Requests a server cannot answer itself, which it sends as a notification holding a
/// list of one list of a number, a command and its argument. The command is run on a
/// partner, and what that gives as its `body` is sent back with the number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forward {
    pub notification: String,
    /// The name of the server that runs the commands.
    pub partner: String,
    /// The command of the partner's that runs them.
    pub command: String,
    /// The notification the answer is sent as.
    pub reply: String,
}

impl LanguageServer {
    /// `files` is a regular expression, or empty for every file.
    pub fn new(
        name: String,
        command: Vec<String>,
        modes: Vec<(String, String)>,
        files: &str,
        roots: Vec<String>,
        options: String,
    ) -> Result<Self, String> {
        let files = (!files.is_empty()).then(|| Regex::new(files));
        let files = files.transpose().map_err(|error| error.to_string())?;
        Ok(Self {
            name,
            command,
            modes,
            files,
            roots,
            options,
            forward: None,
            settings: String::new(),
            overrides: String::new(),
            disabled: Vec::new(),
            trace: String::new(),
        })
    }

    /// What the protocol calls the language of a file in a major mode, if this
    /// server serves it.
    pub fn language(&self, mode: &str, path: &Path) -> Option<&str> {
        let (_, language) = self.modes.iter().find(|(served, _)| served == mode)?;
        let named = |files: &Regex| path.to_str().is_some_and(|path| files.is_match(path));
        (!self.command.is_empty() && self.files.as_ref().is_none_or(named)).then_some(language)
    }
}

/// How bad what a diagnostic says is, the worst first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

/// What a server says is wrong in a file that no buffer is open for. The line and
/// the column in bytes are from zero, as there is no text to make a range of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unopened {
    pub line: usize,
    pub column: usize,
    pub severity: Severity,
    pub message: String,
    pub source: String,
}

/// What a server says of a stretch of a buffer, counted in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub range: Range<usize>,
    pub severity: Severity,
    pub message: String,
    /// What found it, such as the name of a compiler. Empty without.
    pub source: String,
    /// What the finder calls it. Empty without.
    pub code: String,
    /// What it covers is never used.
    pub unused: bool,
    /// What it covers is not to be used any more.
    pub deprecated: bool,
}

/// What a linter says of a place, by line and by column in characters, both from one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub column: usize,
    /// "error", "warning", "information" or "hint"; anything else is a warning.
    pub severity: String,
    pub message: String,
    /// What the linter calls it. Empty without.
    pub code: String,
}

/// What a language server says a stretch of a buffer is, counted in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    /// The part of the syntax it is drawn as, such as `type`.
    pub kind: &'static str,
}

/// What a language server would write beside a line to say more of the code, such
/// as the type of a name, as it is to read at the end of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    /// The byte of the text it is about.
    pub offset: usize,
    pub text: String,
    /// What it reads as where it is, within the line.
    pub inline: String,
}

/// Something a language server offers beside a line, such as running a test there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lens {
    /// Where in the text it is offered.
    pub offset: usize,
    pub title: String,
    /// Tells this lens from the others, as [`DocumentJob::RunLens`] names it.
    pub key: u64,
}

/// A candidate for completing the word at the cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionItem {
    /// What is shown, and beside it.
    pub label: String,
    pub detail: String,
    /// What it puts in the text.
    pub insert: String,
    /// The places of that to fill in, in the order they are gone to: the first is
    /// left selected. A place is the ranges edited together. With none, the cursor
    /// ends after it.
    pub stops: Vec<Vec<Range<usize>>>,
    /// What the typed word is matched against.
    pub filter: String,
    /// The byte where what it replaces begins, if not where the word does.
    pub start: Option<usize>,
    /// Further changes it makes, in text before the word, such as an import.
    pub also: Vec<(Range<usize>, String)>,
    /// What it is, such as "function" or "file", if that is known.
    pub kind: &'static str,
    /// What is said of it, as Markdown. Empty if nothing is, or not yet.
    pub documentation: String,
    /// Tells it from the others to a server that may say more of it, or nought.
    pub key: u64,
}

/// The signature of a function being called, as a language server gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    pub label: String,
    /// The bytes of the label that name the argument being written, if it says.
    pub active: Option<Range<usize>>,
    /// A few rows about the argument being written.
    pub argument: Vec<StyledLine>,
    /// A few rows about the function.
    pub about: Vec<StyledLine>,
    /// The label and all that is said about it, in Markdown.
    pub whole: String,
    /// The other signatures of the name, in the order they are stepped through.
    pub others: Vec<SignatureHelp>,
}

impl SignatureHelp {
    /// The next of the signatures, with this one put after the rest.
    #[must_use]
    pub fn next(mut self) -> Self {
        if self.others.is_empty() {
            return self;
        }
        let mut next = self.others.remove(0);
        let mut others = std::mem::take(&mut self.others);
        others.push(self);
        next.others = others;
        next
    }
}

/// What may be asked of a language server about a place in a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Definition,
    Declaration,
    TypeDefinition,
    Implementation,
    References,
    Hover,
    /// Whether what is there can be renamed, and what it is called.
    PrepareRename,
    /// What can be done there, such as a fix for what is wrong.
    CodeActions,
    /// The symbols of the whole document.
    Symbols,
    /// Where else in the document what is there is used.
    Highlights,
    /// Where what is there is called from, and what it calls.
    IncomingCalls,
    OutgoingCalls,
    /// The types a type there is a kind of, and those that are a kind of it.
    Supertypes,
    Subtypes,
    /// Where the link there goes.
    Link,
    /// The name what is there goes by between projects.
    Moniker,
    /// The parts of the whole document that may be folded away.
    Folds,
    /// What is there, and then each larger part around it.
    Selections,
    /// What is there and the stretches that are to be edited along with it.
    LinkedRanges,
}

impl Query {
    /// Every question, each with the name a script knows it by.
    pub const ALL: [(Self, &'static str); 19] = [
        (Self::Definition, "definition"),
        (Self::Declaration, "declaration"),
        (Self::TypeDefinition, "type-definition"),
        (Self::Implementation, "implementation"),
        (Self::References, "references"),
        (Self::Hover, "hover"),
        (Self::PrepareRename, "prepare-rename"),
        (Self::CodeActions, "code-actions"),
        (Self::Symbols, "symbols"),
        (Self::Highlights, "highlights"),
        (Self::IncomingCalls, "incoming-calls"),
        (Self::OutgoingCalls, "outgoing-calls"),
        (Self::Supertypes, "supertypes"),
        (Self::Subtypes, "subtypes"),
        (Self::Link, "document-link"),
        (Self::Moniker, "moniker"),
        (Self::Folds, "folds"),
        (Self::Selections, "selections"),
        (Self::LinkedRanges, "linked-ranges"),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::ALL.iter().find(|(_, known)| *known == name);
        found.map(|&(query, _)| query)
    }
}

/// A place in a file that a server names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    /// Counted from one.
    pub line: usize,
    /// Bytes into the line.
    pub column: usize,
    /// What the line reads, if it could be read.
    pub text: String,
}

/// A symbol of a project that a language server found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSymbol {
    pub name: String,
    /// What it is, such as `function`.
    pub kind: &'static str,
    /// The name of what it is within, if the server says.
    pub within: String,
    pub at: Location,
}

/// A part of a document that has a name, as a language server lists them. The
/// places are bytes into the text that was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSymbol {
    pub name: String,
    /// What it is, such as `function`.
    pub kind: &'static str,
    /// How many other symbols it is within.
    pub depth: usize,
    pub range: Range<usize>,
    /// Where its name begins.
    pub at: usize,
}

/// What came of a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Places(Vec<Location>),
    /// What a server says of a place. Empty if it has nothing to say.
    Told(String),
    /// What a server offers to do.
    Offered(Vec<ServerOffer>),
    /// The symbols of a document, in order, each before those within it.
    Symbols(Vec<ServerSymbol>),
    /// Stretches of the text that was asked about, in bytes.
    Ranges(Vec<Range<usize>>),
    /// Why there is no answer, for the user to read.
    Failed(String),
}

/// Something a server offers to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerOffer {
    /// The number [`DocumentJob::RunAction`] knows it by.
    pub key: u64,
    /// What it reads.
    pub title: String,
    /// What sort of thing it is: "fix", "refactor", "source" or "other".
    pub kind: &'static str,
    /// What there is to say of it besides, if anything.
    pub note: String,
}

impl Answer {
    /// The answer as the command that asked is given it, or why there is none.
    pub(crate) fn data(self) -> Result<Vec<String>, String> {
        match self {
            Self::Places(places) => {
                let mut data = vec!["places".to_owned()];
                for place in places {
                    data.extend([
                        place.path.to_string_lossy().into_owned(),
                        place.line.to_string(),
                        place.column.to_string(),
                        place.text,
                    ]);
                }
                Ok(data)
            }
            Self::Told(told) => Ok(vec!["told".to_owned(), told]),
            Self::Offered(offered) => {
                let mut data = vec!["actions".to_owned()];
                for one in offered {
                    let kind = one.kind.to_owned();
                    data.extend([one.key.to_string(), one.title, kind, one.note]);
                }
                Ok(data)
            }
            Self::Symbols(symbols) => {
                let mut data = vec!["symbols".to_owned()];
                for one in symbols {
                    data.extend([one.name, one.kind.to_owned()]);
                    let places = [one.depth, one.range.start, one.range.end, one.at];
                    data.extend(places.map(|place| place.to_string()));
                }
                Ok(data)
            }
            Self::Ranges(ranges) => {
                let mut data = vec!["ranges".to_owned()];
                for one in ranges {
                    data.extend([one.start.to_string(), one.end.to_string()]);
                }
                Ok(data)
            }
            Self::Failed(why) => Err(why),
        }
    }
}

/// A change a language server asks for: from a position to another, each a line and
/// the characters into it, counted from zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub text: String,
}

/// The changes a server asks for in one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdit {
    pub path: PathBuf,
    /// The version of the buffer's text the positions are in, if the server has the
    /// buffer. Without one they are in the file, and so in a buffer with nothing
    /// unsaved.
    pub version: Option<Version>,
    pub edits: Vec<TextEdit>,
}

/// What a server asks to be done to a file, besides changing its text. The paths
/// hold no links but perhaps as their last part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOperation {
    /// Make an empty file. One that is there is left as it is, if either flag allows
    /// it; with `overwrite` its buffer is then given the new text alone.
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Delete {
        path: PathBuf,
        recursive: bool,
        ignore_if_not_exists: bool,
    },
}

/// A change made to a file: the path that was, none for a new file, and the path
/// that is, none for one deleted.
pub type FileChange = (Option<PathBuf>, Option<PathBuf>);

/// What came of a [`FileOperation`] that did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operated {
    /// Left as it was, as the operation allowed.
    Skipped,
    /// Done, with the stamp of the file it left, if it left one.
    Made(Option<FileStamp>),
}

/// Changes a server asks for, to be made all together or not at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerEdit {
    /// What the server says is to be agreed to first, a line for each. Changes with
    /// any are shown before they are made, whatever the user's settings.
    pub confirm: Vec<String>,
    pub files: Vec<FileEdit>,
    /// Done in this order once the text is changed. An edit of a file that one of
    /// these renames names it as it was before.
    pub operations: Vec<FileOperation>,
    /// Characters in positions are bytes, and otherwise UTF-16 units.
    pub utf8: bool,
}

/// What changes a server is to be asked to work out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rewriting {
    /// Give what is at a place another name.
    Rename { offset: usize, name: String },
    /// Lay out the text, or the part of it given, with indentation of this width.
    Format {
        range: Option<Range<usize>>,
        tab_size: usize,
        spaces: bool,
    },
}

/// What the outside world is to do about the documents of language servers.
#[derive(Clone, Debug)]
pub enum DocumentJob {
    /// A buffer is from this text on a document of these servers, each with what it
    /// calls the language. One open already has been closed first.
    Open {
        buffer: BufferId,
        path: PathBuf,
        snapshot: Snapshot,
        servers: Vec<(Arc<LanguageServer>, String)>,
    },
    /// Its file is about to be written, from the text of this version. The write
    /// waits for an [`crate::Event::ServerSaving`] of this request, which is to come
    /// soon whatever the servers do.
    Saving {
        request: RequestId,
        buffer: BufferId,
        version: Version,
    },
    /// Its file has been written.
    Saved { buffer: BufferId },
    /// Whether the hints of its servers are wanted. They are not until this says so,
    /// and are said again after each [`DocumentJob::Open`] where they are. The
    /// answers are [`crate::Event::InlayHints`].
    Hints { buffer: BufferId, wanted: bool },
    /// A character has just been typed before a place. A server that lays text out
    /// after it may answer with an [`crate::Event::TypedFormat`].
    TypedFormat {
        session: SessionId,
        buffer: BufferId,
        version: Version,
        offset: usize,
        typed: char,
        tab_size: usize,
        spaces: bool,
    },
    /// It is no longer a document. A buffer that is killed is only said to be
    /// [`crate::Effect::Closed`].
    Close { buffer: BufferId },
    /// Files have been made, renamed or deleted from within Vyne.
    FilesChanged(Vec<FileChange>),
    /// Files are about to be renamed or deleted from within Vyne. A server that asks
    /// to be asked may answer with changes, given as an
    /// [`crate::Event::ServerEdit`]. Once those are made or not, or without them, the
    /// answer is an [`crate::Event::TaskFinished`] for the command, whose data is
    /// "asked", what to say of the server's changes (nothing, or a clause that begins
    /// with a semicolon), and then `data`.
    FilesWillChange {
        session: SessionId,
        changes: Vec<FileChange>,
        command: String,
        data: Vec<String>,
    },
    /// Stop the servers of this document, and start them again.
    Restart { buffer: BufferId },
    /// Ask the servers of this document what is wrong in their whole project. What they
    /// say comes as [`crate::Event::Diagnostics`] and [`crate::Event::UnopenedDiagnostics`];
    /// one that cannot is said so, for everyone to read.
    WorkspaceDiagnostics { buffer: BufferId },
    /// Ask a server about a place in a document, in the text of this version. The
    /// answer is an [`crate::Event::ServerAnswered`] of this request.
    Ask {
        request: RequestId,
        buffer: BufferId,
        version: Version,
        offset: usize,
        query: Query,
    },
    /// The answer to a question is no longer wanted.
    Forget { request: RequestId },
    /// Ask a server of a document for the symbols of its project that match a query.
    /// The answer is an [`crate::Event::ProjectSymbols`] of this request.
    Search {
        request: RequestId,
        buffer: BufferId,
        query: String,
    },
    /// Ask for the signature of what is being called at a place, after typing the
    /// character given, if one was, or `again` while one is shown. It takes the place
    /// of the question it `replaces`, and is asked again too if a server still had
    /// that one. A server asked for none of these reasons, as it sees it, says there
    /// is none. The answer is an [`crate::Event::SignatureHelp`] of this request.
    Signature {
        request: RequestId,
        buffer: BufferId,
        version: Version,
        offset: usize,
        typed: Option<char>,
        again: bool,
        manual: bool,
        replaces: Option<RequestId>,
    },
    /// Ask what can complete the word that ends at a place, after typing the
    /// character given, if one was. `word` says that there is a word or a name to
    /// complete, or that a command asked; without it a server is asked only after a
    /// character it asks to be asked after. `more` says that its last answer was not
    /// the whole of it. It takes the place of the question it `replaces`. The answer
    /// is an [`crate::Event::ServerCompletions`] of this request.
    Complete {
        request: RequestId,
        buffer: BufferId,
        version: Version,
        offset: usize,
        typed: Option<char>,
        word: bool,
        more: bool,
        replaces: Option<RequestId>,
    },
    /// Ask the server that offered a candidate what more it says of it, answered as
    /// an [`crate::Event::ServerExplained`] of this request.
    Explain { request: RequestId, key: u64 },
    /// Have the server carry out what a code lens of this document offers.
    RunLens {
        session: SessionId,
        buffer: BufferId,
        key: u64,
    },
    /// Ask a server to work out changes, from the text of a version. They come back
    /// as an [`crate::Event::ServerEdit`] for the session and the command, as does
    /// why there are none.
    Rewrite {
        session: SessionId,
        command: String,
        buffer: BufferId,
        version: Version,
        ask: Rewriting,
    },
    /// Carry out the code action of this document that a server gave this number.
    RunAction {
        session: SessionId,
        buffer: BufferId,
        key: u64,
    },
    /// What came of the changes of an [`crate::Event::ServerEdit`] of this number:
    /// why none were made, if none were.
    Edited { token: u64, failed: Option<String> },
    /// What was chosen of what an [`crate::Event::ServerQuestion`] of this number
    /// offered, if anything was.
    Chosen { token: u64, title: Option<String> },
    /// Put a server's question that is yet to be answered to a session, as an
    /// [`crate::Event::ServerQuestion`], which offers nothing if there is none.
    Waiting { session: SessionId },
}

/// What a buffer was when it was last decided whether it is a document.
#[derive(Debug, Default)]
struct Decided {
    path: PathBuf,
    mode: Option<String>,
    generation: u64,
    enabled: bool,
}

#[derive(Debug, Default)]
struct Document {
    decided: Decided,
    served: bool,
    /// The names of the servers it was given to.
    servers: Vec<String>,
    /// What each server said last, in the text of this version.
    diagnostics: BTreeMap<String, (Version, Vec<Diagnostic>)>,
    /// What each server offers, in the same way.
    lenses: BTreeMap<String, (Version, Vec<Lens>)>,
    /// What each server says the parts of the text are, in the same way.
    tokens: BTreeMap<String, (Version, Vec<Token>)>,
    /// What each server would write beside lines, in the same way.
    hints: BTreeMap<String, (Version, Vec<InlayHint>)>,
    /// Whether its servers were last told that hints are wanted.
    hinted: bool,
}

/// Servers declared as alternatives for one language, by name in the order they are
/// tried, and what the user has set about them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Group {
    names: Vec<String>,
    /// The one the user names outright. Empty goes by the order.
    named: String,
    /// Whether every one found is run, not the first.
    together: bool,
}

/// Which of each group's servers run, and why, as of a generation.
#[derive(Debug, Default)]
pub(crate) struct Choice {
    /// The servers of groups that are not run.
    skipped: BTreeSet<String>,
    /// What is said of each group and its candidates, for the user.
    pub(crate) lines: Arc<Vec<String>>,
    /// Each declared server: its name, its program, "alternative" if a group does not
    /// run it or else nothing, then the major modes it serves.
    pub(crate) servers: Arc<Vec<Vec<String>>>,
}

/// Whether a program is where the shell would find it, in `path` or else in `PATH`.
fn on_path(program: &str, path: Option<&OsString>) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let paths = path.cloned().or_else(|| std::env::var_os("PATH"));
    paths.is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

#[derive(Debug, Default)]
pub(crate) struct Languages {
    groups: BTreeMap<String, Group>,
    /// Where programs are looked for in place of `PATH`: for tests.
    pub(crate) path: Option<OsString>,
    /// What was chosen of the groups, as of a generation.
    choice: Mutex<Option<(u64, Arc<Choice>)>>,
    /// What each linter found last in a buffer, in the text of a version. Kept apart
    /// from the documents: a buffer needs no server to be linted.
    linted: BTreeMap<BufferId, BTreeMap<String, (Version, Vec<Diagnostic>)>>,
    /// What each server says of files no buffer is open for, by file and server.
    pub(crate) unopened: BTreeMap<(PathBuf, String), Vec<Unopened>>,
    servers: BTreeMap<String, Arc<LanguageServer>>,
    /// Counts the declarations, so that buffers are decided on again after one.
    generation: u64,
    documents: BTreeMap<BufferId, Document>,
}

impl Languages {
    pub(crate) fn declare(&mut self, mut server: LanguageServer) {
        if let Some(before) = self.servers.get(&server.name) {
            server.overrides.clone_from(&before.overrides);
            server.disabled.clone_from(&before.disabled);
            server.trace.clone_from(&before.trace);
        }
        self.generation += 1;
        self.servers.insert(server.name.clone(), Arc::new(server));
    }

    /// Declares servers, by name, as alternatives for one language, in the order they
    /// are tried, in place of any group of the name.
    pub(crate) fn declare_group(&mut self, name: String, names: Vec<String>) {
        let group = self.groups.entry(name).or_default();
        group.names = names;
        self.generation += 1;
    }

    /// The names of the groups.
    pub(crate) fn group_names(&self) -> Vec<String> {
        self.groups.keys().cloned().collect()
    }

    /// What the user has set about a group: the server named outright, if any, and
    /// whether all those found run.
    pub(crate) fn set_group(&mut self, name: &str, named: &str, together: bool) {
        if let Some(group) = self.groups.get_mut(name)
            && (group.named != named || group.together != together)
        {
            named.clone_into(&mut group.named);
            group.together = together;
            self.generation += 1;
        }
    }

    /// Which servers of the groups run, and why.
    pub(crate) fn choice(&self) -> Arc<Choice> {
        let mut kept = self
            .choice
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match &*kept {
            Some((generation, choice)) if *generation == self.generation => Arc::clone(choice),
            _ => {
                let choice = Arc::new(self.choose());
                *kept = Some((self.generation, Arc::clone(&choice)));
                choice
            }
        }
    }

    fn choose(&self) -> Choice {
        let mut choice = Choice::default();
        let mut lines = Vec::new();
        for (group, set) in &self.groups {
            let declared = set.names.iter().map(String::as_str).filter(|name| {
                self.servers
                    .get(*name)
                    .is_some_and(|server| !server.command.is_empty())
            });
            let declared: Vec<&str> = declared.collect();
            let found = |name: &str| {
                let program = self.servers[name].command.first();
                program.is_some_and(|program| on_path(program, self.path.as_ref()))
            };
            let order = set.names.join(", ");
            let named = declared.contains(&set.named.as_str());
            let (run, why): (Vec<&str>, String) = if named {
                (
                    vec![set.named.as_str()],
                    format!("named by the setting {group}-language-server"),
                )
            } else {
                let on: Vec<&str> = declared
                    .iter()
                    .copied()
                    .filter(|name| found(name))
                    .collect();
                let wrong = if set.named.is_empty() {
                    String::new()
                } else {
                    format!("{} is no candidate, so ", set.named)
                };
                if on.is_empty() {
                    (
                        on,
                        format!("{wrong}none of {order} is on PATH, so none is run"),
                    )
                } else if set.together {
                    let why = format!(
                        "{wrong}all of {order} that are on PATH, by {group}-language-servers-together"
                    );
                    (on, why)
                } else {
                    let why = format!("{wrong}the first of {order} that is on PATH");
                    (on[..1].to_vec(), why)
                }
            };
            lines.push(format!("{group}: {}, {why}", run.join(" and ")));
            for name in &set.names {
                let state = if run.contains(&name.as_str()) {
                    "run"
                } else if !declared.contains(&name.as_str()) {
                    "not declared"
                } else if found(name) {
                    "on PATH, not run"
                } else {
                    "not on PATH"
                };
                lines.push(format!("  {name}: {state}"));
                if !run.contains(&name.as_str()) {
                    choice.skipped.insert(name.clone());
                }
            }
        }
        choice.lines = Arc::new(lines);
        let declared = self
            .servers
            .values()
            .filter(|server| !server.command.is_empty());
        let rows = declared.map(|server| {
            let skipped = choice.skipped.contains(&server.name);
            let mut row = vec![
                server.name.clone(),
                server.command[0].clone(),
                if skipped { "alternative" } else { "" }.to_owned(),
            ];
            row.extend(server.modes.iter().map(|(mode, _)| mode.clone()));
            row
        });
        choice.servers = Arc::new(rows.collect());
        choice
    }

    /// Has requests of a declared server's answered by another. Says whether there
    /// is a server of the name.
    pub(crate) fn forward(&mut self, name: &str, forward: Forward) -> bool {
        let Some(server) = self.servers.get_mut(name) else {
            return false;
        };
        self.generation += 1;
        Arc::make_mut(server).forward = Some(forward);
        true
    }

    /// Sets something about a declared server. Says whether there is a server of
    /// the name.
    pub(crate) fn set(&mut self, name: &str, setting: ServerSetting) -> bool {
        let Some(server) = self.servers.get_mut(name) else {
            return false;
        };
        let mut set = LanguageServer::clone(server);
        match setting {
            ServerSetting::Settings(written) => set.settings = written,
            ServerSetting::Override(written) => set.overrides = written,
            ServerSetting::Disabled(features) => set.disabled = features,
            ServerSetting::Trace(level) => set.trace = level,
        }
        // One that is told the same goes on as it is.
        let told = |one: &LanguageServer| {
            let set = [&one.settings, &one.overrides, &one.trace];
            (set.map(String::clone), one.disabled.clone())
        };
        if told(&set) != told(server) {
            self.generation += 1;
            *server = Arc::new(set);
        }
        true
    }

    /// Forgets the buffers that are no longer there.
    pub(crate) fn retain(&mut self, there: impl Fn(BufferId) -> bool) {
        self.documents.retain(|&buffer, _| there(buffer));
        self.linted.retain(|&buffer, _| there(buffer));
    }

    /// Decides whether a buffer of a file is a document, if anything that counts has
    /// changed, and brings what was said of it up to its text.
    pub(crate) fn settle(
        &mut self,
        id: BufferId,
        buffer: &Buffer,
        path: Option<&Path>,
        mode: Option<&str>,
        enabled: bool,
        hinted: bool,
    ) -> impl Iterator<Item = DocumentJob> + use<> {
        let mut jobs = [None, None, None];
        if !self.servers.is_empty() {
            let choice = self.choice();
            let document = self.documents.entry(id).or_default();
            let decided = &document.decided;
            let path = path.unwrap_or(Path::new(""));
            if decided.path != path
                || decided.mode.as_deref() != mode
                || decided.generation != self.generation
                || decided.enabled != enabled
            {
                document.decided = Decided {
                    path: path.to_owned(),
                    mode: mode.map(str::to_owned),
                    generation: self.generation,
                    enabled,
                };
                let serving = self.servers.values().filter_map(|server| {
                    if choice.skipped.contains(&server.name) {
                        return None;
                    }
                    // A server here cannot read another machine's files.
                    let here =
                        !path.as_os_str().is_empty() && crate::remote::Name::of(path).is_none();
                    let mode = mode.filter(|_| enabled && here)?;
                    let language = server.language(mode, path)?;
                    Some((Arc::clone(server), language.to_owned()))
                });
                let servers: Vec<_> = serving.collect();
                if document.served {
                    jobs[0] = Some(DocumentJob::Close { buffer: id });
                    document.diagnostics.clear();
                    document.lenses.clear();
                    document.tokens.clear();
                    document.hints.clear();
                    document.hinted = false;
                }
                document.served = !servers.is_empty();
                let names = servers.iter().map(|(server, _)| server.name.clone());
                document.servers = names.collect();
                if document.served {
                    jobs[1] = Some(DocumentJob::Open {
                        buffer: id,
                        path: path.to_owned(),
                        snapshot: buffer.snapshot(),
                        servers,
                    });
                }
            }
            for (version, diagnostics) in document.diagnostics.values_mut() {
                if !rebase(buffer, *version, diagnostics) {
                    diagnostics.clear();
                }
                *version = buffer.version();
            }
            for (version, tokens) in document.tokens.values_mut() {
                if !stretch(buffer, *version, tokens) {
                    tokens.clear();
                }
                *version = buffer.version();
            }
            for (version, lenses) in document.lenses.values_mut() {
                if !shift(buffer, *version, lenses) {
                    lenses.clear();
                }
                *version = buffer.version();
            }
            for (version, hints) in document.hints.values_mut() {
                if !slide(buffer, *version, hints) {
                    hints.clear();
                }
                *version = buffer.version();
            }
            let hinted = hinted && document.served;
            if document.hinted != hinted {
                document.hinted = hinted;
                if !hinted {
                    document.hints.clear();
                }
                jobs[2] = Some(DocumentJob::Hints {
                    buffer: id,
                    wanted: hinted,
                });
            }
        }
        jobs.into_iter().flatten()
    }

    /// Has a document closed and opened again with its text as it is.
    pub(crate) fn decide_again(&mut self, buffer: BufferId) {
        // Programs may have been installed since.
        *self
            .choice
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        if let Some(document) = self.documents.get_mut(&buffer) {
            document.decided = Decided::default();
        }
    }

    pub(crate) fn is_document(&self, buffer: BufferId) -> bool {
        let document = self.documents.get(&buffer);
        document.is_some_and(|document| document.served)
    }

    /// The names of the language servers a buffer is a document of.
    pub(crate) fn servers_of(&self, buffer: BufferId) -> Vec<String> {
        let document = self.documents.get(&buffer);
        document.map_or_else(Vec::new, |document| document.servers.clone())
    }

    /// Takes in all that a server now says of a buffer, found in the text of a
    /// version. What was said of a text no longer known is dropped.
    pub(crate) fn report(
        &mut self,
        id: BufferId,
        buffer: &Buffer,
        server: String,
        version: Version,
        mut diagnostics: Vec<Diagnostic>,
    ) {
        let Some(document) = self.documents.get_mut(&id).filter(|one| one.served) else {
            return;
        };
        if !rebase(buffer, version, &mut diagnostics) {
            return;
        }
        let text = buffer.text();
        for one in &mut diagnostics {
            // What a server makes of positions is not to be trusted.
            let start = text.floor_char_boundary(one.range.start);
            one.range = start..text.floor_char_boundary(one.range.end).max(start);
        }
        let said = (buffer.version(), diagnostics);
        document.diagnostics.insert(server, said);
    }

    /// Takes in all that a linter found in the text a buffer now has.
    pub(crate) fn lint(
        &mut self,
        id: BufferId,
        buffer: &Buffer,
        source: String,
        found: Vec<Diagnostic>,
    ) {
        let said = (buffer.version(), found);
        self.linted.entry(id).or_default().insert(source, said);
    }

    /// Takes in all the lenses a server now offers for a buffer, found in the text
    /// of a version.
    pub(crate) fn report_lenses(
        &mut self,
        id: BufferId,
        buffer: &Buffer,
        server: String,
        version: Version,
        mut lenses: Vec<Lens>,
    ) {
        let Some(document) = self.documents.get_mut(&id).filter(|one| one.served) else {
            return;
        };
        if !shift(buffer, version, &mut lenses) {
            return;
        }
        for one in &mut lenses {
            one.offset = buffer.text().floor_char_boundary(one.offset);
        }
        let offered = (buffer.version(), lenses);
        document.lenses.insert(server, offered);
    }

    /// Takes in all that a server now says the parts of a buffer are, in the order
    /// of the text of a version.
    pub(crate) fn report_tokens(
        &mut self,
        id: BufferId,
        buffer: &Buffer,
        server: String,
        version: Version,
        mut tokens: Vec<Token>,
    ) {
        let Some(document) = self.documents.get_mut(&id).filter(|one| one.served) else {
            return;
        };
        if !stretch(buffer, version, &mut tokens) {
            return;
        }
        let text = buffer.text();
        for one in &mut tokens {
            let start = text.floor_char_boundary(one.range.start);
            one.range = start..text.floor_char_boundary(one.range.end).max(start);
        }
        let said = (buffer.version(), tokens);
        document.tokens.insert(server, said);
    }

    /// What the servers say the parts within a stretch of a buffer are.
    pub(crate) fn tokens(
        &self,
        id: BufferId,
        buffer: &Buffer,
        within: Range<usize>,
    ) -> impl Iterator<Item = &Token> {
        let said = self.documents.get(&id).into_iter();
        let said = said.flat_map(|one| one.tokens.values());
        // They are brought up to the text as the documents are settled.
        let current = said.filter(move |(version, _)| *version == buffer.version());
        current.flat_map(move |(_, tokens)| {
            let from = tokens.partition_point(|one| one.range.end <= within.start);
            let end = within.end;
            tokens[from..]
                .iter()
                .take_while(move |one| one.range.start < end)
        })
    }

    /// Takes in all that a server would now write beside the lines of a buffer, in
    /// the text of a version.
    pub(crate) fn report_hints(
        &mut self,
        id: BufferId,
        buffer: &Buffer,
        server: String,
        version: Version,
        mut hints: Vec<InlayHint>,
    ) {
        let wanted = |one: &&mut Document| one.served && one.hinted;
        let Some(document) = self.documents.get_mut(&id).filter(wanted) else {
            return;
        };
        if !slide(buffer, version, &mut hints) {
            return;
        }
        for one in &mut hints {
            one.offset = buffer.text().floor_char_boundary(one.offset);
        }
        let said = (buffer.version(), hints);
        document.hints.insert(server, said);
    }

    /// What the servers would write beside the lines of a buffer, in the order of
    /// the text, as [`Self::diagnostics`] has it.
    pub(crate) fn hints(&self, id: BufferId, buffer: &Buffer) -> Vec<Cow<'_, InlayHint>> {
        let said = self.documents.get(&id).into_iter();
        let said = said.flat_map(|one| one.hints.values());
        let mut all: Vec<_> = said
            .flat_map(|(version, hints)| current(buffer, *version, hints, slide))
            .collect();
        all.sort_by_key(|one| one.offset);
        all
    }

    /// What the servers offer in a buffer, in the order of the text, as
    /// [`Self::diagnostics`] has it.
    pub(crate) fn lenses(&self, id: BufferId, buffer: &Buffer) -> Vec<Cow<'_, Lens>> {
        let offered = self.documents.get(&id);
        let offered = offered.into_iter().flat_map(|one| one.lenses.values());
        let mut all: Vec<_> = offered
            .flat_map(|(version, lenses)| current(buffer, *version, lenses, shift))
            .collect();
        all.sort_by_key(|one| (one.offset, one.key));
        all
    }

    /// Makes a buffer a document with something said of it, with no server to say so.
    #[cfg(test)]
    pub(crate) fn pretend(&mut self, id: BufferId, buffer: &Buffer, said: Vec<Diagnostic>) {
        self.documents.entry(id).or_default().served = true;
        self.report(id, buffer, "s".to_owned(), buffer.version(), said);
    }

    /// What the servers say of a buffer, in the order of the text, at its places in
    /// the text as it now is: it may have changed since the documents were settled.
    pub(crate) fn diagnostics(&self, id: BufferId, buffer: &Buffer) -> Vec<Cow<'_, Diagnostic>> {
        let said = self.documents.get(&id);
        let said = said.into_iter().flat_map(|one| one.diagnostics.values());
        let linted = self.linted.get(&id).into_iter().flat_map(BTreeMap::values);
        let said = said.chain(linted);
        let mut all: Vec<_> = said
            .flat_map(|(version, diagnostics)| current(buffer, *version, diagnostics, rebase))
            .collect();
        let place = |one: &Diagnostic| (one.range.start, one.severity, one.range.end);
        all.sort_by(|a, b| (place(a), &a.message).cmp(&(place(b), &b.message)));
        // One found twice, as by a server that both sends and answers, is one.
        all.dedup_by(|a, b| place(a) == place(b) && a.message == b.message);
        all
    }
}

/// What was found in the text of a version, moved to where it is now. Nothing, if
/// the changes since are no longer known.
fn current<'a, T: Clone>(
    buffer: &Buffer,
    version: Version,
    found: &'a [T],
    moved: fn(&Buffer, Version, &mut [T]) -> bool,
) -> Vec<Cow<'a, T>> {
    if version == buffer.version() {
        return found.iter().map(Cow::Borrowed).collect();
    }
    let mut now = found.to_vec();
    if !moved(buffer, version, &mut now) {
        return Vec::new();
    }
    now.into_iter().map(Cow::Owned).collect()
}

/// Moves ranges of the text of a version to where they are now, and says whether
/// the changes since are still known.
fn rebase(buffer: &Buffer, version: Version, diagnostics: &mut [Diagnostic]) -> bool {
    let Some(since) = buffer.since(version) else {
        return false;
    };
    for (_, changes) in since {
        for one in &mut *diagnostics {
            let start = changes.map_offset(one.range.start, Assoc::After);
            let end = changes.map_offset(one.range.end, Assoc::Before);
            one.range = start..end.max(start);
        }
    }
    true
}

/// Moves tokens of the text of a version to where they are now, as [`rebase`] does.
fn stretch(buffer: &Buffer, version: Version, tokens: &mut [Token]) -> bool {
    let Some(since) = buffer.since(version) else {
        return false;
    };
    for (_, changes) in since {
        for one in &mut *tokens {
            let start = changes.map_offset(one.range.start, Assoc::After);
            let end = changes.map_offset(one.range.end, Assoc::Before);
            one.range = start..end.max(start);
        }
    }
    true
}

/// Moves lenses of the text of a version to where they are now, as [`rebase`] does.
fn shift(buffer: &Buffer, version: Version, lenses: &mut [Lens]) -> bool {
    let Some(since) = buffer.since(version) else {
        return false;
    };
    for (_, changes) in since {
        for one in &mut *lenses {
            one.offset = changes.map_offset(one.offset, Assoc::After);
        }
    }
    true
}

/// Moves hints of the text of a version to where they are now, as [`rebase`] does.
fn slide(buffer: &Buffer, version: Version, hints: &mut [InlayHint]) -> bool {
    let Some(since) = buffer.since(version) else {
        return false;
    };
    for (_, changes) in since {
        for one in &mut *hints {
            one.offset = changes.map_offset(one.offset, Assoc::Before);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Text;

    #[test]
    fn a_server_serves_its_modes_and_only_the_files_its_pattern_matches() {
        let server = |command: &[&str], files: &str| {
            let command = command.iter().map(|&word| word.to_owned()).collect();
            let modes = vec![("rust-mode".to_owned(), "rust".to_owned())];
            let name = "s".to_owned();
            LanguageServer::new(name, command, modes, files, Vec::new(), String::new())
        };
        let some = server(&["s"], "/src/").unwrap();
        let of = |mode: &str, path: &str| some.language(mode, Path::new(path));
        assert_eq!(of("rust-mode", "/p/src/a.rs"), Some("rust"));
        assert_eq!(of("rust-mode", "/p/a.rs"), None);
        assert_eq!(of("c-mode", "/p/src/a.c"), None);
        let none = server(&[], "").unwrap();
        assert_eq!(none.language("rust-mode", Path::new("/a.rs")), None);
        assert!(server(&["s"], "(").is_err());
    }

    #[test]
    fn what_is_found_twice_is_shown_once() {
        let mut languages = Languages::default();
        let buffer = Buffer::new(Text::from("one two"), Default::default());
        let id = BufferId(1);
        languages.documents.entry(id).or_default().served = true;
        let found = |source: &str, message: &str| Diagnostic {
            range: 0..3,
            severity: Severity::Error,
            message: message.to_owned(),
            source: source.to_owned(),
            code: String::new(),
            unused: false,
            deprecated: false,
        };
        let version = buffer.version();
        let sent = vec![found("a", "same"), found("a", "own")];
        languages.report(id, &buffer, "s".to_owned(), version, sent);
        let asked = vec![found("b", "same")];
        languages.report(id, &buffer, "s (asked)".to_owned(), version, asked);
        let shown = languages.diagnostics(id, &buffer);
        let said: Vec<_> = shown.iter().map(|one| one.message.as_str()).collect();
        assert_eq!(said, ["own", "same"]);
    }

    #[test]
    fn a_document_decided_again_is_closed_and_opened() {
        let command = vec!["s".to_owned()];
        let modes = vec![("rust-mode".to_owned(), "rust".to_owned())];
        let name = "s".to_owned();
        let server = LanguageServer::new(name, command, modes, "", Vec::new(), String::new());
        let mut languages = Languages::default();
        languages.declare(server.unwrap());
        let buffer = Buffer::new(Text::from("a"), Default::default());
        let id = BufferId(1);
        let settle = |languages: &mut Languages| {
            let path = Some(Path::new("/a.rs"));
            let jobs = languages.settle(id, &buffer, path, Some("rust-mode"), true, false);
            jobs.map(|job| match job {
                DocumentJob::Open { .. } => "open",
                DocumentJob::Close { .. } => "close",
                _ => "other",
            })
            .collect::<Vec<_>>()
        };
        assert_eq!(settle(&mut languages), ["open"]);
        assert!(settle(&mut languages).is_empty());
        languages.decide_again(id);
        assert_eq!(settle(&mut languages), ["close", "open"]);
    }

    /// Servers `ty`, `pyrefly` and `pyright` as alternatives, with fake programs in a
    /// directory of the ones named.
    fn alternatives(installed: &[&str]) -> (Languages, std::path::PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "vyne-alternatives-{}-{}",
            std::process::id(),
            installed.join("-")
        ));
        std::fs::create_dir_all(&directory).unwrap();
        for program in installed {
            std::fs::write(directory.join(program), "").unwrap();
        }
        let mut languages = Languages::default();
        for name in ["ty", "pyrefly", "pyright"] {
            let modes = vec![("python-mode".to_owned(), "python".to_owned())];
            let command = vec![name.to_owned()];
            let server =
                LanguageServer::new(name.to_owned(), command, modes, "", vec![], String::new());
            languages.declare(server.unwrap());
        }
        let names = ["ty", "pyrefly", "pyright"].map(str::to_owned).to_vec();
        languages.declare_group("python".to_owned(), names);
        languages.path = Some(directory.clone().into_os_string());
        (languages, directory)
    }

    fn started(languages: &mut Languages) -> Vec<String> {
        let buffer = Buffer::new(Text::from("a"), Default::default());
        let path = Some(Path::new("/a.py"));
        let mut jobs =
            languages.settle(BufferId(1), &buffer, path, Some("python-mode"), true, false);
        let opened = jobs.find_map(|job| match job {
            DocumentJob::Open { servers, .. } => Some(servers),
            _ => None,
        });
        let servers = opened.unwrap_or_default();
        servers
            .iter()
            .map(|(server, _)| server.name.clone())
            .collect()
    }

    #[test]
    fn the_first_alternative_on_the_path_starts_in_the_order_declared() {
        let (mut languages, directory) = alternatives(&["pyrefly", "pyright"]);
        assert_eq!(started(&mut languages), ["pyrefly"]);
        let lines = languages.choice().lines.clone();
        assert_eq!(
            lines[0],
            "python: pyrefly, the first of ty, pyrefly, pyright that is on PATH"
        );
        assert_eq!(lines[1], "  ty: not on PATH");
        assert_eq!(lines[3], "  pyright: on PATH, not run");
        let servers = languages.choice().servers.clone();
        let row = |name: &str| servers.iter().find(|row| row[0] == name).unwrap().clone();
        assert_eq!(row("pyrefly"), ["pyrefly", "pyrefly", "", "python-mode"]);
        assert_eq!(row("pyright")[2], "alternative");
        let order = ["pyright", "ty", "pyrefly"].map(str::to_owned).to_vec();
        languages.declare_group("python".to_owned(), order);
        assert_eq!(started(&mut languages), ["pyright"]);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_named_alternative_runs_and_all_found_run_when_asked() {
        let (mut languages, directory) = alternatives(&["ty", "pyright"]);
        languages.set_group("python", "pyright", false);
        assert_eq!(started(&mut languages), ["pyright"]);
        assert!(
            languages.choice().lines[0].contains("named by the setting python-language-server")
        );
        languages.set_group("python", "", true);
        assert_eq!(started(&mut languages), ["pyright", "ty"]);
        languages.set_group("python", "missing", false);
        assert_eq!(started(&mut languages), ["ty"]);
        assert!(languages.choice().lines[0].starts_with("python: ty, missing is no candidate"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn none_runs_when_no_alternative_is_on_the_path() {
        let (mut languages, directory) = alternatives(&[]);
        assert!(started(&mut languages).is_empty());
        assert!(languages.choice().lines[0].contains("none of ty, pyrefly, pyright is on PATH"));
        std::fs::remove_dir_all(directory).unwrap();
    }
}
