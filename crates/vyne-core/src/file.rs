//! What the core is told about files. Reading and writing them is done outside it.

use std::hash::{DefaultHasher, Hasher};
use std::path::PathBuf;
use std::time::Duration;

use crate::format::FileFormat;
use crate::style::Setting;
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
    /// The settings `.editorconfig` files give it.
    /// Boxed to keep `Event` small.
    pub settings: Box<[(String, Setting)]>,
    /// The format to write it in if there is no file yet.
    pub new_format: FileFormat,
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

/// A size in the largest unit it fills, in steps of 1,000.
pub fn size_text(bytes: u64) -> String {
    if bytes < 1_000 {
        return format!("{bytes} B");
    }
    let mut tenths = bytes / 100;
    for unit in ["kB", "MB", "GB"] {
        if tenths < 10_000 {
            return format!("{}.{} {unit}", tenths / 10, tenths % 10);
        }
        tenths /= 1_000;
    }
    format!("{}.{} TB", tenths / 10, tenths % 10)
}

/// How long ago something was, in the largest unit it fills.
pub fn age_text(since: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let seconds = since.as_secs();
    let (count, unit) = match seconds {
        0..MINUTE => return "just now".to_owned(),
        MINUTE..HOUR => (seconds / MINUTE, "minute"),
        HOUR..DAY => (seconds / HOUR, "hour"),
        _ if seconds < 60 * DAY => (seconds / DAY, "day"),
        _ if seconds < 730 * DAY => (seconds / (30 * DAY), "month"),
        _ => (seconds / (365 * DAY), "year"),
    };
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{s} ago")
}

/// Where Vyne keeps what is its own to keep: the directory given to
/// [`keep_state_in`], else `VYNE_STATE_DIR`, else `vyne` under `XDG_STATE_HOME`, else
/// under the home directory. `None` without any.
pub fn state_directory() -> Option<PathBuf> {
    if let Some(kept) = KEPT_STATE.get() {
        return Some(kept.clone());
    }
    own_directory("VYNE_STATE_DIR", "XDG_STATE_HOME", ".local/state/vyne")
}

static KEPT_STATE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keeps this process's state in `directory` from now on, whatever the environment says:
/// for tests, which must not write to the user's own. The first directory given stays.
pub fn keep_state_in(directory: PathBuf) {
    let _ = KEPT_STATE.set(directory);
}

/// Where Vyne keeps what it fetches for the user, such as packages: `VYNE_DATA_DIR`,
/// else `vyne` under `XDG_DATA_HOME`, else under the home directory. `None` without
/// any.
pub fn data_directory() -> Option<PathBuf> {
    own_directory("VYNE_DATA_DIR", "XDG_DATA_HOME", ".local/share/vyne")
}

fn own_directory(own: &str, shared: &str, under_home: &str) -> Option<PathBuf> {
    // A relative path would depend on where the program happened to be started.
    let set = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    set(own)
        .or_else(|| Some(set(shared)?.join("vyne")))
        .or_else(|| Some(set("HOME")?.join(under_home)))
}

#[cfg(test)]
mod notes {
    use super::*;

    #[test]
    fn sizes_and_ages_are_said_in_the_largest_unit_they_fill() {
        let sizes = [
            (0, "0 B"),
            (999, "999 B"),
            (1_000, "1.0 kB"),
            (999_999, "999.9 kB"),
            (1_000_000, "1.0 MB"),
            (2_500_000_000, "2.5 GB"),
            (3_000_000_000_000, "3.0 TB"),
        ];
        for (bytes, said) in sizes {
            assert_eq!(size_text(bytes), said);
        }
        let ages = [
            (59, "just now"),
            (60, "1 minute ago"),
            (7_200, "2 hours ago"),
            (86_400, "1 day ago"),
            (59 * 86_400, "59 days ago"),
            (60 * 86_400, "2 months ago"),
            (730 * 86_400, "2 years ago"),
        ];
        for (seconds, said) in ages {
            assert_eq!(age_text(Duration::from_secs(seconds)), said);
        }
    }
}
