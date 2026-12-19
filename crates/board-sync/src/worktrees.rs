//! Leftover worktrees: those under a project's `.vyne/worktrees` that no live run uses, of a
//! goal that was dropped or completed, or of a node that is done or removed. The user removes
//! them from the goals screen; a completed goal's master checkout goes by itself when its
//! master ends. Nothing is forced: `board_git::remove_worktree` keeps one that holds work.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use board_core::node::NodeStatus;
use board_core::{Card, CardId, ProjectId};
use board_store::{Reader, RunRow};
use serde_json::{Value, json};

use crate::master::MASTER;
use crate::{Engine, Result};

/// A worktree nothing needs any more.
struct Leftover {
    root: PathBuf,
    project: ProjectId,
    goal: String,
    /// The node it is of; none for a master's checkout, or a goal's one worktree.
    node: Option<Card>,
    /// `dropped`, `completed`, `done` or `removed`.
    why: &'static str,
    tree: board_git::Worktree,
}

/// The folder a run works in here, with its links followed, as git records worktrees.
fn folder(run: &RunRow) -> PathBuf {
    let path = PathBuf::from(&run.worktree);
    path.canonicalize().unwrap_or(path)
}

/// What a worktree is left over from: its goal, its node and why, or none if it is in use or
/// is not known to this board (another board's, or one the user made there).
fn left(
    read: &Reader<'_>,
    runs: &[RunRow],
    project: &ProjectId,
    tree: &board_git::Worktree,
) -> Result<Option<(String, Option<Card>, &'static str)>> {
    let used = |run: &&RunRow| {
        run.state.is_live() && run.host.is_none() && folder(run).starts_with(&tree.path)
    };
    if runs.iter().any(|run| used(&run)) {
        return Ok(None);
    }
    let master = tree.name.strip_suffix(".master");
    // A goal with no master has one worktree for all its nodes, on a branch of its name.
    let shared = || {
        let name = tree.name.as_str();
        (tree.branch.as_deref() == Some(&*board_core::branch_of(name))).then_some(name)
    };
    if let Some(goal) = master.or_else(shared) {
        let on_board = read
            .deliverables(project)?
            .iter()
            .any(|row| row.slug == goal);
        let why = if on_board {
            read.goal_completed(project, goal)?.map(|_| "completed")
        } else {
            // A dropped goal leaves no row: that a master of this board ran here says it was one.
            let ran =
                |run: &RunRow| run.role == MASTER && run.host.is_none() && folder(run) == tree.path;
            (master.is_none() || runs.iter().any(ran)).then_some("dropped")
        };
        return Ok(why.map(|why| (goal.to_owned(), None, why)));
    }
    let Some((goal, id)) = tree.name.split_once(".nodes/") else {
        return Ok(None);
    };
    let Some(card) = id
        .parse()
        .ok()
        .map(|id| read.card(CardId(id)))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    if card.project != *project || read.has_live_run(card.id)? {
        return Ok(None);
    }
    let why = match card.deliverable.as_deref() {
        // Dropping a goal lets its nodes go of it.
        None => "dropped",
        Some(of) if of != goal => return Ok(None),
        Some(_) if card.node == NodeStatus::Done => "done",
        Some(_) if card.node == NodeStatus::Removed => "removed",
        Some(_) => return Ok(None),
    };
    Ok(Some((goal.to_owned(), Some(card), why)))
}

impl Engine {
    /// The leftover worktrees of every project the board knows: a project whose last goal was
    /// dropped has them still.
    fn leftovers(&self) -> Result<Vec<Leftover>> {
        let context = self.context();
        let projects: BTreeSet<String> = {
            let store = self.lock();
            let read = store.read();
            let cards = read.cards(None)?.into_iter().map(|card| card.project.0);
            let goals = read
                .all_deliverables()?
                .into_iter()
                .map(|row| row.project.0);
            cards.chain(goals).collect()
        };
        // Git is asked outside the lock. A project that is gone, or is no repository, has none.
        let mut found = Vec::new();
        for project in projects.into_iter().map(ProjectId) {
            let Some(root) = context.root_of(&project) else {
                continue;
            };
            for tree in board_git::worktrees(&root).unwrap_or_default() {
                found.push((project.clone(), root.clone(), tree));
            }
        }
        let store = self.lock();
        let read = store.read();
        let runs = read.runs()?;
        let mut leftovers = Vec::new();
        for (project, root, tree) in found {
            if let Some((goal, node, why)) = left(&read, &runs, &project, &tree)? {
                leftovers.push(Leftover {
                    root,
                    project,
                    goal,
                    node,
                    why,
                    tree,
                });
            }
        }
        Ok(leftovers)
    }

