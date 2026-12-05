//! Packages: Git commits named in a lockfile. Addresses, names, branches and
//! manifests are untrusted, so each is checked before Git or the file system sees
//! it, and no work tree is ever checked out. See `docs/features/packages.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::runtime::{Declared, Shared, lock};

/// The version of the Scheme API, which `vyne-api-version` also returns. A package
/// says which it is written for, and is loaded only by that one.
pub const API_VERSION: i64 = 1;

/// The file at the top of a package that says what it is.
const MANIFEST: &str = "vyne-package";

const LOCK_HEADER: &str = "\
# Vyne's packages, written by Vyne. Packages run as you, with all your permissions.
# Each line: name, on or off, commit, address, branch or tag followed; - for none.
";

const MANIFEST_BYTES: u64 = 4 << 10;
const LOCK_BYTES: u64 = 256 << 10;
const FILES: usize = 2_000;
const FILE_BYTES: u64 = 4 << 20;
const PACKAGE_BYTES: u64 = 32 << 20;
/// How long one fetch may take before Git is ended.
const FETCHING: Duration = Duration::from_secs(300);
const PATIENCE: Duration = Duration::from_secs(30);

/// The packages compiled into Vyne: name, manifest, and the file it loads with its
/// code. Each is loaded unless the lockfile turns it off or gives it an address.
pub(crate) const BUNDLED: [(&str, &str, &str, &str); 4] = [
    (
        "evil",
        include_str!("../packages/evil/vyne-package"),
        "evil.scm",
        include_str!("../packages/evil/evil.scm"),
    ),
    (
        "search",
        include_str!("../packages/search/vyne-package"),
        "search.scm",
        include_str!("../packages/search/search.scm"),
    ),
    (
        "vc",
        include_str!("../packages/vc/vyne-package"),
        "vc.scm",
        include_str!("../packages/vc/vc.scm"),
    ),
    (
        "browse-url",
        include_str!("../packages/browse-url/vyne-package"),
        "browse-url.scm",
        include_str!("../packages/browse-url/browse-url.scm"),
    ),
];

fn bundled(name: &str) -> bool {
    BUNDLED.iter().any(|package| package.0 == name)
}

/// Where a server keeps its packages.
#[derive(Clone, Debug)]
pub struct Packages {
    /// `packages.lock`, beside the init file.
    pub lock: PathBuf,
    /// The directory of the checkouts, one for each commit of each package.
    pub store: PathBuf,
    /// Safe start: no package is loaded, those that come with Vyne among them.
    pub safe: bool,
}

impl Packages {
    fn previous(&self) -> PathBuf {
        self.store.join("previous.lock")
    }

    fn checkout(&self, name: &str, commit: &str) -> PathBuf {
        self.store.join(name).join(commit)
    }
}

/// A line of the lockfile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub name: String,
    pub on: bool,
    pub commit: Option<String>,
    pub url: Option<String>,
    pub track: Option<String>,
}

impl Entry {
    /// The five words of the line, which is also how Scheme sees it.
    pub(crate) fn words(&self) -> [String; 5] {
        let or = |part: &Option<String>| part.clone().unwrap_or_else(|| "-".to_owned());
        [
            self.name.clone(),
            if self.on { "on" } else { "off" }.to_owned(),
            or(&self.commit),
            or(&self.url),
            or(&self.track),
        ]
    }

    fn of(words: &[&str]) -> Result<Self, String> {
        let [name, state, commit, url, track] = words else {
            return Err("a line has five words".to_owned());
        };
        check_name(name)?;
        let on = match *state {
            "on" => true,
            "off" => false,
            other => return Err(format!("{other:?} is not on or off")),
        };
        let part = |word: &str, check: fn(&str) -> Result<(), String>| match word {
            "-" => Ok::<_, String>(None),
            word => check(word).map(|()| Some(word.to_owned())),
        };
        Ok(Self {
            name: (*name).to_owned(),
            on,
            commit: part(commit, check_commit)?,
            url: part(url, check_url)?,
            track: part(track, check_track)?,
        })
    }
}

/// A package another needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Requirement {
    pub name: String,
    pub url: Option<String>,
    pub track: Option<String>,
}

/// What a package's `vyne-package` file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub name: String,
    pub api: i64,
    /// The one file loaded, from the top of the package.
    pub load: String,
    pub requires: Vec<Requirement>,
}

pub(crate) fn check_name(name: &str) -> Result<(), String> {
    let good = name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
    match good {
        true => Ok(()),
        false => Err(format!(
            "{name:?} is not a package name: lower case letters, digits and -, \
             beginning with a letter"
        )),
    }
}

