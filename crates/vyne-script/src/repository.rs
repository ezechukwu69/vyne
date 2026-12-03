//! Asking Git about files, with the user's own `git`. A repository's configuration
//! can name programs for Git to run, so everything that would have it run one is
//! switched off: opening a file of a repository nobody trusts runs nothing of its.
//! See `docs/features/git.md`.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use vyne_core::{COMPARED_BYTES, GitFile, GitState, decode};

/// The longest one question may take, after which Git is ended.
const PATIENCE: Duration = Duration::from_secs(10);

/// The most of a repository's settings, or of what has changed in it, that is read.
const LISTED: usize = 4 << 20;

/// How a file Git keeps in large file storage begins, in the place of its text.
const LARGE: &[u8] = b"version https://git-lfs.github.com/spec/";

/// A file's time of change and length, if it is there.
pub type Stamp = Option<(SystemTime, u64)>;

/// Git in a directory, set to run nothing but itself and to fetch nothing.
pub(crate) fn git(directory: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(directory);
    // Without the lock the index is not written, which would run a hook.
    git.args(["--no-pager", "--no-optional-locks", "--literal-pathspecs"]);
    git.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.hooksPath=/dev/null",
    ]);
    // A repository that lacks some of its files fetches them when they are asked
    // for, by whatever its configuration says reaches the other end.
    git.env("GIT_NO_LAZY_FETCH", "1");
    git.env("GIT_ALLOW_PROTOCOL", "");
    git.env("GIT_TERMINAL_PROMPT", "0");
    // Those a hook or another tool that started Vyne may have left.
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_NAMESPACE",
    ] {
        git.env_remove(name);
    }
    git
}

/// What a question prints. Nothing if Git fails, takes too long, cannot be run or
/// prints more than `most` bytes.
fn ask(
    directory: &Path,
    arguments: &[&str],
    most: usize,
    wanted: &dyn Fn() -> bool,
) -> Option<Vec<u8>> {
    if !wanted() {
        return None;
    }
    let mut question = git(directory);
    question.args(arguments);
    run_while(question, most, PATIENCE, wanted).ok()
}

/// What a question of the hardened Git prints, or why there is none: it keeps the time
/// and size limits, and is ended once the task asking is dropped.
pub(crate) fn query(directory: &Path, arguments: &[&str]) -> Result<Vec<u8>, String> {
    let mut question = git(directory);
    question.args(arguments);
    run_while(question, LISTED, PATIENCE, &crate::tasks::wanted)
}

/// What a command prints, or why there is none: it fails, takes too long, cannot be
/// run or prints more than `most` bytes.
pub(crate) fn run(command: Command, most: usize, patience: Duration) -> Result<Vec<u8>, String> {
    run_while(command, most, patience, &|| true)
}

/// As [`run`], ending the command as soon as its answer is no longer `wanted`.
fn run_while(
    mut command: Command,
    most: usize,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let said: Vec<String> = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run Git: {error}"))?;
    let _listed = crate::monitor::list_git(child.id(), &said);
    let output = child.stdout.take().ok_or("Git has no output")?;
    let mut errors = child.stderr.take().ok_or("Git has no output")?;
    // Read as it comes, or Git would wait for room. Past the limit the pipe is
    // closed, which ends it.
    let reader = thread::spawn(move || {
        let mut said = Vec::new();
        let read = output.take(most as u64 + 1).read_to_end(&mut said);
        read.ok().map(|_| said)
    });
    // All of it is read, and the end kept, which says why.
    let complaints = thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0; 4096];
        while let Ok(read @ 1..) = errors.read(&mut chunk) {
            kept.extend_from_slice(&chunk[..read]);
            let spare = kept.len().saturating_sub(chunk.len());
            kept.drain(..spare);
        }
        String::from_utf8_lossy(&kept).into_owned()
    });
    let until = Instant::now() + patience;
    let mut pause = Duration::from_micros(200);
    let succeeded = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < until && wanted() => {}
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                // Whatever it started may hold the pipes open.
                return Err("Git took too long and was stopped".to_owned());
            }
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    };
    let said = reader
        .join()
        .ok()
        .flatten()
        .ok_or("Git's output was lost")?;
    if said.len() > most {
        return Err("Git printed too much".to_owned());
    }
    if !succeeded {
        let complaints = complaints.join().unwrap_or_default();
        let lines = complaints.lines().map(str::trim);
        let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
        let last = &lines[lines.len().saturating_sub(3)..];
        return Err(format!("Git failed: {}", last.join(" ")));
    }
    Ok(said)
}

