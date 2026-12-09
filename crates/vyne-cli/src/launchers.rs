//! The "Vyne Board" launcher entries (M36): on macOS a symlink in the user's
//! `/Applications` to the stub app inside `Vyne.app`, on Linux the two `.desktop` files in
//! the user's data directory. Only the user's own directories are written, and nothing that
//! is not ours is replaced. See docs/packaging.md.

use std::path::{Path, PathBuf};

const BOARD_APP: &str = "Vyne Board.app";

/// Where the launcher entries are written: `VYNE_APPLICATIONS_DIR` or `/Applications` on
/// macOS, the `applications` of `XDG_DATA_HOME` or `~/.local/share` on Linux.
fn target() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(dir) = var("VYNE_APPLICATIONS_DIR") {
        return Some(dir.into());
    }
    if cfg!(target_os = "macos") {
        return Some("/Applications".into());
    }
    let data = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".local/share")))?;
    Some(data.join("applications"))
}

/// The stub app that `exe`, `X.app/Contents/MacOS/vyne`, carries, if it carries one.
fn stub_of(exe: &Path) -> Option<PathBuf> {
    let stub = exe.parent()?.parent()?.join("Library").join(BOARD_APP);
    stub.is_dir().then_some(stub)
}

/// Links `applications/Vyne Board.app` to `stub`. A link of ours that points elsewhere is
/// replaced; a real file or folder of that name is left alone and reported.
fn link_stub(stub: &Path, applications: &Path) -> Result<String, String> {
    let link = applications.join(BOARD_APP);
    match std::fs::symlink_metadata(&link) {
        Ok(meta) if meta.file_type().is_symlink() => {
            if std::fs::read_link(&link).is_ok_and(|to| to == stub) {
                return Ok(format!("{} is linked already", link.display()));
            }
            std::fs::remove_file(&link).map_err(|error| format!("{}: {error}", link.display()))?;
        }
        Ok(_) => {
            return Err(format!(
                "{} exists and is not a link, left alone",
                link.display()
            ));
        }
        Err(_) => {}
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(stub, &link)
        .map_err(|error| format!("{}: {error}", link.display()))?;
    #[cfg(not(unix))]
    return Err("no links here".to_owned());
    Ok(format!("linked {}", link.display()))
}

/// Writes the two desktop entries, `Exec` being `exe`. Exec is not quoted for paths with
/// spaces; shortcut: the install script's prefix has none, quote when one may.
fn write_desktop(exe: &Path, applications: &Path) -> Result<String, String> {
    let exe = exe.display().to_string();
    std::fs::create_dir_all(applications).map_err(|error| error.to_string())?;
    for (name, text) in [
        (
            "vyne.desktop",
            include_str!("../../../packaging/vyne.desktop"),
        ),
        (
            "vyne-board.desktop",
            include_str!("../../../packaging/vyne-board.desktop"),
        ),
        (
            "vyne-url.desktop",
            include_str!("../../../packaging/vyne-url.desktop"),
        ),
    ] {
        // The Board is off in a build without it, so it has no entry.
        if name == "vyne-board.desktop" && !cfg!(feature = "board") {
            continue;
        }
        let text = text.replace("Exec=vyne", &format!("Exec={exe}"));
        std::fs::write(applications.join(name), text).map_err(|error| error.to_string())?;
    }
    Ok(format!(
        "wrote the .desktop entries in {}",
        applications.display()
    ))
}

/// Registers the entries for the `vyne` that runs, and says what it did.
pub fn repair() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let applications = target().ok_or("no home directory to put the entries in")?;
    if cfg!(target_os = "macos") {
        let stub = stub_of(&exe).ok_or("this vyne is not inside a Vyne.app: nothing to link")?;
        let said = link_stub(&stub, &applications)?;
        // So that Launch Services knows the app and the scheme: not fatal if it is missing.
        let bundle = stub.ancestors().nth(3).unwrap_or(&stub);
        let _ = std::process::Command::new(
            "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
        )
        .arg("-f")
        .arg(bundle)
        .status();
        Ok(said)
    } else {
        write_desktop(&exe, &applications)
    }
}

/// The first run: registers once, then leaves a marker so that an entry the user removes
/// stays removed. Quiet unless it fails.
pub fn first_run() {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let Some(state) = var("VYNE_STATE_DIR").map(PathBuf::from).or_else(|| {
        var("XDG_STATE_HOME")
            .map(|dir| Path::new(&dir).join("vyne"))
            .or_else(|| var("HOME").map(|home| Path::new(&home).join(".local/state/vyne")))
    }) else {
        return;
    };
    let marker = state.join("launchers");
    // Only an installed Vyne: a bare `cargo run` binary has no stub and is no entry.
    let installed = std::env::current_exe()
        .is_ok_and(|exe| !cfg!(target_os = "macos") || stub_of(&exe).is_some());
    if marker.exists() || !installed {
        return;
    }
    match repair() {
        Ok(_) => {
            let _ = std::fs::create_dir_all(&state).and_then(|()| std::fs::write(&marker, ""));
        }
        Err(why) => eprintln!("vyne: launcher entries not registered: {why} (`vyne launchers`)"),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_stub_is_linked_and_nothing_else_is_replaced() {
        let dir = std::env::temp_dir().join(format!("vyne-launchers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stub = dir.join("Vyne.app/Contents/Library").join(BOARD_APP);
        let exe = dir.join("Vyne.app/Contents/MacOS/vyne");
        let apps = dir.join("Applications");
        std::fs::create_dir_all(&stub).unwrap();
        std::fs::create_dir_all(&apps).unwrap();
        assert_eq!(stub_of(&exe), Some(stub.clone()));
        assert!(link_stub(&stub, &apps).unwrap().starts_with("linked"));
        assert!(link_stub(&stub, &apps).unwrap().contains("already"));
        // A link that points elsewhere is ours to repair.
        std::fs::remove_file(apps.join(BOARD_APP)).unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), apps.join(BOARD_APP)).unwrap();
        assert!(link_stub(&stub, &apps).unwrap().starts_with("linked"));
        assert_eq!(std::fs::read_link(apps.join(BOARD_APP)).unwrap(), stub);
        // A real folder is not.
        std::fs::remove_file(apps.join(BOARD_APP)).unwrap();
        std::fs::create_dir(apps.join(BOARD_APP)).unwrap();
        assert!(link_stub(&stub, &apps).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
