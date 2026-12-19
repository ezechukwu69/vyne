//! The fixture test CLAUDE.md asks of every adapter: install, reinstall with no change,
//! uninstall back to the original bytes, on copies in a temporary directory.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("board-others-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("work")).unwrap();
        Self { root }
    }

    fn put(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn tool(&self, kind: Kind, vyne: &str) -> Tool {
        Tool {
            kind,
            home: self.root.join("home"),
            project: self.root.join("work"),
            vyne: PathBuf::from(vyne),
            server: crate::Server::Board,
        }
    }

    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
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

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.root.join(relative)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn round_trip(fixture: &Fixture, tool: &Tool, scope: Scope) {
    let before = fixture.snapshot();
    assert_eq!(tool.status(scope).unwrap(), Status::NotInstalled);
    let planned = tool.config_diff(scope, true).unwrap();
    assert!(planned.iter().any(|c| c.diff().contains("+ ")));
    assert_eq!(fixture.snapshot(), before, "a diff writes nothing");

    tool.install(scope).unwrap();
    assert_eq!(tool.status(scope).unwrap(), Status::Installed);
    let installed = fixture.snapshot();
    assert_ne!(installed, before);
    assert!(tool.install(scope).unwrap().iter().all(Change::is_noop));
    assert_eq!(fixture.snapshot(), installed);

    tool.uninstall(scope).unwrap();
    assert_eq!(tool.status(scope).unwrap(), Status::NotInstalled);
    assert_eq!(fixture.snapshot(), before);
}

const GEMINI: &str = "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"x\"\n    }\n  }\n}\n";
const CODEX: &str = "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
const GOOSE: &str =
    "GOOSE_MODE: auto\nextensions:\n  developer:\n    enabled: true\n    type: builtin\nother: 1\n";

#[test]
fn json_tools_round_trip_from_existing_and_from_nothing() {
    for (kind, file) in [
        (Kind::Gemini, "home/.gemini/settings.json"),
        (Kind::Cursor, "home/.cursor/mcp.json"),
        (Kind::Copilot, "home/.copilot/mcp-config.json"),
        (Kind::Amp, "home/.config/amp/settings.json"),
        (Kind::OpenCode, "home/.config/opencode/opencode.json"),
    ] {
        for existing in [false, true] {
            let fixture = Fixture::new(&format!("{}-{}", line!(), kind.slug()));
            let key = match kind {
                Kind::Amp => "amp.mcpServers",
                Kind::OpenCode => "mcp",
                _ => "mcpServers",
            };
            if existing {
                fixture.put(file, &GEMINI.replace("mcpServers", key));
            }
            let tool = fixture.tool(kind, "/opt/my tools/vyne");
            round_trip(&fixture, &tool, Scope::User);
            tool.install(Scope::User).unwrap();
            let text = fixture.read(file);
            assert!(
                text.contains("\"vyne-board\"") && text.contains("/opt/my tools/vyne"),
                "{text}"
            );
            assert_eq!(text.contains("\"other\""), existing);
        }
    }
}

#[test]
fn project_scope_where_a_file_is_known() {
    for (kind, file) in [
        (Kind::Gemini, "work/.gemini/settings.json"),
        (Kind::Cursor, "work/.cursor/mcp.json"),
        (Kind::Amp, "work/.amp/settings.json"),
        (Kind::OpenCode, "work/opencode.json"),
        (Kind::Codex, "work/.codex/config.toml"),
    ] {
        let fixture = Fixture::new(&format!("{}-{}", line!(), kind.slug()));
        let tool = fixture.tool(kind, "/usr/local/bin/vyne");
        round_trip(&fixture, &tool, Scope::Project);
        tool.install(Scope::Project).unwrap();
        assert!(fixture.root.join(file).is_file());
    }
}

#[test]
fn amp_also_gets_its_instructions_block() {
    let fixture = Fixture::new("amp-md");
    fixture.put("home/.config/amp/AGENTS.md", "# My rules\nBe brief.");
    let tool = fixture.tool(Kind::Amp, "/usr/local/bin/vyne");
    round_trip(&fixture, &tool, Scope::User);
    tool.install(Scope::User).unwrap();
    let md = fixture.read("home/.config/amp/AGENTS.md");
    assert!(
        md.starts_with("# My rules\nBe brief.\n<!-- vyne-board:begin") && md.contains("sync_start")
    );
}

#[test]
fn codex_toml_block_round_trips_and_refuses_a_hand_written_entry() {
    for original in [None, Some(CODEX), Some("model = \"x\"")] {
        let fixture = Fixture::new("codexA");
        if let Some(text) = original {
            fixture.put("home/.codex/config.toml", text);
        }
        let tool = fixture.tool(Kind::Codex, "/usr/local/bin/vyne");
        round_trip(&fixture, &tool, Scope::User);
    }
    let fixture = Fixture::new("codex-foreign");
    let mine = "[mcp_servers.vyne-board]\ncommand = \"x\"\n";
    fixture.put("home/.codex/config.toml", mine);
    let tool = fixture.tool(Kind::Codex, "/usr/local/bin/vyne");
    assert!(matches!(
        tool.install(Scope::User),
        Err(Error::Foreign { .. })
    ));
    assert_eq!(fixture.read("home/.codex/config.toml"), mine);
}

#[test]
fn codex_gets_the_tab_variable_and_its_hooks_beside_the_users() {
    let fixture = Fixture::new("codex-hooks");
    let theirs = "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"mine\"\n          }\n        ]\n      }\n    ]\n  }\n}\n";
    fixture.put("home/.codex/hooks.json", theirs);
    let tool = fixture.tool(Kind::Codex, "/usr/local/bin/vyne");
    round_trip(&fixture, &tool, Scope::User);
    tool.install(Scope::User).unwrap();
    let toml = fixture.read("home/.codex/config.toml");
    assert!(
        toml.contains("env_vars = [\"VYNE_BOARD_TERMINAL\"]"),
        "{toml}"
    );
    let hooks: Value = serde_json::from_str(&fixture.read("home/.codex/hooks.json")).unwrap();
    // After the user's: Codex keeps its trust of a hook by its place.
    assert_eq!(hooks["hooks"]["Stop"][0]["hooks"][0]["command"], "mine");
    assert_eq!(
        hooks["hooks"]["Stop"][1]["hooks"][0]["command"],
        "/usr/local/bin/vyne hook Stop codex"
    );
    assert_eq!(
        hooks["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"],
        "/usr/local/bin/vyne hook UserPromptSubmit codex"
    );
}

#[test]
fn goose_goes_inside_extensions_or_makes_the_section() {
    for original in [None, Some(GOOSE), Some("GOOSE_MODE: auto\n")] {
        let fixture = Fixture::new("gooseA");
        if let Some(text) = original {
            fixture.put("home/.config/goose/config.yaml", text);
        }
        let tool = fixture.tool(Kind::Goose, "/usr/local/bin/vyne");
        round_trip(&fixture, &tool, Scope::User);
        tool.install(Scope::User).unwrap();
        let yaml = fixture.read("home/.config/goose/config.yaml");
        assert_eq!(yaml.matches("extensions:").count(), 1, "{yaml}");
        assert!(yaml.contains("cmd: \"/usr/local/bin/vyne\""));
    }
    // A section indented by four spaces would not stay valid YAML: refused, untouched.
    let fixture = Fixture::new("goose-four");
    let four = "extensions:\n    developer:\n        enabled: true\n";
    fixture.put("home/.config/goose/config.yaml", four);
    let tool = fixture.tool(Kind::Goose, "/usr/local/bin/vyne");
    assert!(matches!(
        tool.install(Scope::User),
        Err(Error::Shape { .. })
    ));
    assert_eq!(fixture.read("home/.config/goose/config.yaml"), four);
    // `extensions: {}` is a form that is not rewritten.
    let fixture = Fixture::new("goose-flow");
    fixture.put("home/.config/goose/config.yaml", "extensions: {}\n");
    let tool = fixture.tool(Kind::Goose, "/usr/local/bin/vyne");
    assert!(matches!(
        tool.install(Scope::User),
        Err(Error::Shape { .. })
    ));
}

#[test]
fn aider_has_nothing_to_write() {
    let fixture = Fixture::new("aider");
    let tool = fixture.tool(Kind::Aider, "/usr/local/bin/vyne");
    assert!(tool.install(Scope::User).unwrap().is_empty());
    assert_eq!(tool.status(Scope::User).unwrap(), Status::Installed);
}

#[test]
fn a_moved_binary_is_stale_then_mended_and_bad_input_is_refused() {
    let fixture = Fixture::new("moved");
    fixture.put("home/.cursor/mcp.json", "{\n  \"a\": 1\n}\n");
    fixture
        .tool(Kind::Cursor, "/old/vyne")
        .install(Scope::User)
        .unwrap();
    let new = fixture.tool(Kind::Cursor, "/new/vyne");
    assert!(matches!(new.status(Scope::User), Ok(Status::Stale(_))));
    new.install(Scope::User).unwrap();
    assert!(!fixture.read("home/.cursor/mcp.json").contains("/old/vyne"));
    new.uninstall(Scope::User).unwrap();
    assert_eq!(fixture.read("home/.cursor/mcp.json"), "{\n  \"a\": 1\n}\n");

    fixture.put("home/.gemini/settings.json", "{ not json");
    let gemini = fixture.tool(Kind::Gemini, "/usr/local/bin/vyne");
    assert!(matches!(
        gemini.install(Scope::User),
        Err(Error::Parse { .. })
    ));
    assert_eq!(fixture.read("home/.gemini/settings.json"), "{ not json");
    let relative = fixture.tool(Kind::Cursor, "vyne");
    assert!(matches!(relative.install(Scope::User), Err(Error::Path(_))));
}

/// OpenCode's entry is one command list, enabled; a `.jsonc` is used when there is one, and
/// one with comments is refused rather than rewritten without them.
#[test]
fn opencode_writes_its_own_shape_and_leaves_commented_jsonc_alone() {
    let fixture = Fixture::new("opencode-shape");
    let tool = fixture.tool(Kind::OpenCode, "/opt/vyne");
    tool.install(Scope::Project).unwrap();
    let written: Value = serde_json::from_str(&fixture.read("work/opencode.json")).unwrap();
    assert_eq!(
        written["mcp"]["vyne-board"],
        json!({ "type": "local", "command": ["/opt/vyne", "mcp"], "enabled": true, "timeout": 120_000 })
    );

    let jsonc = "home/.config/opencode/opencode.jsonc";
    fixture.put(jsonc, "{\n  \"mcp\": {\n    \"other\": {}\n  }\n}\n");
    round_trip(&fixture, &tool, Scope::User);
    assert!(
        !fixture
            .root
            .join("home/.config/opencode/opencode.json")
            .exists()
    );

    fixture.put(jsonc, "{\n  // mine\n  \"mcp\": {}\n}\n");
    let before = fixture.snapshot();
    assert!(tool.install(Scope::User).is_err());
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn the_editors_entry_sits_beside_the_boards_and_goes_alone() {
    let sandbox = Fixture::new("editor-beside-board");
    for kind in [Kind::Codex, Kind::Gemini, Kind::OpenCode] {
        let board = sandbox.tool(kind, "/opt/vyne");
        let mut editor = sandbox.tool(kind, "/opt/vyne");
        editor.server = Server::Editor;
        board.install(Scope::User).unwrap();
        let path = board.config_diff(Scope::User, true).unwrap()[0]
            .path
            .clone();
        let alone = fs::read_to_string(&path).unwrap();
        assert_eq!(editor.status(Scope::User).unwrap(), Status::NotInstalled);
        editor.install(Scope::User).unwrap();
        let both = fs::read_to_string(&path).unwrap();
        for part in ["vyne-board", "vyne-editor", "--editor", "--as", kind.slug()] {
            assert!(both.contains(part), "{kind:?} lacks {part}: {both}");
        }
        assert_eq!(editor.status(Scope::User).unwrap(), Status::Installed);
        assert_eq!(board.status(Scope::User).unwrap(), Status::Installed);
        editor.uninstall(Scope::User).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), alone, "{kind:?}");
    }
}
