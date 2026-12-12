//! Gets the project to the remote folder an agent works in: clones it there when the folder is
//! missing, makes a new worktree there, and carries the uncommitted work over.
//!
//! Uncommitted work (tracked changes and untracked files `.gitignore` lets in) is put in a
//! snapshot commit made with a temporary index, so the user's index and files are untouched.
//! The snapshot and the commits no remote-tracking branch has go over ssh as a git bundle,
//! and land as uncommitted changes on the same commit. With no `origin` the bundle holds the
//! whole history. Work is only carried to a folder made here (a clone or a new worktree), so
//! nothing there is overwritten.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::remote::{Remote, folder, login, quote};

/// What to do before the agent starts.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Clone the project into the folder when it is not there.
    pub clone: bool,
    /// Carry the uncommitted work over.
    pub carry: bool,
    /// A new worktree to make there: its folder and branch.
    pub worktree: Option<(String, String)>,
}

static RUNS: AtomicU64 = AtomicU64::new(0);

/// A name for one run's temporary files and ref: up to three tasks run at once.
fn run_name() -> String {
    let n = RUNS.fetch_add(1, Ordering::Relaxed);
    format!("{}-{n}", std::process::id())
}

/// The ref the bundle carries, here and there; taken away when done.
fn reference(run: &str) -> String {
    format!("refs/vyne/carry-{run}")
}

