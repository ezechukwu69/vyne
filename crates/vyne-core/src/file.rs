//! What the core is told about files. Reading and writing them is done outside it.

use std::hash::{DefaultHasher, Hasher};
use std::path::PathBuf;

use crate::format::FileFormat;
use crate::text::Text;

/// Identifies a file's contents, so that a change made by another program can be
/// noticed. Only stamps made by the same program run compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    length: u64,
    hash: u64,
}

impl FileStamp {
    pub fn of(contents: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(contents);
        Self {
            length: contents.len() as u64,
            hash: hasher.finish(),
        }
    }
}

/// What reading a path found.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// The one name of the file, whatever spelling asked for it.
    pub path: PathBuf,
    /// `None` if there is no such file.
    pub file: Option<LoadedFile>,
    /// A copy of this file's text that an earlier run kept because it was not saved.
    pub recovery: Option<Text>,
}

/// What is at a path that is to be written to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The one name of the file, whatever spelling asked for it.
    pub path: PathBuf,
    /// Whether there is a file there.
    pub exists: bool,
}

/// One entry of a directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    /// Whether it is a directory, or a link to one.
    pub directory: bool,
    /// What a list shows beside it, such as its size and age, as whoever listed it
    /// found them. Empty if not known.
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct LoadedFile {
    pub text: Text,
    pub format: FileFormat,
    pub stamp: FileStamp,
}

/// What a write may replace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// There was no such file.
    Absent,
    /// The file as it was last read or written. A file since removed may be
    /// written again, since nothing would be lost.
    Same(FileStamp),
    /// Whatever is there: the user asked to overwrite it.
    Anything,
}

/// Why a file was not written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The file is not what the write expected to replace.
    Changed,
    Failed(String),
}
