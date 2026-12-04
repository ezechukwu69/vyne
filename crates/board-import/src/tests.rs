//! Each scanner, duplicates across sources, and the re-scan, over the fixture in
//! `tests/fixtures/import/project`. The Git parts are built here with `git init`: a
//! nested `.git` cannot be committed.

use std::path::Path;
use std::process::Command;

use board_core::{KnowledgeKind, Stage};

use super::*;

pub(crate) fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@t.test"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The fixture, with an ignored file and a history: one feature, a fix, a decision, a
/// merged branch; and an unmerged branch with a worktree.
pub(crate) fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/import/project");
    copy(&fixture, root);
    std::fs::create_dir_all(root.join("ignored")).unwrap();
    std::fs::write(
        root.join("ignored/hidden.rs"),
        "// TODO: ignored, never found\n",
    )
    .unwrap();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "-A"]);
    git(
        root,
        &[
            "commit",
            "-q",
            "-m",
            "feat: add the parser",
            "-m",
            "It reads the old format.",
        ],
    );
    std::fs::write(root.join("a.txt"), "a").unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "fix: a typo"]);
    git(
        root,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "refactor: switch to ropey instead of strings",
        ],
    );
    git(root, &["checkout", "-q", "-b", "done"]);
    git(
        root,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "feat(cli): add an export flag",
        ],
    );
    git(root, &["checkout", "-q", "main"]);
    git(
        root,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Merge branch 'done'",
            "done",
        ],
    );
    git(root, &["branch", "-d", "done"]);
    git(root, &["checkout", "-q", "-b", "feature/search"]);
    git(
        root,
        &["commit", "-q", "--allow-empty", "-m", "wip: search"],
    );
    git(
        root,
        &["commit", "-q", "--allow-empty", "-m", "wip: search ranking"],
    );
    git(root, &["checkout", "-q", "main"]);
    dir
}

fn run(repo: &Repo, only: Source) -> Vec<ImportCandidate> {
    let options = Options {
        sources: vec![only],
        ..Options::default()
    };
    scan(repo, &options, &mut |_| {}).unwrap()
}

fn titles(found: &[ImportCandidate]) -> Vec<&str> {
    found.iter().map(|c| c.title.as_str()).collect()
}

#[test]
fn planning_docs_give_open_items_and_done_items_with_their_headings() {
    let dir = project();
    let found = run(&Repo::local(dir.path()), Source::PlanningDoc);
    let titles = titles(&found);
    for want in [
        "Add the export command to the CLI",
        "Ship the parser with error recovery",
        "Support remote workspaces over SSH",
        "Offer a plugin gallery",
        "Wire the sync daemon into the launcher",
        "Added a dark mode toggle",
    ] {
        assert!(titles.contains(&want), "{want} in {titles:?}");
    }
    // Not in a fence, not in a style section, not in a released changelog entry, not ignored.
    assert!(!titles.iter().any(|t| t.contains("code fence")));
    assert!(!titles.iter().any(|t| t.contains("not in a task section")));
    assert!(!titles.iter().any(|t| t.contains("release")));
    assert!(!titles.iter().any(|t| t.contains("ignored")));

    let done = found
        .iter()
        .find(|c| c.title.starts_with("Ship the parser"))
        .unwrap();
    assert_eq!(done.class, Class::Done);
    assert_eq!(
        done.target,
        Target::Knowledge {
            kind: KnowledgeKind::ImplementedFeature
        }
    );
    let open = found
        .iter()
        .find(|c| c.title == "Offer a plugin gallery")
        .unwrap();
    assert_eq!(open.class, Class::Todo);
    assert_eq!(open.target, Target::Card { stage: Stage::Plan });
    let from = &open.provenance[0];
    assert_eq!(
        (from.file.as_deref(), from.line),
        (Some("ROADMAP.md"), Some(14))
    );
    assert_eq!(from.headings, ["Roadmap", "Later"]);
}

#[test]
fn an_agents_plan_file_gives_its_steps() {
    let dir = project();
    let found = run(&Repo::local(dir.path()), Source::AgentPlan);
    assert_eq!(
        titles(&found),
        ["Split the parser module", "Add tests for the lexer"]
    );
    assert_eq!(
        found[0].provenance[0].file.as_deref(),
        Some(".claude/plans/refactor-plan.md")
    );
}