/// An address Git can only fetch from: nothing that has it run a program, and nothing
/// it or `ssh` could take for an option.
pub(crate) fn check_url(url: &str) -> Result<(), String> {
    let refused = || {
        Err(format!(
            "{url:?} is not an address of a package: give https://, ssh://, file:// or \
             user@host:path"
        ))
    };
    let plain = url.len() <= 2048
        && !url.starts_with('-')
        && !url.contains("::")
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if !plain {
        return refused();
    }
    let host_is_plain = |authority: &str| {
        !authority.is_empty()
            && authority
                .split('@')
                .all(|part| !part.is_empty() && !part.starts_with('-'))
    };
    if let Some(path) = url.strip_prefix("file://") {
        return if path.starts_with('/') {
            Ok(())
        } else {
            refused()
        };
    }
    for scheme in ["https://", "ssh://"] {
        if let Some(rest) = url.strip_prefix(scheme) {
            let authority = rest.split('/').next().unwrap_or_default();
            return if host_is_plain(authority) {
                Ok(())
            } else {
                refused()
            };
        }
    }
    // `user@host:path`, which Git reaches with ssh.
    let Some((authority, path)) = url.split_once(':') else {
        return refused();
    };
    let named = authority.contains('@') && !authority.contains('/');
    match named && host_is_plain(authority) && !path.is_empty() && !path.starts_with('-') {
        true => Ok(()),
        false => refused(),
    }
}

/// A branch or tag, with nothing Git reads as more than a name.
pub(crate) fn check_track(track: &str) -> Result<(), String> {
    let good = !track.is_empty()
        && track.len() <= 255
        && !track.starts_with(['-', '/'])
        && !track.ends_with('/')
        && !track.ends_with(".lock")
        && !track.contains("..")
        && !track.contains("//")
        && track
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._/-".contains(&c));
    match good {
        true => Ok(()),
        false => Err(format!("{track:?} is not the name of a branch or tag")),
    }
}

/// A whole commit id.
pub(crate) fn check_commit(id: &str) -> Result<(), String> {
    let hex = id.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    match hex && matches!(id.len(), 40 | 64) {
        true => Ok(()),
        false => Err(format!("{id:?} is not a whole commit id")),
    }
}

/// A path that stays inside its package.
fn check_relative(path: &str) -> Result<(), String> {
    let inside = !path.is_empty()
        && !path.starts_with('/')
        && !path.ends_with('/')
        && Path::new(path).components().all(|part| match part {
            Component::Normal(name) => !name.eq_ignore_ascii_case(".git"),
            _ => false,
        });
    match inside {
        true => Ok(()),
        false => Err(format!("{path:?} is not a path inside a package")),
    }
}

/// The lines of a lockfile. An error names the line.
pub(crate) fn read_lock(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first().is_none_or(|word| word.starts_with('#')) {
            continue;
        }
        let wrong = |why: String| format!("packages.lock line {}: {why}", number + 1);
        let entry = Entry::of(&words).map_err(wrong)?;
        if entries.iter().any(|other| other.name == entry.name) {
            return Err(wrong(format!("{} is named twice", entry.name)));
        }
        entries.push(entry);
    }
    Ok(entries)
}

fn lock_text(entries: &[Entry]) -> String {
    let mut lines: Vec<String> = entries.iter().map(|one| one.words().join(" ")).collect();
    lines.sort();
    lines
        .into_iter()
        .fold(LOCK_HEADER.to_owned(), |text, line| text + &line + "\n")
}

/// What a file holds, if it is no longer than `most`. Empty if it is not there.
fn small(file: &Path, most: u64) -> Result<String, String> {
    let wrong = |why: io::Error| format!("cannot read {}: {why}", file.display());
    let opened = match fs::File::open(file) {
        Ok(opened) => opened,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(wrong(error)),
    };
    let mut text = String::new();
    opened
        .take(most + 1)
        .read_to_string(&mut text)
        .map_err(wrong)?;
    match text.len() as u64 > most {
        true => Err(format!("{} is too long", file.display())),
        false => Ok(text),
    }
}

/// What the lockfile of a server names.
pub(crate) fn locked(packages: &Packages) -> Result<Vec<Entry>, String> {
    read_lock(&small(&packages.lock, LOCK_BYTES)?)
}

pub(crate) fn manifest(text: &str) -> Result<Manifest, String> {
    let (mut name, mut api, mut load) = (None, None, None);
    let mut requires = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["name", word] => {
                check_name(word)?;
                name = Some((*word).to_owned());
            }
            ["api", word] => {
                let number = word.parse().map_err(|_| format!("api {word:?}"))?;
                api = Some(number);
            }
            ["load", word] => {
                check_relative(word)?;
                if !word.ends_with(".scm") {
                    return Err(format!("{word:?} is not a Scheme file"));
                }
                load = Some((*word).to_owned());
            }
            ["requires", needed, rest @ ..] if rest.len() <= 2 => {
                check_name(needed)?;
                if let Some(url) = rest.first() {
                    check_url(url)?;
                }
                if let Some(track) = rest.get(1) {
                    check_track(track)?;
                }
                requires.push(Requirement {
                    name: (*needed).to_owned(),
                    url: rest.first().map(|url| (*url).to_owned()),
                    track: rest.get(1).map(|track| (*track).to_owned()),
                });
            }
            [key @ ("name" | "api" | "load" | "requires"), ..] => {
                return Err(format!("the line {key} is not as it should be"));
            }
            // A description, and whatever a later Vyne reads.
            _ => {}
        }
    }
    let missing = |what: &str| format!("{MANIFEST} has no {what} line");
    Ok(Manifest {
        name: name.ok_or_else(|| missing("name"))?,
        api: api.ok_or_else(|| missing("api"))?,
        load: load.ok_or_else(|| missing("load"))?,
        requires,
    })
}

