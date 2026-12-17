//! Branches and worktrees of a Git repository (M9, G7): the list of each, and the things
//! done to them. Git is the hardened one of `repository::git`, run with `--end-of-options`
//! before anything the user typed, which is checked first as well; a name or a path that
//! Git would take for an option never reaches it. See `docs/site/vc.md`.

use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vclog::{ago, names_programs};
use crate::vcs::{full, resolve, text_of};

/// The fields of one `for-each-ref` record, each ended by a NUL.
const FORMAT: &str = "--format=%(refname)%00%(objectname:short)%00%(upstream:short)%00%(upstream:track)%00\
    %(committerdate:unix)%00%(contents:subject)%00%(HEAD)%00%(worktreepath)%00";

/// How far a branch is from its upstream, from `%(upstream:track)`: ("2", "3") for
/// `[ahead 2, behind 3]`, ("", "") if the two are level, and ("gone", "gone") if the
/// upstream is no more.
fn parse_track(track: &str) -> (String, String) {
    let track = track.trim();
    if track.contains("gone") {
        return ("gone".to_owned(), "gone".to_owned());
    }
    let number = |word: &str| {
        track
            .split(['[', ']', ',', ' '])
            .skip_while(|part| *part != word)
            .nth(1)
            .filter(|n| n.parse::<u64>().is_ok())
            .unwrap_or("0")
            .to_owned()
    };
    if track.is_empty() {
        return ("0".to_owned(), "0".to_owned());
    }
    (number("ahead"), number("behind"))
}

/// Reads the output of `for-each-ref` in `FORMAT`: a row for each local branch, then
/// each remote one, of the kind, name, upstream, ahead, behind, short hash, subject, time,
/// age, "1" for the branch checked out here, the path of the worktree that has it
/// checked out ("" for none) and "1" if the upstream is gone.
fn parse_branches(bytes: &[u8], now: i64) -> Vec<Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    let fields: Vec<&str> = text.split('\0').collect();
    let mut rows: Vec<Vec<String>> = fields
        .as_chunks::<8>()
        .0
        .iter()
        .filter_map(|f| {
            let reference = f[0].trim_start_matches('\n');
            let (kind, name) = match reference.strip_prefix("refs/heads/") {
                Some(name) => ("local", name),
                None => ("remote", reference.strip_prefix("refs/remotes/")?),
            };
            if kind == "remote" && (name.ends_with("/HEAD") || !name.contains('/')) {
                return None;
            }
            let (ahead, behind) = parse_track(f[3]);
            let gone = ahead == "gone";
            let time: i64 = f[4].parse().unwrap_or(0);
            Some(vec![
                kind.to_owned(),
                name.to_owned(),
                f[2].to_owned(),
                if gone { "0".to_owned() } else { ahead },
                if gone { "0".to_owned() } else { behind },
                f[1].to_owned(),
                f[5].to_owned(),
                time.to_string(),
                ago(now - time),
                if f[6] == "*" { "1" } else { "" }.to_owned(),
                f[7].to_owned(),
                if gone { "1" } else { "" }.to_owned(),
            ])
        })
        .collect();
    // Local branches first, each kind newest first, which Git's sort already gave.
    rows.sort_by_key(|row| row[0] != "local");
    rows
}

