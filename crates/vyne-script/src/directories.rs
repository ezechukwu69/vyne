//! Listing directories and changing the files in them, for the directory editor. A
//! change names a listing and an entry of it, and is made only if the entry is still
//! what was listed. Nothing is ever replaced. See `docs/features/dired.md`.
//!
//! These read and write the disk, so Scheme calls the slow ones from tasks.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use rustix::fs::{CWD, OFlags, RenameFlags, renameat_with};
use rustix::io::Errno;
use steel::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::remote::Name;
use vyne_core::{Pattern, age_text, size_text};

use crate::remote_directories as there;

use crate::repository;

/// The longest a listing waits for Git to say what has changed in a directory.
// shortcut: a listing is held back until Git answers; list first and mark after, if
// large repositories show the wait.
const STATUSES: Duration = Duration::from_secs(1);

const OUT_OF_DATE: &str = "the listing is out of date: list the directory again (g)";

/// How many readings of a directory are kept, the newest ones: an explorer and dired
/// buffers that show one folder each go on reading their own.
const KEPT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Directory,
    Link,
    Other,
}

impl Kind {
    fn of(about: &fs::Metadata) -> Self {
        let kind = about.file_type();
        if kind.is_symlink() {
            Kind::Link
        } else if kind.is_dir() {
            Kind::Directory
        } else if kind.is_file() {
            Kind::File
        } else {
            Kind::Other
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Directory => "directory",
            Kind::Link => "link",
            Kind::Other => "other",
        }
    }
}

/// What tells whether a file is still the one that was listed, and as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(crate) device: u64,
    pub(crate) inode: u64,
    pub(crate) size: u64,
    pub(crate) modified: (i64, i64),
}

impl Stamp {
    fn of(about: &fs::Metadata) -> Self {
        Self {
            device: about.dev(),
            inode: about.ino(),
            size: about.size(),
            modified: (about.mtime(), about.mtime_nsec()),
        }
    }

    fn same_file(self, other: Self) -> bool {
        (self.device, self.inode) == (other.device, other.inode)
    }
}

pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) mode: u32,
    pub(crate) age: String,
    pub(crate) link: String,
    pub(crate) stamp: Stamp,
}

impl Entry {
    /// As Scheme reads it: name, kind, mode, size, the size said, age, where a link
    /// leads and the name as a line can show it.
    fn record(&self) -> Vec<String> {
        vec![
            self.name.clone(),
            self.kind.name().to_owned(),
            mode_text(self.kind, self.mode),
            self.stamp.size.to_string(),
            size_text(self.stamp.size),
            self.age.clone(),
            on_one_line(&self.link),
            on_one_line(&self.name),
        ]
    }
}

/// A name with `?` for each character that would break its line or hide in it.
fn on_one_line(name: &str) -> String {
    name.replace(char::is_control, "?")
}

struct Listing {
    directory: PathBuf,
    /// By name.
    entries: Vec<Entry>,
}

impl Listing {
    fn entry(&self, name: &str) -> Option<&Entry> {
        let at = self
            .entries
            .binary_search_by(|entry| entry.name.as_str().cmp(name));
        Some(&self.entries[at.ok()?])
    }

    /// Whether another reading found the same files under the same names.
    fn same_files(&self, other: &Self) -> bool {
        let same = |(a, b): (&Entry, &Entry)| {
            a.name == b.name && a.kind == b.kind && a.stamp.same_file(b.stamp)
        };
        self.entries.len() == other.entries.len()
            && self.entries.iter().zip(&other.entries).all(same)
    }
}

/// The names of a listing that the `.gitignore` files from the top of its repository
/// down to it leave out. Outside a repository, none.
///
/// shortcut: git's own settings, its global excludes and `.git/info/exclude` are not
/// read, and a folder that is itself ignored shows what no pattern names. The crate
/// `ignore` does all of it, if that is wanted.
fn ignored(listing: &Listing) -> Vec<String> {
    const LARGEST: u64 = 1 << 20;
    let directory = listing.directory.as_path();
    let is_top = |folder: &&Path| fs::symlink_metadata(folder.join(".git")).is_ok();
    let Some(top) = directory.ancestors().find(is_top) else {
        return Vec::new();
    };
    // From the top down, so that what a deeper file says comes later and counts.
    let within = directory
        .ancestors()
        .take_while(|folder| folder.starts_with(top));
    let folders: Vec<&Path> = within.collect();
    let mut rules = Vec::new();
    for folder in folders.into_iter().rev() {
        let file = folder.join(".gitignore");
        // A link is not followed, as git does not, and a pipe would never end.
        let about = fs::symlink_metadata(&file);
        if !about.is_ok_and(|about| about.is_file() && about.len() <= LARGEST) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let Ok(below) = directory.strip_prefix(folder) else {
            continue;
        };
        let below: Vec<&str> = below.iter().filter_map(|part| part.to_str()).collect();
        let patterns: Vec<Pattern> = text.lines().filter_map(Pattern::read).collect();
        rules.push((below, patterns));
    }
    let left_out = |entry: &&Entry| {
        let mut out = false;
        for (below, patterns) in &rules {
            let mut path = below.clone();
            path.push(&entry.name);
            for pattern in patterns {
                if pattern.matches(&path, entry.kind == Kind::Directory) {
                    out = !pattern.keep;
                }
            }
        }
        out
    };
    let found = listing.entries.iter().filter(left_out);
    found.map(|entry| entry.name.clone()).collect()
}