/// The manifest of a checkout, checked against the name it is locked under and the
/// API this Vyne has, with the file it loads.
fn checked_manifest(checkout: &Path, name: &str) -> Result<(Manifest, PathBuf), String> {
    let file = checkout.join(MANIFEST);
    if !fs::symlink_metadata(&file).is_ok_and(|found| found.is_file()) {
        return Err(format!("it has no {MANIFEST} file"));
    }
    let found = manifest(&small(&file, MANIFEST_BYTES)?)?;
    if found.name != name {
        return Err(format!("it calls itself {}", found.name));
    }
    if found.api != API_VERSION {
        return Err(format!(
            "it needs API {}; this Vyne has {API_VERSION}",
            found.api
        ));
    }
    let entry = checkout.join(&found.load);
    if !fs::symlink_metadata(&entry).is_ok_and(|found| found.is_file()) {
        return Err(format!("it has no file {}", found.load));
    }
    Ok((found, entry))
}

/// Git in a repository of the store, which may fetch, and only from where
/// [`check_url`] allows.
fn git_in(repo: &Path) -> Command {
    let mut git = repository::git(repo);
    git.env("GIT_ALLOW_PROTOCOL", "https:ssh:file");
    for setting in [
        "submodule.recurse=false",
        "fetch.recurseSubmodules=false",
        "transfer.fsckObjects=true",
        // Otherwise a fetch may leave work running after it.
        "gc.auto=0",
        "maintenance.auto=false",
    ] {
        git.args(["-c", setting]);
    }
    git
}

/// What a command of Git in a bare repository prints.
fn ask(repo: &Path, arguments: &[&str], most: u64, patience: Duration) -> Result<Vec<u8>, String> {
    let mut git = git_in(repo);
    git.arg("--git-dir=.").args(arguments);
    repository::run(git, usize::try_from(most).unwrap_or(usize::MAX), patience)
}

fn private(directory: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
        .map_err(|error| format!("cannot make {}: {error}", directory.display()))
}

/// Fetches a package and writes the files of one commit of it into the store: the
/// commit asked for, else the newest of the branch or tag, else of the default
/// branch. Nothing of it is run. Returns the commit and what its manifest says.
pub(crate) fn fetch(
    packages: &Packages,
    name: &str,
    url: &str,
    track: Option<&str>,
    commit: Option<&str>,
) -> Result<(String, Manifest), String> {
    check_name(name)?;
    check_url(url)?;
    track.map(check_track).transpose()?;
    commit.map(check_commit).transpose()?;
    let own = packages.store.join(name);
    private(&packages.store)?;
    private(&own)?;
    // What an interrupted fetch left.
    for left in fs::read_dir(&own).into_iter().flatten().flatten() {
        if left.file_name().to_string_lossy().starts_with(".partial-") {
            let _ = fs::remove_dir_all(left.path());
        }
    }
    let repo = own.join("repo.git");
    if !repo.join("HEAD").is_file() {
        let mut init = git_in(&own);
        init.args(["init", "--bare", "--quiet", "--template=", "repo.git"]);
        repository::run(init, 4096, PATIENCE)?;
    }
    let get = |refspecs: &[&str]| {
        let mut arguments = vec![
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--end-of-options",
            url,
        ];
        arguments.extend(refspecs);
        ask(&repo, &arguments, 64 << 10, FETCHING).map(|_| ())
    };
    let tracked = format!("+{}:refs/vyne/fetched", track.unwrap_or("HEAD"));
    let id = match commit {
        Some(id) => {
            let whole = format!("{id}^{{commit}}");
            let there = || ask(&repo, &["cat-file", "-e", &whole], 16, PATIENCE).is_ok();
            if !there() {
                // The branch may be gone; every branch and tag is asked for next.
                let first = get(&[&tracked]);
                if !there() {
                    let all = get(&[
                        "+refs/heads/*:refs/vyne/heads/*",
                        "+refs/tags/*:refs/vyne/tags/*",
                    ]);
                    all.or(first)?;
                }
                if !there() {
                    return Err(format!("the commit {id} is not in {url}"));
                }
            }
            id.to_owned()
        }
        None => {
            get(&[&tracked])?;
            let found = ask(
                &repo,
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    "refs/vyne/fetched^{commit}",
                ],
                128,
                PATIENCE,
            )?;
            String::from_utf8_lossy(&found).trim().to_owned()
        }
    };
    check_commit(&id)?;
    // So that Git's own tidying keeps it.
    let kept = format!("refs/vyne/kept/{id}");
    ask(&repo, &["update-ref", &kept, &id], 16, PATIENCE)?;
    let checkout = packages.checkout(name, &id);
    if !checkout.is_dir() {
        let partial = own.join(format!(".partial-{id}-{}", std::process::id()));
        let written = materialize(&repo, &id, &partial)
            .and_then(|()| fs::rename(&partial, &checkout).map_err(|error| error.to_string()));
        if let Err(error) = written {
            let _ = fs::remove_dir_all(&partial);
            return Err(error);
        }
    }
    let (found, _) = checked_manifest(&checkout, name)?;
    Ok((id, found))
}

