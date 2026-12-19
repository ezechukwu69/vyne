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
    #[error("it is not a worktree of the board's")]
    Foreign,
    #[error("it has uncommitted changes")]
    Uncommitted,
    #[error("it has {0} commits that are on no branch")]
    Stray(usize),
}

pub type Result<T> = std::result::Result<T, Error>;

fn run(dir: &Path, args: &[&str]) -> Result<String> {
    // The repository is the user's project, which somebody else may have written: nothing
    // it names is run, as in the editor's own Git.
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        git.arg("-C").arg(dir).arg("--no-pager").args(args);
        // Another machine is reached with an `ssh` that never asks and gives up on a dead host.
        git.env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=15",
        );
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

/// Whether the repository has the local branch `name`.
pub fn has_branch(repo: &Path, name: &str) -> bool {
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
/// there, else at `base` (the default branch if none). Calling it again changes nothing.
pub fn ensure_master(repo: &Path, goal: &str, base: Option<&str>) -> Result<PathBuf> {
    slug(goal)?;
    let path = repo.join(".vyne/worktrees").join(format!("{goal}.master"));
    if path.join(".git").exists() {
        return Ok(path);
    }
    // At the goal's branch (M54), which holds every node merged so far.
    let base = ensure_goal_from(repo, goal, base)?;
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

/// A goal's branch (M54): `task/<goal>`.
pub fn goal_branch(goal: &str) -> String {
    format!("task/{goal}")
}

/// A node's branch: `task/<goal>-node-<id>`. (Git cannot hold `task/<goal>/<id>` beside
/// `task/<goal>`: one ref cannot also be a folder of refs.)
pub fn node_branch(goal: &str, node: i64) -> String {
    format!("task/{goal}-node-{node}")
}

/// A node's worktree: `<project>/.vyne/worktrees/<goal>.nodes/<id>`, beside the master's.
pub fn node_dir(repo: &Path, goal: &str, node: i64) -> PathBuf {
    repo.join(".vyne/worktrees")
        .join(format!("{goal}.nodes"))
        .join(node.to_string())
}

/// Makes the goal's branch from the default branch, if it is not there. Returns its name.
pub fn ensure_goal(repo: &Path, goal: &str) -> Result<String> {
    ensure_goal_from(repo, goal, None)
}

/// Makes the goal's branch from `base` (the default branch if none), if it is not there.
/// The master makes it first (`ensure_master`), from the base the goal was made with; the
/// nodes' calls after find it there.
pub fn ensure_goal_from(repo: &Path, goal: &str, base: Option<&str>) -> Result<String> {
    slug(goal)?;
    let branch = goal_branch(goal);
    if !has_branch(repo, &branch) {
        let base = match base {
            Some(base) => base.to_owned(),
            None => default_branch(repo)?,
        };
        run(repo, &["branch", "--no-track", &branch, &base])?;
    }
    Ok(branch)
}

/// The branches a goal can start from: the local ones, then the remote-tracking ones
/// (`origin/x`), each sorted, without the remotes' `HEAD`.
pub fn branches(repo: &Path) -> Result<Vec<String>> {
    let mut all = Vec::new();
    for refs in ["refs/heads", "refs/remotes"] {
        let found = run(repo, &["for-each-ref", "--format=%(refname:short)", refs])?;
        all.extend(
            found
                .lines()
                .filter(|name| !name.is_empty() && !name.ends_with("/HEAD") && *name != "origin")
                .map(str::to_owned),
        );
    }
    Ok(all)
}

/// Makes a node's worktree on its own branch, started from the goal's branch as it stands
/// now (so it holds the work of every node merged before it). A worktree already there is
/// kept, with whatever it holds. Returns its path.
pub fn ensure_node(repo: &Path, goal: &str, node: i64) -> Result<PathBuf> {
    let goal_branch = ensure_goal(repo, goal)?;
    let path = node_dir(repo, goal, node);
    if path.join(".git").exists() {
        return Ok(path);
    }
    let branch = node_branch(goal, node);
    let target = path.to_string_lossy().into_owned();
    if has_branch(repo, &branch) {
        run(repo, &["worktree", "add", &target, &branch])?;
    } else {
        run(
            repo,
            &["worktree", "add", "-b", &branch, &target, &goal_branch],
        )?;
    }
    hide(repo)?;
    Ok(path)
}

/// How a merge went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merged {
    /// The branch was merged, or held nothing new.
    Clean,
    /// It conflicts in these files; nothing was changed.
    Conflict(Vec<String>),
}

/// The identity a merge commit is made with, when the repository has none of its own.
fn identity(dir: &Path) -> Vec<String> {
    if run(dir, &["config", "user.email"]).is_ok_and(|email| !email.trim().is_empty()) {
        return Vec::new();
    }
    [
        "-c",
        "user.name=Vyne Board",
        "-c",
        "user.email=board@vyne.invalid",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Merges `branch` into the branch checked out in `dir`: a fast-forward when it can be, else
/// a merge commit. A conflict is aborted, leaving `dir` as it was.
fn merge_into(dir: &Path, branch: &str, message: &str) -> Result<Merged> {
    let mut args = identity(dir);
    args.extend(["merge", "--no-edit", "-m", message, branch].map(str::to_owned));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(dir, &args) {
        Ok(_) => Ok(Merged::Clean),
        Err(Error::Git { stderr, .. }) => {
            let conflicted: Vec<String> = run(dir, &["diff", "--name-only", "--diff-filter=U"])
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect();
            let _ = run(dir, &["merge", "--abort"]);
            if conflicted.is_empty() {
                Err(Error::Git {
                    args: format!("merge {branch}"),
                    stderr,
                })
            } else {
                Ok(Merged::Conflict(conflicted))
            }
        }
        Err(error) => Err(error),
    }
}

/// Merges a node's branch into its goal's branch, in a worktree of the goal's branch made for
/// the merge and removed after (the goal's branch is checked out nowhere else: the master's
/// checkout is detached). Commits left in the node's worktree are what is merged.
pub fn merge_node(repo: &Path, goal: &str, node: i64) -> Result<Merged> {
    let goal_branch = ensure_goal(repo, goal)?;
    // What the worker left uncommitted is part of its work (the master saw it in its files):
    // committed on the node's branch, so it is merged and not lost with the worktree.
    let dir = node_dir(repo, goal, node);
    if dir.join(".git").exists() && !run(&dir, &["status", "--porcelain"])?.trim().is_empty() {
        run(&dir, &["add", "-A"])?;
        let mut args = identity(&dir);
        let message = format!("Work left uncommitted by node {node}");
        args.extend(["commit", "-q", "-m", &message].map(str::to_owned));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run(&dir, &args)?;
    }
    let place = repo.join(".vyne/worktrees").join(format!("{goal}.merge"));
    if place.exists() {
        let _ = run(
            repo,
            &["worktree", "remove", "--force", &place.to_string_lossy()],
        );
    }
    run(
        repo,
        &["worktree", "add", &place.to_string_lossy(), &goal_branch],
    )?;
    hide(repo)?;
    let merged = merge_into(
        &place,
        &node_branch(goal, node),
        &format!("Merge node {node} into {goal_branch}"),
    );
    let _ = run(
        repo,
        &["worktree", "remove", "--force", &place.to_string_lossy()],
    );
    merged
}

/// Sends the goal's branch, as it stands here, to the copy of the project at `url` (another
/// machine's, `host:/path`), where a node's worktree starts from it (M58). The copy there is
/// only ever given the branch: it is replaced.
pub fn push_goal(repo: &Path, url: &str, goal: &str) -> Result<()> {
    let branch = ensure_goal(repo, goal)?;
    let refspec = format!("+refs/heads/{branch}:refs/heads/{branch}");
    run(repo, &["push", "-q", url, &refspec]).map(drop)
}

/// Fetches a node's branch from the copy of the project at `url`, over the one here, so that
/// the node is merged as a node worked here is (M58).
pub fn fetch_node(repo: &Path, url: &str, goal: &str, node: i64) -> Result<()> {
    slug(goal)?;
    let branch = node_branch(goal, node);
    let refspec = format!("+refs/heads/{branch}:refs/heads/{branch}");
    run(repo, &["fetch", "-q", url, &refspec]).map(drop)
}

/// Brings the goal's branch into a node's worktree (`update_from_goal`), with the same rule
/// for a conflict: aborted, and said.
pub fn update_node(repo: &Path, goal: &str, node: i64) -> Result<Merged> {
    let path = ensure_node(repo, goal, node)?;
    merge_into(
        &path,
        &goal_branch(goal),
        &format!("Merge {} into node {node}", goal_branch(goal)),
    )
}

/// Removes a node's worktree, keeping its branch until the goal is done. Git refuses one
/// holding changes not committed: nothing is thrown away.
pub fn remove_node(repo: &Path, goal: &str, node: i64) -> Result<()> {
    let path = node_dir(repo, goal, node);
    if path.exists() {
        run(repo, &["worktree", "remove", &path.to_string_lossy()])?;
    }
    Ok(())
}

/// A worktree the board made, and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    /// As git records it: every link in it followed.
    pub path: PathBuf,
    /// Its name under `.vyne/worktrees`, such as `auth.master` or `auth.nodes/3`.
    pub name: String,
    /// None when it is detached, as a master's checkout is.
    pub branch: Option<String>,
}

/// The worktrees of `repo` that are under its `.vyne/worktrees`, and no others.
pub fn worktrees(repo: &Path) -> Result<Vec<Worktree>> {
    // Git records paths with their links followed, so the folder they are under is too.
    let under = repo.canonicalize()?.join(".vyne/worktrees");
    let listed = run(repo, &["worktree", "list", "--porcelain"])?;
    Ok(listed
        .split("\n\n")
        .filter_map(|entry| {
            let field = |name: &str| entry.lines().find_map(|line| line.strip_prefix(name));
            let path = PathBuf::from(field("worktree ")?);
            let name = path.strip_prefix(&under).ok()?.to_str()?.to_owned();
            // One whose folder was deleted by hand holds nothing: `git worktree prune` forgets it.
            path.join(".git").exists().then(|| Worktree {
                name,
                branch: field("branch refs/heads/").map(str::to_owned),
                path,
            })
        })
        .collect())
}

/// Whether a worktree holds changes not committed, new files among them, whatever the
/// repository's settings say of showing those.
pub fn uncommitted(path: &Path) -> Result<bool> {
    let args = ["status", "--porcelain", "--untracked-files=normal"];
    Ok(!run(path, &args)?.trim().is_empty())
}

fn count(dir: &Path, range: &[&str]) -> Result<usize> {
    let said = run(dir, &[&["rev-list", "--count"], range].concat())?;
    Ok(said.trim().parse().unwrap_or(usize::MAX))
}

/// How many commits of a worktree its goal's branch lacks (the default branch, when the
/// goal's is gone).
pub fn unmerged(repo: &Path, goal: &str, path: &Path) -> Result<usize> {
    let mut base = goal_branch(goal);
    if !has_branch(repo, &base) {
        base = default_branch(repo)?;
    }
    count(path, &["HEAD", "--not", &base, "--"])
}

/// Removes a worktree of the board's, keeping its branch. One that holds work which would go
/// with it is kept: changes not committed, or commits made while detached, on no branch.
/// What git ignores in it (build output) goes.
pub fn remove_worktree(repo: &Path, path: &Path) -> Result<()> {
    if !worktrees(repo)?.iter().any(|one| one.path == path) {
        return Err(Error::Foreign);
    }
    if uncommitted(path)? {
        return Err(Error::Uncommitted);
    }
    match count(
        path,
        &["HEAD", "--not", "--branches", "--remotes", "--tags"],
    )? {
        0 => run(repo, &["worktree", "remove", &path.to_string_lossy()]).map(drop),
        stray => Err(Error::Stray(stray)),
    }
}

/// The files a node's worktree changed since it left the goal's branch, committed or not.
pub fn node_files(repo: &Path, goal: &str, node: i64) -> Result<Vec<String>> {
    let path = node_dir(repo, goal, node);
    // A folder left where the worktree was (an agent still writing there after it was
    // removed) is no checkout: git would answer for the project's own checkout instead,
    // and list everything the user's branch changed.
    if !path.join(".git").exists() {
        return Err(Error::NoRepo(path));
    }
    let fork = run(&path, &["merge-base", &goal_branch(goal), "HEAD"])?
        .trim()
        .to_owned();
    let mut files: Vec<String> = run(&path, &["diff", "--name-only", &fork])?
        .lines()
        .map(str::to_owned)
        .collect();
    let fresh = run(&path, &["ls-files", "--others", "--exclude-standard"])?;
    files.extend(fresh.lines().map(str::to_owned));
    files.sort();
    files.dedup();
    Ok(files)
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
    fn a_node_worked_in_another_copy_is_fetched_and_merged_as_one_worked_here() {
        let here = repo();
        let there = Dir(here.path().with_extension("there"));
        commit(
            here.path(),
            &[
                "clone",
                "-q",
                &here.0.to_string_lossy(),
                &there.0.to_string_lossy(),
            ],
        );
        let url = there.0.to_string_lossy().into_owned();
        save(here.path(), "b.txt", "goal\n", "on main, after the copy");
        push_goal(here.path(), &url, "auth").unwrap();
        // There, the node's branch starts from the goal's branch as it was sent.
        commit(
            there.path(),
            &["checkout", "-q", "-b", &node_branch("auth", 4), "task/auth"],
        );
        assert_eq!(
            std::fs::read_to_string(there.0.join("b.txt")).unwrap(),
            "goal\n"
        );
        save(there.path(), "c.txt", "node\n", "the node's work");
        fetch_node(here.path(), &url, "auth", 4).unwrap();
        assert_eq!(merge_node(here.path(), "auth", 4).unwrap(), Merged::Clean);
        let files = run(here.path(), &["ls-tree", "--name-only", "task/auth"]).unwrap();
        assert!(files.contains("c.txt"), "{files}");
    }

    #[test]
    fn a_folder_left_where_a_nodes_worktree_was_lists_none_of_the_projects_files() {
        let repo = repo();
        // The user works on another branch, ahead of the default one the goal starts from.
        commit(repo.path(), &["checkout", "-q", "-b", "develop"]);
        save(repo.path(), "README.md", "mine\n", "the user's own work");
        ensure_goal(repo.path(), "auth").unwrap();
        let dir = node_dir(repo.path(), "auth", 1);
        std::fs::create_dir_all(dir.join(".claude_tmp")).unwrap();
        assert!(node_files(repo.path(), "auth", 1).is_err());
    }

    #[test]
    fn nodes_work_apart_and_merge_into_the_goals_branch_or_conflict_without_harm() {
        let repo = repo();
        let one = ensure_node(repo.path(), "auth", 1).unwrap();
        let two = ensure_node(repo.path(), "auth", 2).unwrap();
        assert_eq!(one, repo.path().join(".vyne/worktrees/auth.nodes/1"));
        save(&one, "login.rs", "fn login() {}\n", "login");
        std::fs::write(two.join("notes.txt"), "draft\n").unwrap();
        assert_eq!(node_files(repo.path(), "auth", 1).unwrap(), ["login.rs"]);
        assert_eq!(node_files(repo.path(), "auth", 2).unwrap(), ["notes.txt"]);
        assert_eq!(merge_node(repo.path(), "auth", 1).unwrap(), Merged::Clean);
        let on_goal = run(repo.path(), &["show", "task/auth:login.rs"]).unwrap();
        assert_eq!(on_goal, "fn login() {}\n");
        // A node started later holds what was merged before it; another brings it in.
        let three = ensure_node(repo.path(), "auth", 3).unwrap();
        assert!(three.join("login.rs").is_file());
        assert_eq!(update_node(repo.path(), "auth", 2).unwrap(), Merged::Clean);
        assert!(two.join("login.rs").is_file());
        // Two nodes that change one line the same way conflict: the goal branch is untouched.
        save(&two, "a.txt", "two\n", "two");
        save(&three, "a.txt", "three\n", "three");
        assert_eq!(merge_node(repo.path(), "auth", 2).unwrap(), Merged::Clean);
        let before = run(repo.path(), &["rev-parse", "task/auth"]).unwrap();
        assert_eq!(
            merge_node(repo.path(), "auth", 3).unwrap(),
            Merged::Conflict(vec!["a.txt".to_owned()])
        );
        assert_eq!(
            run(repo.path(), &["rev-parse", "task/auth"]).unwrap(),
            before
        );
        assert_eq!(
            update_node(repo.path(), "auth", 3).unwrap(),
            Merged::Conflict(vec!["a.txt".to_owned()])
        );
        assert_eq!(
            run(&three, &["status", "--porcelain"]).unwrap(),
            "",
            "aborted"
        );
        remove_node(repo.path(), "auth", 1).unwrap();
        assert!(!one.exists());
        // Work left uncommitted is merged too, and only then may the worktree go.
        let four = ensure_node(repo.path(), "auth", 4).unwrap();
        std::fs::write(four.join("left.txt"), "kept\n").unwrap();
        assert!(
            remove_node(repo.path(), "auth", 4).is_err(),
            "a dirty worktree is kept"
        );
        assert_eq!(merge_node(repo.path(), "auth", 4).unwrap(), Merged::Clean);
        assert_eq!(
            run(repo.path(), &["show", "task/auth:left.txt"]).unwrap(),
            "kept\n"
        );
        remove_node(repo.path(), "auth", 4).unwrap();
        assert!(!four.exists());
        assert_eq!(run(repo.path(), &["status", "--porcelain"]).unwrap(), "");
    }

    #[test]
    fn a_worktree_is_removed_only_when_it_is_the_boards_and_holds_no_work() {
        let repo = repo();
        let root = repo.path();
        let master = ensure_master(root, "auth", None).unwrap();
        let clean = ensure_node(root, "auth", 1).unwrap();
        let edited = ensure_node(root, "auth", 2).unwrap();
        let fresh = ensure_node(root, "auth", 3).unwrap();
        // The user's own, beside the project's folder.
        let foreign = Dir(root.with_extension("foreign"));
        let args = ["worktree", "add", "-q", "-b", "mine"];
        commit(root, &[&args[..], &[&foreign.0.to_string_lossy()]].concat());

        let found = worktrees(root).unwrap();
        let names: Vec<&str> = found.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "auth.master",
                "auth.nodes/1",
                "auth.nodes/2",
                "auth.nodes/3"
            ]
        );
        assert_eq!(found[0].branch, None);
        assert_eq!(found[1].branch.as_deref(), Some("task/auth-node-1"));

        save(&clean, "b.txt", "work\n", "not merged");
        assert_eq!(unmerged(root, "auth", &clean).unwrap(), 1);
        remove_worktree(root, &clean).unwrap();
        assert!(!clean.exists());
        assert!(has_branch(root, "task/auth-node-1"), "its commit is kept");

        std::fs::write(edited.join("a.txt"), "changed\n").unwrap();
        // The user's setting hides new files from git's own check.
        commit(root, &["config", "status.showUntrackedFiles", "no"]);
        std::fs::write(fresh.join("new.txt"), "new\n").unwrap();
        for dirty in [&edited, &fresh] {
            let refused = remove_worktree(root, dirty).unwrap_err();
            assert!(matches!(refused, Error::Uncommitted), "{refused}");
            assert!(dirty.exists());
        }
        for other in [&foreign.0, root] {
            let refused = remove_worktree(root, other).unwrap_err();
            assert!(matches!(refused, Error::Foreign), "{refused}");
            assert!(other.exists());
        }
        // A commit made on the detached checkout would be lost with it.
        save(&master, "c.txt", "notes\n", "on no branch");
        let refused = remove_worktree(root, &master).unwrap_err();
        assert!(matches!(refused, Error::Stray(1)), "{refused}");
        commit(&master, &["reset", "-q", "--hard", "HEAD~1"]);
        remove_worktree(root, &master).unwrap();
        assert!(!master.exists());
    }

    #[test]
    fn a_goal_started_from_a_named_base_is_at_that_commit() {
        let repo = repo();
        commit(repo.path(), &["checkout", "-q", "-b", "release"]);
        save(repo.path(), "r.txt", "release\n", "on release");
        commit(repo.path(), &["checkout", "-q", "main"]);
        assert_eq!(branches(repo.path()).unwrap(), ["main", "release"]);
        let master = ensure_master(repo.path(), "fix", Some("release")).unwrap();
        let at = |what: &str| run(repo.path(), &["rev-parse", what]).unwrap();
        assert_eq!(at("task/fix"), at("release"));
        assert!(master.join("r.txt").is_file());
        // Without a base, the default branch.
        ensure_goal(repo.path(), "plain").unwrap();
        assert_eq!(at("task/plain"), at("main"));
    }

    #[test]
    fn a_masters_checkout_is_detached_and_leaves_the_goals_branch_free() {
        let repo = repo();
        let path = ensure_master(repo.path(), "auth", None).unwrap();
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
        assert_eq!(ensure_master(repo.path(), "auth", None).unwrap(), path);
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