/// The listings kept. A directory's may be applied if its files are those of the
/// latest reading, and no more once one has been.
#[derive(Default)]
struct Listings {
    next: u64,
    latest: HashMap<PathBuf, (u64, Arc<Listing>)>,
    kept: HashMap<u64, Arc<Listing>>,
    /// What has been done to files and not yet been taken: what each was and is.
    done: Vec<Vec<String>>,
}

impl Listings {
    fn keep(&mut self, number: u64, listing: Listing) {
        let listing = Arc::new(listing);
        let latest = self.latest.get(&listing.directory);
        if latest.is_none_or(|(latest, _)| *latest < number) {
            let latest = (number, Arc::clone(&listing));
            self.latest.insert(listing.directory.clone(), latest);
        }
        let directory = listing.directory.clone();
        self.kept.insert(number, listing);
        let same = self
            .kept
            .iter()
            .filter(|(_, one)| one.directory == directory);
        let mut numbers: Vec<u64> = same.map(|(&number, _)| number).collect();
        numbers.sort_unstable();
        for older in &numbers[..numbers.len().saturating_sub(KEPT)] {
            self.kept.remove(older);
        }
    }

    fn get(&self, number: u64) -> Result<(Arc<Listing>, bool), String> {
        let listing = self.kept.get(&number).ok_or(OUT_OF_DATE)?;
        let latest = self.latest.get(&listing.directory);
        let current = latest.is_some_and(|(_, latest)| listing.same_files(latest));
        Ok((Arc::clone(listing), current))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Move,
    Copy,
    Delete,
    Create,
}

struct Change {
    op: Op,
    name: String,
    /// Empty for a deletion and a creation.
    target: PathBuf,
}

/// Changes as Scheme writes them: lists of an operation, a name and a target.
fn parse(changes: Vec<Vec<String>>) -> Result<Vec<Change>, String> {
    let read = |change: Vec<String>| {
        let Ok([op, name, target]) = <[String; 3]>::try_from(change) else {
            return Err("a change is a list of an operation, a name and a target".to_owned());
        };
        let op = match op.as_str() {
            "move" => Op::Move,
            "copy" => Op::Copy,
            "delete" => Op::Delete,
            "create" => Op::Create,
            other => {
                return Err(format!(
                    "a change is move, copy, delete or create, not {other}"
                ));
            }
        };
        let target = PathBuf::from(target);
        Ok(Change { op, name, target })
    };
    changes.into_iter().map(read).collect()
}

/// What is wrong with a set of changes before anything is done: pairs of a name, empty
/// for the whole set, and what is wrong with it.
fn problems(listing: &Listing, current: bool, changes: &[Change]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut wrong = |name: &str, why: String| found.push((name.to_owned(), why));
    if !current {
        wrong("", OUT_OF_DATE.to_owned());
    }
    if changes.windows(2).any(|pair| pair[0].op != pair[1].op) {
        wrong("", "only one kind of change is made at a time".to_owned());
    }
    let moving: HashSet<&str> = changes
        .iter()
        .filter(|change| change.op == Op::Move)
        .map(|change| change.name.as_str())
        .collect();
    let mut targets: HashMap<&Path, usize> = HashMap::new();
    let landing = |change: &&Change| matches!(change.op, Op::Move | Op::Copy);
    for change in changes.iter().filter(landing) {
        *targets.entry(&change.target).or_default() += 1;
    }
    let mut names = HashSet::new();
    for change in changes {
        let name = change.name.as_str();
        if change.op == Op::Create {
            // One `/` at the end asks for a directory.
            let bare = name.strip_suffix('/').unwrap_or(name);
            if matches!(bare, "" | "." | "..") || bare.contains('/') {
                wrong(name, "is not a name for one new file".to_owned());
            } else if listing.entry(bare).is_some() {
                wrong(name, "is already there".to_owned());
            } else if !names.insert(bare) {
                wrong(name, "is changed twice".to_owned());
            }
            continue;
        }
        let Some(entry) = listing.entry(name) else {
            wrong(name, "is not in the listing".to_owned());
            continue;
        };
        if !names.insert(name) {
            wrong(name, "is changed twice".to_owned());
        }
        if change.op == Op::Delete {
            continue;
        }
        let target = change.target.as_path();
        let said = target.to_string_lossy();
        let dotted = said.split('/').any(|part| part == "." || part == "..");
        if !target.is_absolute() || target.file_name().is_none() || dotted {
            wrong(name, format!("{said} is not a full path"));
            continue;
        }
        let source = listing.directory.join(name);
        if targets[target] > 1 {
            wrong(name, format!("{said} is the target of two files"));
        } else if target == source {
            if change.op == Op::Copy {
                wrong(name, "cannot be copied onto itself".to_owned());
            }
        } else if entry.kind == Kind::Directory && target.starts_with(&source) {
            wrong(name, "cannot be put into itself".to_owned());
        } else if target.parent() == Some(&listing.directory)
            && let Some(there) = target.file_name().and_then(|there| there.to_str())
            && listing.entry(there).is_some()
            && !moving.contains(there)
        {
            wrong(name, format!("{there} is already there"));
        }
    }
    found
}

/// One renaming of those that carry out a set of moves.
#[derive(Debug, PartialEq, Eq)]
struct Step {
    from: PathBuf,
    to: PathBuf,
    /// Which of the moves it belongs to.
    of: usize,
}

/// Renamings that carry out moves whose targets all differ without any of them
/// landing on a file that has yet to move: chains from their free ends, and cycles by
/// way of a temporary name.
fn order(moves: &[(PathBuf, PathBuf)], temporary: &mut dyn FnMut(&Path) -> PathBuf) -> Vec<Step> {
    let sources: HashSet<&Path> = moves.iter().map(|(from, _)| from.as_path()).collect();
    let into: HashMap<&Path, usize> = moves
        .iter()
        .enumerate()
        .map(|(at, (_, to))| (to.as_path(), at))
        .collect();
    let mut done = vec![false; moves.len()];
    let mut steps = Vec::new();
    let step = |from: &Path, to: &Path, of| Step {
        from: from.to_owned(),
        to: to.to_owned(),
        of,
    };
    for (end, (_, to)) in moves.iter().enumerate() {
        if sources.contains(to.as_path()) {
            continue;
        }
        // Whatever wants the place just left goes next.
        let mut next = Some(end);
        while let Some(at) = next {
            let (from, to) = &moves[at];
            steps.push(step(from, to, at));
            done[at] = true;
            next = into.get(from.as_path()).copied();
        }
    }
    for first in 0..moves.len() {
        if done[first] {
            continue;
        }
        let (from, to) = &moves[first];
        let aside = temporary(from);
        steps.push(step(from, &aside, first));
        done[first] = true;
        let mut next = into[from.as_path()];
        while next != first {
            let (from, to) = &moves[next];
            steps.push(step(from, to, next));
            done[next] = true;
            next = into[from.as_path()];
        }
        steps.push(step(&aside, to, first));
    }
    steps
}

/// A name beside a file that nothing has, and that a person can see and understand.
fn temporary(path: &Path) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".vyne-{}-{count}", std::process::id()));
    path.with_file_name(name)
}