/// What a fetch of the branch or tag each package follows finds newer than its locked commit,
/// as lines of `update name commit`, or `blocked name why` when the newest wants another API
/// than this Vyne has. A package that cannot be reached, or has no address or commit, says
/// nothing. It fetches, so a task runs it, never the editor.
pub(crate) fn updates(packages: &Packages) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    for entry in locked(packages)? {
        let (Some(url), Some(locked)) = (&entry.url, &entry.commit) else {
            continue;
        };
        if !entry.on {
            continue;
        }
        match fetch(packages, &entry.name, url, entry.track.as_deref(), None) {
            Ok((id, _)) if &id != locked => found.push(format!("update {} {id}", entry.name)),
            Err(why) if why.starts_with("it needs API") => {
                found.push(format!("blocked {} {why}", entry.name));
            }
            _ => {}
        }
    }
    Ok(found)
}

/// Writes the files of a commit into a new directory, from Git's objects alone, so
/// that no hook, filter or attribute of the package has anything to run in.
fn materialize(repo: &Path, id: &str, into: &Path) -> Result<(), String> {
    let listed = ask(
        repo,
        &[
            "ls-tree",
            "-r",
            "-z",
            "-l",
            "--full-tree",
            "--end-of-options",
            id,
        ],
        4 << 20,
        PATIENCE,
    )?;
    let odd = "Git listed a file oddly";
    let mut files = Vec::new();
    let mut bytes = 0_u64;
    for entry in listed
        .split(|&byte| byte == 0)
        .filter(|one| !one.is_empty())
    {
        let entry = std::str::from_utf8(entry).map_err(|_| "a file name is not UTF-8")?;
        let (about, path) = entry.split_once('\t').ok_or(odd)?;
        let about: Vec<&str> = about.split_whitespace().collect();
        let [mode, _, object, size] = about.as_slice() else {
            return Err(odd.to_owned());
        };
        if !matches!(*mode, "100644" | "100755") {
            return Err(format!(
                "{path} is a symbolic link or a submodule, which a package may not hold"
            ));
        }
        check_relative(path)?;
        check_commit(object)?;
        let size: u64 = size.parse().map_err(|_| odd)?;
        bytes = bytes.saturating_add(size);
        if size > FILE_BYTES || bytes > PACKAGE_BYTES || files.len() >= FILES {
            return Err("the package is too large".to_owned());
        }
        files.push(((*object).to_owned(), path.to_owned(), size));
    }
    private(into)?;
    // shortcut: one Git for each file; `cat-file --batch` if packages grow large.
    for (object, path, size) in files {
        let text = ask(repo, &["cat-file", "blob", &object], size, PATIENCE)?;
        let file = into.join(&path);
        private(file.parent().ok_or("a file is in no directory")?)?;
        fs::OpenOptions::new()
            .write(true)
            // Two names that are one to this file system are refused.
            .create_new(true)
            .mode(0o644)
            .open(&file)
            .and_then(|mut made| {
                made.write_all(&text)?;
                made.sync_all()
            })
            .map_err(|error| format!("cannot write {path}: {error}"))?;
    }
    Ok(())
}

/// Replaces a file at once, following a symbolic link so that it stays one.
fn replace(file: &Path, text: &str) -> Result<(), String> {
    let file = fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let wrong = |why: io::Error| format!("cannot write {}: {why}", file.display());
    let directory = file.parent().ok_or("the file is in no directory")?;
    fs::create_dir_all(directory).map_err(wrong)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let beside = directory.join(format!(".{name}.{}", std::process::id()));
    let _ = fs::remove_file(&beside);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&beside)
        .and_then(|mut made| {
            made.write_all(text.as_bytes())?;
            made.sync_all()
        })
        .and_then(|()| fs::rename(&beside, &file))
        .map_err(wrong)
}

