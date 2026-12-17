//! Hosting the board's engine: its store under Vyne's state directory, and Vyne's known
//! projects (M19) as the board's `ProjectRegistry`. See docs/board/wiring.md.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use board_core::{ProjectId, ProjectInfo, ProjectRegistry};
use vyne_core::project::project_root;
use vyne_core::state_directory;

/// The most roots kept, as the project API keeps them.
const KEPT: usize = 200;

/// Vyne's known projects: the `projects` file of the state directory, one root to a line,
/// the latest first, which `(known-projects)` reads and writes.
///
/// shortcut: a server and this share the file with no lock, as the project API's own
/// writers do (docs/features/projects.md, "State"); a change made by both at once is lost.
pub struct KnownProjects {
    file: PathBuf,
    /// Writers in this process take turns.
    writing: Mutex<()>,
}

impl KnownProjects {
    pub fn new(directory: &Path) -> Self {
        Self {
            file: directory.join("projects"),
            writing: Mutex::new(()),
        }
    }

    fn roots(&self) -> Vec<String> {
        let text = fs::read_to_string(&self.file).unwrap_or_default();
        text.lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn keep(&self, roots: &[String]) -> io::Result<()> {
        let directory = self
            .file
            .parent()
            .ok_or_else(|| io::Error::other("no directory"))?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)?;
        let beside = directory.join(format!(".projects.{}", std::process::id()));
        let _ = fs::remove_file(&beside);
        let mut made = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&beside)?;
        for root in roots {
            writeln!(made, "{root}")?;
        }
        made.sync_all()?;
        fs::rename(&beside, &self.file)
    }
}

fn info(root: &str) -> ProjectInfo {
    let path = PathBuf::from(root);
    let name = path.file_name().map_or_else(
        || root.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    ProjectInfo {
        id: ProjectId(root.to_owned()),
        name,
        root: path,
    }
}

impl ProjectRegistry for KnownProjects {
    fn projects(&self) -> Vec<ProjectInfo> {
        self.roots().iter().map(|root| info(root)).collect()
    }

    fn project_for_path(&self, path: &Path) -> Option<ProjectInfo> {
        // The deepest known root that holds the path; else the root Vyne would find,
        // if that is a known one.
        let known = self.roots();
        let held = known
            .iter()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.len());
        let found = held.cloned().or_else(|| {
            let root = project_root(path, &[])?
                .into_os_string()
                .into_string()
                .ok()?;
            known.contains(&root).then_some(root)
        });
        found.map(|root| info(&root))
    }

    fn add_project(&self, root: &Path) -> Result<ProjectInfo, String> {
        let root =
            fs::canonicalize(root).map_err(|error| format!("{}: {error}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("{} is not a directory", root.display()));
        }
        let root = root
            .into_os_string()
            .into_string()
            .map_err(|_| "the path is not text".to_owned())?;
        if root.contains('\n') {
            return Err("the path holds a newline".to_owned());
        }
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut roots = self.roots();
        roots.retain(|known| known != &root);
        roots.insert(0, root.clone());
        roots.truncate(KEPT);
        self.keep(&roots).map_err(|error| error.to_string())?;
        Ok(info(&root))
    }

    fn remove_project(&self, id: &ProjectId) -> Result<(), String> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut roots = self.roots();
        let before = roots.len();
        roots.retain(|known| known != &id.0);
        if roots.len() == before {
            return Err(format!("Vyne knows no project {}", id.0));
        }
        self.keep(&roots).map_err(|error| error.to_string())
    }
}

/// The engine of this server, over a store beside Vyne's other state. With no state
/// directory there is nowhere to keep one, and the server has none.
pub fn engine(socket: &Path) -> Option<Arc<board_sync::Engine>> {
    let directory = state_directory()?;
    let registry: Arc<dyn ProjectRegistry> = Arc::new(KnownProjects::new(&directory));
    let board = directory.join("board");
    let opened = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&board)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            board_sync::Engine::open(&board.join("board.db"), Some(registry))
                .map_err(|error| error.to_string())
        });
    match opened {
        Ok(engine) => Some(Arc::new(
            engine
                .with_server_socket(socket)
                .with_peek(Arc::new(crate::peek::peek)),
        )),
        Err(error) => {
            eprintln!("vyne: the board's store cannot be opened, so there is no engine: {error}");
            None
        }
    }
}

