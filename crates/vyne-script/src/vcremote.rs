//! Fetch, pull, push, merge and rebase of a Git repository (M9, G8a): what the argument
//! list of each is, which a script runs on a task into a buffer so that its progress is
//! seen, and what Git said when it ended. Nothing here runs a remote command: it builds
//! the line, after checking the names and the repository's own settings, and Scheme
//! starts it. A command that reaches a remote runs with the protocols limited, no
//! prompt and no program the repository's own settings name. See `docs/site/vc.md`.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vcbranch::branch_name;
use crate::vclog::names_programs;
use crate::vcs::{full, revision, text_of};
use crate::vcstash::stash_ref;
use crate::vctodo::{editor_for, kept, squash_message, stopped_at_reword};

/// The protocols a remote command may use: nothing else, `ext::` above all.
const PROTOCOLS: [&str; 4] = ["https", "ssh", "git", "file"];

/// What each verb takes as its own arguments: nothing else gets through.
fn allowed(verb: &str) -> &'static [&'static str] {
    match verb {
        "fetch" => &["--prune"],
        "pull" => &["--rebase", "--ff-only", "--autostash"],
        "push" => &["--set-upstream", "--force-with-lease", "--verify"],
        "push-delete" => &["--verify"],
        "merge" => &["--no-ff", "--ff-only", "--autostash"],
        "rebase" | "rebase-i" => &["--autostash", "--rebase-merges", "--update-refs"],
        "stash-push" => &["--include-untracked", "--keep-index"],
        _ => &[],
    }
}

/// Removes the user and password of a URL (`https://user:token@host/path` becomes
/// `https://host/path`), wherever one is in a text.
pub(crate) fn strip_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || matches!(c, '"' | '\'' | '>' | ')'))
            .unwrap_or(tail.len());
        let authority = &tail[..end];
        out.push_str(
            authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host),
        );
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// The remotes of the repository, by name.
fn remotes(root: &Path) -> Result<Vec<String>, String> {
    let said = repository::query(root, &["remote"])?;
    Ok(String::from_utf8_lossy(&said)
        .lines()
        .map(str::to_owned)
        .collect())
}

/// A remote's name, which `git remote` lists: nothing the user typed that Git would take
/// for an option, or a URL.
fn remote_name<'a>(root: &Path, name: &'a str) -> Result<&'a str, String> {
    let bad = || format!("{name:?} is not a remote of this repository");
    if name.is_empty() || name.starts_with('-') || name.contains(['\0', '\n']) {
        return Err(bad());
    }
    if remotes(root)?.iter().any(|one| one == name) {
        Ok(name)
    } else {
        Err(bad())
    }
}

/// A branch of a remote, or of this repository, as it is to be named to Git.
fn ref_name<'a>(root: &Path, name: &'a str) -> Result<&'a str, String> {
    // A leading + in a refspec forces the update.
    if name.contains("..") || name.starts_with('+') {
        return Err(format!("{name:?} is not a branch name"));
    }
    branch_name(root, name)
}

/// What a merge or a rebase is to take: a name that is a commit, as it was typed, as it
/// is the name that Git says in its messages. Not an option, and not a range.
pub(crate) fn commit_name<'a>(root: &Path, name: &'a str) -> Result<&'a str, String> {
    revision(name)?;
    if name.contains("..") {
        return Err(format!("{name:?} is not a commit"));
    }
    let named = format!("{name}^{{commit}}");
    repository::query(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &named,
        ],
    )
    .map_err(|_| format!("{name} is not a commit"))?;
    Ok(name)
}

/// Why a command that reaches a remote must not run, if the repository's own settings
/// (its config and what that includes, and a worktree's) name a program Git would run
/// to reach it. The user's own settings are theirs and run as they are.
fn refused_for_remote(root: &Path) -> Result<(), String> {
    let said = repository::query(root, &["config", "--null", "--show-scope", "--list"])?;
    let said = String::from_utf8_lossy(&said).into_owned();
    let mut parts = said.split('\0');
    while let (Some(scope), Some(setting)) = (parts.next(), parts.next()) {
        if !matches!(scope, "local" | "worktree") {
            continue;
        }
        let name = setting.split('\n').next().unwrap_or(setting);
        if let Some(why) = names_remote_program(name) {
            return Err(format!(
                "This repository's own settings name a program Git would run to reach a remote ({why}): do it in a terminal, or keep that setting in your own Git config"
            ));
        }
    }
    Ok(())
}

/// A setting name (`section.subsection.key`, the section and key in lower case) that
/// gives Git a program to run for a remote, or a URL that `ext::` is: what it is.
pub(crate) fn names_remote_program(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let (section, rest) = lower.split_once('.')?;
    let (middle, key) = match rest.rsplit_once('.') {
        Some((middle, key)) => (Some(middle), key),
        None => (None, rest),
    };
    let shown = || name.to_owned();
    match (section, middle, key) {
        ("core", None, "sshcommand" | "gitproxy") => Some(shown()),
        ("credential", _, "helper") => Some(shown()),
        ("remote", Some(_), "uploadpack" | "receivepack" | "vcs") => Some(shown()),
        ("url", Some(base), "insteadof" | "pushinsteadof") if base.starts_with("ext::") => {
            Some(shown())
        }
        _ => None,
    }
}

