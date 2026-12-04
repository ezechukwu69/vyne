//! Bisect (M9, G12): what a bisect that is going on in a Git repository has settled and
//! what is left, read from the refs Git keeps (`refs/bisect`) and from `git rev-list
//! --bisect-vars`, on a task. Starting, marking, running and resetting are Git's own, run
//! as a process by `vc-git-command` ("bisect-start", "bisect-good", "bisect-bad",
//! "bisect-skip", "bisect-run" and "bisect-reset"). See `docs/site/vc.md`.

use std::path::Path;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vcs::{full, text_of};

/// The most commits of the range that are listed.
const LISTED: usize = 400;

/// What Git keeps of a bisect.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Refs {
    pub(crate) active: bool,
    /// What a commit with the fault is called, and one without it: "bad" and "good" unless
    /// the bisect was started with other terms.
    pub(crate) bad_term: String,
    pub(crate) good_term: String,
    /// The branch the bisect was started on, or the commit if it was detached.
    pub(crate) start: String,
    pub(crate) bad: Option<String>,
    pub(crate) good: Vec<String>,
    pub(crate) skip: Vec<String>,
}

/// What `git rev-list --bisect-vars` says of a range.
#[derive(Debug, Default, PartialEq, Eq)]
struct Vars {
    all: usize,
    steps: usize,
}

fn parse_vars(text: &str) -> Vars {
    let mut vars = Vars::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let number = value.trim().trim_matches('\'').parse().unwrap_or(0);
        match key.trim() {
            "bisect_all" => vars.all = number,
            "bisect_steps" => vars.steps = number,
            _ => {}
        }
    }
    vars
}

/// What a list of `refs/bisect` (`hash refname` on each line) and the terms stand for.
fn parse_refs(
    listed: &str,
    bad_term: &str,
    good_term: &str,
) -> (Option<String>, Vec<String>, Vec<String>) {
    let (mut bad, mut good, mut skip) = (None, Vec::new(), Vec::new());
    let good_prefix = format!("{good_term}-");
    for line in listed.lines() {
        let Some((hash, name)) = line.split_once(' ') else {
            continue;
        };
        let Some(name) = name.strip_prefix("refs/bisect/") else {
            continue;
        };
        if name == bad_term {
            bad = Some(hash.to_owned());
        } else if name.starts_with(&good_prefix) {
            good.push(hash.to_owned());
        } else if name.starts_with("skip-") {
            skip.push(hash.to_owned());
        }
    }
    (bad, good, skip)
}

/// What Git keeps of a bisect in the repository.
pub(crate) fn refs(root: &Path) -> Result<Refs, String> {
    let said = repository::query(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "BISECT_START",
            "--git-path",
            "BISECT_TERMS",
        ],
    )?;
    let said = String::from_utf8_lossy(&said).into_owned();
    let mut paths = said.lines().map(Path::new);
    let (Some(start), Some(terms)) = (paths.next(), paths.next()) else {
        return Err("Git did not say where its state is".to_owned());
    };
    if !start.exists() {
        return Ok(Refs::default());
    }
    let text = std::fs::read_to_string(terms).unwrap_or_default();
    let mut words = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let bad_term = words.next().unwrap_or("bad").to_owned();
    let good_term = words.next().unwrap_or("good").to_owned();
    let listed = repository::query(
        root,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/bisect",
        ],
    )?;
    let (bad, good, skip) = parse_refs(&String::from_utf8_lossy(&listed), &bad_term, &good_term);
    Ok(Refs {
        active: true,
        bad_term,
        good_term,
        start: std::fs::read_to_string(start)
            .unwrap_or_default()
            .trim()
            .to_owned(),
        bad,
        good,
        skip,
    })
}

fn short(hash: &str) -> String {
    hash.chars().take(7).collect()
}

/// The commits of the range, newest first, with their subjects.
fn listed(root: &Path, bad: &str, good: &[String]) -> Result<Vec<(String, String)>, String> {
    let limit = format!("-n{}", LISTED + 1);
    let mut arguments = vec![
        "log",
        "--no-show-signature",
        "--topo-order",
        "--format=%H%x1f%s",
        &limit,
        bad,
        "--not",
    ];
    arguments.extend(good.iter().map(String::as_str));
    let said = repository::query(root, &arguments)?;
    Ok(subjects(&String::from_utf8_lossy(&said)))
}

fn subjects(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.split_once('\u{1f}'))
        .map(|(hash, subject)| (hash.to_owned(), subject.to_owned()))
        .collect()
}