/// Writes the lockfile, keeping what it held for [`rollback`], and removes the
/// checkouts neither names. Writing what it already says changes nothing.
pub(crate) fn write_lock(packages: &Packages, entries: &[Entry]) -> Result<(), String> {
    let before = small(&packages.lock, LOCK_BYTES)?;
    let mut held = read_lock(&before)?;
    let text = lock_text(entries);
    let mut now = read_lock(&text)?;
    held.sort_by(|a, b| a.name.cmp(&b.name));
    now.sort_by(|a, b| a.name.cmp(&b.name));
    if held == now {
        return Ok(());
    }
    private(&packages.store)?;
    replace(&packages.previous(), &before)?;
    replace(&packages.lock, &text)?;
    now.extend(held);
    collect(&packages.store, &now);
    Ok(())
}

/// Puts the lockfile back as it was before the last change, and keeps what it held,
/// so that doing it again redoes the change. False if nothing was changed yet.
pub(crate) fn rollback(packages: &Packages) -> Result<bool, String> {
    let previous = packages.previous();
    if !previous.is_file() {
        return Ok(false);
    }
    let old = small(&previous, LOCK_BYTES)?;
    read_lock(&old)?;
    let now = small(&packages.lock, LOCK_BYTES)?;
    replace(&packages.lock, &old)?;
    replace(&previous, &now)?;
    Ok(true)
}

/// Removes the checkouts of commits not kept, and what is left of packages none of
/// the kept lines name. Only directories named as the store names them.
fn collect(store: &Path, keep: &[Entry]) {
    for package in fs::read_dir(store).into_iter().flatten().flatten() {
        let name = package.file_name().to_string_lossy().into_owned();
        if check_name(&name).is_err() || !package.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        if !keep.iter().any(|one| one.name == name) {
            let _ = fs::remove_dir_all(package.path());
            continue;
        }
        for checkout in fs::read_dir(package.path()).into_iter().flatten().flatten() {
            let found = checkout.file_name().to_string_lossy().into_owned();
            let kept = |one: &Entry| one.name == name && one.commit.as_ref() == Some(&found);
            let stale = check_commit(&found).is_ok() && !keep.iter().any(kept);
            if stale || found.starts_with(".partial-") {
                let _ = fs::remove_dir_all(checkout.path());
            }
        }
    }
}

/// A package to load.
#[derive(Clone, Debug)]
pub struct Load {
    pub name: String,
    /// The file loaded, and what it holds.
    pub entry: PathBuf,
    pub code: String,
    pub requires: Vec<String>,
}

/// What to load as a server starts.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Each after those it requires, else by name.
    pub load: Vec<Load>,
    /// What keeps packages from loading, to be said.
    pub problems: Vec<String>,
    /// Packages whose locked commit is not in the store.
    pub missing: Vec<String>,
}

/// Whether a package that comes with Vyne is the one used: neither turned off nor
/// given an address to be fetched from instead.
fn own_is_used(entries: &[Entry], name: &str) -> bool {
    entries
        .iter()
        .all(|one| one.name != name || (one.on && one.url.is_none()))
}

/// The packages that come with Vyne and are to be loaded, as `engine` does.
pub(crate) fn bundled_to_load(
    packages: Option<&Packages>,
) -> impl Iterator<Item = (&'static str, &'static str, &'static str, &'static str)> {
    let safe = packages.is_some_and(|packages| packages.safe);
    // A lockfile that cannot be read turns nothing off; `plan` says what is wrong.
    let entries = packages.and_then(|packages| locked(packages).ok());
    let entries = entries.unwrap_or_default();
    BUNDLED
        .into_iter()
        .filter(move |package| !safe && own_is_used(&entries, package.0))
}