fn git(local: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let command = |args: &[&str]| {
        let mut git = Command::new("git");
        git.arg("-C").arg(local).arg("--no-pager").args(args);
        git.envs(env.iter().copied());
        git
    };
    // No hook or file system monitor of the repository's: a write here still runs its
    // filters, so that what is carried is what a commit would hold.
    let settings = || {
        let said = command(&board_core::git::SETTINGS).output();
        said.map(|said| said.stdout)
            .map_err(|e| format!("Cannot run git: {e}"))
    };
    let out = board_core::git::guard(command(args), settings)?
        .output()
        .map_err(|e| format!("Cannot run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(format!(
            "git {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The snapshot of the uncommitted work, a commit whose parent is HEAD; HEAD itself when
/// there is nothing uncommitted.
fn snapshot(local: &Path, head: &str, run: &str) -> Result<String, String> {
    let index = std::env::temp_dir().join(format!("vyne-carry-{run}.index"));
    let index_text = index.display().to_string();
    let env = [("GIT_INDEX_FILE", index_text.as_str())];
    let made = (|| {
        git(local, &["read-tree", head], &env)?;
        git(local, &["add", "-A"], &env)?;
        let tree = git(local, &["write-tree"], &env)?;
        if tree == git(local, &["rev-parse", &format!("{head}^{{tree}}")], &[])? {
            return Ok(head.to_owned());
        }
        git(
            local,
            &[
                "commit-tree",
                &tree,
                "-p",
                head,
                "-m",
                "vyne: uncommitted work",
            ],
            // A throwaway commit: it needs a name even where git has none set.
            &[
                ("GIT_AUTHOR_NAME", "Vyne"),
                ("GIT_AUTHOR_EMAIL", "vyne@localhost"),
                ("GIT_COMMITTER_NAME", "Vyne"),
                ("GIT_COMMITTER_EMAIL", "vyne@localhost"),
            ],
        )
    })();
    let _ = std::fs::remove_file(&index);
    made
}

/// A bundle of `top` and what it needs that the remote cannot get from `origin` or already
/// has (`has`, a commit there), or None when it would be empty: nothing is sent twice.
fn bundle(
    local: &Path,
    top: &str,
    whole: bool,
    has: Option<&str>,
    run: &str,
) -> Result<Option<Vec<u8>>, String> {
    if has == Some(top) {
        return Ok(None);
    }
    let name = reference(run);
    let refname = name.as_str();
    git(local, &["update-ref", refname, top], &[])?;
    let file = std::env::temp_dir().join(format!("vyne-carry-{run}.bundle"));
    let path = file.display().to_string();
    let made = if let Some(has) = has {
        git(
            local,
            &["bundle", "create", &path, refname, "--not", has],
            &[],
        )
        .map(|_| true)
    } else if whole {
        git(local, &["bundle", "create", &path, refname], &[]).map(|_| true)
    } else if git(
        local,
        &["rev-list", "--count", refname, "--not", "--remotes"],
        &[],
    )? == "0"
    {
        Ok(false)
    } else {
        git(
            local,
            &["bundle", "create", &path, refname, "--not", "--remotes"],
            &[],
        )
        .map(|_| true)
    };
    let _ = git(local, &["update-ref", "-d", refname], &[]);
    let bytes = match made {
        Ok(true) => std::fs::read(&file).map(Some).map_err(|e| e.to_string()),
        Ok(false) => Ok(None),
        Err(why) => Err(why),
    };
    let _ = std::fs::remove_file(&file);
    bytes
}

/// Readies the remote folder as `plan` says; returns the folder the agent works in.
pub fn prepare(remote: &Remote, local: &Path, dir: &str, plan: &Plan) -> Result<String, String> {
    let there = remote.has_folder(dir)?;
    if !there && !plan.clone {
        return Err(format!(
            "{dir} is not on {}: turn on \"Clone it there\" or name a folder that is",
            remote.host
        ));
    }
    if there && plan.carry && plan.worktree.is_none() {
        return Err(format!(
            "{dir} is already on {}: uncommitted work is only carried to a new clone or a new worktree",
            remote.host
        ));
    }
    // What is needed of this machine's project: only when cloning or carrying.
    let local_needed = !there || plan.carry;
    let run = run_name();
    let (head, top, origin) = if local_needed {
        let head = git(local, &["rev-parse", "HEAD"], &[])
            .map_err(|_| format!("{} has no commit to start from", local.display()))?;
        let top = if plan.carry {
            snapshot(local, &head, &run)?
        } else {
            head.clone()
        };
        let origin = git(local, &["remote", "get-url", "origin"], &[]).ok();
        (head, top, origin)
    } else {
        (String::new(), String::new(), None)
    };
    let quiet = |args: &[&str]| remote.git(dir, args, b"");
    // With no origin, or one the host cannot clone (no credentials there for a private
    // forge), the whole history goes in the bundle.
    let mut whole = origin.is_none();
    if !there {
        let cloned = origin.as_ref().map(|url| {
            let script = format!("git clone -q --no-checkout {} {}", quote(url), folder(dir));
            remote.run(&login(&script), b"")
        });
        if !matches!(cloned, Some(Ok(_))) {
            whole = true;
            // A clone that failed half way may have left the folder.
            let script = format!("rm -rf {0} && git init -q {0}", folder(dir));
            remote.run(&login(&script), b"")?;
        }
    } else if local_needed {
        // The commits the bundle leaves out are those of origin: have them.
        let _ = quiet(&["fetch", "-q"]);
    }
    if local_needed {
        // A folder that has this commit already needs only what is newer.
        let has = (there && quiet(&["cat-file", "-e", &format!("{head}^{{commit}}")]).is_ok())
            .then_some(head.as_str());
        if let Some(bytes) = bundle(local, &top, whole, has, &run)? {
            let file = format!(".git/vyne-carry-{run}.bundle");
            let script = format!("cd {} && cat > {file}", folder(dir));
            remote.run(&script, &bytes)?;
            let refname = reference(&run);
            let fetched = quiet(&["fetch", "-q", &file, &format!("{refname}:{refname}")]);
            let _ = remote.run(&format!("cd {} && rm -f {file}", folder(dir)), b"");
            fetched?;
        }
        if !there {
            let branch = git(local, &["symbolic-ref", "--short", "-q", "HEAD"], &[]).ok();
            match branch.filter(|b| !b.is_empty()) {
                Some(branch) => quiet(&["checkout", "-q", "-B", &branch, &head])?,
                None => quiet(&["checkout", "-q", "--detach", &head])?,
            };
        }
    }
    let work = match &plan.worktree {
        Some((path, branch)) => {
            let from = if local_needed { head.as_str() } else { "HEAD" };
            quiet(&["worktree", "add", "-q", "-b", branch, path, from])?;
            path.clone()
        }
        None => dir.to_owned(),
    };
    if plan.carry && top != head {
        // The snapshot's files, left uncommitted on HEAD.
        remote.git(&work, &["read-tree", "-m", "-u", "HEAD", &top], b"")?;
        remote.git(&work, &["reset", "-q"], b"")?;
    }
    if local_needed {
        let _ = quiet(&["update-ref", "-d", &reference(&run)]);
    }
    Ok(work)
}
