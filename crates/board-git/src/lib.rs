//! Worktrees for deliverables: `<project>/.vyne/worktrees/<slug>` on branch `deliv/<slug>`,
//! made from the project's default branch. It runs the system's `git` and nothing else.

use std::path::{Path, PathBuf};
use std::process::Command;

use board_core::{Changes, Commit, DIFF_MAX, branch_of, valid_slug, worktree_dir};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("`{slug}` is not a slug: use a-z, 0-9 and -, at most 64 characters")]
    Slug { slug: String },
    #[error("could not run git: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("git {args} failed: {stderr}")]
    Git { args: String, stderr: String },
    #[error("{} is not a git repository with a commit", .0.display())]
    NoRepo(PathBuf),
}

pub type Result<T> = std::result::Result<T, Error>;

fn run(dir: &Path, args: &[&str]) -> Result<String> {
    // The repository is the user's project, which somebody else may have written: nothing
    // it names is run, as in the editor's own Git.
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        git.arg("-C").arg(dir).arg("--no-pager").args(args);
        git
    };
    let settings = || {
        let said = git(&board_core::git::SETTINGS).output();
        said.map(|said| said.stdout)
            .map_err(|error| error.to_string())
    };
    let out = board_core::git::guard(git(args), settings)
        .map_err(std::io::Error::other)?
        .output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(Error::Git {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        })
    }
}

fn ok(dir: &Path, args: &[&str]) -> bool {
    run(dir, args).is_ok()
}

fn has_branch(repo: &Path, name: &str) -> bool {
    ok(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
}

fn slug(slug: &str) -> Result<()> {
    valid_slug(slug).then_some(()).ok_or_else(|| Error::Slug {
        slug: slug.to_owned(),
    })
}

/// The branch deliverables start from: what `origin/HEAD` names, else `main`, else
/// `master`, else the branch checked out in `repo`.
pub fn default_branch(repo: &Path) -> Result<String> {
    if let Ok(head) = run(
        repo,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    ) && let Some(name) = head.trim().strip_prefix("origin/")
    {
        return Ok(name.to_owned());
    }
    for name in ["main", "master"] {
        if has_branch(repo, name) {
            return Ok(name.to_owned());
        }
    }
    run(repo, &["symbolic-ref", "--short", "HEAD"])
        .map(|name| name.trim().to_owned())
        .map_err(|_| Error::NoRepo(repo.to_owned()))
}

/// Makes the deliverable's worktree and branch if they are not there, and returns its path.
/// The branch is kept if it exists (a worktree removed earlier), else started at the default
/// branch. Calling it again changes nothing.
pub fn ensure(repo: &Path, name: &str) -> Result<PathBuf> {
    slug(name)?;
    let path = worktree_dir(repo, name);
    if path.join(".git").exists() {
        return Ok(path);
    }
    let base = default_branch(repo)?;
    let branch = branch_of(name);
    let target = path.to_string_lossy().into_owned();
    if has_branch(repo, &branch) {
        run(repo, &["worktree", "add", &target, &branch])?;
    } else {
        run(repo, &["worktree", "add", "-b", &branch, &target, &base])?;
    }
    hide(repo)?;
    Ok(path)
}

/// The goal's master's checkout (M53), `<project>/.vyne/worktrees/<goal>.master`: detached,
/// so the goal's branch stays free for the worktrees that merge into it, and beside the
/// goal's node worktrees rather than around them. It starts at the goal's branch if that is
/// there, else at the default branch. Calling it again changes nothing.
pub fn ensure_master(repo: &Path, goal: &str) -> Result<PathBuf> {
    slug(goal)?;
    let path = repo.join(".vyne/worktrees").join(format!("{goal}.master"));
    if path.join(".git").exists() {
        return Ok(path);
    }
    let branch = branch_of(goal);
    let base = if has_branch(repo, &branch) {
        branch
    } else {
        default_branch(repo)?
    };
    let target = path.to_string_lossy().into_owned();
    run(repo, &["worktree", "add", "--detach", &target, &base])?;
    hide(repo)?;
    Ok(path)
}

/// Keeps the worktrees out of the project's `git status`, without touching a tracked file.
fn hide(repo: &Path) -> Result<()> {
    let found = run(repo, &["rev-parse", "--git-path", "info/exclude"])?;
    let file = repo.join(found.trim());
    let have = std::fs::read_to_string(&file).unwrap_or_default();
    if !have.lines().any(|line| line == ".vyne/worktrees/") {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let gap = if have.is_empty() || have.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        std::fs::write(&file, format!("{have}{gap}.vyne/worktrees/\n"))?;
    }
    Ok(())
}

/// Removes the worktree, and the branch too if `branch` (refused while it holds unmerged
/// commits: the safe `-d`). Removing what is not there is not an error.
pub fn remove(repo: &Path, name: &str, branch: bool) -> Result<()> {
    slug(name)?;
    let path = worktree_dir(repo, name);
    if path.exists() {
        run(repo, &["worktree", "remove", &path.to_string_lossy()])?;
    }
    if branch && has_branch(repo, &branch_of(name)) {
        run(repo, &["branch", "-d", &branch_of(name)])?;
    }
    Ok(())
}

/// The commits of the deliverable's branch that the default branch lacks, latest first.
pub fn commits(repo: &Path, name: &str) -> Result<Vec<Commit>> {
    slug(name)?;
    let range = format!("{}..{}", default_branch(repo)?, branch_of(name));
    let log = run(repo, &["log", "--format=%H%x09%s", &range])?;
    Ok(log
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(sha, subject)| Commit {
            sha: sha.to_owned(),
            subject: subject.to_owned(),
        })
        .collect())
}

