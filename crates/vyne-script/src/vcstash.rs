//! Stashes of a Git repository (M9, G8b): the list, a preview of one with its diff laid
//! out as the stash buffer draws it, and the check of the name of one. What is done to a
//! stash (stash, apply, pop, drop, branch) is a command of `vcremote.rs`, run by the
//! process runner. A stash is only ever named `stash@{N}` with N one of the list's
//! positions; nothing the user typed reaches Git as a ref. See `docs/site/vc.md`.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vcs::{full, text_of};

/// The most lines of a stash's diff the preview holds.
const PREVIEW_LINES: usize = 400;

/// The stashes, newest first, each as its position, its name (`stash@{0}`), the message
/// Git gave it, when it was made (seconds), how long ago, and the branch it was made on
/// ("" if the message does not say).
fn stashes(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let said = repository::query(
        root,
        &["stash", "list", "-z", "--no-color", "--format=%ct%x1f%gs"],
    )?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let text = String::from_utf8_lossy(&said);
    Ok(text
        .split('\0')
        .filter(|record| !record.trim().is_empty())
        .enumerate()
        .map(|(n, record)| {
            let (time, message) = record
                .trim_start_matches('\n')
                .split_once('\u{1f}')
                .unwrap_or(("0", record));
            let time: i64 = time.parse().unwrap_or(0);
            vec![
                n.to_string(),
                format!("stash@{{{n}}}"),
                message.to_owned(),
                time.to_string(),
                said_ago(now, time),
                branch_of(message),
            ]
        })
        .collect())
}

/// How long ago a stash was made, in the words the stashes screen has: "2 min ago",
/// "3 h ago", "yesterday", "5 days ago", and past two weeks the date, as blame says it.
fn said_ago(now: i64, then: i64) -> String {
    let (seconds, days) = (now - then, now.div_euclid(86_400) - then.div_euclid(86_400));
    match days {
        0 if seconds < 3600 => crate::vcblame::age(now, then),
        0 => format!("{} h ago", seconds / 3600),
        1 => "yesterday".to_owned(),
        2..=13 => format!("{days} days ago"),
        _ => crate::vcblame::age(now, then),
    }
}

/// The branch a stash message names: `WIP on main: ...` and `On main: ...`.
fn branch_of(message: &str) -> String {
    let rest = message
        .strip_prefix("WIP on ")
        .or_else(|| message.strip_prefix("On "));
    rest.and_then(|rest| rest.split_once(':'))
        .map(|(branch, _)| branch.to_owned())
        .unwrap_or_default()
}

/// A stash's name as Git is to be given it: exactly `stash@{N}` and N a position the
/// list has now. Anything else, an option or a ref that is not a stash, is refused.
pub(crate) fn stash_ref(root: &Path, name: &str) -> Result<String, String> {
    let bad = || format!("{name:?} is not a stash of this repository");
    let digits = name
        .strip_prefix("stash@{")
        .and_then(|rest| rest.strip_suffix('}'))
        .ok_or_else(bad)?;
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(bad());
    }
    let n: usize = digits.parse().map_err(|_| bad())?;
    if n < stashes(root)?.len() {
        Ok(format!("stash@{{{n}}}"))
    } else {
        Err(bad())
    }
}