fn git_branches(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let said = repository::query(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            FORMAT,
            "--end-of-options",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    Ok(parse_branches(&said, now))
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Tree {
    path: String,
    head: String,
    branch: String,
    bare: bool,
    locked: Option<String>,
    prunable: Option<String>,
}

/// Reads `git worktree list --porcelain -z`: each worktree is a run of NUL-ended
/// lines (`worktree`, `HEAD`, `branch` or `detached`, `locked`, `prunable`), and a
/// worktree ends with an empty one.
fn parse_worktrees(bytes: &[u8]) -> Vec<Tree> {
    let text = String::from_utf8_lossy(bytes);
    let mut trees = Vec::new();
    let mut tree = Tree::default();
    for line in text.split('\0') {
        if line.is_empty() {
            if !tree.path.is_empty() {
                trees.push(std::mem::take(&mut tree));
            }
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "worktree" => tree.path = value.to_owned(),
            "HEAD" => tree.head = value.chars().take(7).collect(),
            "branch" => {
                tree.branch = value
                    .strip_prefix("refs/heads/")
                    .unwrap_or(value)
                    .to_owned();
            }
            "bare" => tree.bare = true,
            "locked" => tree.locked = Some(value.to_owned()),
            "prunable" => tree.prunable = Some(value.to_owned()),
            _ => {}
        }
    }
    if !tree.path.is_empty() {
        trees.push(tree);
    }
    trees
}

fn list_trees(root: &Path) -> Result<Vec<Tree>, String> {
    let said = repository::query(root, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(parse_worktrees(&said))
}

/// How many files a worktree has changed or untracked, or "" when it cannot be said.
fn changed_count(path: &str) -> String {
    let said = repository::query(Path::new(path), &["status", "--porcelain=v1", "-z"]);
    match said {
        Ok(said) => said
            .split(|b| *b == 0)
            .filter(|part| !part.is_empty())
            .count()
            .to_string(),
        Err(_) => String::new(),
    }
}

/// A row for each worktree: path, short HEAD, branch ("" if detached), "1" for the
/// main one, "1" if locked, why it is, why it is prunable ("prunable" if Git says
/// nothing; "" if it is not), how many files have changed in it, "1" for the one at
/// `root`.
fn git_worktrees(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let here = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    Ok(list_trees(root)?
        .into_iter()
        .enumerate()
        .map(|(n, tree)| {
            let there =
                std::fs::canonicalize(&tree.path).unwrap_or_else(|_| PathBuf::from(&tree.path));
            let changed = if tree.prunable.is_some() || tree.bare {
                String::new()
            } else {
                changed_count(&tree.path)
            };
            vec![
                tree.path,
                tree.head,
                tree.branch,
                if n == 0 { "1" } else { "" }.to_owned(),
                if tree.locked.is_some() { "1" } else { "" }.to_owned(),
                tree.locked.unwrap_or_default(),
                tree.prunable
                    .map(|why| {
                        if why.is_empty() {
                            "prunable".to_owned()
                        } else {
                            why
                        }
                    })
                    .unwrap_or_default(),
                changed,
                if there == here { "1" } else { "" }.to_owned(),
            ]
        })
        .collect())
}

/// A branch name Git accepts (`check-ref-format --branch`), which is not an option,
/// `HEAD` or a shorthand such as `@{-1}` that Git would turn into another name.
pub(crate) fn branch_name<'a>(root: &Path, name: &'a str) -> Result<&'a str, String> {
    let bad = || format!("{name:?} is not a branch name");
    if name.is_empty()
        || name.starts_with('-')
        || name.contains(['\0', '\n'])
        || name.contains("@{")
        || name == "HEAD"
    {
        return Err(bad());
    }
    let said =
        repository::query(root, &["check-ref-format", "--branch", name]).map_err(|_| bad())?;
    if text_of(said) == name {
        Ok(name)
    } else {
        Err(bad())
    }
}

fn exists(root: &Path, reference: &str) -> bool {
    repository::query(root, &["show-ref", "--verify", "--quiet", reference]).is_ok()
}

/// What a branch starts from: HEAD, or a commit, or with `track` the branch (local or
/// remote) that is named, as the full ref that Git can set an upstream from.
fn start_point(root: &Path, start: &str, track: bool) -> Result<String, String> {
    if start.is_empty() {
        return Ok("HEAD".to_owned());
    }
    if track {
        for prefix in ["refs/heads/", "refs/remotes/"] {
            let full = format!("{prefix}{start}");
            if !start.starts_with('-') && exists(root, &full) {
                return Ok(full);
            }
        }
        return Err(format!("{start} is not a branch to follow"));
    }
    resolve(root, start)
}

const REFUSED: &str = "This repository's settings name a filter or a merge driver, which Git would run: do it in a terminal";

/// Runs Git, told not to sign or to start an editor. A change that checks files out is
/// refused, saying so, if the repository's own settings name a program Git would run.
fn run_git(root: &Path, arguments: &[&str], changes_files: bool) -> Result<(), String> {
    if changes_files && names_programs(root)? {
        return Err(REFUSED.to_owned());
    }
    let mut command = repository::git(root);
    command.args(["-c", "commit.gpgsign=false"]).args(arguments);
    command.env("GIT_EDITOR", "true");
    repository::run(command, 1 << 20, std::time::Duration::from_secs(300)).map(drop)
}

/// Does one thing to a branch: "create" (name, from `other`, or HEAD), "create-checkout",
/// "checkout" (a local branch only), "checkout-force" (and throw away changes), "spin-off"
/// (a new branch from HEAD, the branch checked out going back to its upstream), "reset"
/// (a branch that is not checked out, to the commit `other`), "rename" (to `other`), "delete" (`-d`, which Git
/// refuses for a branch not merged), "delete-force" (`-D`) or "upstream" (to `other`, a
/// branch; "" removes it). `track` makes a new branch follow the branch it starts from.
/// Returns the branch's name afterwards. Git's reason is the error.
fn branch_act(
    root: &Path,
    action: &str,
    name: &str,
    other: &str,
    track: bool,
) -> Result<String, String> {
    let name = branch_name(root, name)?;
    let local = format!("refs/heads/{name}");
    // Tracking is of a branch that is named: a branch from HEAD follows nothing.
    let track = track && !other.is_empty();
    let mode = if track { "--track" } else { "--no-track" };
    match action {
        "create" | "create-checkout" => {
            if exists(root, &local) {
                return Err(format!("{name} is already a branch"));
            }
            let start = start_point(root, other, track)?;
            if action == "create" {
                run_git(
                    root,
                    &["branch", mode, "--end-of-options", name, &start],
                    false,
                )?;
            } else {
                run_git(
                    root,
                    &["switch", mode, "-c", name, "--end-of-options", &start],
                    true,
                )?;
            }
        }
        "checkout" => {
            if !exists(root, &local) {
                return Err(format!(
                    "{name} is not a local branch: make one from the remote branch first"
                ));
            }
            run_git(root, &["switch", "--end-of-options", name], true)?;
        }
        "checkout-force" => {
            // The canvas's `- f`: the branch is checked out whatever the files hold, and
            // changes that are not committed are thrown away. The caller asks first.
            if !exists(root, &local) {
                return Err(format!("{name} is not a local branch"));
            }
            run_git(root, &["switch", "--force", "--end-of-options", name], true)?;
        }
        "spin-off" => {
            // The commits that this branch has beyond its upstream move to a new branch,
            // which is checked out, and this one goes back to its upstream.
            if exists(root, &local) {
                return Err(format!("{name} is already a branch"));
            }
            let current = repository::query(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
                .map(text_of)
                .map_err(|_| "HEAD is detached: there is no branch to spin off from".to_owned())?;
            let upstream = repository::query(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--symbolic-full-name",
                    &format!("{current}@{{upstream}}"),
                ],
            )
            .map(text_of)
            .map_err(|_| {
                format!("{current} has no upstream to go back to: a new branch (c) is all that is wanted")
            })?;
            run_git(
                root,
                &[
                    "switch",
                    "--no-track",
                    "-c",
                    name,
                    "--end-of-options",
                    "HEAD",
                ],
                true,
            )?;
            run_git(
                root,
                &["branch", "-f", "--end-of-options", &current, &upstream],
                false,
            )?;
        }
        "reset" => {
            // Another branch is moved to a commit; the branch checked out is reset from
            // the log, where it is asked how (soft, mixed or hard).
            if !exists(root, &local) {
                return Err(format!("{name} is not a local branch"));
            }
            let current = repository::query(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
                .map(text_of)
                .unwrap_or_default();
            if current == name {
                return Err(format!(
                    "{name} is checked out: reset it from the log (X on a commit), which asks how"
                ));
            }
            let target = resolve(root, other)?;
            run_git(
                root,
                &["branch", "-f", "--end-of-options", name, &target],
                false,
            )?;
        }
        "rename" => {
            let to = branch_name(root, other)?;
            run_git(root, &["branch", "-m", "--end-of-options", name, to], false)?;
            return Ok(to.to_owned());
        }
        "delete" | "delete-force" => {
            let flag = if action == "delete" { "-d" } else { "-D" };
            run_git(root, &["branch", flag, "--end-of-options", name], false)?;
        }
        "upstream" => {
            if other.is_empty() {
                run_git(
                    root,
                    &["branch", "--unset-upstream", "--end-of-options", name],
                    false,
                )?;
            } else if other.starts_with('-') || other.contains(['\0', '\n']) {
                return Err(format!("{other:?} is not a branch"));
            } else {
                let found = ["refs/remotes/", "refs/heads/"]
                    .iter()
                    .any(|prefix| exists(root, &format!("{prefix}{other}")));
                if !found {
                    return Err(format!("{other} is not a branch"));
                }
                let setting = format!("--set-upstream-to={other}");
                run_git(root, &["branch", &setting, "--end-of-options", name], false)?;
            }
        }
        _ => return Err(format!("{action} is not something to do to a branch")),
    }
    Ok(name.to_owned())
}

/// Where a worktree goes: a full path, or one from the directory the repository is in.
/// Neither `..` nor `.git` may be in it, nor the repository's own git directory.
fn tree_path(root: &Path, path: &str) -> Result<PathBuf, String> {
    let bad = |why: &str| format!("{path:?} is not a place for a worktree: {why}");
    if path.is_empty() || path.contains(['\0', '\n']) {
        return Err(bad("it is empty or has a line break"));
    }
    let given = Path::new(path);
    let whole = if given.is_absolute() {
        given.to_path_buf()
    } else {
        root.parent()
            .ok_or_else(|| bad("the repository has no parent directory"))?
            .join(given)
    };
    for part in whole.components() {
        match part {
            Component::ParentDir => return Err(bad("it has ..")),
            Component::Normal(name) if name == ".git" => return Err(bad("it is inside .git")),
            _ => {}
        }
    }
    let common = repository::query(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    if whole.starts_with(text_of(common)) {
        return Err(bad("it is inside the git directory"));
    }
    Ok(whole)
}

/// Whether two paths name one place, through symlinks such as macOS's /var.
fn same_place(listed: &str, place: &Path) -> bool {
    Path::new(listed) == place
        || matches!((std::fs::canonicalize(listed), std::fs::canonicalize(place)), (Ok(a), Ok(b)) if a == b)
}

/// A worktree of this repository at `path` that is neither the main one nor the one this
/// window is in, as the full path.
fn existing_tree(root: &Path, path: &str) -> Result<String, String> {
    let place = tree_path(root, path)?;
    let trees = list_trees(root)?;
    match trees.iter().position(|tree| same_place(&tree.path, &place)) {
        None => return Err(format!("{path} is not a worktree of this repository")),
        Some(0) => return Err("The main worktree stays where it is".to_owned()),
        Some(_) => {}
    }
    let here = std::fs::canonicalize(root).ok();
    if here.is_some() && here == std::fs::canonicalize(&place).ok() {
        return Err("This window is in that worktree: do it from another".to_owned());
    }
    Ok(place.to_string_lossy().into_owned())
}

/// Does one thing to the worktrees: "add" (at `path`, for the local branch `branch`),
/// "add-new" (with the new branch `branch`, from `start` or HEAD), "add-detached" (at the
/// commit `branch`), "move" (to the path `branch`), "lock" (with the reason `branch`) and
/// "unlock", "remove" (the worktree
/// at `path`, which Git refuses while it has changes), "remove-force" (also then) or
/// "prune" (what Git calls stale). Returns the path, or "" for prune.
fn tree_act(
    root: &Path,
    action: &str,
    path: &str,
    branch: &str,
    start: &str,
) -> Result<String, String> {
    if action == "prune" {
        run_git(root, &["worktree", "prune"], false)?;
        return Ok(String::new());
    }
    match action {
        "add" | "add-new" => {
            let place = tree_path(root, path)?;
            let place = place.to_string_lossy().into_owned();
            let branch = branch_name(root, branch)?;
            if action == "add" {
                if !exists(root, &format!("refs/heads/{branch}")) {
                    return Err(format!("{branch} is not a local branch"));
                }
                run_git(
                    root,
                    &["worktree", "add", "--end-of-options", &place, branch],
                    true,
                )?;
            } else {
                if exists(root, &format!("refs/heads/{branch}")) {
                    return Err(format!("{branch} is already a branch"));
                }
                let from = if start.is_empty() {
                    resolve(root, "HEAD")?
                } else {
                    resolve(root, start)?
                };
                run_git(
                    root,
                    &[
                        "worktree",
                        "add",
                        "-b",
                        branch,
                        "--end-of-options",
                        &place,
                        &from,
                    ],
                    true,
                )?;
            }
            Ok(place)
        }
        "add-detached" => {
            // The commit is named by `branch`, as anything that resolves to one.
            let place = tree_path(root, path)?.to_string_lossy().into_owned();
            let commit = resolve(root, branch)?;
            run_git(
                root,
                &[
                    "worktree",
                    "add",
                    "--detach",
                    "--end-of-options",
                    &place,
                    &commit,
                ],
                true,
            )?;
            Ok(place)
        }
        "move" => {
            // `branch` is where it goes. The main worktree and the one this window is in stay.
            let from = existing_tree(root, path)?;
            let to = tree_path(root, branch)?.to_string_lossy().into_owned();
            run_git(
                root,
                &["worktree", "move", "--end-of-options", &from, &to],
                false,
            )?;
            Ok(to)
        }
        "lock" | "unlock" => {
            // `branch` is the reason for a lock: one line, or nothing.
            let place = existing_tree(root, path)?;
            if action == "lock" {
                if branch.contains(['\0', '\n', '\r']) {
                    return Err("The reason for a lock is one line".to_owned());
                }
                let mut arguments = vec!["worktree", "lock"];
                if !branch.is_empty() {
                    arguments.extend(["--reason", branch]);
                }
                arguments.extend(["--end-of-options", &place]);
                run_git(root, &arguments, false)?;
            } else {
                run_git(
                    root,
                    &["worktree", "unlock", "--end-of-options", &place],
                    false,
                )?;
            }
            Ok(place)
        }
        "remove" | "remove-force" => {
            let place = tree_path(root, path)?;
            let trees = list_trees(root)?;
            let listed = trees.iter().position(|tree| same_place(&tree.path, &place));
            match listed {
                None => return Err(format!("{path} is not a worktree of this repository")),
                Some(0) => return Err("The main worktree cannot be removed".to_owned()),
                Some(_) => {}
            }
            let place = place.to_string_lossy().into_owned();
            let here = std::fs::canonicalize(root).ok();
            if here.is_some() && here == std::fs::canonicalize(&place).ok() {
                return Err("This window is in that worktree: remove it from another".to_owned());
            }
            let mut arguments = vec!["worktree", "remove"];
            if action == "remove-force" {
                arguments.push("--force");
            }
            arguments.extend(["--end-of-options", &place]);
            run_git(root, &arguments, false)?;
            Ok(place)
        }
        _ => Err(format!("{action} is not something to do to a worktree")),
    }
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-git-branches", |root: String| git_branches(full(&root)?));
    engine.register_fn("vc-git-worktrees", |root: String| {
        git_worktrees(full(&root)?)
    });
    engine.register_fn("vc-git-worktree-paths", |root: String| {
        let root = full(&root)?;
        let here = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        Ok::<_, String>(
            list_trees(root)?
                .into_iter()
                .filter(|tree| !tree.bare && tree.prunable.is_none())
                .map(|tree| {
                    let there = std::fs::canonicalize(&tree.path).unwrap_or_default();
                    let same = if there == here { "1" } else { "" };
                    vec![tree.path, tree.branch, same.to_owned()]
                })
                .collect::<Vec<_>>(),
        )
    });
    engine.register_fn(
        "vc-git-branch-act",
        |root: String, action: String, name: String, other: String, track: bool| {
            branch_act(full(&root)?, &action, &name, &other, track)
        },
    );
    engine.register_fn(
        "vc-git-worktree-act",
        |root: String, action: String, path: String, branch: String, start: String| {
            tree_act(full(&root)?, &action, &path, &branch, &start)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_track_says_how_far_a_branch_is_from_its_upstream() {
        assert_eq!(parse_track("[ahead 2, behind 3]"), ("2".into(), "3".into()));
        assert_eq!(parse_track("[ahead 2]"), ("2".into(), "0".into()));
        assert_eq!(parse_track("[behind 5]"), ("0".into(), "5".into()));
        assert_eq!(parse_track(""), ("0".into(), "0".into()));
        assert_eq!(parse_track("[gone]"), ("gone".into(), "gone".into()));
    }

    #[test]
    fn the_branches_are_read_from_their_fixed_format() {
        let said = "refs/remotes/origin/main\0aaaaaaa\0\0\x00100\0one\0 \0\0\
                    \nrefs/heads/main\0bbbbbbb\0origin/main\0[ahead 1, behind 2]\x00200\0fix: a\0*\0/w/r\0\
                    \nrefs/remotes/origin/HEAD\0aaaaaaa\0\0\x00100\0one\0 \0\0\
                    \nrefs/heads/old\0ccccccc\0origin/old\0[gone]\x00300\0x\0 \0\0";
        let rows = parse_branches(said.as_bytes(), 1000);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0][..6],
            ["local", "main", "origin/main", "1", "2", "bbbbbbb"]
        );
        assert_eq!(rows[0][9..11], ["1", "/w/r"]);
        assert_eq!(rows[1][1], "old");
        assert_eq!(rows[1][11], "1");
        assert_eq!(rows[2][..2], ["remote", "origin/main"]);
    }

    #[test]
    fn the_worktrees_are_read_with_their_state() {
        let said = "worktree /a/r\0HEAD 1234567890\0branch refs/heads/main\0\0\
                    worktree /a/w\0HEAD abcdef0123\0detached\0locked agent working\0\0\
                    worktree /a/gone\0HEAD 1111111111\0branch refs/heads/x\0prunable gitdir file points to non-existent location\0\0";
        let trees = parse_worktrees(said.as_bytes());
        assert_eq!(trees.len(), 3);
        assert_eq!(
            (trees[0].branch.as_str(), trees[0].head.as_str()),
            ("main", "1234567")
        );
        assert_eq!(trees[1].branch, "");
        assert_eq!(trees[1].locked.as_deref(), Some("agent working"));
        assert!(trees[2].prunable.is_some());
        assert!(parse_worktrees(b"").is_empty());
    }

    #[test]
    fn worktree_paths_stay_out_of_dotgit_and_do_not_climb() {
        let root = Path::new("/nonexistent/repo");
        // These are refused before Git is asked anything.
        assert!(tree_path(root, "").is_err());
        assert!(tree_path(root, "../x").is_err());
        assert!(tree_path(root, "/a/.git/x").is_err());
        assert!(tree_path(root, "a\nb").is_err());
    }
}