/// Renames a file, never onto another.
fn rename_new(from: &Path, to: &Path) -> Result<(), String> {
    if Name::of(from).is_some() || Name::of(to).is_some() {
        return there::rename_new(from, to);
    }
    let error = match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => return Ok(()),
        Err(error) => error,
    };
    // Some file systems cannot rename without replacing. A link refuses a taken name,
    // and until the old name goes the file merely has two.
    let unsupported = matches!(error, Errno::INVAL | Errno::NOTSUP | Errno::NOSYS);
    if unsupported && fs::symlink_metadata(from).is_ok_and(|about| about.is_file()) {
        fs::hard_link(from, to).map_err(|error| said(&error, to))?;
        return fs::remove_file(from)
            .map_err(|error| format!("is now at {} as well: {error}", to.display()));
    }
    Err(match error {
        Errno::XDEV => "cannot move to another file system: copy it, then delete it".to_owned(),
        error => said(&error.into(), to),
    })
}

fn said(error: &io::Error, to: &Path) -> String {
    if error.kind() == io::ErrorKind::AlreadyExists {
        format!("{} is in the way", to.display())
    } else {
        error.to_string()
    }
}

/// Copies a file, a link or a directory and what is in it to a name nothing has. Links
/// are copied as links and never followed.
fn copy_new(from: &Path, to: &Path) -> Result<(), String> {
    if Name::of(from).is_some() || Name::of(to).is_some() {
        return there::copy_new(from, to);
    }
    let about = fs::symlink_metadata(from).map_err(|error| error.to_string())?;
    let failed = |error: io::Error| said(&error, to);
    match Kind::of(&about) {
        Kind::File => {
            let mut source = OpenOptions::new()
                .read(true)
                .custom_flags(OFlags::NOFOLLOW.bits() as i32)
                .open(from)
                .map_err(|error| error.to_string())?;
            let mut copy = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(to)
                .map_err(failed)?;
            io::copy(&mut source, &mut copy)
                .and_then(|_| copy.set_permissions(about.permissions()))
                .map_err(|error| format!("partly copied: {error}"))
        }
        Kind::Link => {
            let leads = fs::read_link(from).map_err(|error| error.to_string())?;
            symlink(leads, to).map_err(failed)
        }
        Kind::Directory => {
            // However it is spelled, a directory is not copied into itself.
            let within = to
                .parent()
                .map(fs::canonicalize)
                .transpose()
                .map_err(failed)?;
            let source = fs::canonicalize(from).map_err(|error| error.to_string())?;
            if within.is_some_and(|within| within.starts_with(source)) {
                return Err("cannot be put into itself".to_owned());
            }
            fs::create_dir(to).map_err(failed)?;
            let partly = |why: String| format!("partly copied: {why}");
            for entry in fs::read_dir(from).map_err(|error| partly(error.to_string()))? {
                let entry = entry.map_err(|error| partly(error.to_string()))?;
                let name = entry.file_name();
                copy_new(&entry.path(), &to.join(&name))
                    .map_err(|why| partly(format!("{}: {why}", name.display())))?;
            }
            // Last, so that one that may not be written in is filled first.
            fs::set_permissions(to, about.permissions()).map_err(|error| partly(error.to_string()))
        }
        Kind::Other => Err("cannot copy a special file".to_owned()),
    }
}

/// Makes an empty file, or for a name ending in `/` a directory, where nothing is.
fn create_new(directory: &Path, name: &str) -> Result<(), String> {
    let path = directory.join(name.trim_end_matches('/'));
    if Name::of(&path).is_some() {
        return there::create_new(&path, name.ends_with('/'));
    }
    let made = if name.ends_with('/') {
        fs::create_dir(&path)
    } else {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).open(&path).map(drop)
    };
    made.map_err(|error| said(&error, &path))
}