/// The state of a bisect as rows. The first has: "none" (no bisect is going on),
/// "waiting" (it has no bad or no good commit yet) "testing" (a commit is to be tried),
/// "done" (the first bad commit is found) or "skipped" (only skipped commits are left);
/// the terms of a bad and a good commit; where it was started; about how many steps are
/// left; how many commits are in the range; the bad commit ("" if none); which of "bad",
/// "good" or "both" is still to be marked; and the commit checked out. Each row after it
/// is a commit: "bad", "skip", "testing", "good" or "" for the others, its full hash and its
/// subject; the last may be "more", the count left out and a word about it.
pub(crate) fn state(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let now = refs(root)?;
    if !now.active {
        return Ok(vec![vec!["none".to_owned()]]);
    }
    let head = repository::query(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .map(text_of)
        .unwrap_or_default();
    let need = match (&now.bad, now.good.is_empty()) {
        (None, true) => "both",
        (None, false) => "bad",
        (Some(_), true) => "good",
        _ => "",
    };
    let head_row = |status: &str, steps: usize, all: usize| {
        vec![
            status.to_owned(),
            now.bad_term.clone(),
            now.good_term.clone(),
            now.start.clone(),
            steps.to_string(),
            all.to_string(),
            now.bad.clone().unwrap_or_default(),
            need.to_owned(),
            head.clone(),
        ]
    };
    let mut rows = Vec::new();
    let Some(bad) = now.bad.as_deref().filter(|_| !now.good.is_empty()) else {
        rows.push(head_row("waiting", 0, 0));
        let mut shown: Vec<(String, &str)> = Vec::new();
        if let Some(bad) = &now.bad {
            shown.push((bad.clone(), "bad"));
        }
        shown.extend(now.good.iter().map(|hash| (hash.clone(), "good")));
        for (hash, kind) in shown {
            rows.push(vec![kind.to_owned(), hash.clone(), subject_of(root, &hash)]);
        }
        return Ok(rows);
    };
    let said = repository::query(root, &{
        let mut arguments = vec!["rev-list", "--bisect-vars", bad, "--not"];
        arguments.extend(now.good.iter().map(String::as_str));
        arguments
    })?;
    let vars = parse_vars(&String::from_utf8_lossy(&said));
    let commits = listed(root, bad, &now.good)?;
    let hidden = commits.len().saturating_sub(LISTED);
    let untested = commits
        .iter()
        .filter(|(hash, _)| hash != bad && !now.skip.contains(hash))
        .count();
    let status = if vars.all <= 1 {
        "done"
    } else if untested == 0 {
        "skipped"
    } else {
        "testing"
    };
    rows.push(head_row(status, vars.steps, vars.all));
    for (hash, subject) in commits.into_iter().take(LISTED) {
        let kind = if hash == bad {
            "bad"
        } else if now.skip.contains(&hash) {
            "skip"
        } else if hash == head {
            "testing"
        } else {
            ""
        };
        rows.push(vec![kind.to_owned(), hash, subject]);
    }
    if hidden > 0 {
        rows.push(vec![
            "more".to_owned(),
            hidden.to_string(),
            format!("{hidden} more commits in the range"),
        ]);
    }
    for hash in &now.good {
        rows.push(vec![
            "good".to_owned(),
            hash.clone(),
            subject_of(root, hash),
        ]);
    }
    Ok(rows)
}

fn subject_of(root: &Path, hash: &str) -> String {
    repository::query(
        root,
        &[
            "log",
            "--no-walk",
            "--no-show-signature",
            "--format=%s",
            hash,
        ],
    )
    .map(text_of)
    .unwrap_or_default()
}

/// What the status buffer says of a bisect going on: how many commits are left, about how
/// many steps, the branch it started on and the first bad commit if it is found.
pub(crate) fn summary(root: &Path) -> Result<Vec<String>, String> {
    let rows = state(root)?;
    let first = &rows[0];
    if first[0] == "none" {
        return Err("no bisect is going on".to_owned());
    }
    let found = if first[0] == "done" {
        short(&first[6])
    } else {
        String::new()
    };
    Ok(vec![
        first[5].clone(),
        first[4].clone(),
        first[3].clone(),
        found,
    ])
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-git-bisect", |root: String| state(full(&root)?));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vars_of_a_range_are_read() {
        let text = "bisect_rev='abc'\nbisect_nr=5\nbisect_good=0\nbisect_bad=1\nbisect_all=12\nbisect_steps=3\n";
        assert_eq!(parse_vars(text), Vars { all: 12, steps: 3 });
        assert_eq!(parse_vars(""), Vars::default());
    }

    #[test]
    fn marks_are_told_by_their_terms() {
        let listed = "aaa refs/bisect/bad\nbbb refs/bisect/good-bbb\nccc refs/bisect/skip-ccc\nddd refs/bisect/good-ddd\neee refs/heads/main\n";
        let (bad, good, skip) = parse_refs(listed, "bad", "good");
        assert_eq!(
            (bad.as_deref(), good, skip),
            (
                Some("aaa"),
                vec!["bbb".to_owned(), "ddd".to_owned()],
                vec!["ccc".to_owned()]
            )
        );
        // Other terms: the new commit is the bad one.
        let listed = "aaa refs/bisect/new\nbbb refs/bisect/old-bbb\n";
        let (bad, good, _) = parse_refs(listed, "new", "old");
        assert_eq!(
            (bad.as_deref(), good),
            (Some("aaa"), vec!["bbb".to_owned()])
        );
    }

    #[test]
    fn the_commits_of_a_range_have_their_subjects() {
        assert_eq!(
            subjects("a1\u{1f}fix: x\nb2\u{1f}\n"),
            [
                ("a1".to_owned(), "fix: x".to_owned()),
                ("b2".to_owned(), String::new())
            ]
        );
    }

    fn git(root: &Path, arguments: &[&str]) -> String {
        let done = std::process::Command::new("git")
            .args(["-C"])
            .arg(root)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    #[test]
    fn a_bisect_shows_its_range_marks_and_the_first_bad_commit() {
        let root = std::env::temp_dir().join(format!("vyne-bisect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        for n in 1..=9 {
            std::fs::write(root.join("f"), format!("{n}\n")).unwrap();
            git(&root, &["add", "f"]);
            git(&root, &["commit", "-q", "-m", &format!("commit {n}")]);
        }
        let hashes: Vec<String> = (1..=9)
            .map(|n| git(&root, &["rev-parse", &format!("HEAD~{}", 9 - n)]))
            .collect();
        let hash = |n: usize| hashes[n - 1].clone();
        assert_eq!(state(&root).unwrap(), [["none"]]);
        assert!(summary(&root).is_err());
        git(&root, &["bisect", "start"]);
        git(&root, &["bisect", "bad", &hash(9)]);
        let rows = state(&root).unwrap();
        assert_eq!(
            (rows[0][0].as_str(), rows[0][7].as_str(), rows.len()),
            ("waiting", "good", 2)
        );
        git(&root, &["bisect", "good", &hash(1)]);
        let rows = state(&root).unwrap();
        // The range is commits 2 to 9: eight, with the bad one among them.
        assert_eq!(
            (
                rows[0][0].as_str(),
                rows[0][5].as_str(),
                rows[0][3].as_str()
            ),
            ("testing", "8", "main")
        );
        let kinds: Vec<&str> = rows[1..].iter().map(|row| row[0].as_str()).collect();
        assert_eq!(kinds.first(), Some(&"bad"));
        assert_eq!(kinds.last(), Some(&"good"));
        assert_eq!(kinds.iter().filter(|kind| **kind == "testing").count(), 1);
        assert_eq!(rows.len(), 1 + 8 + 1);
        assert_eq!(rows[1][2], "commit 9");
        // Skipping the checked out commit tags it.
        git(&root, &["bisect", "skip"]);
        let rows = state(&root).unwrap();
        assert_eq!(rows[1..].iter().filter(|row| row[0] == "skip").count(), 1);
        // Commit 5 is the first bad one: every commit from it on is bad.
        git(&root, &["bisect", "reset"]);
        git(&root, &["bisect", "start", &hash(9), &hash(1)]);
        loop {
            let rows = state(&root).unwrap();
            if rows[0][0] == "done" {
                assert_eq!(rows[0][6], hash(5));
                break;
            }
            let at: usize = git(&root, &["show", "-s", "--format=%s", "HEAD"])
                .trim_start_matches("commit ")
                .parse()
                .unwrap();
            git(&root, &["bisect", if at >= 5 { "bad" } else { "good" }]);
        }
        let found = summary(&root).unwrap();
        assert_eq!((found[0].as_str(), found[3].as_str()), ("1", &hash(5)[..7]));
        git(&root, &["bisect", "reset"]);
        assert_eq!(state(&root).unwrap(), [["none"]]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
