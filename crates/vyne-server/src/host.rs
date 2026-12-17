//! What the server runs beside the board's engine (M43): the orchestrator's host, and the
//! engine settings that act on the machine.
//!
//! - **The orchestrator.** An `Orchestrator` over `VyneAcpBackend`, over Vyne's own ACP agent
//!   (`vyne_acp::board::VyneAcp`), is given to a `Host`, which a thread ticks. The host does
//!   nothing while the orchestrator setting `enabled` is off, which is the default
//!   (`board_core::OrchestratorSettings`). What it triggers is in `board-orchestrator`.
//! - **Commits** (M48). The same thread runs `board_sync::CommitWatch`, which records new commits
//!   on deliverable branches as steps of their cards.
//! - **Start at login.** The `start_at_login` setting writes (or removes) a LaunchAgent in
//!   `~/Library/LaunchAgents` that runs `vyne engine --background`. Only macOS has one;
//!   elsewhere the setting is kept and nothing acts on it. It is written only after the
//!   user turned the setting on, and only a file of ours is ever removed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use board_core::Cancel;
use board_orchestrator::{DirectApiBackend, Host, KeychainKeys, Orchestrator, VyneAcpBackend};
use board_sync::Engine;
use serde_json::json;

/// How often the host looks at the engine.
const EVERY: Duration = Duration::from_secs(2);

/// Ticks between looks at the deliverables' branches (M48's commit watcher).
const COMMIT_TICKS: u32 = 5;

/// The LaunchAgent's label, and the file it is kept in.
pub const LOGIN_LABEL: &str = "dev.vyne.Vyne.Engine";

/// A running host. Dropping it asks the thread to stop, which it does within a tick.
pub struct Running(Cancel);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Starts the host's thread over `engine`. `scratch` is the directory the orchestrator's
/// agent works in, and `vyne` is the program the login item would run. Nothing is asked of
/// any model until the user turns the orchestrator on.
pub fn start(
    engine: Arc<Engine>,
    scratch: PathBuf,
    home: Option<PathBuf>,
    vyne: PathBuf,
) -> Running {
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let spawned = std::thread::Builder::new()
        .name("vyne-board-host".to_owned())
        .spawn(move || {
            let acp = Arc::new(vyne_acp::board::VyneAcp::new(vyne_acp::registry::defaults()));
            let sink = Arc::clone(&engine);
            let orchestrator = Orchestrator::new(
                move |tool: &str, args: serde_json::Value| sink.call(tool, args),
                Box::new(VyneAcpBackend::new(acp)),
                scratch,
            )
            .with_backend(Box::new(DirectApiBackend::new(KeychainKeys)));
            let mut host = Host::new(orchestrator);
            let mut applied: Option<bool> = None;
            let mut commits = board_sync::CommitWatch::default();
            let mut ticks = 0u32;
            while !stop.is_cancelled() {
                // New commits on deliverable branches become steps, every few ticks: it runs git.
                if ticks.is_multiple_of(COMMIT_TICKS) {
                    commits.tick(&engine);
                    // Agent runs (M51): hosts that came up, agents that ended, hosts lost.
                    if let Err(error) = engine.reconcile() {
                        eprintln!("vyne: the board's agent runs: {error}");
                    }
                }
                ticks = ticks.wrapping_add(1);
                if let Some(done) = host.tick(&stop) {
                    match &done.result {
                        Ok(said) => eprintln!("vyne: orchestrator: {said}"),
                        Err(why) => eprintln!("vyne: orchestrator: {why}"),
                    }
                }
                if let Some(home) = &home {
                    login_item(&engine, home, &vyne, &mut applied);
                }
                std::thread::sleep(EVERY);
            }
        });
    if let Err(error) = spawned {
        eprintln!("vyne: the board's host cannot start: {error}");
    }
    Running(cancel)
}

/// Brings the login item in line with the `start_at_login` setting when it changes.
fn login_item(engine: &Engine, home: &Path, vyne: &Path, applied: &mut Option<bool>) {
    let Ok(settings) = engine.call("board.settings", json!({})) else {
        return;
    };
    let wanted = settings["start_at_login"] == "true" || settings["start_at_login"] == json!(true);
    // Not written on the first look unless the user wants it, and then only if missing.
    if *applied == Some(wanted) || (applied.is_none() && !wanted) {
        *applied = Some(wanted);
        return;
    }
    let done = if wanted {
        write_login_item(home, vyne)
    } else {
        remove_login_item(home)
    };
    match done {
        Ok(()) => *applied = Some(wanted),
        Err(error) => eprintln!("vyne: the login item cannot be changed: {error}"),
    }
}

pub fn login_item_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{LOGIN_LABEL}.plist"))
}

/// A LaunchAgent that starts the engine, kept up, when the user logs in. macOS only: on
/// another system this is an error the caller prints once.
pub fn write_login_item(home: &Path, vyne: &Path) -> io::Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(io::Error::other("only macOS has a LaunchAgent"));
    }
    let path = login_item_path(home);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, plist(vyne))
}

/// Removes the login item, if it is there.
pub fn remove_login_item(home: &Path) -> io::Result<()> {
    match fs::remove_file(login_item_path(home)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn plist(vyne: &Path) -> String {
    let escaped = vyne
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key><string>{LOGIN_LABEL}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n\
         \t\t<string>{escaped}</string>\n\t\t<string>engine</string>\n\t\t<string>--background</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key><true/>\n\
         </dict>\n</plist>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyne-host-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_login_item_runs_the_engine_in_the_background_and_goes_away_when_removed() {
        let text = plist(Path::new("/Apps/Vyne & Co/vyne"));
        assert!(text.contains("<string>/Apps/Vyne &amp; Co/vyne</string>"));
        assert!(text.contains("<string>engine</string>") && text.contains("--background"));
        assert!(text.contains("<key>RunAtLoad</key><true/>"));

        let home = temp("login");
        // Removing what is not there is fine, and nothing is made by looking.
        remove_login_item(&home).unwrap();
        assert!(!login_item_path(&home).exists());
        if cfg!(target_os = "macos") {
            write_login_item(&home, Path::new("/bin/vyne")).unwrap();
            assert!(login_item_path(&home).is_file());
            remove_login_item(&home).unwrap();
            assert!(!login_item_path(&home).exists());
        } else {
            assert!(write_login_item(&home, Path::new("/bin/vyne")).is_err());
        }
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_setting_is_acted_on_only_when_the_user_turns_it_on() {
        let engine = Engine::new(
            board_store::Store::in_memory().unwrap(),
            None,
            Arc::new(|| 1),
            board_sync::Timing::default(),
        );
        let home = temp("setting");
        let mut applied = None;
        // Off from the start: nothing is written.
        login_item(&engine, &home, Path::new("/bin/vyne"), &mut applied);
        assert!(!login_item_path(&home).exists());
        engine
            .call(
                "board.set_setting",
                json!({ "key": "start_at_login", "value": "true" }),
            )
            .unwrap();
        login_item(&engine, &home, Path::new("/bin/vyne"), &mut applied);
        assert_eq!(login_item_path(&home).exists(), cfg!(target_os = "macos"));
        engine
            .call(
                "board.set_setting",
                json!({ "key": "start_at_login", "value": "false" }),
            )
            .unwrap();
        applied = Some(true);
        login_item(&engine, &home, Path::new("/bin/vyne"), &mut applied);
        assert!(!login_item_path(&home).exists());
        fs::remove_dir_all(home).unwrap();
    }
}