/// Removes what a listed name holds, a directory with everything in it.
fn remove(path: &Path, kind: Kind) -> Result<(), String> {
    if Name::of(path).is_some() {
        return there::remove(path, kind == Kind::Directory);
    }
    if kind == Kind::Directory {
        // Links inside are removed, not followed.
        fs::remove_dir_all(path).map_err(|error| format!("partly deleted: {error}"))
    } else {
        fs::remove_file(path).map_err(|error| error.to_string())
    }
}

/// Makes the changes that can be made and says for each name what came of it: nothing
/// if it was done. If there is a [problem](problems) with the set, none is made.
fn apply(listing: &Listing, current: bool, changes: &[Change]) -> Vec<(String, String)> {
    let found = problems(listing, current, changes);
    if !found.is_empty() {
        return found;
    }
    let paths: Vec<PathBuf> = changes
        .iter()
        .map(|change| listing.directory.join(&change.name))
        .collect();
    let mut outcomes = vec![String::new(); changes.len()];
    let mut moves = Vec::new();
    // Which change each move is.
    let mut whose = Vec::new();
    for (at, change) in changes.iter().enumerate() {
        // What is new was never listed.
        if change.op == Op::Create {
            continue;
        }
        let listed = listing.entry(&change.name).expect("there were no problems");
        outcomes[at] = match stamp_of(&paths[at]) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => "is gone".to_owned(),
            Err(error) => error.to_string(),
            Ok(now) if !now.same_file(listed.stamp) => {
                "was replaced since it was listed".to_owned()
            }
            // What is deleted must be what the user saw, and not only the same file.
            Ok(now) if change.op == Op::Delete && now != listed.stamp => {
                "has changed since it was listed".to_owned()
            }
            Ok(_) => String::new(),
        };
        if outcomes[at].is_empty() && change.op == Op::Move && change.target != paths[at] {
            moves.push((paths[at].clone(), change.target.clone()));
            whose.push(at);
        }
    }
    let mut asides = HashSet::new();
    let steps = order(&moves, &mut |path| {
        let name = temporary(path);
        asides.insert(name.clone());
        name
    });
    // The moves that failed part of the way, whose later steps are left out.
    let mut failed = HashSet::new();
    for step in steps {
        let at = whose[step.of];
        if failed.contains(&at) {
            continue;
        }
        let from_aside = asides.contains(&step.from);
        // A name that differs only in case may be the same name to the file system.
        let same = !from_aside && is_same_file(&step.from, &step.to);
        let done = if same {
            let middle = temporary(&step.from);
            rename_new(&step.from, &middle).and_then(|()| {
                rename_new(&middle, &step.to).map_err(|why| put_back(&middle, &step.from, why))
            })
        } else {
            rename_new(&step.from, &step.to).map_err(|why| match from_aside {
                true => put_back(&step.from, &paths[at], why),
                false => why,
            })
        };
        if let Err(why) = done {
            outcomes[at] = why;
            failed.insert(at);
        }
    }
    for (at, change) in changes.iter().enumerate() {
        if !outcomes[at].is_empty() {
            continue;
        }
        let done = match change.op {
            Op::Move => continue,
            Op::Copy => copy_new(&paths[at], &change.target),
            Op::Create => create_new(&listing.directory, &change.name),
            Op::Delete => {
                let listed = listing.entry(&change.name).expect("there were no problems");
                remove(&paths[at], listed.kind)
            }
        };
        if let Err(why) = done {
            outcomes[at] = why;
        }
    }
    let names = changes.iter().map(|change| change.name.clone());
    names.zip(outcomes).collect()
}

/// What was done of changes: for each the path that was, empty for something new, and
/// the path that is, empty for something gone.
fn made(directory: &Path, changes: &[Change], outcomes: &[(String, String)]) -> Vec<Vec<String>> {
    // With a problem in the set nothing is done, and every outcome says why.
    let done = changes.iter().zip(outcomes);
    let done = done.filter(|(_, (_, why))| why.is_empty());
    done.filter_map(|(change, _)| {
        let path = directory.join(change.name.trim_end_matches('/'));
        let told = |path: &Path| path.to_str().map(str::to_owned);
        let (was, is) = match change.op {
            Op::Move if change.target == path => return None,
            Op::Move => (told(&path)?, told(&change.target)?),
            Op::Copy => (String::new(), told(&change.target)?),
            Op::Create => (String::new(), told(&path)?),
            Op::Delete => (told(&path)?, String::new()),
        };
        Some(vec![was, is])
    })
    .collect()
}

/// What is at a path now, on this machine or another, without following a link.
fn stamp_of(path: &Path) -> io::Result<Stamp> {
    if Name::of(path).is_none() {
        return fs::symlink_metadata(path).map(|about| Stamp::of(&about));
    }
    let found = there::stamp(path).map_err(io::Error::other)?;
    found.ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    let stamp = stamp_of;
    matches!((stamp(a), stamp(b)), (Ok(a), Ok(b)) if a.same_file(b))
}

/// Returns a file left under a temporary name to its own, and says why it was there.
fn put_back(aside: &Path, own: &Path, why: String) -> String {
    match rename_new(aside, own) {
        Ok(()) => why,
        Err(_) => format!("left as {}: {why}", aside.display()),
    }
}

