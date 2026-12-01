//! What Git says of a file, as whoever runs it tells the editor, and the comparing of
//! a buffer's text with the file as last committed. See `docs/features/git.md`.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::compare::{self, Change};
use crate::text::Text;
use crate::{BufferId, RequestId};

/// The setting that says whether Git is asked about files and their changes shown.
pub const GIT_SETTING: &str = "git-indicators";

/// Longer texts are not compared.
pub const COMPARED_BYTES: usize = 4 << 20;

/// How a file stands in its repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitState {
    /// The last commit holds it.
    Committed,
    /// It is to be committed, and the last commit lacks it.
    Added,
    Untracked,
    Ignored,
}

impl GitState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Committed => "committed",
            Self::Added => "added",
            Self::Untracked => "untracked",
            Self::Ignored => "ignored",
        }
    }
}

/// What Git says of a file in a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitFile {
    /// The branch checked out, or where none is, the start of the commit's name.
    pub branch: String,
    pub state: GitState,
    /// The text changes are counted from: that of the last commit, or none for a file
    /// to be added. None where changes are not shown, as for a file Git does not
    /// track.
    pub base: Option<Text>,
    /// The repository's files that change when any of this does.
    pub watched: Vec<PathBuf>,
}

/// Work for another thread: comparing a buffer's text with its file's last commit.
#[derive(Clone, Debug)]
pub struct CompareJob {
    pub request: RequestId,
    pub buffer: BufferId,
    pub(crate) file: Arc<GitFile>,
    pub(crate) text: Text,
    pub(crate) dropped: Arc<AtomicBool>,
}

impl CompareJob {
    /// The changes, in order. Nothing if they are no longer wanted.
    pub fn run(&self) -> Option<Vec<Change>> {
        let stop = || self.dropped.load(Ordering::Relaxed);
        line_changes(&self.file, &self.text, &stop)
    }
}

/// What a comparison found, with what it compared.
#[derive(Debug, PartialEq, Eq)]
pub struct Comparison {
    pub file: Arc<GitFile>,
    pub text: Text,
    /// In order.
    pub changes: Vec<Change>,
}

/// How a change is marked beside a text: `added`, `changed`, `removed` for lines
/// gone from before the line it is marked on, or `removed-after` for lines gone from
/// the end, and that line, which for lines added or changed is their first.
pub fn change_mark(change: &Change, text: &Text) -> (&'static str, usize) {
    if !change.new.is_empty() {
        let kind = if change.old.is_empty() {
            "added"
        } else {
            "changed"
        };
        return (kind, change.new.start);
    }
    // A break at the end of the text starts no line that Git counts.
    let ends = text.line_range(text.line_count() - 1).is_empty();
    let lines = text.line_count() - usize::from(ends);
    match change.new.start < lines {
        true => ("removed", change.new.start),
        false => ("removed-after", lines.saturating_sub(1)),
    }
}

/// The bytes that these lines of a text take, with the break that ends each.
pub fn lines_bytes(text: &Text, lines: &Range<usize>) -> Range<usize> {
    let start = |line| match line < text.line_count() {
        true => text.line_range(line).start,
        false => text.len(),
    };
    start(lines.start)..start(lines.end)
}

/// How a text differs from the file's last commit: nothing there is to say where that
/// is not known or the texts are too long.
pub fn line_changes(file: &GitFile, text: &Text, stop: &dyn Fn() -> bool) -> Option<Vec<Change>> {
    let Some(base) = &file.base else {
        return Some(Vec::new());
    };
    if base.len() > COMPARED_BYTES || text.len() > COMPARED_BYTES {
        return Some(Vec::new());
    }
    let whole = |text: &Text| text.chunks().collect::<String>();
    compare::changes(&whole(base), &whole(text), stop)
}
