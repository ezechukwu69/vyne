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

use vyne_core::remote::{self, Name};
use vyne_core::{COMPARED_BYTES, GitFile, GitState, decode};

/// The longest one question may take, after which Git is ended.
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);

/// The most of a repository's settings, or of what has changed in it, that is read.
const LISTED: usize = 4 << 20;

/// How a file Git keeps in large file storage begins, in the place of its text.
const LARGE: &[u8] = b"version https://git-lfs.github.com/spec/";

/// A file's time of change and length, if it is there.
pub type Stamp = Option<(SystemTime, u64)>;

/// Git in a directory, set to run nothing but itself and to fetch nothing.
pub(crate) fn git(directory: &Path) -> Command {
    hardened(directory, false)
}

/// As [`git`], for a push whose hooks the user has said to run: the hooks are left as
/// Git finds them, and nothing is set that would change what they do themselves. It is
/// not to be given to [`guard`], which turns hooks off.
pub(crate) fn git_running_hooks(directory: &Path) -> Command {
    hardened(directory, true)
}

fn hardened(directory: &Path, hooks: bool) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(directory);
    // Spare the index where Git allows: hooks are off whether it is written or not.
    git.args(["--no-pager", "--no-optional-locks"]);
    git.args(["-c", "core.fsmonitor=false"]);
    if !hooks {
        git.args(["--literal-pathspecs", "-c", "core.hooksPath=/dev/null"]);
        // A repository that lacks some of its files fetches them when they are asked
        // for, by whatever its configuration says reaches the other end.
        git.env("GIT_NO_LAZY_FETCH", "1");
    }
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

/// Jujutsu in a repository, set to run nothing but itself. A read (`read`) is given
/// `--ignore-working-copy`, which stops it from snapshotting the working copy and so from
/// recording an operation, and an empty `JJ_CONFIG`, which leaves the user's own
/// configuration out: no alias of theirs, no editor, no pager, no tool. (Checked for
/// 0.44: aliases cannot shadow a built-in command in any case, and a repository's own
/// configuration is kept with the user's, not in the repository.) A write keeps the
/// user's configuration, which holds their name and email and their signing, and the
/// editors are still turned off by command-line settings, which are the last to count.
/// Nothing is asked, there is no pager and no colour, and it runs in the repository, as
/// the paths it prints are from there.
pub(crate) fn jj(root: &Path, read: bool) -> Command {
    let mut jj = Command::new("jj");
    jj.current_dir(root).arg("-R").arg(root);
    jj.args(["--no-pager", "--color=never"]);
    for setting in [
        "ui.editor=\"false\"",
        "ui.diff-editor=\"false\"",
        "ui.merge-editor=\"false\"",
        "ui.paginate=\"never\"",
        "ui.graph.style=\"square\"",
        "fsmonitor.backend=\"none\"",
    ] {
        jj.arg(format!("--config={setting}"));
    }
    if read {
        jj.arg("--ignore-working-copy");
        jj.env("JJ_CONFIG", "/dev/null");
        // `mine()` is the changes of the user's email, which an empty configuration lacks.
        if let Some(email) = jj_email(root) {
            jj.arg(format!(
                "--config=user.email=\"{}\"",
                email.replace('\\', "\\\\").replace('"', "\\\"")
            ));
        }
    }
    jj.env("JJ_EDITOR", "false");
    jj.env("GIT_TERMINAL_PROMPT", "0");
    jj.env("GIT_ASKPASS", "");
    jj.env("SSH_ASKPASS_REQUIRE", "never");
    jj.env("GIT_ALLOW_PROTOCOL", "https:ssh:git:file");
    jj.env_remove("SSH_ASKPASS");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        jj.env_remove(name);
    }
    jj
}

/// The email Jujutsu has for the user in a repository, asked once of the user's own
/// configuration with a command that reads no repository's changes.
fn jj_email(root: &Path) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Option<String>>>> = LazyLock::new(Mutex::default);
    let mut known = KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    known
        .entry(root.to_path_buf())
        .or_insert_with(|| {
            let mut ask = jj(root, false);
            ask.args(["config", "get", "user.email"]);
            let said = run_while(ask, 4096, Duration::from_secs(5), &|| true).ok()?;
            let said = String::from_utf8_lossy(&said).trim().to_owned();
            (!said.is_empty()).then_some(said)
        })
        .clone()
}

/// What a read of Jujutsu prints, or why there is nothing: as `query` is for Git, with
/// the end of its error output too.
pub(crate) fn jj_query(root: &Path, arguments: &[&str]) -> Result<(Vec<u8>, String), String> {
    let mut question = jj(root, true);
    question.args(arguments);
    run_full(question, LISTED, PATIENCE, &crate::tasks::wanted)
}

/// The repository root of Jujutsu that a path is in, if the repository nearest to it is
/// one (a `.jj` directory, which a colocated repository has beside its `.git`).
pub fn jj_root(path: &Path) -> Option<PathBuf> {
    let root = path
        .ancestors()
        .find(|one| one.join(".jj").exists() || one.join(".git").exists())?;
    root.join(".jj").exists().then(|| root.to_path_buf())
}