/// What a question prints, without the break at its end.
fn line(directory: &Path, arguments: &[&str], wanted: &dyn Fn() -> bool) -> Option<String> {
    let said = ask(directory, arguments, 16 * 1024, wanted)?;
    let said = String::from_utf8(said).ok()?;
    Some(said.trim_end_matches(['\n', '\r']).to_owned())
}

/// What Git says of a file, with the repository's files that it depends on as they
/// were before it was asked. Nothing if the file is in no repository's working tree,
/// or there is no Git.
pub fn read(path: &Path, wanted: &dyn Fn() -> bool) -> Option<(GitFile, Vec<(PathBuf, Stamp)>)> {
    let directory = path.parent()?;
    let name = path.file_name()?.to_str()?;
    let places = [
        "rev-parse",
        "--is-inside-work-tree",
        "--absolute-git-dir",
        "--git-common-dir",
    ];
    let places = line(directory, &places, wanted)?;
    let mut places = places.lines();
    if places.next() != Some("true") {
        return None;
    }
    let own = PathBuf::from(places.next()?);
    // Said from the directory asked in, unless it is said in whole.
    let common = directory.join(places.next()?);
    let full = line(directory, &["symbolic-ref", "--quiet", "HEAD"], wanted);
    let branch = match &full {
        Some(full) => full.strip_prefix("refs/heads/").unwrap_or(full).to_owned(),
        None => line(directory, &["rev-parse", "--short", "HEAD"], wanted)?,
    };
    // A commit, a switch and staging each change one of these.
    let mut watched = vec![
        own.join("HEAD"),
        own.join("index"),
        own.join("logs/HEAD"),
        common.join("packed-refs"),
    ];
    watched.extend(full.map(|full| common.join(full)));
    let stamps = watched.iter().map(|path| (path.clone(), stamp(path)));
    let stamps = stamps.collect();

    let committed = format!("HEAD:./{name}");
    let size = line(directory, &["cat-file", "-s", &committed], wanted);
    let (state, base) = match size.and_then(|size| size.parse::<usize>().ok()) {
        Some(size) => {
            let bytes = (size <= COMPARED_BYTES)
                .then(|| ask(directory, &["cat-file", "blob", &committed], size, wanted))
                .flatten()
                .filter(|bytes| !bytes.starts_with(LARGE) && !bytes.contains(&0));
            let text = bytes.and_then(|bytes| decode(&bytes).ok());
            (GitState::Committed, text.map(|(text, _)| text))
        }
        None => {
            let known = ["ls-files", "--error-unmatch", "--", name];
            if ask(directory, &known, 16 * 1024, wanted).is_some() {
                (GitState::Added, Some(Default::default()))
            } else if ask(directory, &["check-ignore", "-q", "--", name], 0, wanted).is_some() {
                (GitState::Ignored, None)
            } else {
                (GitState::Untracked, None)
            }
        }
    };
    let file = GitFile {
        branch,
        state,
        base,
        watched,
    };
    Some((file, stamps))
}

/// Names to leave settings of the repository's own out by: the filters it names,
/// which Git would run to see whether a file has changed.
fn own_filters(directory: &Path, wanted: &dyn Fn() -> bool) -> Option<Vec<String>> {
    let said = ask(
        directory,
        &["config", "--null", "--show-scope", "--list"],
        LISTED,
        wanted,
    )?;
    let said = String::from_utf8_lossy(&said).into_owned();
    // A scope, then a name and its value a line apart.
    let mut parts = said.split('\0');
    let mut found = Vec::new();
    while let (Some(scope), Some(setting)) = (parts.next(), parts.next()) {
        let name = setting.split('\n').next().unwrap_or(setting);
        let filter = name.strip_prefix("filter.");
        let filter = filter.and_then(|rest| rest.rsplit_once('.'));
        if let Some((filter, _)) = filter
            && matches!(scope, "local" | "worktree")
            && !found.iter().any(|one| one == filter)
        {
            found.push(filter.to_owned());
        }
    }
    Some(found)
}