#[test]
fn code_markers_come_with_file_line_and_context_and_skip_strings_and_ignored_files() {
    let dir = project();
    let found = run(&Repo::local(dir.path()), Source::CodeMarker);
    let titles = titles(&found);
    assert_eq!(found.len(), 5, "{titles:?}");
    assert!(titles.contains(&"Support remote workspaces over SSH"));
    assert!(titles.contains(&"FIXME: this leaks a handle"));
    assert!(titles.contains(&"HACK: works around the old parser"));
    assert!(titles.contains(&"todo!() in b"));
    assert!(titles.contains(&"unimplemented!() in c"));

    let fixme = found.iter().find(|c| c.title.starts_with("FIXME")).unwrap();
    assert_eq!(
        fixme.target,
        Target::Knowledge {
            kind: KnowledgeKind::KnownIssue
        }
    );
    assert_eq!(fixme.provenance[0].line, Some(4));
    assert!(fixme.detail.contains("4| // FIXME: this leaks a handle"));
    assert!(fixme.detail.contains("5| pub fn b() {"));
    let todo = found
        .iter()
        .find(|c| c.title.starts_with("todo!()"))
        .unwrap();
    assert_eq!(todo.target, Target::Card { stage: Stage::Plan });
}

#[test]
fn skipped_tests_become_test_cards() {
    let dir = project();
    let found = run(&Repo::local(dir.path()), Source::SkippedTest);
    let mut titles = titles(&found);
    titles.sort_unstable();
    assert_eq!(
        titles,
        [
            "Un-skip test renders the chart",
            "Un-skip test slow_roundtrip",
            "Un-skip test test_login"
        ]
    );
    assert!(
        found
            .iter()
            .all(|c| c.target == Target::Card { stage: Stage::Test })
    );
}

#[test]
fn an_unmerged_branch_and_its_worktree_are_work_in_progress() {
    let dir = project();
    let trees = tempfile::tempdir().unwrap();
    let tree = trees.path().join("search-tree");
    git(
        dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            tree.to_str().unwrap(),
            "feature/search",
        ],
    );
    let found = run(&Repo::local(dir.path()), Source::Branch);
    assert_eq!(
        titles(&found),
        ["Finish feature/search"],
        "the merged branch is gone"
    );
    let branch = &found[0];
    assert_eq!(
        (branch.class, branch.target),
        (
            Class::InProgress,
            Target::Card {
                stage: Stage::Build
            }
        )
    );
    assert!(branch.detail.starts_with("2 commit(s) ahead of main"));
    assert!(branch.detail.contains("wip: search ranking"));
    let from = &branch.provenance[0];
    assert_eq!(from.branch.as_deref(), Some("feature/search"));
    assert!(from.worktree.as_deref().unwrap().ends_with("search-tree"));
}

#[test]
fn history_gives_features_decisions_and_merges_and_respects_its_depth() {
    let dir = project();
    let repo = Repo::local(dir.path());
    let found = run(&repo, Source::History);
    let mut by_title: Vec<(&str, KnowledgeKind)> = found
        .iter()
        .map(|c| match c.target {
            Target::Knowledge { kind } => (c.title.as_str(), kind),
            Target::Card { .. } => panic!("history makes knowledge"),
        })
        .collect();
    by_title.sort_unstable_by_key(|(title, _)| *title);
    assert_eq!(
        by_title,
        [
            ("Merged 'done'", KnowledgeKind::ImplementedFeature),
            ("add an export flag", KnowledgeKind::ImplementedFeature),
            ("add the parser", KnowledgeKind::ImplementedFeature),
            (
                "switch to ropey instead of strings",
                KnowledgeKind::Decision
            ),
        ]
    );
    let parser = found.iter().find(|c| c.title == "add the parser").unwrap();
    assert!(parser.detail.contains("It reads the old format."));
    assert!(parser.provenance[0].commit.is_some());

    let shallow = Options {
        sources: vec![Source::History],
        history_depth: 2,
        ..Options::default()
    };
    let found = scan(&repo, &shallow, &mut |_| {}).unwrap();
    assert!((1..=2).contains(&found.len()), "{:?}", titles(&found));
    let none = Options {
        sources: vec![Source::History],
        history_depth: 0,
        ..Options::default()
    };
    assert!(scan(&repo, &none, &mut |_| {}).unwrap().is_empty());
}

