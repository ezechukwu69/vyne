//! A deliverable's worktree, as pure data and rules: where it is, what its branch is called,
//! what its changes look like, and which paths an agent may name (docs/board/CLAUDE.md:
//! "Agents write only inside their deliverable's worktree"). No IO: `board-git` does it.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Stage, Status};

/// A slug is a directory and a branch name, so it is kept to `a-z`, `0-9` and `-`.
pub fn valid_slug(slug: &str) -> bool {
    (1..=64).contains(&slug.len())
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `<project>/.vyne/worktrees/<slug>`.
pub fn worktree_dir(project: &Path, slug: &str) -> PathBuf {
    project.join(".vyne").join("worktrees").join(slug)
}

/// `deliv/<slug>`.
pub fn branch_of(slug: &str) -> String {
    format!("deliv/{slug}")
}

/// A path an agent names, as a path relative to the worktree, if it lies inside it: a
/// relative path without `..`, or an absolute one under the worktree. Nothing is read from
/// disk, so a link inside the worktree is not followed.
pub fn inside(worktree: &Path, name: &str) -> Option<String> {
    let path = Path::new(name);
    let relative = if path.is_absolute() {
        path.strip_prefix(worktree).ok()?
    } else {
        path
    };
    let mut kept = Vec::new();
    for part in relative.components() {
        match part {
            Component::Normal(part) => kept.push(part.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!kept.is_empty()).then(|| kept.join("/"))
}

/// What happens to the work after a card ends: the stage of the card the engine makes.
/// A completed Build is tested; a failed Test goes back to Build. Plan cards make theirs
/// through `submit_plan` (M42), and a Test that completed ends the deliverable.
pub fn follow_up(stage: Stage, status: Status) -> Option<Stage> {
    match (stage, status) {
        (Stage::Build, Status::Completed) => Some(Stage::Test),
        (Stage::Test, Status::Failed) => Some(Stage::Build),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub sha: String,
    pub subject: String,
}

/// What a deliverable's branch holds beyond the default branch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub branch: String,
    pub base: String,
    pub path: String,
    /// Commits ahead of the base, latest first.
    pub commits: Vec<Commit>,
    /// Every file that differs from the base, including new ones not yet added.
    pub files: Vec<String>,
    /// The unified diff of the tracked files, cut at `DIFF_MAX` bytes.
    pub diff: String,
    pub truncated: bool,
}

pub const DIFF_MAX: usize = 64 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_directory_and_branch_safe() {
        for (slug, ok) in [
            ("login", true),
            ("a-b-2", true),
            ("", false),
            ("-a", false),
            ("a-", false),
            ("A", false),
            ("a/b", false),
            ("a..b", false),
            ("a b", false),
        ] {
            assert_eq!(valid_slug(slug), ok, "{slug:?}");
        }
    }

    #[test]
    fn only_paths_inside_the_worktree_are_named() {
        let wt = Path::new("/p/.vyne/worktrees/x");
        for (name, expected) in [
            ("src/a.rs", Some("src/a.rs")),
            ("./src/a.rs", Some("src/a.rs")),
            ("/p/.vyne/worktrees/x/src/a.rs", Some("src/a.rs")),
            ("/p/src/a.rs", None),
            ("/p/.vyne/worktrees/xy/a.rs", None),
            ("../a.rs", None),
            ("src/../../a.rs", None),
            ("/p/.vyne/worktrees/x/../y/a.rs", None),
            ("/p/.vyne/worktrees/x", None),
            ("", None),
        ] {
            assert_eq!(inside(wt, name).as_deref(), expected, "{name:?}");
        }
    }

    #[test]
    fn follow_ups_by_stage_and_outcome() {
        use Stage::*;
        use Status::*;
        for stage in [Plan, Build, Test] {
            for status in Status::ALL {
                let expected = match (stage, status) {
                    (Build, Completed) => Some(Test),
                    (Test, Failed) => Some(Build),
                    _ => None,
                };
                assert_eq!(follow_up(stage, status), expected, "{stage:?} {status:?}");
            }
        }
    }
}