    /// `board.worktrees`: the leftover worktrees, each with what it holds.
    pub(crate) fn list_worktrees(&self) -> Result<Value> {
        self.reconcile()?;
        let listed: Vec<Value> = self
            .leftovers()?
            .into_iter()
            .map(|one| {
                let path = &one.tree.path;
                let holds = match board_git::uncommitted(path) {
                    Ok(false) => "clean",
                    Ok(true) => "uncommitted",
                    Err(_) => "unknown",
                };
                json!({
                    "path": path.to_string_lossy(),
                    "project": one.project.0,
                    "goal": one.goal,
                    "node": one.node.as_ref().map(|card| card.id.0),
                    "title": one.node.as_ref().map(|card| &card.title),
                    "master": one.tree.name.ends_with(".master"),
                    "why": one.why,
                    "branch": one.tree.branch,
                    "holds": holds,
                    "unmerged": board_git::unmerged(&one.root, &one.goal, path).ok(),
                })
            })
            .collect();
        Ok(json!({ "worktrees": listed }))
    }

    /// `board.remove_worktrees`: removes those of `paths` that are still left over. Says which
    /// went, and which were kept and why.
    pub(crate) fn remove_worktrees(&self, paths: &[String]) -> Result<Value> {
        // No beat starts a worker in one while it goes.
        let _beat = self
            .beat
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.reconcile()?;
        let leftovers: BTreeMap<PathBuf, Leftover> = self
            .leftovers()?
            .into_iter()
            .map(|one| (one.tree.path.clone(), one))
            .collect();
        let (mut removed, mut kept) = (Vec::new(), Vec::new());
        for path in paths {
            let gone = match leftovers.get(Path::new(path)) {
                Some(one) => board_git::remove_worktree(&one.root, &one.tree.path)
                    .map_err(|error| error.to_string()),
                None => Err("it is in use, or is not a leftover of the board's".to_owned()),
            };
            match gone {
                Ok(()) => removed.push(path),
                Err(why) => kept.push(json!({"path": path, "why": why})),
            }
        }
        if !removed.is_empty() {
            let now = (self.clock)();
            let said = json!({"removed": removed, "kept": kept});
            self.lock()
                .transaction(|tx| tx.log(now, "worktrees.removed", None, None, &said))?;
        }
        Ok(json!({"removed": removed, "kept": kept}))
    }

    /// Removes the checkouts of the completed goals whose masters just ended, at `folders`.
    /// One that holds work stays, and is in the user's list.
    pub(crate) fn tidy_masters(&self, folders: &[PathBuf]) -> Result<()> {
        if folders.is_empty() {
            return Ok(());
        }
        for one in self.leftovers()? {
            if one.node.is_none() && one.why == "completed" && folders.contains(&one.tree.path) {
                let _ = board_git::remove_worktree(&one.root, &one.tree.path);
            }
        }
        Ok(())
    }

    /// How many worktrees a goal has.
    pub(crate) fn worktrees_of(&self, project: &str, goal: &str) -> usize {
        let root = self.context().root_of(&ProjectId(project.to_owned()));
        let trees = root.and_then(|root| board_git::worktrees(&root).ok());
        let (master, nodes) = (format!("{goal}.master"), format!("{goal}.nodes/"));
        trees
            .unwrap_or_default()
            .iter()
            .filter(|tree| {
                tree.name == goal || tree.name == master || tree.name.starts_with(&nodes)
            })
            .count()
    }
}