#[test]
fn a_todo_and_a_roadmap_line_that_say_the_same_are_one_candidate_with_both_sources() {
    let dir = project();
    let found = scan(&Repo::local(dir.path()), &Options::default(), &mut |_| {}).unwrap();
    let same: Vec<_> = found
        .iter()
        .filter(|c| c.title == "Support remote workspaces over SSH")
        .collect();
    assert_eq!(same.len(), 1);
    let files: Vec<_> = same[0]
        .provenance
        .iter()
        .filter_map(|p| p.file.as_deref())
        .collect();
    assert_eq!(files, ["ROADMAP.md", "src/lib.rs"]);
    // Every fingerprint is its own.
    let mut prints: Vec<_> = found.iter().map(|c| &c.fingerprint).collect();
    prints.sort();
    prints.dedup();
    assert_eq!(prints.len(), found.len());
}

#[test]
fn files_over_the_size_limit_are_not_read() {
    let dir = project();
    let big = format!("// TODO: found only in a big file\n{}", "x".repeat(2_000));
    std::fs::write(dir.path().join("big.rs"), big).unwrap();
    let repo = Repo::local(dir.path());
    let small = Options {
        sources: vec![Source::CodeMarker],
        max_file_bytes: 1_000,
        ..Options::default()
    };
    let titles: Vec<_> = scan(&repo, &small, &mut |_| {})
        .unwrap()
        .into_iter()
        .map(|c| c.title)
        .collect();
    assert!(!titles.iter().any(|t| t.contains("big file")));
    let found = run(&repo, Source::CodeMarker);
    assert!(found.iter().any(|c| c.title.contains("big file")));
}

#[test]
fn progress_names_each_scanner_then_finishes() {
    let dir = project();
    let mut seen = Vec::new();
    scan(&Repo::local(dir.path()), &Options::default(), &mut |p| {
        seen.push((p.scanner, p.finished, p.total))
    })
    .unwrap();
    assert_eq!(seen.first(), Some(&("planning docs", 0, 6)));
    assert_eq!(seen.last().map(|p| (p.0, p.1)), Some(("done", 6)));
}

fn known(found: &[ImportCandidate], state: State) -> Vec<Known> {
    found
        .iter()
        .map(|c| Known {
            fingerprint: c.fingerprint.clone(),
            content_hash: c.content_hash.clone(),
            state,
        })
        .collect()
}

#[test]
fn a_rescan_of_the_same_repository_proposes_nothing() {
    let dir = project();
    let repo = Repo::local(dir.path());
    let first = scan(&repo, &Options::default(), &mut |_| {}).unwrap();
    let nothing = Known {
        fingerprint: String::new(),
        content_hash: String::new(),
        state: State::Pending,
    };
    assert_eq!(diff(&[nothing], &first).new.len(), first.len());
    let again = scan(&repo, &Options::default(), &mut |_| {}).unwrap();
    assert_eq!(
        diff(&known(&first, State::Pending), &again),
        Diff::default()
    );
}

#[test]
fn a_rescan_finds_new_changed_and_vanished_items_and_a_rejected_one_stays_rejected_until_its_source_changes()
 {
    let dir = project();
    let repo = Repo::local(dir.path());
    let first = scan(&repo, &Options::default(), &mut |_| {}).unwrap();
    let mut stored = known(&first, State::Pending);
    let gallery = first
        .iter()
        .find(|c| c.title == "Offer a plugin gallery")
        .unwrap()
        .fingerprint
        .clone();
    let wire = first
        .iter()
        .find(|c| c.title.starts_with("Wire the sync"))
        .unwrap()
        .fingerprint
        .clone();
    for k in &mut stored {
        if k.fingerprint == gallery {
            k.state = State::Rejected;
        }
    }

    let roadmap = std::fs::read_to_string(dir.path().join("ROADMAP.md")).unwrap();
    let edited = roadmap
        .replace(
            "- [ ] Offer a plugin gallery",
            "- [x] Offer a plugin gallery",
        )
        .replace(
            "- [ ] Add the export command to the CLI",
            "- [ ] Add the export command to the CLI and the GUI",
        )
        + "- [ ] A brand new item for the roadmap\n";
    std::fs::write(dir.path().join("ROADMAP.md"), edited).unwrap();
    std::fs::write(dir.path().join("AGENTS.md"), "# Agents\n").unwrap();
    let second = scan(&repo, &Options::default(), &mut |_| {}).unwrap();
    let found = diff(&stored, &second);

    let title_of = |fingerprint: &String| -> String {
        second
            .iter()
            .find(|c| &c.fingerprint == fingerprint)
            .map_or_else(
                || {
                    first
                        .iter()
                        .find(|c| &c.fingerprint == fingerprint)
                        .unwrap()
                        .title
                        .clone()
                },
                |c| c.title.clone(),
            )
    };
    assert_eq!(
        found.new.iter().map(&title_of).collect::<Vec<_>>(),
        [
            "Add the export command to the CLI and the GUI",
            "A brand new item for the roadmap"
        ]
    );
    // The ticked item has the same fingerprint, and a new content hash: it is changed, and
    // being rejected it is proposed again.
    assert_eq!(found.changed, std::slice::from_ref(&gallery));
    assert_eq!(next_state(State::Rejected, true), State::Pending);
    assert_eq!(next_state(State::Rejected, false), State::Rejected);
    assert_eq!(next_state(State::Accepted, true), State::Accepted);
    assert!(found.vanished.contains(&wire));
    // Item reworded in place: the old wording vanished.
    assert!(
        found
            .vanished
            .iter()
            .any(|f| title_of(f) == "Add the export command to the CLI")
    );
    // What was reported gone once is not reported again.
    let mut after = known(&second, State::Pending);
    after.extend(
        stored
            .iter()
            .filter(|k| found.vanished.contains(&k.fingerprint))
            .map(|k| Known {
                state: State::Vanished,
                ..k.clone()
            }),
    );
    assert_eq!(diff(&after, &second), Diff::default());
}