/// What a question prints. Nothing if Git fails, takes too long, cannot be run or
/// prints more than `most` bytes.
fn ask(
    directory: &Path,
    arguments: &[&str],
    most: usize,
    wanted: &dyn Fn() -> bool,
) -> Option<Vec<u8>> {
    // The marks asked for as files are opened and listed are not asked of another
    // machine: only the version control commands are run there.
    if !wanted() || Name::of(directory).is_some() {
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
    command: Command,
    most: usize,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    run_full(command, most, patience, wanted).map(|(said, _)| said)
}

/// A command of Git for a repository on another machine (M23): the script that runs the
/// same there, with the same settings. None for one here.
pub(crate) fn there(command: &Command) -> Option<(Name, String)> {
    let mut arguments = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned());
    if command.get_program() != "git" || arguments.next()? != "-C" {
        return None;
    }
    let root = Name::parse(&arguments.next()?)?;
    let mut unset = Vec::new();
    let mut set = Vec::new();
    for (name, value) in command.get_envs() {
        let name = name.to_string_lossy();
        // What would have Git ask through this machine stays here.
        if name.contains("ASKPASS") || name.starts_with("VYNE_") {
            continue;
        }
        match value {
            Some(value) => {
                let value = value.to_string_lossy();
                set.push(remote::quote(&format!("{name}={value}")));
            }
            None => unset.push(format!("-u {}", remote::quote(&name))),
        }
    }
    let rest: Vec<String> = arguments
        .map(|argument| remote::quote(&remote::argument(&root, &argument)))
        .collect();
    let script = format!(
        "exec env {} {} git -C {} {}",
        unset.join(" "),
        set.join(" "),
        root.shell_path(),
        rest.join(" ")
    );
    Some((root, remote::login(&script)))
}

/// `git -C directory ...` set to run nothing the repository names ([`board_core::git::guard`]).
/// What [`run`] runs is guarded already: this is for a command that is run some other way.
pub(crate) fn guard(command: Command) -> Result<Command, String> {
    guarded(command, &|| true)
}

fn guarded(command: Command, wanted: &dyn Fn() -> bool) -> Result<Command, String> {
    let mut arguments = command.get_args().skip_while(|argument| *argument != "-C");
    let Some(directory) = arguments.nth(1).map(PathBuf::from) else {
        return Ok(command);
    };
    board_core::git::guard(command, || settings(&directory, wanted))
}

/// The settings Git reads in a repository, each with its scope.
pub(crate) fn settings(directory: &Path, wanted: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let mut question = git(directory);
    question.args(board_core::git::SETTINGS);
    run_while(question, LISTED, PATIENCE, wanted)
}

/// Whether a file goes through large file storage or a filter the repository's own settings
/// name, so that a part of it cannot be staged: Git reads such a file without the filter.
pub(crate) fn filtered(root: &Path, path: &str) -> Result<bool, String> {
    let said = query(root, &["check-attr", "-z", "filter", "--", path])?;
    let filter = String::from_utf8_lossy(&said)
        .split('\0')
        .nth(2)
        .unwrap_or("")
        .to_owned();
    if matches!(filter.as_str(), "" | "unspecified" | "unset") {
        return Ok(false);
    }
    let own = board_core::git::own_filters(&settings(root, &crate::tasks::wanted)?);
    Ok(filter == "lfs" || own.contains(&filter))
}

