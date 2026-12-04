//! Initial sync through the command bus: scan, review, accept, and the re-scan.

use std::path::Path;
use std::process::Command;

use super::*;

struct Rig {
    engine: Engine,
    dir: tempfile::TempDir,
    project: String,
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@t.test"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("ROADMAP.md"),
            "# Roadmap\n## Next\n- [ ] Add the export command\n- [ ] Support remote workspaces\n- [x] Ship the parser\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "// FIXME: this leaks a handle\n").unwrap();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "feat: add the parser"]);
        let project = root.to_string_lossy().into_owned();
        let engine = Engine::new(
            Store::in_memory().unwrap(),
            None,
            Arc::new(|| 5_000),
            Timing::default(),
        );
        Self {
            engine,
            dir,
            project,
        }
    }

    fn ok(&self, tool: &str, mut args: Value) -> Value {
        args["project"] = json!(self.project);
        self.engine
            .call(tool, args)
            .unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    fn err(&self, tool: &str, mut args: Value) -> String {
        args["project"] = json!(self.project);
        self.engine.call(tool, args).unwrap_err()
    }

    fn scan(&self) -> Value {
        self.ok("board.import_scan", json!({}));
        self.engine.wait_for_imports();
        self.ok("board.import_status", json!({}))
    }

    fn candidates(&self, state: &str) -> Vec<Value> {
        let all = self.ok("board.import_candidates", json!({ "state": state }));
        all["candidates"].as_array().unwrap().clone()
    }

    fn find(&self, state: &str, title: &str) -> String {
        let found = self.candidates(state);
        let one = found
            .iter()
            .find(|c| c["candidate"]["title"].as_str().unwrap().starts_with(title));
        one.unwrap_or_else(|| panic!("{title} in {found:?}"))["fingerprint"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

#[test]
fn a_scan_runs_in_the_background_and_proposes_without_touching_the_board() {
    let rig = Rig::new();
    assert_eq!(rig.ok("board.import_status", json!({}))["state"], "idle");
    let status = rig.scan();
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["new"], 5);
    assert_eq!(rig.candidates("pending").len(), 5);
    assert!(
        rig.ok("board.cards", json!({}))["cards"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        rig.err("board.import_accept", json!({ "fingerprints": ["nope"] }))
            .contains("no candidate")
    );
}

#[test]
fn accepting_makes_cards_and_knowledge_and_a_rescan_proposes_nothing_twice() {
    let rig = Rig::new();
    rig.scan();
    let export = rig.find("pending", "Add the export command");
    let shipped = rig.find("pending", "Ship the parser");
    let done = rig.ok(
        "board.import_accept",
        json!({ "fingerprints": [export, shipped] }),
    );
    let accepted = done["accepted"].as_array().unwrap();
    assert!(accepted[0]["card"].is_i64() && accepted[0]["knowledge"].is_null());
    assert!(accepted[1]["knowledge"].is_i64() && accepted[1]["card"].is_null());

    let cards = rig.ok("board.cards", json!({}));
    let card = &cards["cards"][0];
    assert_eq!(
        (card["title"].as_str(), card["stage"].as_str()),
        (Some("Add the export command"), Some("plan"))
    );
    assert!(card["detail"].as_str().unwrap().contains("ROADMAP.md:3"));
    rig.engine
        .call(
            "sync_start",
            json!({ "agent": "a", "cwd": rig.project, "project": rig.project }),
        )
        .unwrap();
    let entries = rig
        .engine
        .call(
            "search_knowledge",
            json!({ "session_id": 1, "query": "parser" }),
        )
        .unwrap();
    assert_eq!(entries["entries"][0]["kind"], "implemented_feature");
    assert_eq!(entries["entries"][0]["files"][0], "ROADMAP.md");

    // Nothing changed in the project: nothing is proposed, nothing is made twice.
    let again = rig.scan();
    assert_eq!(
        (
            again["new"].as_i64(),
            again["changed"].as_i64(),
            again["vanished"].as_i64()
        ),
        (Some(0), Some(0), Some(0))
    );
    assert_eq!(rig.candidates("pending").len(), 3);
    assert_eq!(
        rig.ok("board.cards", json!({}))["cards"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_rejected_item_stays_rejected_until_its_source_changes() {
    let rig = Rig::new();
    rig.scan();
    let support = rig.find("pending", "Support remote workspaces");
    rig.ok("board.import_reject", json!({ "fingerprints": [support] }));
    assert_eq!(rig.scan()["new"], 0);
    assert_eq!(rig.candidates("rejected").len(), 1);
    assert!(
        rig.err("board.import_accept", json!({ "fingerprints": [support] }))
            .contains("rejected")
    );

    let path = rig.dir.path().join("ROADMAP.md");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        text.replace(
            "- [ ] Support remote workspaces",
            "- [x] Support remote workspaces",
        ),
    )
    .unwrap();
    let status = rig.scan();
    assert_eq!(status["changed"], 1);
    let back = rig.candidates("pending");
    let item = back
        .iter()
        .find(|c| c["fingerprint"] == support.as_str())
        .unwrap();
    assert_eq!(item["candidate"]["class"], "done");
}

#[test]
fn what_vanished_is_marked_and_not_reported_again() {
    let rig = Rig::new();
    rig.scan();
    std::fs::write(rig.dir.path().join("src/lib.rs"), "").unwrap();
    assert_eq!(rig.scan()["vanished"], 1);
    assert_eq!(rig.candidates("vanished").len(), 1);
    assert_eq!(rig.scan()["vanished"], 0);
}

#[test]
fn bulk_accept_takes_what_is_at_or_above_the_threshold() {
    let rig = Rig::new();
    rig.scan();
    // Roadmap items are 85 sure; the FIXME 65; the commit 70.
    let done = rig.ok("board.import_accept_above", json!({ "threshold": 80 }));
    assert_eq!(done["accepted"].as_array().unwrap().len(), 3);
    assert_eq!(rig.candidates("pending").len(), 2);
    assert!(
        rig.err("board.import_accept_above", json!({ "threshold": 101 }))
            .contains("percentage")
    );
}

#[test]
fn a_candidate_is_edited_merged_and_split_before_it_is_accepted() {
    let rig = Rig::new();
    rig.scan();
    let export = rig.find("pending", "Add the export command");
    let support = rig.find("pending", "Support remote workspaces");

    rig.ok("board.import_edit", json!({ "fingerprint": export, "title": "Export to CSV", "target": { "type": "card", "stage": "build" } }));
    let merged = rig.ok(
        "board.import_merge",
        json!({ "fingerprints": [export, support], "title": "Export and remote" }),
    );
    assert_eq!(
        merged["candidate"]["provenance"].as_array().unwrap().len(),
        2
    );
    assert_eq!(rig.candidates("merged").len(), 1);

    let made = rig.ok(
        "board.import_split",
        json!({ "fingerprint": export, "titles": ["Export to CSV", "Export to JSON"] }),
    );
    assert_eq!(made["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(rig.candidates("split").len(), 1);
    // A scan does not call what the user made vanished, or the split parent new.
    let status = rig.scan();
    assert_eq!(
        (status["new"].as_i64(), status["vanished"].as_i64()),
        (Some(0), Some(0))
    );

    let part = rig.find("pending", "Export to JSON");
    rig.ok("board.import_accept", json!({ "fingerprints": [part] }));
    let cards = rig.ok("board.cards", json!({}));
    assert_eq!(cards["cards"][0]["stage"], "build");
    assert!(
        rig.err("board.import_merge", json!({ "fingerprints": [part] }))
            .contains("two")
    );
}

#[test]
fn auto_accept_takes_new_candidates_above_the_threshold_when_a_scan_ends() {
    let rig = Rig::new();
    rig.ok(
        "board.set_import_settings",
        json!({ "settings": { "auto_accept": true, "threshold": 80 } }),
    );
    let settings = rig.ok("board.import_settings", json!({}));
    assert_eq!(
        (
            settings["auto_accept"].as_bool(),
            settings["threshold"].as_i64()
        ),
        (Some(true), Some(80))
    );
    let status = rig.scan();
    assert_eq!(status["accepted"], 3);
    assert_eq!(
        rig.ok("board.cards", json!({}))["cards"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Off by default: the first test shows nothing is accepted then.
    assert!(
        rig.err(
            "board.set_import_settings",
            json!({ "settings": { "threshold": 200 } })
        )
        .contains("at most 100")
    );
}

#[test]
fn history_depth_is_a_setting_and_a_scan_can_override_it() {
    let rig = Rig::new();
    rig.ok(
        "board.set_import_settings",
        json!({ "settings": { "depth": 0 } }),
    );
    assert_eq!(rig.scan()["new"], 4);
    rig.ok("board.import_scan", json!({ "depth": 10 }));
    rig.engine.wait_for_imports();
    assert_eq!(rig.ok("board.import_status", json!({}))["new"], 1);
}

#[test]
fn a_scan_that_fails_says_so() {
    let rig = Rig::new();
    let engine = &rig.engine;
    let nothing = tempfile::tempdir().unwrap();
    let missing = nothing.path().join("gone").to_string_lossy().into_owned();
    engine
        .call("board.import_scan", json!({ "project": missing }))
        .unwrap();
    engine.wait_for_imports();
    let status = engine
        .call("board.import_status", json!({ "project": missing }))
        .unwrap();
    assert_eq!(status["state"], "failed", "{status}");
}

#[test]
fn a_remote_project_is_scanned_on_the_remote_host() {
    use std::os::unix::fs::PermissionsExt;
    let mut rig = Rig::new();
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
    rig.engine = Engine::new(
        Store::in_memory().unwrap(),
        None,
        Arc::new(|| 5_000),
        Timing::default(),
    )
    .with_ssh_program(&script);
    rig.ok(
        "board.set_remote",
        json!({ "remote": { "name": "box", "host": "box.test" } }),
    );
    assert!(
        rig.err("board.import_scan", json!({ "remote": "nowhere" }))
            .contains("no remote")
    );
    rig.ok(
        "board.import_scan",
        json!({ "remote": "box", "root": rig.project }),
    );
    rig.engine.wait_for_imports();
    let status = rig.ok("board.import_status", json!({}));
    assert_eq!(
        (status["state"].as_str(), status["new"].as_i64()),
        (Some("done"), Some(5)),
        "{status}"
    );
}

#[test]
fn write_back_is_off_until_the_user_turns_it_on_and_then_commits_in_a_worktree() {
    let rig = Rig::new();
    rig.scan();
    assert!(
        rig.err("board.import_write_back", json!({}))
            .contains("write-back is off")
    );
    rig.ok(
        "board.set_import_settings",
        json!({ "settings": { "write_back": true } }),
    );

    let export = rig.find("pending", "Add the export command");
    let done = rig.ok("board.import_accept", json!({ "fingerprints": [export] }));
    let card = done["accepted"][0]["card"].as_i64().unwrap();
    assert_eq!(
        rig.ok("board.import_write_back", json!({}))["ticked"],
        0,
        "no card is complete yet"
    );

    rig.engine
        .call(
            "sync_start",
            json!({ "agent": "a", "cwd": rig.project, "project": rig.project }),
        )
        .unwrap();
    rig.engine
        .call("board.assign", json!({ "card_id": card, "agent": "a" }))
        .unwrap();
    rig.engine
        .call("claim", json!({ "session_id": 1, "card_id": card }))
        .unwrap();
    rig.engine
        .call("complete_card", json!({ "session_id": 1, "card_id": card }))
        .unwrap();
    let written = rig.ok("board.import_write_back", json!({}));
    assert_eq!(written["ticked"], 1, "{written}");
    let tree = written["worktree"].as_str().unwrap();
    let ticked = std::fs::read_to_string(Path::new(tree).join("ROADMAP.md")).unwrap();
    assert!(ticked.contains("- [x] Add the export command"));
    let original = std::fs::read_to_string(rig.dir.path().join("ROADMAP.md")).unwrap();
    assert!(original.contains("- [ ] Add the export command"));
    git(rig.dir.path(), &["worktree", "remove", "--force", tree]);
}