#[test]
fn candidates_are_grouped_by_heading_and_by_module() {
    let dir = project();
    let found = scan(&Repo::local(dir.path()), &Options::default(), &mut |_| {}).unwrap();
    let groups = group(&found);
    let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
    for want in [
        "ROADMAP.md > Next",
        "ROADMAP.md > Later",
        "src",
        "py",
        "Branches",
        "History",
    ] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    let next = groups
        .iter()
        .find(|g| g.name == "ROADMAP.md > Next")
        .unwrap();
    assert_eq!(next.fingerprints.len(), 3);
}

#[test]
fn write_back_ticks_a_completed_item_in_a_new_worktree_and_leaves_the_branch_alone() {
    let dir = project();
    let repo = Repo::local(dir.path());
    let found = run(&repo, Source::PlanningDoc);
    let gallery: Vec<_> = found
        .into_iter()
        .filter(|c| c.title == "Offer a plugin gallery")
        .collect();
    let done = write_back(&repo, &gallery, "t1").unwrap().unwrap();
    assert_eq!(done.ticked, 1);
    let ticked = std::fs::read_to_string(Path::new(&done.worktree).join("ROADMAP.md")).unwrap();
    assert!(ticked.contains("- [x] Offer a plugin gallery"));
    let original = std::fs::read_to_string(dir.path().join("ROADMAP.md")).unwrap();
    assert!(original.contains("- [ ] Offer a plugin gallery"));
    assert_eq!(
        repo.git("rev-parse --abbrev-ref HEAD").unwrap().trim(),
        "main"
    );
    assert_eq!(
        repo.git(&format!("log -1 --format=%s {}", done.branch))
            .unwrap()
            .trim(),
        "docs: tick the roadmap items the board completed"
    );
    git(
        dir.path(),
        &["worktree", "remove", "--force", &done.worktree],
    );
}

#[test]
fn a_remote_project_is_scanned_through_the_executor() {
    use std::os::unix::fs::PermissionsExt;
    let dir = project();
    let bin = tempfile::tempdir().unwrap();
    let script = bin.path().join("fake-ssh");
    std::fs::write(&script, include_str!("../../board-exec/tests/fake-ssh")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // On Linux a child another test forks while the script is open for writing keeps it
    // open until that child runs its program, and running the script meanwhile fails
    // with "Text file busy"; board-exec's tests wait the same way.
    for _ in 0..100 {
        let tried = std::process::Command::new(&script)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match tried {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => break,
        }
    }
    let remote = board_core::Remote {
        name: "box".into(),
        host: "box.test".into(),
        port: None,
        user: None,
        auth: board_core::Auth::Default,
        jump: None,
    };
    let executor = board_exec::Executor::with_program(remote, script);
    let repo = Repo::new(executor, dir.path().to_str().unwrap());
    let remote_found = scan(&repo, &Options::default(), &mut |_| {}).unwrap();
    let local_found = scan(&Repo::local(dir.path()), &Options::default(), &mut |_| {}).unwrap();
    assert_eq!(remote_found, local_found);
    assert!(remote_found.len() > 15);
}