/// As [`run_while`], with what the command printed on its error output as well (the
/// end of it, as Jujutsu says what it will do and what it did there).
pub(crate) fn run_full(
    mut command: Command,
    most: usize,
    mut patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> Result<(Vec<u8>, String), String> {
    if command.get_program() == "git" {
        command = guarded(command, wanted)?;
    }
    let said: Vec<String> = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let who = match command.get_program().to_str() {
        Some("jj") => "Jujutsu",
        Some("gh") => "gh",
        Some("glab") => "glab",
        _ => "Git",
    };
    if let Some((machine, script)) = there(&command) {
        // Off a task, the editor's scripts wait: no login there, and not for long.
        if crate::tasks::on_task() {
            remote::open(&machine, &|| !wanted())?;
        } else if !remote::connected(&machine) {
            return Err(format!("there is no connection to {} yet", machine.host));
        } else {
            patience = patience.min(crate::remote_directories::SHORT);
        }
        let script = format!("exec /bin/sh -c {}", remote::quote(&script));
        let argv = remote::argv(&machine, false, &script)?;
        command = Command::new(&argv[0]);
        command.args(&argv[1..]);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run {who}: {error}"))?;
    let _listed = crate::monitor::list_git(child.id(), &said);
    let output = child
        .stdout
        .take()
        .ok_or_else(|| format!("{who} has no output"))?;
    let mut errors = child
        .stderr
        .take()
        .ok_or_else(|| format!("{who} has no output"))?;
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
            let spare = kept.len().saturating_sub(chunk.len() * 4);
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
                return Err(format!("{who} took too long and was stopped"));
            }
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    };
    let said = reader
        .join()
        .ok()
        .flatten()
        .ok_or_else(|| format!("{who}'s output was lost"))?;
    if said.len() > most {
        return Err(format!("{who} printed too much"));
    }
    let complaints = complaints.join().unwrap_or_default();
    if !succeeded {
        let lines = complaints.lines().map(str::trim);
        let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
        let last = &lines[lines.len().saturating_sub(3)..];
        return Err(format!("{who} failed: {}", last.join(" ")));
    }
    Ok((said, complaints))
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
    // A Jujutsu repository, colocated with Git or not, is read as one: Git is not asked.
    if let Some(root) = jj_root(directory) {
        return jj_read(&root, path, wanted);
    }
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

/// A path as a fileset names a file of the repository exactly (its own directory, no
/// pattern), with the quote and backslash escaped.
pub(crate) fn fileset(path: &str) -> String {
    format!(
        "root-file:\"{}\"",
        path.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// Where Jujutsu keeps a repository's operations, which change at every operation: the
/// directory of the heads. A workspace other than the first has a `.jj/repo` that is a
/// file naming the place, from `.jj`.
pub(crate) fn jj_operations(root: &Path) -> PathBuf {
    let own = root.join(".jj/repo");
    if own.is_dir() {
        return own.join("op_heads/heads");
    }
    let said = std::fs::read_to_string(&own).unwrap_or_default();
    root.join(".jj").join(said.trim()).join("op_heads/heads")
}

/// What Jujutsu says of a file, as `read` says it for Git: the file as the working-copy
/// change's parent has it is what changes are counted from, and it is read without
/// snapshotting, so that looking at a file records nothing. A file made since the last
/// snapshot is untracked until a snapshot takes it in.
fn jj_read(
    root: &Path,
    path: &Path,
    wanted: &dyn Fn() -> bool,
) -> Option<(GitFile, Vec<(PathBuf, Stamp)>)> {
    let name = path.strip_prefix(root).ok()?.to_str()?;
    let ask = |arguments: &[&str], most: usize| {
        if !wanted() {
            return None;
        }
        let mut question = jj(root, true);
        question.args(arguments);
        run_full(question, most, PATIENCE, wanted)
            .ok()
            .map(|(said, _)| said)
    };
    let said = ask(
        &[
            "log",
            "--no-graph",
            "--revisions=@",
            "--template=change_id.short(8) ++ \"\\x1f\" ++ if(parents.len() > 0, parents.first().commit_id(), \"\")",
        ],
        LISTED,
    )?;
    let said = String::from_utf8_lossy(&said).into_owned();
    let (change, parent) = said.trim().split_once('\x1f')?;
    // The nearest bookmark, or if there is none the change's own name.
    let near = ask(
        &[
            "log",
            "--no-graph",
            "--limit=1",
            "--revisions=latest(::@ & bookmarks(), 1)",
            "--template=local_bookmarks.map(|b| b.name()).join(\" \")",
        ],
        LISTED,
    )
    .map(|said| String::from_utf8_lossy(&said).trim().to_owned())
    .unwrap_or_default();
    let branch = near
        .split(' ')
        .next()
        .filter(|near| !near.is_empty())
        .unwrap_or(change);
    let stamps = [jj_operations(root)];
    let stamps: Vec<(PathBuf, Stamp)> = stamps
        .iter()
        .map(|path| (path.clone(), stamp(path)))
        .collect();
    let set = fileset(name);
    let listed = |revision: &str| {
        let revision = format!("--revision={revision}");
        ask(&["file", "list", &revision, &set], 16 * 1024).is_some_and(|said| !said.is_empty())
    };
    let (state, base) = if !parent.is_empty() && listed(parent) {
        let revision = format!("--revision={parent}");
        let bytes = ask(&["file", "show", &revision, &set], COMPARED_BYTES);
        let text = bytes
            .filter(|bytes| !bytes.starts_with(LARGE) && !bytes.contains(&0))
            .and_then(|bytes| decode(&bytes).ok());
        (GitState::Committed, text.map(|(text, _)| text))
    } else if listed("@") {
        (GitState::Added, Some(Default::default()))
    } else {
        (GitState::Untracked, None)
    };
    let file = GitFile {
        branch: branch.to_owned(),
        state,
        base,
        watched: stamps.iter().map(|(path, _)| path.clone()).collect(),
    };
    Some((file, stamps))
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

#[cfg(test)]
mod elsewhere {
    use super::*;

    #[test]
    fn git_of_a_repository_on_another_machine_runs_there() {
        remote::add_test_method();
        let top = std::env::temp_dir().join(format!("vyne-remote-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let root = PathBuf::from(format!("/fake:h:{}", top.display()));
        query(&root, &["init", "-q"]).unwrap();
        std::fs::write(top.join("a $(b)"), "x").unwrap();
        let said = query(&root, &["status", "--porcelain"]).unwrap();
        assert_eq!(String::from_utf8_lossy(&said), "?? \"a $(b)\"\n");
        std::fs::remove_dir_all(&top).unwrap();
    }
}