/// What is in a directory, by name, and how many names that are not text were left
/// out.
fn read(directory: &Path) -> io::Result<(Vec<Entry>, usize)> {
    let mut entries = Vec::new();
    let mut skipped = 0;
    let now = SystemTime::now();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            skipped += 1;
            continue;
        };
        // One that has gone meanwhile is not listed.
        let Ok(about) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let kind = Kind::of(&about);
        let link = match kind {
            Kind::Link => fs::read_link(entry.path()).ok(),
            _ => None,
        };
        let age = about.modified().ok().map(|changed| {
            // A time ahead of the clock counts as now.
            age_text(now.duration_since(changed).unwrap_or_default())
        });
        entries.push(Entry {
            name,
            kind,
            mode: about.mode(),
            age: age.unwrap_or_default(),
            link: link.map_or_else(String::new, |link| link.to_string_lossy().into_owned()),
            stamp: Stamp::of(&about),
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((entries, skipped))
}

/// A kind and permissions as `ls` writes them.
fn mode_text(kind: Kind, mode: u32) -> String {
    let first = match kind {
        Kind::File => '-',
        Kind::Directory => 'd',
        Kind::Link => 'l',
        Kind::Other => '?',
    };
    let bits = (0..9).map(|bit| match mode & (0o400 >> bit) {
        0 => '-',
        _ => ['r', 'w', 'x'][bit % 3],
    });
    std::iter::once(first).chain(bits).collect()
}

fn lock(listings: &Mutex<Listings>) -> MutexGuard<'_, Listings> {
    // Nothing is left half changed by a panic.
    listings.lock().unwrap_or_else(PoisonError::into_inner)
}

fn number(written: isize) -> Result<u64, String> {
    u64::try_from(written).map_err(|_| OUT_OF_DATE.to_owned())
}

fn pairs(found: Vec<(String, String)>) -> Vec<Vec<String>> {
    found.into_iter().map(|(a, b)| vec![a, b]).collect()
}

/// The lines that differ between two texts of as many lines, as lists of the number
/// from 0, the old line and the new.
fn changed_lines(before: &str, after: &str) -> Result<Vec<Vec<String>>, String> {
    if before.split('\n').count() != after.split('\n').count() {
        return Err("lines were added or removed".to_owned());
    }
    let lines = before.split('\n').zip(after.split('\n')).enumerate();
    Ok(lines
        .filter(|(_, (old, new))| old != new)
        .map(|(at, (old, new))| vec![at.to_string(), old.to_owned(), new.to_owned()])
        .collect())
}

