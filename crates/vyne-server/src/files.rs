//! Reading and writing files, off the core thread.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use vyne_core::{
    CANDIDATES, DirEntry, Expect, FileOperation, FileStamp, Operated, WriteError, age_text,
    size_text,
};

/// How much of a file is read between looks at whether it is still wanted.
const CHUNK: u64 = 1024 * 1024;

/// How many links in a row are followed to a file that is not there yet.
const LINKS: usize = 40;

/// Tells a job that its result is no longer wanted.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Where files are. Every file the server reads or writes goes through this.
pub trait FileStore: Send + Sync {
    /// The one name of the file at an absolute path, and what it holds, or `None`
    /// if there is no such file. A long read gives up once cancelled.
    fn read(&self, path: &Path, cancel: &Cancel) -> Result<(PathBuf, Option<Vec<u8>>), String>;

    /// What is in the directory at an absolute path, at most [`CANDIDATES`] entries in
    /// no particular order, and none if there is no such directory. Names that are
    /// not UTF-8 are left out. A long listing gives up once cancelled.
    fn list(&self, path: &Path, cancel: &Cancel) -> Result<Vec<DirEntry>, String>;

    /// The one name of the directory at an absolute path, if there is a directory
    /// there, which opening it shows rather than reads.
    fn directory(&self, _path: &Path) -> Option<PathBuf> {
        None
    }

    /// What tells whether files have been added to a directory, removed from it or
    /// renamed, which is the same until they are. None if it cannot be looked at.
    fn directory_stamp(&self, _path: &Path) -> Option<DirectoryStamp> {
        None
    }

    /// Puts `contents` in the file, if it holds what is expected. Returns the stamp
    /// of what it holds then.
    fn write(&self, path: &Path, contents: &[u8], expect: Expect) -> Result<FileStamp, WriteError>;

    /// Creates, renames or deletes a file as asked.
    fn operate(&self, _operation: &FileOperation) -> Result<Operated, String> {
        Err("files cannot be created, renamed or deleted here".to_owned())
    }
}

/// A directory's device, number and time of its last change of entries.
pub type DirectoryStamp = (u64, u64, i64, i64);

/// What a list shows beside a file: its size, unless it is a directory, and how long
/// ago it was changed.
fn note(about: &fs::Metadata) -> String {
    let size = (!about.is_dir()).then(|| size_text(about.len()));
    // A time ahead of the clock counts as now.
    let age = about.modified().ok().map(|changed| {
        let since = SystemTime::now().duration_since(changed);
        age_text(since.unwrap_or_default())
    });
    let parts: Vec<String> = size.into_iter().chain(age).collect();
    parts.join(", ")
}

/// The files of the machine the server runs on.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalFiles;

impl FileStore for LocalFiles {
    fn read(&self, path: &Path, cancel: &Cancel) -> Result<(PathBuf, Option<Vec<u8>>), String> {
        let text = |error: io::Error| error.to_string();
        let path = canonical(path).map_err(text)?;
        let contents = contents(&path, cancel).map_err(text)?;
        Ok((path, contents))
    }

    fn directory(&self, path: &Path) -> Option<PathBuf> {
        let is_one = fs::metadata(path).is_ok_and(|about| about.is_dir());
        is_one.then(|| canonical(path).ok()).flatten()
    }

    fn directory_stamp(&self, path: &Path) -> Option<DirectoryStamp> {
        let about = fs::metadata(path).ok()?;
        Some((about.dev(), about.ino(), about.mtime(), about.mtime_nsec()))
    }

    fn list(&self, path: &Path, cancel: &Cancel) -> Result<Vec<DirEntry>, String> {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut found = Vec::new();
        for entry in entries {
            if cancel.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            let entry = entry.map_err(|error| error.to_string())?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // A link is what it leads to, and one that leads nowhere is itself.
            let about = fs::metadata(entry.path()).or_else(|_| entry.metadata());
            let directory = about.as_ref().is_ok_and(fs::Metadata::is_dir);
            let note = about.map_or_else(|_| String::new(), |about| note(&about));
            found.push(DirEntry {
                name,
                directory,
                note,
            });
            if found.len() == CANDIDATES {
                break;
            }
        }
        Ok(found)
    }

    fn write(
        &self,
        path: &Path,
        contents_new: &[u8],
        expect: Expect,
    ) -> Result<FileStamp, WriteError> {
        let failed = |error: io::Error| WriteError::Failed(error.to_string());
        // A link put there since the file was read is followed, not replaced.
        let path = canonical(path).map_err(failed)?;
        if expect != Expect::Anything {
            let found = contents(&path, &Cancel::default())
                .map_err(failed)?
                .map(|found| FileStamp::of(&found));
            let as_expected = match (expect, found) {
                (_, None) => true,
                (Expect::Same(stamp), Some(found)) => stamp == found,
                _ => false,
            };
            if !as_expected {
                return Err(WriteError::Changed);
            }
        }
        replace(&path, contents_new).map_err(failed)?;
        Ok(FileStamp::of(contents_new))
    }

