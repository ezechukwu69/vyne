//! The fixture test that CLAUDE.md asks of every adapter, on copies in a temporary
//! directory: the real `~/.claude*` files are never touched.

use std::fs;
use std::path::PathBuf;

use super::*;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("board-int-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("work")).unwrap();
        Self { root }
    }

    fn put(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn adapter(&self, vyne: &str) -> ClaudeCode {
        ClaudeCode {
            home: self.root.join("home"),
            project: self.root.join("work"),
            vyne: PathBuf::from(vyne),
            server: crate::Server::Board,
        }
    }

    /// Every file under the root, with its bytes.
    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            let mut entries: Vec<_> = fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    out.push((path.clone(), Vec::new()));
                    walk(&path, out);
                } else {
                    out.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const CLAUDE_JSON: &str = r#"{
  "numStartups": 3,
  "mcpServers": {
    "other": {
      "type": "stdio",
      "command": "other-server",
      "args": [],
      "env": {}
    }
  },
  "projects": {}
}
"#;

const SETTINGS: &str = r#"{
  "permissions": {
    "allow": [
      "Bash(git status)"
    ]
  },
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Edit",
        "hooks": [
          {
            "type": "command",
            "command": "/usr/local/bin/lint"
          }
        ]
      }
    ],
    "Notification": []
  }
}
"#;