/// What has changed of what a directory holds since the last commit, by name:
/// `modified`, `added`, `untracked` or `conflicted`. A directory in it is `untracked`
/// if all of it is, and otherwise `modified` if anything in it has changed. Empty if
/// the directory is in no repository's working tree, Git takes longer than
/// `patience`, or the answer stops being `wanted`.
///
/// Filters that the repository's own settings name are not run, so a file that one
/// would make the same as the commit's is said to be modified.
pub fn statuses(
    directory: &Path,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> BTreeMap<String, &'static str> {
    changed(directory, patience, wanted).unwrap_or_default()
}

fn changed(
    directory: &Path,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> Option<BTreeMap<String, &'static str>> {
    let mut found = BTreeMap::new();
    for (path, state) in records(directory, patience, wanted)? {
        let (name, deeper) = path.split_once('/').unwrap_or((&path, ""));
        // A directory holds what has changed in it.
        let state = match deeper {
            "" => state,
            _ => "modified",
        };
        found
            .entry(name.to_owned())
            .and_modify(|was| {
                if *was != state {
                    *was = "modified";
                }
            })
            .or_insert(state);
    }
    Some(found)
}

/// What has changed of all that is in a directory and below it, by path from there,
/// as [`statuses`] says it. A directory all of which is untracked stands for its
/// files, with `/` at its end.
pub fn changed_files(
    directory: &Path,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> BTreeMap<String, &'static str> {
    let found = records(directory, patience, wanted).unwrap_or_default();
    found.into_iter().collect()
}

/// Where the repository a directory is in keeps itself, which Git writes to at each
/// commit, switch and staging.
pub fn git_directory(directory: &Path) -> Option<PathBuf> {
    let found = directory
        .ancestors()
        .find(|one| one.join(".git").exists())?;
    let git = found.join(".git");
    if git.is_dir() {
        return Some(git);
    }
    // A worktree has a file that says where it is.
    let said = std::fs::read_to_string(&git).ok()?;
    let place = said.strip_prefix("gitdir:")?.trim();
    Some(found.join(place)).filter(|place| place.is_dir())
}

fn records(
    directory: &Path,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> Option<Vec<(String, &'static str)>> {
    // Most listings outside a repository need not wait for Git to start and say so.
    let real = directory.canonicalize().ok()?;
    if !real.ancestors().any(|one| one.join(".git").exists()) {
        return None;
    }
    // The directory's place in the repository, which paths are said from.
    let prefix = line(directory, &["rev-parse", "--show-prefix"], wanted)?;
    let mut question = git(directory);
    question.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=normal",
        "--ignore-submodules=all",
        "--no-renames",
        "--",
        ".",
    ]);
    // Given by the environment, which takes any name, as `-c` does not one with =.
    let mut given = 0;
    for filter in own_filters(directory, wanted)? {
        for (setting, value) in [
            ("clean", ""),
            ("smudge", ""),
            ("process", ""),
            ("required", "false"),
        ] {
            question.env(
                format!("GIT_CONFIG_KEY_{given}"),
                format!("filter.{filter}.{setting}"),
            );
            question.env(format!("GIT_CONFIG_VALUE_{given}"), value);
            given += 1;
        }
    }
    question.env("GIT_CONFIG_COUNT", given.to_string());
    let said = run_while(question, LISTED, patience, wanted).ok()?;
    let mut found = Vec::new();
    for record in String::from_utf8_lossy(&said).split_terminator('\0') {
        let (Some(code), Some(path)) = (record.get(..2), record.get(3..)) else {
            continue;
        };
        let Some(path) = path.strip_prefix(&prefix) else {
            continue;
        };
        let state = match code {
            "??" => "untracked",
            "DD" | "AA" => "conflicted",
            _ if code.contains('U') => "conflicted",
            "A " => "added",
            _ => "modified",
        };
        found.push((path.to_owned(), state));
    }
    Some(found)
}

/// A file of a repository's as it is now, for telling when it changes.
pub fn stamp(path: &Path) -> Stamp {
    let about = std::fs::metadata(path).ok()?;
    Some((about.modified().ok()?, about.len()))
}