/// Works out which of the locked packages load, and in what order. Those that come
/// with Vyne are loaded before, and only count as there to be required.
pub fn plan(packages: &Packages) -> Plan {
    let mut plan = Plan::default();
    if packages.safe {
        return plan;
    }
    let entries = match locked(packages) {
        Ok(entries) => entries,
        Err(problem) => {
            plan.problems.push(problem);
            return plan;
        }
    };
    let mut waiting: BTreeMap<String, Load> = BTreeMap::new();
    for entry in &entries {
        if !entry.on || (bundled(&entry.name) && entry.url.is_none()) {
            continue;
        }
        let checkout = entry
            .commit
            .as_ref()
            .map(|commit| packages.checkout(&entry.name, commit))
            .filter(|checkout| fs::symlink_metadata(checkout).is_ok_and(|found| found.is_dir()));
        let Some(checkout) = checkout else {
            plan.missing.push(entry.name.clone());
            continue;
        };
        let read = checked_manifest(&checkout, &entry.name).and_then(|(manifest, file)| {
            let code = small(&file, FILE_BYTES)?;
            Ok(Load {
                name: entry.name.clone(),
                entry: file,
                code,
                requires: manifest.requires.into_iter().map(|one| one.name).collect(),
            })
        });
        match read {
            Ok(load) => {
                waiting.insert(entry.name.clone(), load);
            }
            Err(why) => plan
                .problems
                .push(format!("{} was not loaded: {why}", entry.name)),
        }
    }
    let own: BTreeSet<&str> = BUNDLED
        .iter()
        .map(|package| package.0)
        .filter(|name| own_is_used(&entries, name))
        .collect();
    // Leaving one out may leave out those that require it.
    loop {
        let lacking = waiting.values().find_map(|load| {
            let needed = load
                .requires
                .iter()
                .find(|needed| !own.contains(needed.as_str()) && !waiting.contains_key(*needed))?;
            let off = entries.iter().any(|one| one.name == *needed && !one.on);
            let why = if off { "is off" } else { "cannot be loaded" };
            let problem = format!(
                "{} was not loaded: it needs {needed}, which {why}",
                load.name
            );
            Some((load.name.clone(), problem))
        });
        let Some((name, problem)) = lacking else {
            break;
        };
        waiting.remove(&name);
        plan.problems.push(problem);
    }
    let mut ready: BTreeSet<String> = own.iter().map(|name| (*name).to_owned()).collect();
    loop {
        let next = waiting
            .values()
            .find(|load| load.requires.iter().all(|needed| ready.contains(needed)))
            .map(|load| load.name.clone());
        let Some(load) = next.and_then(|name| waiting.remove(&name)) else {
            break;
        };
        ready.insert(load.name.clone());
        plan.load.push(load);
    }
    if !waiting.is_empty() {
        let names: Vec<&str> = waiting.keys().map(String::as_str).collect();
        plan.problems.push(format!(
            "not loaded, as their requirements go in a circle: {}",
            names.join(", ")
        ));
    }
    plan
}