/// Starts the host of this engine (the orchestrator, the login item). The server has no
/// say in what it does: that is the board's settings, and the orchestrator is off until the
/// user turns it on.
pub fn host(engine: Arc<board_sync::Engine>) -> crate::host::Running {
    let directory = state_directory()
        .unwrap_or_else(std::env::temp_dir)
        .join("board");
    let scratch = directory.join("orchestrator");
    let _ = fs::create_dir_all(&scratch);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let vyne = std::env::current_exe().unwrap_or_default();
    crate::host::start(engine, scratch, home, vyne)
}

/// The cards that agents hold, as rows of the folder and tab of the session that holds each,
/// and the card's label, from the engine's cards and live sessions.
/// The board's agent runs, live first, as rows of the run's label (`#3 master auth` or
/// `#4 worker #12 Login`), its directory and its state: for `agent-run-open` (M55).
pub fn agent_runs(engine: &board_sync::Engine) -> Vec<[String; 3]> {
    let (Ok(runs), Ok(cards)) = (
        engine.call("board.runs", serde_json::json!({})),
        engine.call("board.cards", serde_json::json!({})),
    ) else {
        return Vec::new();
    };
    let cards = cards["cards"].as_array().cloned().unwrap_or_default();
    let mut rows: Vec<(bool, [String; 3])> = runs["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|run| {
            let card = cards.iter().find(|card| card["id"] == run["node"]);
            let goal = card
                .and_then(|card| card["deliverable"].as_str())
                .unwrap_or("");
            let what = match (run["role"].as_str(), card) {
                (Some("master"), _) => format!("master {goal}"),
                (role, Some(card)) => format!(
                    "{} #{} {}",
                    role.unwrap_or("agent"),
                    card["id"],
                    card["title"].as_str().unwrap_or("")
                ),
                (role, None) => role.unwrap_or("agent").to_owned(),
            };
            let state = run["state"].as_str().unwrap_or("").to_owned();
            let live = matches!(state.as_str(), "starting" | "running");
            let label = format!("#{} {what}", run["id"]);
            (
                live,
                [label, run["dir"].as_str().unwrap_or("").to_owned(), state],
            )
        })
        .collect();
    rows.sort_by_key(|(live, _)| !*live);
    rows.into_iter().map(|(_, row)| row).collect()
}

pub fn held_cards(engine: &board_sync::Engine) -> Vec<[String; 3]> {
    let (Ok(cards), Ok(sessions)) = (
        engine.call("board.cards", serde_json::json!({})),
        engine.call("board.sessions", serde_json::json!({})),
    ) else {
        return Vec::new();
    };
    let sessions = sessions["sessions"].as_array().cloned().unwrap_or_default();
    cards["cards"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|card| {
            let holder = &card["claim"]["session"];
            let session = sessions.iter().find(|one| &one["id"] == holder)?;
            let label = format!("#{} {}", card["id"], card["title"].as_str().unwrap_or(""));
            Some([
                session["cwd"].as_str().unwrap_or("").to_owned(),
                session["tab"].as_str().unwrap_or("").to_owned(),
                label,
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_projects_are_added_latest_first_found_by_path_and_removed() {
        let top = std::env::temp_dir().join(format!("vyne-board-projects-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("a/inner")).unwrap();
        // The roots are kept as the system spells them (`/var` is `/private/var`).
        let top = fs::canonicalize(&top).unwrap();
        let (a, b) = (top.join("a"), top.join("a/inner"));
        let known = KnownProjects::new(&top.join("state"));
        assert!(known.projects().is_empty());

        let first = known.add_project(&a).unwrap();
        let second = known.add_project(&b).unwrap();
        known.add_project(&a).unwrap();
        let ids: Vec<_> = known.projects().into_iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [first.id.clone(), second.id.clone()],
            "latest first, no twice"
        );

        // The deepest root holds a path.
        let file = b.join("src/x.rs");
        assert_eq!(known.project_for_path(&file).unwrap().id, second.id);
        assert_eq!(known.project_for_path(&a.join("y")).unwrap().id, first.id);
        assert_eq!(known.project_for_path(&top.join("elsewhere")), None);
        assert!(known.add_project(&top.join("missing")).is_err());

        known.remove_project(&second.id).unwrap();
        assert_eq!(known.projects().len(), 1);
        assert!(known.remove_project(&second.id).is_err());
        fs::remove_dir_all(top).unwrap();
    }
}