fn round_trip(fixture: &Fixture, adapter: &ClaudeCode, scope: Scope) {
    let before = fixture.snapshot();
    assert!(matches!(adapter.status(scope), Ok(Status::NotInstalled)));

    // A dry run writes nothing, and shows what would be.
    let planned = adapter.config_diff(scope, true).unwrap();
    assert!(planned.iter().any(|c| c.diff().contains("+ ")));
    assert_eq!(fixture.snapshot(), before);

    adapter.install(scope).unwrap();
    assert_eq!(adapter.status(scope).unwrap(), Status::Installed);
    let installed = fixture.snapshot();
    assert_ne!(installed, before);

    // Again: nothing changes, not a byte.
    let again = adapter.install(scope).unwrap();
    assert!(again.iter().all(Change::is_noop));
    assert_eq!(fixture.snapshot(), installed);

    adapter.uninstall(scope).unwrap();
    assert_eq!(adapter.status(scope).unwrap(), Status::NotInstalled);
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn user_scope_merges_is_idempotent_and_uninstalls_to_the_same_bytes() {
    let fixture = Fixture::new("user");
    fixture.put("home/.claude.json", CLAUDE_JSON);
    fixture.put("home/.claude/settings.json", SETTINGS);
    fixture.put(
        "home/Library/Application Support/Claude/claude_desktop_config.json",
        "{}\n",
    );
    let adapter = fixture.adapter("/opt/my tools/vyne");
    round_trip(&fixture, &adapter, Scope::User);

    adapter.install(Scope::User).unwrap();
    let settings = fs::read_to_string(fixture.root.join("home/.claude/settings.json")).unwrap();
    // The user's own hook is still first, and ours is a quoted absolute path.
    assert!(settings.contains("/usr/local/bin/lint"));
    assert!(settings.contains("'/opt/my tools/vyne' hook SessionStart"));
    let claude = fs::read_to_string(fixture.root.join("home/.claude.json")).unwrap();
    assert!(claude.contains("\"vyne-board\"") && claude.contains("\"other\""));
    let desktop = fs::read_to_string(
        fixture
            .root
            .join("home/Library/Application Support/Claude/claude_desktop_config.json"),
    )
    .unwrap();
    assert!(desktop.contains("\"args\": [\n        \"mcp\""));
}

#[test]
fn project_scope_from_nothing_leaves_nothing_behind() {
    let fixture = Fixture::new("project");
    let adapter = fixture.adapter("/usr/local/bin/vyne");
    round_trip(&fixture, &adapter, Scope::Project);
    adapter.install(Scope::Project).unwrap();
    assert!(fixture.root.join("work/.mcp.json").is_file());
    assert!(
        fixture
            .root
            .join("work/.claude/settings.local.json")
            .is_file()
    );
}

#[test]
fn a_file_keeps_its_indentation_and_missing_final_newline() {
    let fixture = Fixture::new("layout");
    fixture.put(
        "work/.mcp.json",
        "{\n\t\"mcpServers\": {\n\t\t\"a\": {}\n\t}\n}",
    );
    let adapter = fixture.adapter("/usr/local/bin/vyne");
    let before = fixture.snapshot();
    adapter.install(Scope::Project).unwrap();
    let text = fs::read_to_string(fixture.root.join("work/.mcp.json")).unwrap();
    assert!(text.contains("\n\t\t\"vyne-board\""), "{text}");
    assert!(!text.ends_with('\n'));
    adapter.uninstall(Scope::Project).unwrap();
    // The settings file install made is gone again; this one is what it was.
    let after = fixture.snapshot();
    assert_eq!(
        after.iter().find(|(p, _)| p.ends_with("work/.mcp.json")),
        before.iter().find(|(p, _)| p.ends_with("work/.mcp.json")),
    );
}

#[test]
fn a_moved_binary_is_found_and_its_path_rewritten() {
    let fixture = Fixture::new("moved");
    fixture.put("home/.claude/settings.json", SETTINGS);
    let old = fixture.adapter("/old/vyne");
    old.install(Scope::User).unwrap();
    let new = fixture.adapter("/new/vyne");
    assert!(matches!(new.status(Scope::User), Ok(Status::Stale(_))));
    new.install(Scope::User).unwrap();
    assert_eq!(new.status(Scope::User).unwrap(), Status::Installed);
    let settings = fs::read_to_string(fixture.root.join("home/.claude/settings.json")).unwrap();
    assert!(!settings.contains("/old/vyne"));
    assert_eq!(settings.matches("/new/vyne hook").count(), EVENTS.len());
    new.uninstall(Scope::User).unwrap();
    let settings = fs::read_to_string(fixture.root.join("home/.claude/settings.json")).unwrap();
    assert_eq!(settings, SETTINGS);
}

#[test]
fn a_file_that_is_not_json_is_refused_and_not_written() {
    let fixture = Fixture::new("bad");
    let path = fixture.put("work/.mcp.json", "{ not json");
    let adapter = fixture.adapter("/usr/local/bin/vyne");
    assert!(matches!(
        adapter.install(Scope::Project),
        Err(Error::Parse { .. })
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), "{ not json");
    // And a vyne that is not absolute is refused too.
    let fixture = Fixture::new("relative");
    let relative = fixture.adapter("vyne");
    assert!(matches!(
        relative.install(Scope::Project),
        Err(Error::Path(_))
    ));
}

#[test]
fn the_editors_entry_sits_beside_the_boards_and_goes_alone() {
    let sandbox = Fixture::new("editor-beside-board");
    let board = sandbox.adapter("/opt/vyne");
    let mut editor = sandbox.adapter("/opt/vyne");
    editor.server = crate::Server::Editor;
    // The desktop app's file is only written if it exists.
    let desktop = editor.desktop_config();
    fs::create_dir_all(desktop.parent().unwrap()).unwrap();
    fs::write(&desktop, "{}\n").unwrap();
    board.install(Scope::User).unwrap();
    let paths: Vec<_> = board.config_diff(Scope::User, true).unwrap();
    let read = || -> Vec<String> {
        let paths = paths.iter();
        paths
            .map(|c| fs::read_to_string(&c.path).unwrap())
            .collect()
    };
    let alone = read();
    assert_eq!(editor.status(Scope::User).unwrap(), Status::NotInstalled);
    assert_eq!(
        editor.install(Scope::User).unwrap().len(),
        2,
        "no hooks file"
    );
    assert_eq!(editor.status(Scope::User).unwrap(), Status::Installed);
    assert_eq!(board.status(Scope::User).unwrap(), Status::Installed);
    assert!(
        fs::read_to_string(&desktop)
            .unwrap()
            .contains("vyne-editor")
    );
    editor.uninstall(Scope::User).unwrap();
    assert_eq!(read(), alone);
}

#[test]
fn a_runs_own_hooks_are_the_installers_marked_and_nothing_else() {
    let settings = run_hooks("/my apps/vyne", "/s's/v.sock", false).unwrap();
    let settings: Value = serde_json::from_str(&settings).unwrap();
    assert_eq!(settings.as_object().unwrap().len(), 1, "{settings}");
    assert_eq!(settings["hooks"].as_object().unwrap().len(), EVENTS.len());
    for event in EVENTS {
        let want = format!("'/my apps/vyne' hook {event} --injected --socket '/s'\\''s/v.sock'");
        let handler = json!({ "type": "command", "command": want, "timeout": 10 });
        assert_eq!(settings["hooks"][event], json!([{ "hooks": [handler] }]));
    }
    let there = run_hooks("/h/vyne", "/h/e.sock", true).unwrap();
    assert!(there.contains("/h/vyne hook Stop --injected --remote --socket /h/e.sock"));
}