/// The folders of the masters among `runs`, to tidy once their end is recorded.
pub(crate) fn master_folders<'a>(runs: impl Iterator<Item = &'a RunRow>) -> Vec<PathBuf> {
    runs.filter(|run| run.role == MASTER && run.host.is_none())
        .map(folder)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::Arc;

    use board_core::node::{Actor, NodeAction, NodeKind};
    use board_store::{NewRun, Store};

    use crate::{Error, Timing};

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let done = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    }

    struct Rig {
        engine: Engine,
        project: String,
        root: PathBuf,
        runs: PathBuf,
        _dir: tempfile::TempDir,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            // Not canonical, as a project's path may not be: on macOS /var is a link.
            let root = dir.path().join("shop");
            std::fs::create_dir(&root).unwrap();
            git(&root, &["init", "-q", "-b", "main"]);
            git(&root, &["commit", "-q", "--allow-empty", "-m", "first"]);
            let engine = Engine::new(
                Store::in_memory().unwrap(),
                None,
                Arc::new(|| 1_000),
                Timing::default(),
            );
            let rig = Self {
                engine,
                project: root.to_str().unwrap().to_owned(),
                root,
                runs: dir.path().join("runs"),
                _dir: dir,
            };
            rig.ok(
                "board.set_deliverable",
                json!({"project": rig.project, "deliverable": {"title": "Auth", "slug": "auth"}}),
            );
            rig
        }

        fn ok(&self, tool: &str, args: Value) -> Value {
            self.engine
                .call(tool, args)
                .unwrap_or_else(|why| panic!("{tool}: {why}"))
        }

        /// A node of the goal at `status`, with its worktree.
        fn node(&self, title: &str, status: NodeStatus) -> (i64, PathBuf) {
            let id = self.engine.lock().transaction(|tx| {
                let project = ProjectId(self.project.clone());
                let mut card = tx.new_card(&project, title, "", 1)?;
                card.deliverable = Some("auth".to_owned());
                card.node = status;
                tx.save_card(&card)?;
                Ok::<_, Error>(card.id.0)
            });
            let id = id.unwrap();
            (id, board_git::ensure_node(&self.root, "auth", id).unwrap())
        }

        /// A live run in `folder`, until `end` is told its directory.
        fn run(&self, node: i64, role: &str, folder: &Path) -> PathBuf {
            let dir = self.runs.join(format!("{role}-{node}"));
            std::fs::create_dir_all(&dir).unwrap();
            let run = NewRun {
                node: CardId(node),
                role: role.to_owned(),
                agent: "fake".to_owned(),
                model: None,
                dir: dir.to_string_lossy().into_owned(),
                worktree: folder.to_string_lossy().into_owned(),
                started_ms: 1_000,
                host: None,
            };
            // Starting, and within its grace: the reconciler waits for its host.
            self.engine
                .lock()
                .transaction(|tx| tx.new_run(&run))
                .unwrap();
            dir
        }

        fn master(&self) -> (PathBuf, PathBuf) {
            let checkout = board_git::ensure_master(&self.root, "auth", None).unwrap();
            let plan = self.engine.lock().transaction(|tx| {
                let mut card = tx.new_card(&ProjectId(self.project.clone()), "Plan", "", 1)?;
                card.deliverable = Some("auth".to_owned());
                card.kind = NodeKind::Plan;
                card.node_go(NodeAction::Start, Actor::Engine, true, 1)
                    .unwrap();
                tx.save_card(&card)?;
                Ok::<_, Error>(card.id.0)
            });
            let run = self.run(plan.unwrap(), MASTER, &checkout);
            (checkout, run)
        }

        fn complete(&self) {
            let project = ProjectId(self.project.clone());
            let mut store = self.engine.lock();
            store
                .transaction(|tx| tx.complete_goal(&project, "auth", 1_000))
                .unwrap();
        }

        fn listed(&self) -> Vec<Value> {
            let said = self.ok("board.worktrees", json!({}));
            said["worktrees"].as_array().unwrap().clone()
        }
    }

    /// Its agent ended: what its host writes.
    fn end(run: &Path) {
        let exit = json!({"code": 0, "signal": null, "at_ms": 1_000});
        std::fs::write(run.join(board_host::EXIT), exit.to_string()).unwrap();
    }

    #[test]
    fn a_completed_goals_clean_master_checkout_goes_when_its_master_ends() {
        let rig = Rig::new();
        let (checkout, run) = rig.master();
        rig.complete();
        rig.engine.reconcile().unwrap();
        assert!(checkout.exists(), "its master still runs");
        assert!(rig.listed().is_empty());
        end(&run);
        rig.engine.reconcile().unwrap();
        assert!(!checkout.exists());
        // R makes it again (the agent itself cannot start in this engine).
        let was = board_host::Run {
            hook: Vec::new(),
            program: "fake".to_owned(),
            args: vec![],
            cwd: checkout.clone(),
            env: BTreeMap::new(),
            cols: 80,
            rows: 24,
        };
        board_host::write_json(&run.join(board_host::RUN), &was).unwrap();
        let _ = rig.engine.replace_master(&rig.project, "auth");
        assert!(checkout.exists());

        // One whose goal goes on is kept, and so is one with something in it.
        let rig = Rig::new();
        let (checkout, run) = rig.master();
        end(&run);
        rig.engine.reconcile().unwrap();
        assert!(checkout.exists(), "the goal is not completed");
        let rig = Rig::new();
        let (checkout, run) = rig.master();
        rig.complete();
        std::fs::write(checkout.join("notes.txt"), "mine\n").unwrap();
        end(&run);
        rig.engine.reconcile().unwrap();
        assert!(checkout.join("notes.txt").exists());
        let listed = rig.listed();
        assert_eq!(listed[0]["why"], "completed", "{listed:?}");
        assert_eq!(listed[0]["holds"], "uncommitted", "{listed:?}");
    }

    #[test]
    fn only_clean_leftovers_of_the_board_are_removed() {
        let rig = Rig::new();
        let (done, clean) = rig.node("Login", NodeStatus::Done);
        let (_, dirty) = rig.node("Logout", NodeStatus::Removed);
        let (busy, live) = rig.node("Session", NodeStatus::Done);
        let (_, open) = rig.node("Later", NodeStatus::Open);
        std::fs::write(dirty.join("draft.txt"), "draft\n").unwrap();
        rig.run(busy, "worker", &live);
        // The user's own: beside the project, and one put among the board's.
        let foreign = rig.root.with_extension("mine");
        let among = rig.root.join(".vyne/worktrees/mine");
        for (path, branch) in [(&foreign, "mine"), (&among, "among")] {
            git(
                &rig.root,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    branch,
                    path.to_str().unwrap(),
                ],
            );
        }
        let listed = rig.listed();
        let titles: Vec<&str> = listed
            .iter()
            .filter_map(|one| one["title"].as_str())
            .collect();
        assert_eq!(titles, ["Login", "Logout"], "{listed:?}");
        assert_eq!(listed[0]["branch"], format!("task/auth-node-{done}"));
        assert_eq!(listed[0]["holds"], "clean");
        assert_eq!(listed[0]["unmerged"], 0);

        let all = [&clean, &dirty, &live, &open, &foreign, &among, &rig.root];
        let paths: Vec<PathBuf> = all
            .iter()
            .map(|path| path.canonicalize().unwrap())
            .collect();
        let said = rig.ok("board.remove_worktrees", json!({ "paths": paths }));
        assert_eq!(said["removed"], json!([paths[0]]), "{said}");
        let kept = said["kept"].as_array().unwrap();
        assert_eq!(kept.len(), 6, "{said}");
        assert_eq!(kept[0]["why"], "it has uncommitted changes");
        assert!(!clean.exists());
        for path in &all[1..] {
            assert!(path.exists(), "{}", path.display());
        }
        assert!(board_git::has_branch(
            &rig.root,
            &board_git::node_branch("auth", done)
        ));
    }

    #[test]
    fn a_dropped_goals_worktrees_are_left_over_once_its_agents_end() {
        let rig = Rig::new();
        let (checkout, run) = rig.master();
        let (_, node) = rig.node("Login", NodeStatus::Open);
        // What a goal with no master has.
        let shared = board_git::ensure(&rig.root, "auth").unwrap();
        let dropped = rig.ok(
            "board.remove_deliverable",
            json!({"project": rig.project, "slug": "auth"}),
        );
        assert_eq!(dropped["worktrees"], 3, "{dropped}");
        assert!(checkout.exists() && node.exists() && shared.exists());
        assert_eq!(rig.listed().len(), 2, "its master has not ended yet");
        end(&run);
        let listed = rig.listed();
        assert_eq!(listed.len(), 3, "{listed:?}");
        assert!(listed.iter().all(|one| one["why"] == "dropped"));
        // A new goal of that name takes the master's checkout up: it is not left over.
        rig.ok(
            "board.set_deliverable",
            json!({"project": rig.project, "deliverable": {"title": "Auth", "slug": "auth"}}),
        );
        let listed = rig.listed();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0]["title"], "Login");
    }
}