pub(crate) fn register(engine: &mut Engine) {
    let listings = Arc::new(Mutex::new(Listings::default()));
    let theirs = Arc::clone(&listings);
    engine.register_fn("list-directory", move |path: String| {
        let directory = PathBuf::from(&path);
        if !directory.is_absolute() {
            return Err(format!("{path} is not a full path"));
        }
        // Numbered before it is read: of two readings, the one begun later counts.
        let number = {
            let mut listings = lock(&theirs);
            listings.next += 1;
            listings.next
        };
        let listed = match Name::of(&directory) {
            Some(name) => there::read(&name),
            None => read(&directory).map_err(|error| error.to_string()),
        };
        let (entries, skipped) = listed.map_err(|error| format!("{path}: {error}"))?;
        lock(&theirs).keep(number, Listing { directory, entries });
        let counts = [number, skipped as u64];
        Ok::<_, String>(counts.map(|count| count as isize).to_vec())
    });
    let theirs = Arc::clone(&listings);
    engine.register_fn("%git-directory", |path: String| {
        let found = repository::git_directory(Path::new(&path));
        match found.and_then(|found| found.into_os_string().into_string().ok()) {
            Some(found) => SteelVal::StringV(found.into()),
            None => SteelVal::BoolV(false),
        }
    });
    engine.register_fn("git-statuses", |path: String| {
        let directory = PathBuf::from(&path);
        if !directory.is_absolute() {
            return Err(format!("{path} is not a full path"));
        }
        // shortcut: no marks of Git's in a listing of another machine.
        if Name::of(&directory).is_some() {
            return Ok(Vec::new());
        }
        let changed = repository::statuses(&directory, STATUSES, &crate::tasks::wanted);
        Ok(changed
            .into_iter()
            .map(|(name, state)| vec![name, state.to_owned()])
            .collect::<Vec<_>>())
    });
    engine.register_fn("listing-entries", move |listing: isize| {
        let (listing, _) = lock(&theirs).get(number(listing)?)?;
        Ok::<_, String>(
            listing
                .entries
                .iter()
                .map(Entry::record)
                .collect::<Vec<_>>(),
        )
    });
    let theirs = Arc::clone(&listings);
    engine.register_fn("listing-entry", move |listing: isize, index: isize| {
        let (listing, _) = lock(&theirs).get(number(listing)?)?;
        let index = usize::try_from(index).ok();
        let entry = index.and_then(|index| listing.entries.get(index));
        Ok::<_, String>(entry.map(Entry::record))
    });
    let theirs = Arc::clone(&listings);
    engine.register_fn("ignored-entries", move |listing: isize| {
        let (listing, _) = lock(&theirs).get(number(listing)?)?;
        Ok::<_, String>(ignored(&listing))
    });
    let theirs = Arc::clone(&listings);
    engine.register_fn(
        "check-file-changes",
        move |listing: isize, changes: Vec<Vec<String>>| {
            let (listing, current) = lock(&theirs).get(number(listing)?)?;
            let found = problems(&listing, current, &parse(changes)?);
            Ok::<_, String>(pairs(found))
        },
    );
    let theirs = Arc::clone(&listings);
    engine.register_fn(
        "planned-file-changes",
        move |listing: isize, changes: Vec<Vec<String>>| {
            let changes = parse(changes)?;
            let (listing, _) = lock(&theirs).get(number(listing)?)?;
            let done = vec![(String::new(), String::new()); changes.len()];
            Ok::<_, String>(made(&listing.directory, &changes, &done))
        },
    );
    let theirs = Arc::clone(&listings);
    engine.register_fn(
        "apply-file-changes",
        move |listing: isize, changes: Vec<Vec<String>>| {
            let changes = parse(changes)?;
            if changes.is_empty() {
                return Ok(Vec::new());
            }
            // Taken before anything is done, so that no listing is applied twice.
            let (listing, current) = {
                let mut listings = lock(&theirs);
                let (listing, current) = listings.get(number(listing)?)?;
                if current {
                    listings.latest.remove(&listing.directory);
                }
                (listing, current)
            };
            let outcomes = apply(&listing, current, &changes);
            let done = made(&listing.directory, &changes, &outcomes);
            lock(&theirs).done.extend(done);
            Ok::<_, String>(pairs(outcomes))
        },
    );
    let theirs = Arc::clone(&listings);
    engine.register_fn("take-file-changes", move || {
        std::mem::take(&mut lock(&theirs).done)
    });
    let theirs = Arc::clone(&listings);
    engine.register_fn("%forget-listing", move |listing: isize| {
        let Ok(number) = number(listing) else {
            return;
        };
        let mut listings = lock(&theirs);
        if let Some(listing) = listings.kept.remove(&number) {
            let latest = listings.latest.get(&listing.directory);
            if latest.is_some_and(|(latest, _)| *latest == number) {
                listings.latest.remove(&listing.directory);
            }
        }
    });
    engine.register_fn("regexp-lines", |patterns: Vec<String>, text: String| {
        vyne_core::regexp_lines(&patterns, &text)
    });
    engine.register_fn(
        "replace-regexp-lines",
        |text: String, pattern: String, replacement: String, every: bool| {
            let done = vyne_core::replace_in_lines(&text, &pattern, &replacement, every);
            done.map(|(text, count)| vec![text, count.to_string()])
        },
    );
    engine.register_fn(
        "query-replace-matches",
        |text: String,
         pattern: String,
         replacement: String,
         from: isize,
         to: isize,
         regexp: bool,
         every: bool| {
            let range = (from.max(0) as usize, to.max(0) as usize);
            let found = vyne_core::query_replace_matches(
                &text,
                &pattern,
                &replacement,
                range,
                regexp,
                every,
            )?;
            let flat = found
                .into_iter()
                .flat_map(|(start, end, with)| [start.to_string(), end.to_string(), with]);
            Ok::<_, String>(flat.collect::<Vec<_>>())
        },
    );
    engine.register_fn("changed-lines", |before: String, after: String| {
        changed_lines(&before, &after)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_of_another_machine_is_listed_and_changed() {
        vyne_core::remote::add_test_method();
        let top = std::env::temp_dir().join(format!("vyne-remote-dired-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("sub")).unwrap();
        fs::write(top.join("a"), "a").unwrap();
        fs::write(top.join("b $(x)"), "bb").unwrap();
        symlink("a", top.join("l")).unwrap();
        let directory = PathBuf::from(format!("/fake:h:{}", top.display()));
        let name = Name::of(&directory).unwrap();
        let listing = || {
            let (entries, skipped) = there::read(&name).unwrap();
            assert_eq!(skipped, 0);
            Listing {
                directory: directory.clone(),
                entries,
            }
        };
        let first = listing();
        let seen: Vec<_> = first.entries.iter().map(|e| (&*e.name, e.kind)).collect();
        let (file, dir, link) = (Kind::File, Kind::Directory, Kind::Link);
        let wanted = [("a", file), ("b $(x)", file), ("l", link), ("sub", dir)];
        assert_eq!(seen, wanted);
        assert_eq!(first.entry("b $(x)").unwrap().stamp.size, 2);
        assert_eq!(first.entry("l").unwrap().link, "a");

        let change = |op: &str, name: &str, to: &str| {
            let to = match to {
                "" => String::new(),
                to => directory.join(to).display().to_string(),
            };
            vec![op.to_owned(), name.to_owned(), to]
        };
        let swap = parse(vec![
            change("move", "a", "b $(x)"),
            change("move", "b $(x)", "a"),
        ]);
        let done = apply(&first, true, &swap.unwrap());
        assert!(done.iter().all(|(_, why)| why.is_empty()), "{done:?}");
        assert_eq!(fs::read(top.join("a")).unwrap(), b"bb");

        let second = listing();
        fs::write(top.join("a"), "changed since").unwrap();
        let delete = parse(vec![change("delete", "a", ""), change("delete", "sub", "")]);
        let done = apply(&second, true, &delete.unwrap());
        assert_eq!(done[0].1, "has changed since it was listed");
        assert!(done[1].1.is_empty() && !top.join("sub").exists());
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn ignore_patterns_match_as_git_reads_them() {
        let matches = |line: &str, path: &str, directory: bool| {
            let path: Vec<&str> = path.split('/').collect();
            Pattern::read(line).is_some_and(|pattern| pattern.matches(&path, directory))
        };
        for (line, path) in [
            ("*.log", "a.log"),
            ("*.log", "deep/down/a.log"),
            ("/top", "top"),
            ("a/b", "a/b"),
            ("**/b", "x/y/b"),
            ("a/**", "a/b/c"),
            ("a/**/c", "a/c"),
            ("a/**/c", "a/x/y/c"),
            ("file?.[ch]", "file1.c"),
            ("[!a-c]x", "dx"),
            ("\\#name", "#name"),
            ("end  ", "end"),
            ("!kept", "kept"),
        ] {
            assert!(matches(line, path, false), "{line} {path}");
        }
        for (line, path) in [
            ("/top", "deep/top"),
            ("a/b", "x/a/b"),
            ("a/*", "a/b/c"),
            ("a/**", "a"),
            ("dir/", "dir"),
            ("[!a-c]x", "bx"),
            ("# note", "# note"),
            ("", "x"),
            (
                "a*a*a*a*a*a*a*a*b",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ),
        ] {
            assert!(!matches(line, path, false), "{line} {path}");
        }
        assert!(matches("dir/", "deep/dir", true));
    }

    #[test]
    fn the_ignore_files_from_the_top_down_say_what_is_left_out() {
        let directory = Directory::with(&[]);
        let top = &directory.0;
        // Above the repository, so not read.
        fs::write(top.join(".gitignore"), "plain\n").unwrap();
        let repository = top.join("repository");
        let inside = repository.join("inside");
        fs::create_dir_all(repository.join(".git")).unwrap();
        fs::create_dir_all(inside.join("build")).unwrap();
        fs::write(
            repository.join(".gitignore"),
            "*.o\nbuild/\n/plain\ninside/own\n",
        )
        .unwrap();
        fs::write(inside.join(".gitignore"), "!wanted.o\n").unwrap();
        for file in ["a.o", "wanted.o", "own", "plain"] {
            fs::write(inside.join(file), "").unwrap();
        }
        let listing = |directory: &Path| Listing {
            directory: directory.to_owned(),
            entries: read(directory).unwrap().0,
        };
        let mut found = ignored(&listing(&inside));
        found.sort();
        assert_eq!(found, ["a.o", "build", "own"]);
        assert!(ignored(&listing(top)).is_empty());
    }

    /// A directory of its own for a test, removed afterwards.
    struct Directory(PathBuf);

    impl Directory {
        fn with(files: &[&str]) -> Self {
            let path = temporary(&std::env::temp_dir().join("vyne-directories"));
            fs::create_dir(&path).unwrap();
            let directory = Self(fs::canonicalize(path).unwrap());
            for file in files {
                // Each file holds its first name, to tell where it ends up.
                fs::write(directory.0.join(file), file).unwrap();
            }
            directory
        }

        fn listing(&self) -> Listing {
            let (entries, _) = read(&self.0).unwrap();
            Listing {
                directory: self.0.clone(),
                entries,
            }
        }

        /// The names there are, each with what it holds.
        fn holds(&self) -> Vec<String> {
            let mut found: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    let name = entry.file_name().into_string().unwrap();
                    let held = fs::read_to_string(entry.path()).unwrap_or_default();
                    format!("{name}={held}")
                })
                .collect();
            found.sort();
            found
        }

        fn change(&self, op: Op, name: &str, target: &str) -> Change {
            let target = match target {
                "" => PathBuf::new(),
                target => self.0.join(target),
            };
            Change {
                op,
                name: name.to_owned(),
                target,
            }
        }

        fn moves(&self, moves: &[(&str, &str)]) -> Vec<Change> {
            let moves = moves.iter();
            moves
                .map(|(from, to)| self.change(Op::Move, from, to))
                .collect()
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn failed(outcomes: &[(String, String)]) -> Vec<&str> {
        let failed = outcomes.iter().filter(|(_, why)| !why.is_empty());
        failed.map(|(name, _)| name.as_str()).collect()
    }

    #[test]
    fn swaps_cycles_and_chains_end_with_every_file_under_its_new_name() {
        let d = Directory::with(&["a", "b", "c", "d", "e", "f", "g"]);
        let changes = d.moves(&[
            // A swap, a cycle of three and a chain.
            ("a", "b"),
            ("b", "a"),
            ("c", "d"),
            ("d", "e"),
            ("e", "c"),
            ("f", "h"),
            ("g", "f"),
        ]);
        let outcomes = apply(&d.listing(), true, &changes);
        assert_eq!(failed(&outcomes), Vec::<&str>::new(), "{outcomes:?}");
        assert_eq!(d.holds(), ["a=b", "b=a", "c=e", "d=c", "e=d", "f=g", "h=f"]);
    }

    #[test]
    fn nothing_is_ever_replaced() {
        let d = Directory::with(&["a", "b", "c", "foo"]);
        let before = d.holds();
        // Refused before anything is done.
        for changes in [
            d.moves(&[("a", "x"), ("b", "x")]),
            d.moves(&[("a", "b")]),
            vec![d.change(Op::Copy, "a", "b")],
            vec![d.change(Op::Copy, "a", "a")],
            d.moves(&[("a", "../a")]),
        ] {
            assert!(!failed(&apply(&d.listing(), true, &changes)).is_empty());
            assert_eq!(d.holds(), before);
        }
        // Made after the listing, and so found only as it is done.
        let listing = d.listing();
        fs::write(d.0.join("new"), "new").unwrap();
        for changes in [
            d.moves(&[("a", "new")]),
            vec![d.change(Op::Copy, "b", "new")],
        ] {
            let outcomes = apply(&listing, true, &changes);
            assert!(outcomes[0].1.ends_with("is in the way"), "{outcomes:?}");
        }
        assert_eq!(d.holds(), ["a=a", "b=b", "c=c", "foo=foo", "new=new"]);
        // A name that differs only in case.
        let outcomes = apply(&d.listing(), true, &d.moves(&[("foo", "Foo")]));
        assert_eq!(failed(&outcomes), Vec::<&str>::new(), "{outcomes:?}");
        assert_eq!(d.holds(), ["Foo=foo", "a=a", "b=b", "c=c", "new=new"]);
    }

    #[test]
    fn what_has_changed_since_the_listing_is_left_alone() {
        let d = Directory::with(&["a", "b", "c", "d"]);
        let listing = d.listing();
        // Made before the old one is removed, so as to be another file.
        fs::write(d.0.join("other"), "other").unwrap();
        fs::rename(d.0.join("other"), d.0.join("b")).unwrap();
        fs::remove_file(d.0.join("c")).unwrap();
        let moves = d.moves(&[("a", "A1"), ("b", "B1"), ("c", "C1")]);
        let outcomes = apply(&listing, true, &moves);
        assert_eq!(failed(&outcomes), ["b", "c"], "{outcomes:?}");
        assert_eq!(d.holds(), ["A1=a", "b=other", "d=d"]);
        let listing = d.listing();
        fs::write(d.0.join("d"), "more than before").unwrap();
        let deletions = [d.change(Op::Delete, "d", ""), d.change(Op::Delete, "b", "")];
        assert_eq!(failed(&apply(&listing, true, &deletions)), ["d"]);
        assert_eq!(d.holds(), ["A1=a", "d=more than before"]);
        // Two viewers of a directory both read and apply what they were shown, while
        // the files are the same ones.
        let mut listings = Listings::default();
        listings.keep(1, d.listing());
        listings.keep(2, d.listing());
        assert!(listings.get(1).unwrap().1);
        assert!(listings.get(2).unwrap().1);
        // Once a later reading finds other files, the earlier one is applied no more,
        // even if it arrives last.
        fs::write(d.0.join("new"), "new").unwrap();
        listings.keep(3, d.listing());
        assert!(!listings.get(1).unwrap().1);
        fs::remove_file(d.0.join("new")).unwrap();
        listings.keep(0, d.listing());
        assert!(!listings.get(0).unwrap().1);
        assert!(listings.get(3).unwrap().1);
        // Only the newest few are kept.
        for number in 4..4 + KEPT as u64 {
            listings.keep(number, d.listing());
        }
        assert!(listings.get(3).is_err() && listings.get(4).is_ok());
        let old = apply(&d.listing(), false, &[d.change(Op::Delete, "d", "")]);
        assert_eq!(old, [(String::new(), OUT_OF_DATE.to_owned())]);
        assert_eq!(d.holds(), ["A1=a", "d=more than before"]);
    }

    #[test]
    fn creating_makes_what_is_missing_and_replaces_nothing() {
        let d = Directory::with(&["a"]);
        let create = |name| d.change(Op::Create, name, "");
        let both = [create("b"), create("c/")];
        assert_eq!(
            failed(&apply(&d.listing(), true, &both)),
            Vec::<&str>::new()
        );
        assert_eq!(d.holds(), ["a=a", "b=", "c="]);
        assert!(d.0.join("c").is_dir() && d.0.join("b").is_file());
        for name in ["a", "a/", "..", "", "/", "x/y", "../x", "x//"] {
            let outcomes = apply(&d.listing(), true, &[create(name)]);
            assert_eq!(failed(&outcomes), [name], "{outcomes:?}");
        }
        // Made after the listing, a link to nowhere included.
        let listing = d.listing();
        symlink(d.0.join("nowhere"), d.0.join("late")).unwrap();
        let outcomes = apply(&listing, true, &[create("late")]);
        assert!(outcomes[0].1.ends_with("is in the way"), "{outcomes:?}");
        assert!(!d.0.join("nowhere").exists());
        let old = apply(&d.listing(), false, &[create("z")]);
        assert_eq!(old, [(String::new(), OUT_OF_DATE.to_owned())]);
        assert!(!d.0.join("z").exists());
    }

    #[test]
    fn links_are_never_followed_out() {
        let outside = Directory::with(&["precious"]);
        let d = Directory::with(&[]);
        for name in ["gone", "copied"] {
            fs::create_dir(d.0.join(name)).unwrap();
            symlink(&outside.0, d.0.join(name).join("out")).unwrap();
        }
        let copy = [d.change(Op::Copy, "copied", "twin")];
        assert!(failed(&apply(&d.listing(), true, &copy)).is_empty());
        let twin = fs::symlink_metadata(d.0.join("twin/out")).unwrap();
        assert!(twin.file_type().is_symlink());
        let delete = [d.change(Op::Delete, "gone", "")];
        assert!(failed(&apply(&d.listing(), true, &delete)).is_empty());
        assert!(!d.0.join("gone").exists());
        assert_eq!(outside.holds(), ["precious=precious"]);
        // Into itself, said as it is and by way of a link.
        symlink(d.0.join("copied"), d.0.join("round")).unwrap();
        for target in ["copied/inside", "round/inside"] {
            let into = [d.change(Op::Copy, "copied", target)];
            assert_eq!(failed(&apply(&d.listing(), true, &into)), ["copied"]);
            assert!(!d.0.join("copied/inside").exists());
        }
    }
}
