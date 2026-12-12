//! Copies of unsaved text, kept so that it outlives a server that ends badly. The
//! user's files are never touched here.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vyne_core::state_directory;

use crate::socket::private;

/// The longest part of a file's name used in the names of its copies, in bytes.
const NAME: usize = 100;

/// Where to keep copies of unsaved text, and how often.
#[derive(Clone, Debug)]
pub struct Recovery {
    /// Made if need be. It must be the user's alone.
    pub directory: PathBuf,
    /// How often changed text is copied.
    pub every: Duration,
}

/// The directory for copies when the user names none.
pub fn default_recovery_directory() -> Option<PathBuf> {
    Some(state_directory()?.join("recovery"))
}

/// Where Vyne keeps what lasts between runs and is not the user's configuration:
/// The copies of one run of a server. Each run writes under a name of its own, so
/// that it never overwrites what an earlier one left.
pub(crate) struct Copies {
    directory: PathBuf,
    run: String,
    /// For the names of files being written.
    written: AtomicU64,
}

impl Copies {
    pub(crate) fn new(directory: PathBuf) -> Self {
        static RUNS: AtomicU64 = AtomicU64::new(0);
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let count = RUNS.fetch_add(1, Ordering::Relaxed);
        Self {
            directory,
            run: format!("{}-{started}-{count}", process::id()),
            written: AtomicU64::new(0),
        }
    }

    /// Makes this run's copy of the file at `path` hold `bytes`. The copy is whole
    /// or as it was, whatever fails.
    pub(crate) fn keep(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.directory)?;
        private(&self.directory)?;
        let count = self.written.fetch_add(1, Ordering::Relaxed);
        let beside = self.directory.join(format!(".{}.{count}", self.run));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&beside)?;
        let done = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&beside, self.own(path)));
        if done.is_err() {
            let _ = fs::remove_file(&beside);
        }
        done?;
        // So that the name survives a crash too. Some file systems cannot.
        let _ = File::open(&self.directory).and_then(|directory| directory.sync_all());
        Ok(())
    }

    /// Removes this run's copy of the file at `path`, if there is one.
    pub(crate) fn remove(&self, path: &Path) -> io::Result<()> {
        gone(fs::remove_file(self.own(path)))
    }

    /// The newest copy of the file at `path` that other runs left.
    pub(crate) fn left(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        self.newest(path)?.map(fs::read).transpose()
    }

    /// Removes the newest copy that other runs left, which is the one offered. Older
    /// ones stay, to be offered in turn, as they may hold what it does not.
    pub(crate) fn discard_newest(&self, path: &Path) -> io::Result<()> {
        match self.newest(path)? {
            Some(copy) => gone(fs::remove_file(copy)),
            None => Ok(()),
        }
    }

    fn newest(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        let others = self.others(path)?.into_iter();
        Ok(others.max_by_key(|copy| fs::metadata(copy).and_then(|found| found.modified()).ok()))
    }

    /// Removes every copy of the file at `path` that other runs left.
    pub(crate) fn discard(&self, path: &Path) -> io::Result<()> {
        for copy in self.others(path)? {
            gone(fs::remove_file(copy))?;
        }
        Ok(())
    }

    fn own(&self, path: &Path) -> PathBuf {
        self.directory.join(prefix(path) + &self.run)
    }

    fn others(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        // Whoever could write there could put text in front of the user.
        match private(&self.directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            checked => checked?,
        }
        let prefix = prefix(path);
        let own = self.own(path);
        let mut others = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let ours = entry.file_name().as_bytes().starts_with(prefix.as_bytes());
            if ours && entry.path() != own {
                others.push(entry.path());
            }
        }
        Ok(others)
    }
}

/// The start of the name of every run's copy of a file: what a reader needs to find
/// one by hand, then a hash of the whole path.
fn prefix(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let short = &name[..name.floor_char_boundary(NAME)];
    format!("{short}~{:016x}~", hash(path.as_os_str().as_bytes()))
}

/// FNV-1a. Copies are found by it in later runs, so it must never change.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Counts a file already gone as removed.
fn gone(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_copy_of_a_file_of_another_machine_stays_here_and_private() {
        let directory = env::temp_dir().join(format!("vyne-r-there-{}", process::id()));
        let _ = fs::remove_dir_all(&directory);
        let copies = Copies::new(directory.clone());
        copies
            .keep(Path::new("/ssh:me@box:/etc/secret"), b"text")
            .unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&directory), 0o700);
        let kept: Vec<_> = fs::read_dir(&directory).unwrap().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(mode(&kept[0].as_ref().unwrap().path()), 0o600);
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_run_keeps_its_own_copy_and_finds_only_those_of_others() {
        let directory = env::temp_dir().join(format!("vyne-r-{}", process::id()));
        let _ = fs::remove_dir_all(&directory);
        let (first, second) = (
            Copies::new(directory.clone()),
            Copies::new(directory.clone()),
        );
        let (file, namesake) = (Path::new("/a/notes"), Path::new("/b/notes"));
        assert_eq!(first.left(file).unwrap(), None);
        first.keep(file, b"one").unwrap();
        first.keep(namesake, b"other").unwrap();
        assert_eq!(first.left(file).unwrap(), None);
        assert_eq!(second.left(file).unwrap().as_deref(), Some(&b"one"[..]));

        second.keep(file, b"two").unwrap();
        second.discard(file).unwrap();
        // Its own stays, as does the copy of the other file.
        assert_eq!(first.left(file).unwrap().as_deref(), Some(&b"two"[..]));
        assert_eq!(first.left(namesake).unwrap(), None);
        assert_eq!(
            second.left(namesake).unwrap().as_deref(),
            Some(&b"other"[..])
        );
        second.remove(file).unwrap();
        second.remove(file).unwrap();
        assert_eq!(first.left(file).unwrap(), None);

        // A directory that others can enter is not believed or written to.
        fs::set_permissions(&directory, Permissions::from_mode(0o755)).unwrap();
        assert!(second.left(namesake).is_err());
        assert!(second.keep(file, b"three").is_err());
        fs::remove_dir_all(&directory).unwrap();
    }

    /// A copy made by an earlier version must still be found.
    #[test]
    fn the_names_of_copies_do_not_change() {
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(
            prefix(Path::new("/a/notes")),
            format!("notes~{:016x}~", hash(b"/a/notes"))
        );
    }
}