/// The remote command's own arguments: the protocols that are allowed, nothing run
/// for a hook, a submodule or later upkeep, and no signing.
fn limits() -> Vec<String> {
    let mut each = vec!["-c".to_owned(), "protocol.allow=never".to_owned()];
    for protocol in PROTOCOLS {
        each.extend(["-c".to_owned(), format!("protocol.{protocol}.allow=always")]);
    }
    for setting in [
        "protocol.ext.allow=never",
        "submodule.recurse=false",
        "fetch.recurseSubmodules=false",
        "gc.auto=0",
        "maintenance.auto=false",
    ] {
        each.extend(["-c".to_owned(), setting.to_owned()]);
    }
    each
}

/// Which operation is going on in the repository: "rebase", "merge", "cherry-pick",
/// "revert" or "bisect", the step and the count of steps ("" for those without; for a
/// bisect the commits left and the steps), the branch it is for and what it is onto or
/// merging ("" if not known; for a bisect the branch it was started on and the first bad
/// commit once found), and a last one kept empty for "1" for a rebase that is interactive.
/// (All empty if there is none.)
pub(crate) fn operation(root: &Path) -> Result<Vec<String>, String> {
    let names = [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "MERGE_MSG",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_START",
    ];
    let mut arguments = vec!["rev-parse", "--path-format=absolute"];
    for name in names {
        arguments.extend(["--git-path", name]);
    }
    let said = repository::query(root, &arguments)?;
    let said = String::from_utf8_lossy(&said).into_owned();
    let paths: Vec<&Path> = said.lines().map(Path::new).collect();
    if paths.len() != names.len() {
        return Err("Git did not say where its state is".to_owned());
    }
    let read = |dir: &Path, file: &str| {
        std::fs::read_to_string(dir.join(file))
            .map(|text| text.trim().to_owned())
            .unwrap_or_default()
    };
    let short = |hash: String| hash.chars().take(7).collect::<String>();
    let branch_of = |head: String| {
        head.strip_prefix("refs/heads/")
            .map(str::to_owned)
            .unwrap_or_default()
    };
    if paths[0].is_dir() {
        return Ok(vec![
            "rebase".to_owned(),
            read(paths[0], "msgnum"),
            read(paths[0], "end"),
            branch_of(read(paths[0], "head-name")),
            short(read(paths[0], "onto")),
            if paths[0].join("interactive").exists() {
                "1"
            } else {
                ""
            }
            .to_owned(),
        ]);
    }
    if paths[1].is_dir() && !paths[1].join("applying").exists() {
        return Ok(vec![
            "rebase".to_owned(),
            read(paths[1], "next"),
            read(paths[1], "last"),
            branch_of(read(paths[1], "head-name")),
            short(read(paths[1], "onto")),
            String::new(),
        ]);
    }
    if paths[2].exists() {
        let message = std::fs::read_to_string(paths[3]).unwrap_or_default();
        let first = message.lines().next().unwrap_or("").to_owned();
        let head = repository::query(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .map(text_of)
            .unwrap_or_default();
        return Ok(vec![
            "merge".to_owned(),
            String::new(),
            String::new(),
            head,
            first,
            String::new(),
        ]);
    }
    for (kind, at) in [("cherry-pick", 4), ("revert", 5)] {
        if paths[at].exists() {
            let hash = std::fs::read_to_string(paths[at]).unwrap_or_default();
            return Ok(vec![
                kind.to_owned(),
                String::new(),
                String::new(),
                String::new(),
                short(hash.trim().to_owned()),
                String::new(),
            ]);
        }
    }
    if paths[6].exists() {
        // How many commits are left, about how many steps, the branch it was started on and,
        // when it is found, the first bad commit.
        let [left, steps, start, found] =
            <[String; 4]>::try_from(crate::vcbisect::summary(root).unwrap_or_default())
                .unwrap_or_else(|_| [String::new(), String::new(), String::new(), String::new()]);
        return Ok(vec![
            "bisect".to_owned(),
            left,
            steps,
            start,
            found,
            String::new(),
        ]);
    }
    Ok(vec![String::new(); 6])
}

/// The files that have a conflict, by path.
fn conflicts(root: &Path) -> Result<Vec<String>, String> {
    let said = repository::query(
        root,
        &[
            "diff",
            "--name-only",
            "--diff-filter=U",
            "-z",
            "--no-renames",
        ],
    )?;
    Ok(String::from_utf8_lossy(&said)
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

/// How many commits `remote/branch` has that HEAD has not: those a push would be
/// rejected for. Nothing if the remote's branch is not known here.
fn behind(root: &Path, remote: &str, branch: &str) -> Result<String, String> {
    let remote = remote_name(root, remote)?;
    let branch = ref_name(root, branch)?;
    let name = format!("refs/remotes/{remote}/{branch}");
    if repository::query(root, &["show-ref", "--verify", "--quiet", &name]).is_err() {
        return Ok("0".to_owned());
    }
    let range = format!("HEAD..{name}");
    repository::query(root, &["rev-list", "--count", &range, "--"]).map(text_of)
}

/// Whether the branch checked out follows another.
fn has_upstream(root: &Path) -> bool {
    repository::query(
        root,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .is_ok()
}

/// The command to run for `verb`, as the program and its arguments in the form that
/// start-process! takes, and in the first place a line for people to read. The verbs are
/// "fetch", "pull", "push", "merge", "rebase" and, for what is going on, "continue",
/// "skip" and "abort". `remote` and `branch` are the places to reach (both empty for
/// the branch's upstream); for merge and rebase, `branch` is what to merge or rebase
/// onto. Names are checked here and the repository's own settings: see
/// `refused_for_remote` and `names_programs`.
pub(crate) fn command(
    root: &Path,
    verb: &str,
    options: &[String],
    remote: &str,
    branch: &str,
) -> Result<Vec<String>, String> {
    let reaches = matches!(verb, "fetch" | "pull" | "push" | "push-delete" | "pr-fetch");
    if matches!(
        verb,
        "fetch"
            | "pull"
            | "push"
            | "push-delete"
            | "pr-fetch"
            | "merge"
            | "rebase"
            | "rebase-i"
            | "stash-push"
            | "stash-apply"
            | "stash-pop"
            | "stash-drop"
            | "stash-branch"
    ) {
        for option in options {
            if !allowed(verb).contains(&option.as_str()) {
                return Err(format!("{option} is not an argument of {verb}"));
            }
        }
    } else if !matches!(verb, "continue" | "skip" | "abort") && !verb.starts_with("bisect-") {
        return Err(format!("{verb} is not something to run"));
    }
    if reaches {
        refused_for_remote(root)?;
    }
    let filtered = matches!(
        verb,
        "pull"
            // What is fetched is switched to next, which runs a filter.
            | "pr-fetch"
            | "merge"
            | "rebase"
            | "rebase-i"
            | "continue"
            | "skip"
            | "abort"
            | "stash-push"
            | "stash-apply"
            | "stash-pop"
            | "stash-branch"
    ) || verb.starts_with("bisect-");
    if filtered && names_programs(root)? {
        return Err(
            "This repository's settings name a filter or a merge driver, which Git would run: do it in a terminal".to_owned(),
        );
    }
    // Git's own word for running the hooks of a push, which the user has to have said.
    let hooks = matches!(verb, "push" | "push-delete") && options.iter().any(|o| o == "--verify");
    if verb == "push" && !hooks && crate::vcs::pushes_run_a_hook(root)? {
        nothing_large_goes_out(root, remote)?;
    }
    let mut git = match hooks {
        true => repository::git_running_hooks(root),
        false => repository::git(root),
    };
    let mut sequence_editor: Option<String> = None;
    let mut shown = vec!["git".to_owned()];
    let mut rest: Vec<String> = Vec::new();
    let separate = |rest: &mut Vec<String>| rest.push("--end-of-options".to_owned());
    match verb {
        "fetch" => {
            rest.extend(["fetch".to_owned(), "--progress".to_owned()]);
            rest.extend(options.iter().cloned());
            rest.push("--no-recurse-submodules".to_owned());
            if remote.is_empty() {
                rest.push("--all".to_owned());
                shown.extend(["fetch".to_owned()]);
                shown.extend(options.iter().cloned());
                shown.push("--all".to_owned());
            } else {
                let remote = remote_name(root, remote)?;
                separate(&mut rest);
                rest.push(remote.to_owned());
                shown.push("fetch".to_owned());
                shown.extend(options.iter().cloned());
                shown.push(remote.to_owned());
            }
        }
        "pull" | "push" => {
            rest.extend([verb.to_owned(), "--progress".to_owned()]);
            shown.push(verb.to_owned());
            rest.extend(options.iter().cloned());
            if verb == "pull" {
                // Git asks how to reconcile divergent branches unless it is told.
                if !options.iter().any(|flag| flag == "--rebase") {
                    rest.push("--no-rebase".to_owned());
                }
                rest.push("--no-recurse-submodules".to_owned());
            }
            shown.extend(options.iter().cloned());
            if remote.is_empty() {
                if !branch.is_empty() || options.iter().any(|o| o == "--set-upstream") {
                    return Err(
                        "A remote is needed to name a branch or to set an upstream".to_owned()
                    );
                }
                if !has_upstream(root) {
                    return Err(
                        "This branch has no upstream: choose a remote and a branch".to_owned()
                    );
                }
            } else {
                let remote = remote_name(root, remote)?;
                separate(&mut rest);
                rest.push(remote.to_owned());
                shown.push(remote.to_owned());
                if !branch.is_empty() {
                    let branch = ref_name(root, branch)?;
                    // The branch checked out goes to the branch named, whatever that is
                    // called here.
                    rest.push(if verb == "push" {
                        format!("HEAD:refs/heads/{branch}")
                    } else {
                        branch.to_owned()
                    });
                    shown.push(branch.to_owned());
                } else if verb == "push" {
                    return Err("A branch is needed to push to a remote".to_owned());
                }
            }
        }
        // A pull request's head, by its number (`branch`), into a branch pr-N. Not forced:
        // a branch of the user's with commits the pull request lacks is left alone.
        "pr-fetch" => {
            let number: u64 = branch
                .parse()
                .map_err(|_| "a pull request is named by its number".to_owned())?;
            let remote = remote_name(root, remote)?;
            rest.extend(
                ["fetch", "--no-recurse-submodules", "--end-of-options"].map(str::to_owned),
            );
            rest.push(remote.to_owned());
            rest.push(format!("refs/pull/{number}/head:refs/heads/pr-{number}"));
            shown.extend([
                "fetch".to_owned(),
                remote.to_owned(),
                format!("pr-{number}"),
            ]);
        }
        "push-delete" => {
            // A branch of a remote is deleted by name, never by what HEAD is: the remote
            // and the branch are both given, and the branch is spelled as a full ref.
            if remote.is_empty() || branch.is_empty() {
                return Err("A remote and a branch are needed to delete a branch there".to_owned());
            }
            let remote = remote_name(root, remote)?;
            let branch = ref_name(root, branch)?;
            rest.extend([
                "push".to_owned(),
                "--progress".to_owned(),
                "--delete".to_owned(),
            ]);
            rest.extend(options.iter().cloned());
            separate(&mut rest);
            rest.push(remote.to_owned());
            rest.push(format!("refs/heads/{branch}"));
            shown.extend([
                "push".to_owned(),
                "--delete".to_owned(),
                remote.to_owned(),
                branch.to_owned(),
            ]);
        }
        "merge" => {
            rest.extend(["merge".to_owned(), "--no-edit".to_owned()]);
            rest.extend(options.iter().cloned());
            shown.push("merge".to_owned());
            shown.extend(options.iter().cloned());
            let target = commit_name(root, branch)?;
            separate(&mut rest);
            rest.push(target.to_owned());
            shown.push(target.to_owned());
        }
        "rebase" => {
            rest.push("rebase".to_owned());
            rest.extend(options.iter().cloned());
            shown.push("rebase".to_owned());
            shown.extend(options.iter().cloned());
            let target = commit_name(root, branch)?;
            separate(&mut rest);
            rest.push(target.to_owned());
            shown.push(target.to_owned());
        }
        "rebase-i" => {
            // The todo that the user's buffer held, checked again: Git's own is replaced
            // by a copy of that file, by a fixed program with the file as its argument.
            let now = operation(root)?;
            if !now[0].is_empty() {
                return Err(format!(
                    "A {} is going on: go on with it or abort it first",
                    now[0]
                ));
            }
            let target = commit_name(root, branch)?;
            kept(root, target)?;
            sequence_editor = Some(editor_for(root)?);
            rest.extend(["rebase".to_owned(), "--interactive".to_owned()]);
            rest.extend(options.iter().cloned());
            separate(&mut rest);
            rest.push(target.to_owned());
            shown.extend(["rebase".to_owned(), "-i".to_owned()]);
            shown.extend(options.iter().cloned());
            shown.push(target.to_owned());
        }
        "stash-push" => {
            rest.extend(["stash".to_owned(), "push".to_owned()]);
            rest.extend(options.iter().cloned());
            shown.extend(["stash".to_owned(), "push".to_owned()]);
            shown.extend(options.iter().cloned());
            // The message is the value of -m, which Git takes whatever it starts with.
            if !branch.is_empty() {
                if branch.contains(['\0', '\n', '\r']) {
                    return Err("A stash message is one line".to_owned());
                }
                rest.extend(["-m".to_owned(), branch.to_owned()]);
                shown.extend(["-m".to_owned(), format!("{branch:?}")]);
            }
        }
        "stash-apply" | "stash-pop" | "stash-drop" | "stash-branch" => {
            // `remote` is the stash, as stash@{N}; checked against the list.
            let stash = stash_ref(root, remote)?;
            let what = verb.trim_start_matches("stash-");
            rest.extend(["stash".to_owned(), what.to_owned()]);
            shown.extend(["stash".to_owned(), what.to_owned()]);
            if verb == "stash-branch" {
                let name = branch_name(root, branch)?;
                rest.push(name.to_owned());
                shown.push(name.to_owned());
            }
            rest.push(stash.clone());
            shown.push(stash);
        }
        "bisect-start" | "bisect-good" | "bisect-bad" | "bisect-skip" | "bisect-reset"
        | "bisect-run" => {
            bisect_line(root, verb, options, branch, &mut rest, &mut shown)?;
        }
        _ => {
            let now = operation(root)?;
            let kind = now[0].as_str();
            if kind == "bisect" {
                return Err(
                    "A bisect is going on: reset it (x in its buffer), or go on with it there"
                        .to_owned(),
                );
            }
            if kind.is_empty() {
                return Err("Nothing is going on to continue, skip or abort".to_owned());
            }
            if verb == "skip" && kind == "merge" {
                return Err("A merge cannot be skipped: continue it, or abort it".to_owned());
            }
            let flag = format!("--{verb}");
            rest.extend([kind.to_owned(), flag.clone()]);
            shown.extend([kind.to_owned(), flag]);
        }
    }
    if !hooks {
        git.args(["-c", "commit.gpgsign=false"]);
    }
    if reaches {
        git.args(limits());
    } else {
        git.args([
            "-c",
            "submodule.recurse=false",
            "-c",
            "sequence.editor=true",
        ]);
        if verb == "rebase-i" {
            // Lines missing from the todo are dropped, and nothing else is added to it.
            git.args([
                "-c",
                "rebase.missingCommitsCheck=ignore",
                "-c",
                "rebase.updateRefs=false",
            ]);
        }
    }
    git.args(&rest);
    git.env("GIT_EDITOR", "true");
    git.env(
        "GIT_SEQUENCE_EDITOR",
        sequence_editor.as_deref().unwrap_or("true"),
    );
    // On another machine, Git asks nothing: its own keys and helpers are used there.
    let here = vyne_core::remote::Name::of(root).is_none();
    if reaches {
        // The environment's list is the one that holds over the repository's own.
        git.env("GIT_ALLOW_PROTOCOL", PROTOCOLS.join(":"));
        let asking = match here {
            true => crate::vcaskpass::environment(),
            false => Vec::new(),
        };
        if asking.is_empty() {
            git.env("SSH_ASKPASS_REQUIRE", "never");
            // Empty, so that Git does not look for a program in its settings either.
            git.env("GIT_ASKPASS", "");
            git.env_remove("SSH_ASKPASS");
        }
        // Otherwise `vyne askpass` asks the user, in a prompt that shows dots.
        for setting in &asking {
            if let Some((name, value)) = setting.split_once('=') {
                git.env(name, value);
            }
        }
    }
    // As the program and arguments that `env` is given: those it unsets come first, as
    // it takes no option after a setting.
    let git = match hooks {
        true => git,
        false => repository::guard(git)?,
    };
    let mut line = vec![shown.join(" "), "/usr/bin/env".to_owned()];
    let mut sets = Vec::new();
    for (name, value) in git.get_envs() {
        match value {
            Some(value) => sets.push(format!(
                "{}={}",
                name.to_string_lossy(),
                value.to_string_lossy()
            )),
            None => line.extend(["-u".to_owned(), name.to_string_lossy().into_owned()]),
        }
    }
    line.extend(sets);
    line.push("git".to_owned());
    // Git's own clean of the untracked files a stash takes is told to match pathspecs
    // literally too, and then leaves them where they were: a stash is given no pathspec.
    line.extend(
        git.get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            // The process runs in the repository's directory, on whichever machine.
            .map(|argument| match vyne_core::remote::Name::parse(&argument) {
                Some(name) => name.path,
                None => argument,
            })
            .filter(|argument| !(verb == "stash-push" && argument == "--literal-pathspecs")),
    );
    Ok(line)
}

/// Refuses a push without its hook if the commits going out hold files of Git LFS: only
/// the hook sends their contents, and the remote would be given names of files it lacks.
/// They are known by the pointer lines the commits add, among those of HEAD that no
/// branch known of the remote has.
// shortcut: only what is new to the remote is looked at, as far as the last fetch knows,
// so files an earlier push left behind are not noticed; `git lfs push --all` sends those.
fn nothing_large_goes_out(root: &Path, remote: &str) -> Result<(), String> {
    let remote = match remote {
        "" => {
            let head = repository::query(root, &["symbolic-ref", "--quiet", "HEAD"])?;
            let head = String::from_utf8_lossy(&head).trim().to_owned();
            let asked = ["for-each-ref", "--format=%(push:remotename)", &head];
            String::from_utf8_lossy(&repository::query(root, &asked)?)
                .trim()
                .to_owned()
        }
        given => given.to_owned(),
    };
    let known = format!("--remotes={remote}");
    let said = repository::query(
        root,
        &[
            "log",
            "-z",
            "--format=",
            "--name-only",
            "--diff-filter=AM",
            "--diff-merges=dense-combined",
            "-G^oid sha256:[0-9a-f]{64}$",
            "HEAD",
            "--not",
            &known,
            "--",
        ],
    )
    .map_err(|why| {
        format!("Cannot tell whether files of Git LFS would be pushed, so nothing was: {why}")
    })?;
    let said = String::from_utf8_lossy(&said);
    let mut files: Vec<&str> = said
        .split('\0')
        .map(|name| name.trim_start_matches('\n'))
        .filter(|name| !name.is_empty())
        .collect();
    files.sort_unstable();
    files.dedup();
    if files.is_empty() {
        return Ok(());
    }
    let more = match files.len() {
        0..=3 => String::new(),
        all => format!(" and {} more", all - 3),
    };
    files.truncate(3);
    Err(format!(
        "Nothing was pushed: {}{more} is in Git LFS, and only the pre-push hook sends its contents. P - h pushes with the hook",
        files.join(", ")
    ))
}

/// The arguments of a bisect verb, and the words that show it: "bisect-start" starts one
/// with nothing marked; "bisect-good", "bisect-bad" and "bisect-skip" mark the commit named
/// in `target` (the one checked out if it is empty) in the terms the bisect was started
/// with; "bisect-run" runs the command in `target`, by the shell, at each step, which is
/// the user's own; "bisect-reset" ends the bisect and goes back to where it was started.
fn bisect_line(
    root: &Path,
    verb: &str,
    options: &[String],
    target: &str,
    rest: &mut Vec<String>,
    shown: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(option) = options.first() {
        return Err(format!("{option} is not an argument of {verb}"));
    }
    let other = operation(root)?;
    if !matches!(other[0].as_str(), "" | "bisect") {
        return Err(format!(
            "A {} is going on: go on with it or abort it first",
            other[0]
        ));
    }
    let now = crate::vcbisect::refs(root)?;
    let word = verb.trim_start_matches("bisect-");
    if word == "start" && now.active {
        return Err("A bisect is going on already".to_owned());
    }
    if word != "start" && !now.active {
        return Err("No bisect is going on: mark a bad and a good commit to start one".to_owned());
    }
    rest.push("bisect".to_owned());
    shown.push("bisect".to_owned());
    match word {
        "start" | "reset" => {
            rest.push(word.to_owned());
            shown.push(word.to_owned());
        }
        "good" | "bad" | "skip" => {
            let term = match word {
                "good" => now.good_term.as_str(),
                "bad" => now.bad_term.as_str(),
                _ => "skip",
            };
            rest.push(term.to_owned());
            shown.push(term.to_owned());
            let name = if target.is_empty() { "HEAD" } else { target };
            let hash = crate::vcs::resolve(root, name)?;
            shown.push(hash.chars().take(7).collect());
            rest.push(hash);
        }
        _ => {
            if target.trim().is_empty() || target.contains(['\0', '\r']) {
                return Err("A command to run is needed".to_owned());
            }
            if now.bad.is_none() || now.good.is_empty() {
                return Err(
                    "Mark a bad and a good commit before running a command at each step".to_owned(),
                );
            }
            // The command is the user's own, and the shell reads it from one argument.
            rest.extend([
                "run".to_owned(),
                "sh".to_owned(),
                "-c".to_owned(),
                target.to_owned(),
            ]);
            shown.extend(["run".to_owned(), target.to_owned()]);
        }
    }
    Ok(())
}

/// The commits that the ref lines of an output (`a1b2c3d..e4f5a6b  main -> origin/main`)
/// brought, as a count and the names of the branches, and the number of new branches.
fn ref_changes(root: &Path, output: &str) -> (u64, Vec<String>, usize) {
    let mut commits = 0;
    let mut names: Vec<String> = Vec::new();
    let mut fresh = 0;
    for line in output.lines() {
        let Some((from, to)) = line.split_once("->") else {
            continue;
        };
        if line.contains("[new branch]") || line.contains("[new tag]") {
            fresh += usize::from(line.contains("[new branch]"));
            continue;
        }
        let range = from.split_whitespace().find(|part| part.contains(".."));
        let Some(range) = range else { continue };
        let (a, b) = range
            .split_once("...")
            .or_else(|| range.split_once(".."))
            .unwrap_or(("", ""));
        let hex = |s: &str| s.len() >= 7 && s.chars().all(|c| c.is_ascii_hexdigit());
        if !hex(a) || !hex(b) {
            continue;
        }
        let span = format!("{a}..{b}");
        let counted = repository::query(root, &["rev-list", "--count", &span, "--"]).map(text_of);
        commits += counted
            .ok()
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0);
        let to = to.trim();
        let name = from.split_whitespace().last().unwrap_or("");
        let shown = if line.starts_with(' ')
            && to.contains('/')
            && !name.is_empty()
            && !line.contains("To ")
        {
            to.split_once('/').map_or(to, |(_, branch)| branch)
        } else {
            to
        };
        names.push(shown.to_owned());
    }
    (commits, names, fresh)
}

fn plural(n: u64, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// What a run came to, from what it printed and how it exited (`code` is -1 if it was
/// ended or Git could not be run): the state ("ok", "failed" or "stopped" for a
/// conflict the user is to settle), a line saying what happened, a hint for what to
/// offer ("rejected", "conflict", "credentials", "" for none) and the output, with any
/// URL's user and password taken out.
fn summarize(root: &Path, verb: &str, output: &str, code: i64) -> Vec<String> {
    let text = strip_userinfo(output);
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let find = |needle: &str| lines.iter().any(|line| line.contains(needle));
    let done = |state: &str, summary: String, hint: &str| {
        vec![state.to_owned(), summary, hint.to_owned(), text.clone()]
    };
    if code < 0 {
        return done("failed", "stopped before it ended".to_owned(), "");
    }
    if verb.starts_with("stash-") {
        return summarize_stash(verb, &lines, code, done);
    }
    if verb.starts_with("bisect-") {
        return summarize_bisect(verb, &lines, code, done);
    }
    if code != 0 {
        if find("[rejected]") || find("[remote rejected]") {
            let why = if find("(fetch first)") || find("(non-fast-forward)") {
                "rejected: the remote has commits you do not have".to_owned()
            } else if find("stale info") {
                "rejected: the remote branch moved since you fetched".to_owned()
            } else if let Some(line) = lines.iter().find(|line| line.contains("[remote rejected]"))
            {
                let reason = line
                    .rsplit_once('(')
                    .map_or("", |(_, r)| r.trim_end_matches(')'));
                format!("the remote refused it ({reason})")
            } else {
                "rejected".to_owned()
            };
            let hint =
                if find("[remote rejected]") && !find("(fetch first)") && !find("non-fast-forward")
                {
                    ""
                } else {
                    "rejected"
                };
            return done("failed", why, hint);
        }
        // A push that Git gave up with no ref rejected, as when a pre-push hook fails: the
        // reason is in the line before Git's closing one, which says nothing itself.
        let gave_up = lines
            .iter()
            .position(|line| line.starts_with("error: failed to push some refs"));
        if let Some(at) = gave_up.filter(|_| verb.starts_with("push")) {
            let words = lines[..at]
                .iter()
                .rev()
                .find(|line| !line.trim().is_empty() && !line.starts_with('$'));
            let said = words.map_or("Git gave no reason", |line| {
                line.trim().trim_start_matches("error:").trim()
            });
            return done("failed", format!("nothing was pushed: {said}"), "");
        }
        let conflicted =
            find("CONFLICT") || find("Automatic merge failed") || find("could not apply");
        if conflicted
            && let Ok(now) = operation(root)
            && !matches!(now[0].as_str(), "" | "bisect")
        {
            let step = if now[1].is_empty() {
                String::new()
            } else {
                format!(" at {}/{}", now[1], now[2])
            };
            return done(
                "stopped",
                format!("stopped{step} on a conflict"),
                "conflict",
            );
        }
        let needs = [
            "terminal prompts disabled",
            "could not read Username",
            "could not read Password",
            "Authentication failed",
            "Permission denied (publickey",
            "Host key verification failed",
            "passphrase",
        ];
        if needs.iter().any(|needle| find(needle)) {
            return done(
                "failed",
                "needs a password or passphrase, which Vyne does not ask for: add your key to ssh-agent, or set up a credential helper, then run it again".to_owned(),
                "credentials",
            );
        }
        let last = lines
            .iter()
            .rev()
            .find(|line| line.starts_with("fatal:") || line.starts_with("error:"));
        let last = last.or_else(|| lines.iter().rev().find(|line| !line.trim().is_empty()));
        let said = last.map_or(format!("exit code {code}"), |line| {
            line.trim_start_matches("fatal:")
                .trim_start_matches("error:")
                .trim()
                .to_owned()
        });
        return done("failed", said, "");
    }
    // An interactive rebase that stops at a commit to be edited, as Git does for an edit
    // line, ends without failing, with the rebase still going on. A commit the todo said
    // to reword is such a stop too: the hint "reword" has the editor open its message.
    if matches!(verb, "rebase-i" | "continue" | "skip")
        && let Ok(now) = operation(root)
        && now[0] == "rebase"
    {
        let step = if now[1].is_empty() {
            String::new()
        } else {
            format!(" at {}/{}", now[1], now[2])
        };
        if squash_message(root).is_some() {
            return done(
                "stopped",
                format!(
                    "stopped{step}, to edit the joined message of a squash: C-c C-c in it amends and goes on, C-c C-k goes on with the first message"
                ),
                "reword",
            );
        }
        if stopped_at_reword(root) {
            return done(
                "stopped",
                format!(
                    "stopped{step}, to reword the commit: C-c C-c in its message amends it and goes on"
                ),
                "reword",
            );
        }
        return done(
            "stopped",
            format!("stopped{step}, to change the commit: c w rewords it, then r c goes on"),
            "edit",
        );
    }
    let (commits, names, fresh) = ref_changes(root, &text);
    let mut bits: Vec<String> = Vec::new();
    if commits > 0 {
        let mut on: Vec<String> = names.iter().take(2).cloned().collect();
        if names.len() > 2 {
            on.push(format!("{} more", names.len() - 2));
        }
        bits.push(if verb == "push" {
            format!(
                "pushed {} to {}",
                plural(commits, "commit", "commits"),
                on.join(", ")
            )
        } else {
            format!(
                "{} on {}",
                plural(commits, "new commit", "new commits"),
                on.join(", ")
            )
        });
    }
    if fresh > 0 {
        bits.push(plural(fresh as u64, "new branch", "new branches"));
    }
    let tail = if find("Successfully rebased") {
        "rebased"
    } else if find("Fast-forward") {
        "fast-forward"
    } else if find("Merge made by") {
        "merged"
    } else if find("up to date") || find("up-to-date") {
        "up to date"
    } else {
        ""
    };
    if !tail.is_empty() && !(tail == "up to date" && !bits.is_empty()) {
        bits.push(tail.to_owned());
    }
    let summary = match verb {
        "abort" => "aborted".to_owned(),
        "skip" if bits.is_empty() => "skipped".to_owned(),
        _ if bits.is_empty() && verb == "fetch" => "nothing new".to_owned(),
        _ if bits.is_empty() => "done".to_owned(),
        _ => bits.join(" · "),
    };
    done("ok", summary, "")
}

/// What a bisect command came to: Git's own words for where it is, or why it did not go on.
fn summarize_bisect(
    verb: &str,
    lines: &[&str],
    code: i64,
    done: impl Fn(&str, String, &str) -> Vec<String>,
) -> Vec<String> {
    let find = |needle: &str| lines.iter().any(|line| line.contains(needle));
    let last = |predicate: &dyn Fn(&str) -> bool| {
        lines
            .iter()
            .rev()
            .find(|line| predicate(line))
            .map(|line| line.trim().to_owned())
    };
    // "<hash> is the first bad commit"; Git 2.47 and later quote the term, which may be
    // one the bisect was started with: "is the first 'new' commit".
    if let Some(line) = lines.iter().find(|line| {
        let line = line.trim_end();
        let hash = line.split(' ').next().unwrap_or("");
        hash.len() >= 7
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && line.contains(" is the first ")
            && line.ends_with(" commit")
    }) {
        let hash: String = line.trim().chars().take(7).collect();
        return done("ok", format!("found: {hash} is the first bad commit"), "");
    }
    if code != 0 {
        let said = last(&|line| {
            line.starts_with("fatal:") || line.starts_with("error:") || line.contains("bisect run")
        })
        .or_else(|| last(&|line| !line.trim().is_empty()))
        .map_or(format!("exit code {code}"), |line| {
            line.trim_start_matches("fatal:")
                .trim_start_matches("error:")
                .trim()
                .to_owned()
        });
        return done("failed", said, "");
    }
    if let Some(line) = lines.iter().find(|line| line.starts_with("Bisecting:")) {
        let left = line
            .trim_start_matches("Bisecting:")
            .split('[')
            .next()
            .unwrap_or("")
            .trim();
        return done("ok", left.to_owned(), "");
    }
    if find("only 'skip'ped commits left") {
        return done(
            "ok",
            "only skipped commits are left: the first bad one is among them".to_owned(),
            "",
        );
    }
    let said = match verb {
        "bisect-start" => "started: mark a bad commit and a good one",
        "bisect-reset" => "reset: back where it was started",
        "bisect-run" => "ran at each step",
        _ if find("waiting for") => "marked: waiting for a bad and a good commit",
        _ => "marked",
    };
    done("ok", said.to_owned(), "")
}

/// What a stash command came to: "ok" with a line, or "failed" and, if apply, pop or
/// branch stopped on a conflict, the hint "stash-conflict".
fn summarize_stash(
    verb: &str,
    lines: &[&str],
    code: i64,
    done: impl Fn(&str, String, &str) -> Vec<String>,
) -> Vec<String> {
    let find = |needle: &str| lines.iter().any(|line| line.contains(needle));
    if code != 0 {
        if find("CONFLICT") || find("conflict") {
            let kept = if verb == "stash-apply" {
                ""
            } else {
                ": the stash is kept"
            };
            return done(
                "failed",
                format!("it conflicts with what is here{kept}"),
                "stash-conflict",
            );
        }
        let last = lines
            .iter()
            .rev()
            .find(|line| line.starts_with("fatal:") || line.starts_with("error:"));
        let last = last.or_else(|| lines.iter().rev().find(|line| !line.trim().is_empty()));
        let said = last.map_or(format!("exit code {code}"), |line| {
            line.trim_start_matches("fatal:")
                .trim_start_matches("error:")
                .trim()
                .to_owned()
        });
        return done("failed", said, "");
    }
    let dropped = lines
        .iter()
        .find(|line| line.starts_with("Dropped "))
        .map(|line| line.trim().to_owned());
    let said = match verb {
        "stash-push" if find("No local changes") => "nothing to stash: no changes".to_owned(),
        "stash-push" => "stashed".to_owned(),
        "stash-apply" => "applied, the stash is kept".to_owned(),
        "stash-pop" => "applied, and the stash dropped".to_owned(),
        "stash-drop" => dropped.unwrap_or_else(|| "dropped".to_owned()),
        _ => "branch made from the stash, which is applied and dropped".to_owned(),
    };
    done("ok", said, "")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-git-remotes", |root: String| remotes(full(&root)?));
    engine.register_fn("vc-git-operation", |root: String| operation(full(&root)?));
    engine.register_fn("vc-git-conflicts", |root: String| conflicts(full(&root)?));
    engine.register_fn(
        "vc-git-behind",
        |root: String, remote: String, branch: String| behind(full(&root)?, &remote, &branch),
    );
    engine.register_fn(
        "vc-git-command",
        |root: String, verb: String, options: Vec<String>, remote: String, branch: String| {
            command(full(&root)?, &verb, &options, &remote, &branch)
        },
    );
    engine.register_fn(
        "vc-git-summary",
        |root: String, verb: String, output: String, code: i64| -> Result<Vec<String>, String> {
            Ok(summarize(full(&root)?, &verb, &output, code))
        },
    );
    engine.register_fn("vc-strip-userinfo", |text: String| strip_userinfo(&text));
    engine.register_fn("vc-now-ms", now_ms);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bad_commit_is_found_in_old_and_new_words() {
        let done = |state: &str, said: String, _: &str| vec![state.to_owned(), said];
        let hash = "fd9a0a992575cc8b339a6cf8a6c13361725c714d";
        for line in [
            format!("{hash} is the first bad commit"),
            format!("{hash} is the first 'bad' commit"),
            format!("{hash} is the first 'new' commit"),
        ] {
            let lines = [
                "Bisecting: 0 revisions left to test after this",
                line.as_str(),
            ];
            let said = summarize_bisect("bisect-run", &lines, 0, done);
            assert_eq!(said[1], "found: fd9a0a9 is the first bad commit", "{line}");
        }
        let lines = [
            "running 'sh' '-c' 'test 1'",
            "bisect found first 'bad' commit",
        ];
        let said = summarize_bisect("bisect-run", &lines, 0, done);
        assert!(!said[1].starts_with("found"), "{said:?}");
    }

    #[test]
    fn a_url_loses_its_user_and_password() {
        assert_eq!(
            strip_userinfo("From https://me:tok@host.org/a/b.git"),
            "From https://host.org/a/b.git"
        );
        assert_eq!(
            strip_userinfo("To ssh://git@host/x and https://u:p@h/y"),
            "To ssh://host/x and https://h/y"
        );
        assert_eq!(strip_userinfo("no url, a@b"), "no url, a@b");
        assert_eq!(strip_userinfo("https://host/p@th"), "https://host/p@th");
    }

    #[test]
    fn settings_that_name_a_program_are_found() {
        for name in [
            "core.sshCommand",
            "core.gitProxy",
            "credential.helper",
            "credential.https://x.org.helper",
            "remote.origin.uploadpack",
            "remote.a.b.receivepack",
            "remote.origin.vcs",
            "url.ext::sh -c x.insteadOf",
        ] {
            assert!(names_remote_program(name).is_some(), "{name}");
        }
        for name in [
            "core.editor",
            "remote.origin.url",
            "url.https://x/.insteadOf",
            "user.name",
            "credential.username",
        ] {
            assert!(names_remote_program(name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_branch_that_would_force_a_push_is_refused() {
        // Refused before Git is asked anything.
        let root = Path::new("/nonexistent/repo");
        for name in ["+main", "a..b", "-x", "a\nb", ""] {
            assert!(ref_name(root, name).is_err(), "{name}");
        }
    }

    #[test]
    fn only_the_arguments_of_a_verb_get_through() {
        assert!(allowed("push").contains(&"--force-with-lease"));
        assert!(!allowed("push").contains(&"--force"));
        assert!(allowed("bogus").is_empty());
    }
}