/// What a stash's diff comes to, laid out for the stash buffer: a line for each file
/// (`▾ path`, with what was done to it if it was added, deleted or is binary), then its
/// hunks as Git wrote them. Returns the number of files, the lines added and removed, and
/// the text, which stops after `PREVIEW_LINES` lines.
fn lay_out(diff: &str) -> (usize, usize, usize, String) {
    let mut files = 0;
    let (mut plus, mut minus) = (0, 0);
    let mut lines: Vec<String> = Vec::new();
    // The line of the file being read, to say what happened to it once its headers end.
    let mut heading = 0;
    let mut in_hunk = false;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            files += 1;
            in_hunk = false;
            let path = rest.rsplit_once(" b/").map_or(rest, |(_, path)| path);
            heading = lines.len();
            lines.push(format!("▾ {path}"));
        } else if !in_hunk && heading < lines.len() {
            if line.starts_with("new file mode") {
                lines[heading].push_str("  (new file)");
            } else if line.starts_with("deleted file mode") {
                lines[heading].push_str("  (deleted)");
            } else if line.starts_with("Binary files") || line.starts_with("GIT binary patch") {
                lines[heading].push_str("  (binary)");
            } else if let Some(from) = line.strip_prefix("rename from ") {
                lines[heading].push_str(&format!("  (renamed from {from})"));
            } else if line.starts_with("@@") {
                in_hunk = true;
                lines.push(line.to_owned());
            }
        } else if in_hunk {
            match line.as_bytes().first() {
                Some(b'+') => plus += 1,
                Some(b'-') => minus += 1,
                _ => {}
            }
            lines.push(line.to_owned());
        }
    }
    let more = lines.len().saturating_sub(PREVIEW_LINES);
    lines.truncate(PREVIEW_LINES);
    if more > 0 {
        lines.push(format!("… {more} more lines"));
    }
    (files, plus, minus, lines.join("\n"))
}

/// A preview of the stash `name`: its name, its branch, the files, lines added and lines
/// removed (as numbers), the count of untracked files it holds, "1" if it kept what was
/// staged apart from the rest, and the diff laid out (see `lay_out`).
fn preview(root: &Path, name: &str) -> Result<Vec<String>, String> {
    let stash = stash_ref(root, name)?;
    let listed = stashes(root)?;
    let branch = listed
        .iter()
        .find(|row| row[1] == stash)
        .map(|row| row[5].clone())
        .unwrap_or_default();
    let hash = text_of(repository::query(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{stash}^{{commit}}"),
        ],
    )?);
    let parent = format!("{hash}^1");
    let diff = repository::query(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--end-of-options",
            &parent,
            &hash,
        ],
    )?;
    let (files, plus, minus, body) = lay_out(&String::from_utf8_lossy(&diff));
    // A third parent holds the untracked files, which the tracked diff leaves out.
    let third = format!("{hash}^3");
    let untracked = repository::query(root, &["ls-tree", "-r", "--name-only", &third])
        .map(|said| String::from_utf8_lossy(&said).lines().count())
        .unwrap_or(0);
    let second = format!("{hash}^2");
    let staged = repository::query(root, &["diff", "--name-only", &parent, &second])
        .map(|said| !said.is_empty())
        .unwrap_or(false);
    Ok(vec![
        stash,
        branch,
        files.to_string(),
        plus.to_string(),
        minus.to_string(),
        untracked.to_string(),
        if staged { "1" } else { "" }.to_owned(),
        body,
    ])
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-git-stashes", |root: String| stashes(full(&root)?));
    engine.register_fn("vc-git-stash-preview", |root: String, name: String| {
        preview(full(&root)?, &name)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_of_a_message_is_read() {
        assert_eq!(branch_of("WIP on main: abc1234 subject"), "main");
        assert_eq!(branch_of("On feature/x: a note"), "feature/x");
        assert_eq!(branch_of("a message of its own"), "");
    }

    #[test]
    fn a_diff_is_laid_out_by_file() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n same\n\
diff --git a/b.txt b/b.txt\nnew file mode 100644\nindex 0..3\n--- /dev/null\n+++ b/b.txt\n@@ -0,0 +1 @@\n+hi\n";
        let (files, plus, minus, text) = lay_out(diff);
        assert_eq!((files, plus, minus), (2, 2, 1));
        assert_eq!(
            text,
            "▾ src/a.rs\n@@ -1,2 +1,2 @@\n-old\n+new\n same\n▾ b.txt  (new file)\n@@ -0,0 +1 @@\n+hi"
        );
    }

    #[test]
    fn only_a_stash_of_the_list_is_named() {
        let root = Path::new("/nonexistent/repo");
        // Refused before Git is asked anything.
        for name in [
            "",
            "stash@{}",
            "stash@{-1}",
            "stash@{0} --x",
            "refs/stash",
            "--help",
            "stash@{1e3}",
            "HEAD",
            "stash@{0}\n",
        ] {
            assert!(stash_ref(root, name).is_err(), "{name:?}");
        }
    }
}