/// Every package there is, with how it stands and what it requires.
pub(crate) fn status(packages: &Packages) -> Result<Vec<(Entry, String, Vec<String>)>, String> {
    let mut entries = locked(packages)?;
    for (name, ..) in BUNDLED {
        if entries.iter().all(|one| one.name != name) {
            entries.push(Entry {
                name: name.to_owned(),
                on: true,
                commit: None,
                url: None,
                track: None,
            });
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let stands = |entry: &Entry| {
        if bundled(&entry.name) && entry.url.is_none() {
            return ("comes with Vyne".to_owned(), Vec::new());
        }
        let checkout = entry
            .commit
            .as_ref()
            .map(|commit| packages.checkout(&entry.name, commit));
        let Some(checkout) = checkout.filter(|checkout| checkout.is_dir()) else {
            return ("not installed".to_owned(), Vec::new());
        };
        match checked_manifest(&checkout, &entry.name) {
            Ok((found, _)) => {
                let needs = found.requires.into_iter().map(|one| one.name).collect();
                ("installed".to_owned(), needs)
            }
            Err(why) => (format!("broken: {why}"), Vec::new()),
        }
    };
    Ok(entries
        .into_iter()
        .map(|entry| {
            let (how, needs) = stands(&entry);
            (entry, how, needs)
        })
        .collect())
}

/// Refuses a package whose file defines, at its top level, a name that is not its
/// own, or one there is already: no package replaces another's function, or Vyne's,
/// by accident. It is no guard against one that means to.
pub(crate) fn check_names(
    package: &str,
    names: &[String],
    mut defined: impl FnMut(&str) -> bool,
) -> Result<(), String> {
    let prefix = format!("{package}-");
    for name in names {
        let own = name.strip_prefix('%').unwrap_or(name);
        if !own.starts_with(&prefix) && own != package {
            return Err(format!(
                "it defines {name}, whose name does not begin with {prefix}"
            ));
        }
        if defined(name) {
            return Err(format!("it defines {name}, which there is already"));
        }
    }
    Ok(())
}

/// The functions behind the package commands of `packages.scm`. Each checks what it
/// is given again: any script can call it.
pub(crate) fn register(
    engine: &mut Engine,
    packages: Option<Packages>,
    declared: &Shared<Declared>,
) {
    let safe = packages.as_ref().is_some_and(|packages| packages.safe);
    engine.register_fn("%package-safe?", move || safe);
    let theirs = Arc::clone(declared);
    engine.register_fn("%packages-loaded", move || {
        lock(&theirs).loaded.keys().cloned().collect::<Vec<_>>()
    });
    let kept = move || {
        let none = || "this server keeps no packages".to_owned();
        packages.clone().ok_or_else(none)
    };
    // With nowhere to keep packages there are none to list, and nothing to undo.
    let here = kept.clone();
    engine.register_fn("%package-lock", move || {
        let entries = match here() {
            Ok(packages) => locked(&packages)?,
            Err(_) => Vec::new(),
        };
        let rows = entries.iter().map(|entry| entry.words().to_vec());
        Ok::<_, String>(rows.collect::<Vec<_>>())
    });
    let here = kept.clone();
    let theirs = Arc::clone(declared);
    engine.register_fn("%package-write-lock!", move |rows: Vec<Vec<String>>| {
        let entries = rows.iter().map(|row| {
            let words: Vec<&str> = row.iter().map(String::as_str).collect();
            Entry::of(&words)
        });
        write_lock(&here()?, &entries.collect::<Result<Vec<_>, _>>()?)?;
        // Even if it says what it did: a package it names may only now be here.
        lock(&theirs).relock = true;
        Ok::<_, String>(())
    });
    let here = kept.clone();
    let theirs = Arc::clone(declared);
    engine.register_fn("%package-rollback!", move || match here() {
        Ok(packages) => {
            let back = rollback(&packages)?;
            lock(&theirs).relock |= back;
            Ok::<_, String>(back)
        }
        Err(_) => Ok(false),
    });
    let here = kept.clone();
    engine.register_fn(
        "%package-fetch!",
        move |name: String, url: String, track: String, commit: String| {
            let some = |word: &str| (word != "-").then(|| word.to_owned());
            let (track, commit) = (some(&track), some(&commit));
            let (id, found) = fetch(&here()?, &name, &url, track.as_deref(), commit.as_deref())?;
            // The commit, then each requirement as `name address branch`.
            let needs = found.requires.into_iter().map(|one| {
                let or = |part: Option<String>| part.unwrap_or_else(|| "-".to_owned());
                format!("{} {} {}", one.name, or(one.url), or(one.track))
            });
            Ok::<_, String>(std::iter::once(id).chain(needs).collect::<Vec<_>>())
        },
    );
    let here = kept.clone();
    engine.register_fn("%package-updates", move || updates(&here()?));
    engine.register_fn("%package-status", move || {
        let found = match kept() {
            Ok(packages) => status(&packages)?,
            Err(_) => Vec::new(),
        };
        let rows = found.into_iter().map(|(entry, how, needs)| {
            let mut row = entry.words().to_vec();
            row.push(how);
            row.extend(needs);
            row
        });
        Ok::<_, String>(rows.collect::<Vec<_>>())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    /// A directory of its own, removed afterwards.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("vyne-packages-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn packages(&self) -> Packages {
            Packages {
                lock: self.0.join("config/packages.lock"),
                store: self.0.join("store"),
                safe: false,
            }
        }

        /// A repository holding a package, and its address and commit.
        fn repository(&self, name: &str, requires: &str) -> (String, String) {
            let repo = self.0.join(format!("repo-{name}"));
            fs::create_dir_all(&repo).unwrap();
            git(&repo, &["init", "--quiet", "--initial-branch=main"]);
            let manifest = format!("name {name}\napi 1\nload main.scm\n{requires}");
            fs::write(repo.join(MANIFEST), manifest).unwrap();
            fs::write(repo.join("main.scm"), "").unwrap();
            let id = commit(&repo);
            (format!("file://{}", repo.display()), id)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn git(directory: &Path, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(directory)
            .args(["-c", "user.name=Tester", "-c", "commit.gpgsign=false"])
            .args(["-c", "user.email=tester@example.invalid"])
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(repo: &Path) -> String {
        git(repo, &["add", "--all"]);
        git(repo, &["commit", "--quiet", "--allow-empty", "-m", "next"]);
        git(repo, &["rev-parse", "HEAD"])
    }

    fn entry(name: &str, commit: &str, url: &str) -> Entry {
        Entry::of(&[name, "on", commit, url, "-"]).unwrap()
    }

    #[test]
    fn addresses_that_could_run_something_are_refused() {
        for bad in [
            "ext::sh -c x",
            "ext::sh",
            "fd::3",
            "-oProxyCommand=x",
            "--upload-pack=x",
            "http://host/x",
            "git://host/x",
            "/a/path",
            "ssh://-oProxyCommand=x/y",
            "ssh://user@-x/y",
            "-x@host:y",
            "user@host:-y",
            "file://relative",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        for good in [
            "https://example.com/a.git",
            "ssh://git@example.com:22/a",
            "git@example.com:a/b.git",
            "file:///a/b",
        ] {
            assert!(check_url(good).is_ok(), "{good}");
        }
        for bad in ["-x", "a..b", "a b", "x@{1}", "/a", "a.lock"] {
            assert!(check_track(bad).is_err(), "{bad}");
        }
        assert!(check_name("../x").is_err());
        assert!(manifest("name a\napi 1\nload ../x.scm\n").is_err());
        assert!(manifest("name a\napi 1\nload .git/x.scm\n").is_err());
        assert!(read_lock("a on - - -\na on - - -\n").is_err());
        let names = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert!(check_names("a", &names(&["a-x", "%a-y", "a"]), |_| false).is_ok());
        assert!(check_names("a", &names(&["message!"]), |_| false).is_err());
        assert!(check_names("a", &names(&["a-x"]), |_| true).is_err());
        for (name, text, ..) in BUNDLED {
            let found = manifest(text).unwrap();
            assert_eq!((found.name.as_str(), found.api), (name, API_VERSION));
        }

        let place = Place::new("refused");
        let packages = place.packages();
        assert!(fetch(&packages, "a", "ext::sh", None, None).is_err());
        assert!(!packages.store.exists());
    }

    #[test]
    fn a_commit_is_fetched_as_named_and_links_and_submodules_are_refused() {
        let place = Place::new("fetch");
        let packages = place.packages();
        let (url, first) = place.repository("a", "");
        let repo = place.0.join("repo-a");
        fs::write(repo.join("main.scm"), "; second").unwrap();
        let second = commit(&repo);

        let (id, _) = fetch(&packages, "a", &url, None, None).unwrap();
        assert_eq!(id, second);
        let (id, _) = fetch(&packages, "a", &url, Some("main"), Some(&first)).unwrap();
        assert_eq!(id, first);
        let old = packages.checkout("a", &first);
        assert_eq!(fs::read_to_string(old.join("main.scm")).unwrap(), "");
        assert!(!old.join(".git").exists());
        let gone = "0".repeat(40);
        assert!(fetch(&packages, "a", &url, None, Some(&gone)).is_err());

        fs::write(repo.join(MANIFEST), "name a\napi 2\nload main.scm\n").unwrap();
        commit(&repo);
        let refused = fetch(&packages, "a", &url, None, None).unwrap_err();
        assert!(refused.contains("needs API 2"), "{refused}");
        fs::write(repo.join(MANIFEST), "name a\napi 1\nload main.scm\n").unwrap();
        commit(&repo);

        let sub = format!("160000,{first},sub");
        git(&repo, &["update-index", "--add", "--cacheinfo", &sub]);
        git(&repo, &["commit", "--quiet", "-m", "submodule"]);
        let refused = fetch(&packages, "a", &url, None, None).unwrap_err();
        assert!(refused.contains("submodule"), "{refused}");
        git(&repo, &["rm", "--quiet", "--cached", "sub"]);
        std::os::unix::fs::symlink("/etc/passwd", repo.join("link")).unwrap();
        let linked = commit(&repo);
        let refused = fetch(&packages, "a", &url, None, None).unwrap_err();
        assert!(refused.contains("symbolic link"), "{refused}");
        assert!(!packages.checkout("a", &linked).exists());
    }

    #[test]
    fn a_newer_commit_is_an_update_and_one_for_another_api_is_blocked() {
        let place = Place::new("updates");
        let packages = place.packages();
        let (url, first) = place.repository("a", "");
        fetch(&packages, "a", &url, None, None).unwrap();
        write_lock(&packages, &[entry("a", &first, &url)]).unwrap();
        assert!(updates(&packages).unwrap().is_empty());

        let repo = place.0.join("repo-a");
        fs::write(repo.join("main.scm"), "; second").unwrap();
        let second = commit(&repo);
        assert_eq!(updates(&packages).unwrap(), [format!("update a {second}")]);

        fs::write(repo.join(MANIFEST), "name a\napi 2\nload main.scm\n").unwrap();
        commit(&repo);
        let blocked = updates(&packages).unwrap();
        assert_eq!(blocked.len(), 1, "{blocked:?}");
        assert!(
            blocked[0].starts_with("blocked a it needs API 2"),
            "{blocked:?}"
        );
    }

    #[test]
    fn the_lock_rolls_back_and_the_load_order_follows_requirements() {
        let place = Place::new("lock");
        let packages = place.packages();
        let (a_url, a) = place.repository("a", "requires b\n");
        let (b_url, b) = place.repository("b", "requires evil\n");
        fetch(&packages, "a", &a_url, None, None).unwrap();
        fetch(&packages, "b", &b_url, None, None).unwrap();
        let both = [entry("a", &a, &a_url), entry("b", &b, &b_url)];

        write_lock(&packages, &both).unwrap();
        let names: Vec<String> = plan(&packages)
            .load
            .into_iter()
            .map(|load| load.name)
            .collect();
        assert_eq!(names, ["b", "a"]);

        // Without Evil neither can load, and each says why.
        let evil = Entry::of(&["evil", "off", "-", "-", "-"]).unwrap();
        let without = [both[0].clone(), both[1].clone(), evil];
        write_lock(&packages, &without).unwrap();
        let planned = plan(&packages);
        assert_eq!(planned.problems.len(), 2, "{:?}", planned.problems);
        assert!(planned.load.is_empty());

        assert!(rollback(&packages).unwrap());
        assert_eq!(locked(&packages).unwrap(), both);
        // Writing the same keeps what rollback goes back to.
        write_lock(&packages, &both).unwrap();
        assert!(rollback(&packages).unwrap());
        assert_eq!(locked(&packages).unwrap().len(), 3);

        // Two writes later nothing names the first package.
        write_lock(&packages, &both[1..]).unwrap();
        assert!(packages.checkout("a", &a).exists());
        write_lock(&packages, &[]).unwrap();
        assert!(!packages.store.join("a").exists());
        assert!(packages.checkout("b", &b).exists());
    }
}