    fn operate(&self, operation: &FileOperation) -> Result<Operated, String> {
        // A link counts as there, wherever it leads.
        let there = |path: &Path| fs::symlink_metadata(path).is_ok();
        let failed = |what: &str, path: &Path, error: io::Error| {
            format!("cannot {what} {}: {error}", path.display())
        };
        let parents = |path: &Path| path.parent().map_or(Ok(()), fs::create_dir_all);
        match operation {
            FileOperation::Create {
                path,
                overwrite,
                ignore_if_exists,
            } => {
                parents(path).map_err(|error| failed("create", path, error))?;
                match fs::File::create_new(path) {
                    Ok(_) => Ok(Operated::Made(Some(FileStamp::of(&[])))),
                    // What is to be in its place is in its buffer, to be saved.
                    Err(error)
                        if error.kind() == io::ErrorKind::AlreadyExists
                            && (*overwrite || *ignore_if_exists) =>
                    {
                        Ok(Operated::Skipped)
                    }
                    Err(error) => Err(failed("create", path, error)),
                }
            }
            FileOperation::Rename {
                from,
                to,
                overwrite,
                ignore_if_exists,
            } => {
                // shortcut: a file made at the new name between this look and the
                // renaming is replaced; there is no portable way to refuse that.
                if there(to) && !overwrite {
                    return match ignore_if_exists {
                        true => Ok(Operated::Skipped),
                        false => Err(format!("{} is already there", to.display())),
                    };
                }
                parents(to).map_err(|error| failed("rename to", to, error))?;
                fs::rename(from, to).map_err(|error| failed("rename", from, error))?;
                let moved = contents(to, &Cancel::default()).ok().flatten();
                Ok(Operated::Made(moved.map(|moved| FileStamp::of(&moved))))
            }
            FileOperation::Delete {
                path,
                recursive,
                ignore_if_not_exists,
            } => {
                let about = match fs::symlink_metadata(path) {
                    Ok(about) => about,
                    Err(error)
                        if error.kind() == io::ErrorKind::NotFound && *ignore_if_not_exists =>
                    {
                        return Ok(Operated::Skipped);
                    }
                    Err(error) => return Err(failed("delete", path, error)),
                };
                let gone = match (about.is_dir(), recursive) {
                    (true, true) => fs::remove_dir_all(path),
                    (true, false) => fs::remove_dir(path),
                    (false, _) => fs::remove_file(path),
                };
                gone.map_err(|error| failed("delete", path, error))?;
                Ok(Operated::Made(None))
            }
        }
    }
}

/// The absolute path without links, `.` or `..`, for a file that need not exist.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    resolve(path, LINKS)
}

fn resolve(path: &Path, links: usize) -> io::Result<PathBuf> {
    let missing = match fs::canonicalize(path) {
        Ok(path) => return Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => error,
        Err(error) => return Err(error),
    };
    let Some(parent) = path.parent() else {
        return Err(missing);
    };
    // A link to a file that is not there yet names that file.
    if let Ok(target) = fs::read_link(path) {
        let links = links
            .checked_sub(1)
            .ok_or_else(|| io::Error::other("too many links"))?;
        return resolve(&parent.join(target), links);
    }
    match path.file_name() {
        Some(name) => Ok(resolve(parent, links)?.join(name)),
        None => Err(missing),
    }
}

/// What a regular file holds, or `None` if there is nothing at the path.
fn contents(path: &Path, cancel: &Cancel) -> io::Result<Option<Vec<u8>>> {
    // Looked at before it is opened: opening a pipe would wait for its writer.
    match fs::metadata(path) {
        Ok(found) if found.is_file() => {}
        Ok(found) if found.is_dir() => return Err(io::Error::other("it is a directory")),
        Ok(_) => return Err(io::Error::other("it is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        if (&file).take(CHUNK).read_to_end(&mut bytes)? == 0 {
            return Ok(Some(bytes));
        }
    }
}

/// Replaces a file's contents so that, if anything fails, it keeps its old ones: a
/// new file is written beside it and renamed over it. A file with other hard links,
/// or owned in a way a new file would not be, is written where it is instead.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let old = match fs::metadata(path) {
        Ok(old) if !old.is_file() => return Err(io::Error::other("it is not a regular file")),
        Ok(old) if old.permissions().readonly() => {
            return Err(io::Error::other("it is read-only"));
        }
        Ok(old) => Some(old),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let (Some(directory), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::other("it does not name a file"));
    };
    let beside = directory.join(temporary(name.to_string_lossy().as_ref()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    if old.is_some() {
        // Nobody else may read it before it has the old file's permissions.
        options.mode(0o600);
    }
    let mut new = options.open(&beside)?;
    let done = (|| {
        if let Some(old) = &old {
            let ours = new.metadata()?;
            if old.nlink() > 1 || (old.uid(), old.gid()) != (ours.uid(), ours.gid()) {
                return in_place(path, bytes).map(|()| false);
            }
        }
        new.write_all(bytes)?;
        if let Some(old) = &old {
            new.set_permissions(old.permissions())?;
        }
        new.sync_all()?;
        fs::rename(&beside, path)?;
        Ok(true)
    })();
    if !matches!(done, Ok(true)) {
        let _ = fs::remove_file(&beside);
    }
    if done? {
        // So that the new name survives a crash too. Some file systems cannot.
        let _ = File::open(directory).and_then(|directory| directory.sync_all());
    }
    Ok(())
}

fn in_place(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// A name for a file being written, unlikely to be anyone else's and short enough
/// for any file system.
fn temporary(name: &str) -> OsString {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let short = &name[..name.floor_char_boundary(100)];
    format!(".{short}.vyne-{}-{count}", std::process::id()).into()
}
