//! Write-back, which is opt-in: ticks the checkbox of a planning-doc item whose card
//! completed. It never touches the working copy or the default branch: the change is a
//! commit on a new branch, in a new worktree, which the user merges or drops. Local
//! projects only.

use std::path::PathBuf;

use crate::candidate::{ImportCandidate, Source, normalize};
use crate::{Error, Repo, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteBack {
    pub branch: String,
    pub worktree: String,
    pub commit: String,
    pub ticked: usize,
}

/// Ticks the planning-doc items among `completed` in a new worktree and commits them.
/// `tag` makes the branch name unique. `None` when no item could be found to tick.
pub fn write_back(
    repo: &Repo,
    completed: &[ImportCandidate],
    tag: &str,
) -> Result<Option<WriteBack>> {
    if !repo.is_local() {
        return Err(Error::Refused(
            "write-back works on local projects only".to_owned(),
        ));
    }
    let wanted: Vec<(&str, &ImportCandidate)> = completed
        .iter()
        .flat_map(|c| {
            c.provenance
                .iter()
                .filter(|p| p.source == Some(Source::PlanningDoc))
                .filter_map(move |p| p.file.as_deref().map(|file| (file, c)))
        })
        .collect();
    if wanted.is_empty() {
        return Ok(None);
    }
    let branch = format!("board/import-{tag}");
    let tree: PathBuf = std::env::temp_dir().join(format!("vyne-import-{tag}"));
    let tree_text = tree.to_string_lossy().into_owned();
    repo.git(&format!(
        "worktree add -b {} {}",
        board_exec::quote(&branch),
        board_exec::quote(&tree_text)
    ))?;
    let mut ticked = 0;
    for (file, candidate) in wanted {
        let path = tree.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let (new, done) = tick(&text, candidate);
        if done {
            std::fs::write(&path, new)?;
            ticked += 1;
        }
    }
    let inside = Repo::local(&tree);
    if ticked == 0 {
        repo.git(&format!(
            "worktree remove --force {}",
            board_exec::quote(&tree_text)
        ))?;
        repo.git(&format!("branch -D {}", board_exec::quote(&branch)))?;
        return Ok(None);
    }
    inside.git("add -A")?;
    // Hooks of the settings are turned off one by one, and the commit is not signed: it
    // is not the user's own, and a signing program may be the repository's.
    let listing = inside.git(&board_core::git::SETTINGS.join(" "))?;
    let off: String = board_core::git::set_hooks(listing.as_bytes())
        .iter()
        .map(|hook| {
            format!(
                "-c {} ",
                board_exec::quote(&format!("hook.{hook}.enabled=false"))
            )
        })
        .collect();
    inside.git(&format!(
        "{off}-c commit.gpgsign=false -c user.name=Vyne -c user.email=board@vyne.invalid commit -q -m 'docs: tick the roadmap items the board completed'"
    ))?;
    let commit = inside.git("rev-parse --short HEAD")?.trim().to_owned();
    Ok(Some(WriteBack {
        branch,
        worktree: tree_text,
        commit,
        ticked,
    }))
}

/// `text` with the first open checkbox that says what `candidate` says ticked.
fn tick(text: &str, candidate: &ImportCandidate) -> (String, bool) {
    let full = normalize(&candidate.detail);
    let mut done = false;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let trimmed = line.trim_start();
            let open = ["- [ ]", "* [ ]", "+ [ ]"]
                .iter()
                .find(|m| trimmed.starts_with(**m));
            if let Some(mark) = open.filter(|_| !done) {
                let words = normalize(&trimmed[mark.len()..]);
                if !words.is_empty() && full.starts_with(&words) {
                    done = true;
                    return line.replacen("[ ]", "[x]", 1);
                }
            }
            line.to_owned()
        })
        .collect();
    (lines.join("\n"), done)
}