/// What the deliverable changed against the default branch: committed or not.
pub fn changes(repo: &Path, name: &str) -> Result<Changes> {
    slug(name)?;
    let path = worktree_dir(repo, name);
    let base = default_branch(repo)?;
    let fork = run(&path, &["merge-base", &base, "HEAD"])?
        .trim()
        .to_owned();
    let mut files: Vec<String> = run(&path, &["diff", "--name-only", &fork])?
        .lines()
        .map(str::to_owned)
        .collect();
    let fresh = run(&path, &["ls-files", "--others", "--exclude-standard"])?;
    files.extend(fresh.lines().map(str::to_owned));
    let mut diff = run(&path, &["diff", &fork])?;
    let truncated = diff.len() > DIFF_MAX;
    if truncated {
        let mut end = DIFF_MAX;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
    }
    Ok(Changes {
        branch: branch_of(name),
        base,
        path: path.to_string_lossy().into_owned(),
        commits: commits(repo, name)?,
        files,
        diff,
        truncated,
    })
}

/// Reports commits made on a deliverable's branch since it last looked.
#[derive(Debug, Default)]
pub struct Watcher {
    seen: Option<String>,
}

impl Watcher {
    /// The commits new since the last call, oldest first. The first call reports all the
    /// branch holds beyond the default branch.
    pub fn poll(&mut self, repo: &Path, name: &str) -> Result<Vec<Commit>> {
        let all = commits(repo, name)?;
        let end = match &self.seen {
            Some(seen) => all.iter().position(|c| &c.sha == seen).unwrap_or(all.len()),
            None => all.len(),
        };
        if let Some(latest) = all.first() {
            self.seen = Some(latest.sha.clone());
        }
        let mut fresh = all[..end].to_vec();
        fresh.reverse();
        Ok(fresh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A temp directory, removed on drop.
    struct Dir(PathBuf);

    impl Dir {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn commit(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn save(dir: &Path, file: &str, text: &str, message: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        commit(dir, &["add", file]);
        commit(dir, &["commit", "-q", "-m", message]);
    }

    fn repo() -> Dir {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "board-git-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&path).unwrap();
        let dir = Dir(path.canonicalize().unwrap());
        commit(dir.path(), &["init", "-q", "-b", "main"]);
        save(dir.path(), "a.txt", "one\n", "first");
        dir
    }

    #[test]
    fn a_masters_checkout_is_detached_and_leaves_the_goals_branch_free() {
        let repo = repo();
        let path = ensure_master(repo.path(), "auth").unwrap();
        assert_eq!(path, repo.path().join(".vyne/worktrees/auth.master"));
        assert!(path.join("a.txt").is_file());
        assert_eq!(
            run(&path, &["rev-parse", "--abbrev-ref", "HEAD"])
                .unwrap()
                .trim(),
            "HEAD"
        );
        // The goal's own worktree and branch can still be made, and the master's is kept.
        ensure(repo.path(), "auth").unwrap();
        assert_eq!(ensure_master(repo.path(), "auth").unwrap(), path);
        assert_eq!(run(repo.path(), &["status", "--porcelain"]).unwrap(), "");
    }

    #[test]
    fn a_worktree_is_made_once_on_its_own_branch() {
        let repo = repo();
        let path = ensure(repo.path(), "login").unwrap();
        assert_eq!(path, repo.path().join(".vyne/worktrees/login"));
        assert!(path.join("a.txt").exists());
        let branch = run(&path, &["symbolic-ref", "--short", "HEAD"]).unwrap();
        assert_eq!(branch.trim(), "deliv/login");
        assert_eq!(
            ensure(repo.path(), "login").unwrap(),
            path,
            "again changes nothing"
        );
        let status = run(repo.path(), &["status", "--porcelain"]).unwrap();
        assert_eq!(status, "", "the worktrees are not the project's changes");
    }

    #[test]
    fn a_bad_slug_never_reaches_git() {
        let repo = repo();
        for bad in ["", "../x", "A", "a/b"] {
            assert!(
                matches!(ensure(repo.path(), bad), Err(Error::Slug { .. })),
                "{bad:?}"
            );
        }
        assert!(!repo.path().join(".vyne").exists());
    }

    #[test]
    fn changes_show_committed_edited_and_new_files_against_the_default_branch() {
        let repo = repo();
        let path = ensure(repo.path(), "login").unwrap();
        assert!(changes(repo.path(), "login").unwrap().files.is_empty());
        save(&path, "b.txt", "two\n", "add b");
        std::fs::write(path.join("a.txt"), "one\nmore\n").unwrap();
        std::fs::write(path.join("c.txt"), "new\n").unwrap();
        let found = changes(repo.path(), "login").unwrap();
        let mut files = found.files.clone();
        files.sort();
        assert_eq!(files, ["a.txt", "b.txt", "c.txt"]);
        assert!(found.diff.contains("+more") && found.diff.contains("+two"));
        assert_eq!(
            (found.base.as_str(), found.branch.as_str()),
            ("main", "deliv/login")
        );
        assert_eq!(found.commits.len(), 1);
        assert_eq!(found.commits[0].subject, "add b");
        // The default branch moving on is not the deliverable's change.
        save(repo.path(), "d.txt", "main\n", "main moves");
        assert!(
            !changes(repo.path(), "login")
                .unwrap()
                .files
                .contains(&"d.txt".to_owned())
        );
    }

    #[test]
    fn the_watcher_reports_each_commit_once_oldest_first() {
        let repo = repo();
        let path = ensure(repo.path(), "w").unwrap();
        let mut watcher = Watcher::default();
        assert!(watcher.poll(repo.path(), "w").unwrap().is_empty());
        save(&path, "x", "x", "x");
        save(&path, "y", "y", "y");
        let subjects =
            |found: Vec<Commit>| found.into_iter().map(|c| c.subject).collect::<Vec<_>>();
        assert_eq!(
            subjects(watcher.poll(repo.path(), "w").unwrap()),
            ["x", "y"]
        );
        assert!(watcher.poll(repo.path(), "w").unwrap().is_empty());
        save(&path, "z", "z", "z");
        assert_eq!(subjects(watcher.poll(repo.path(), "w").unwrap()), ["z"]);
    }

    #[test]
    fn removing_keeps_the_branch_unless_asked_and_refuses_unmerged_work() {
        let repo = repo();
        let path = ensure(repo.path(), "gone").unwrap();
        remove(repo.path(), "gone", false).unwrap();
        assert!(!path.exists());
        let again = ensure(repo.path(), "gone").unwrap();
        save(&again, "n", "n", "n");
        remove(repo.path(), "gone", false).unwrap();
        assert!(
            remove(repo.path(), "gone", true).is_err(),
            "unmerged commits stay"
        );
        commit(repo.path(), &["merge", "-q", "deliv/gone"]);
        remove(repo.path(), "gone", true).unwrap();
        remove(repo.path(), "gone", true).unwrap();
    }
}
