//! `vyne mergetool BASE LOCAL REMOTE MERGED`: Git's merge tool, and Jujutsu's too (`jj
//! resolve --tool`, which Vyne gives on its command line, never in a configuration). It
//! asks the running editor (a server is started if none runs) to open its merge editor on
//! the four files and waits for the user to mark the file resolved (exit 0) or to leave it
//! (exit 1). `vyne diffedit LEFT RIGHT` is Jujutsu's diff editor, for `split -i` and
//! `squash -i`: it asks for the diff editor on the two trees and waits for the choice to be
//! written into RIGHT (exit 0) or given up (exit 1). The editor answers through a file named
//! `done` in a directory made here that only this user can enter, so that nothing but a
//! user's own process can say it is done.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vyne_protocol::{
    Attach, Capabilities, Client, ClientError, Request, ServerMessage, WindowKind,
};

use crate::Failure;

/// How often the answer is looked for.
const POLL: Duration = Duration::from_millis(100);
/// How long a window that was asked for has to open.
const OPENING: Duration = Duration::from_secs(15);

/// A path as the server is told it: absolute, and a plain file that is not a link. The
/// base may be missing, as Git has none for a file added on both sides.
fn given(directory: &Path, path: &Path, what: &str, optional: bool) -> Result<String, String> {
    let full = std::path::absolute(directory.join(path))
        .map_err(|error| format!("bad {what} path: {error}"))?;
    match std::fs::symlink_metadata(&full) {
        Ok(meta) if meta.file_type().is_symlink() => return Err(format!("{what} is a link")),
        Ok(meta) if !meta.is_file() => return Err(format!("{what} is not a plain file")),
        Err(_) if !optional => return Err(format!("{what} does not exist: {}", full.display())),
        _ => {}
    }
    full.into_os_string()
        .into_string()
        .map_err(|_| format!("{what}'s path is not text"))
}

/// Asks the server to open the merge editor. Its answer says whether an editor window
/// took it.
fn ask(socket: &Path, request: Request) -> Result<Client, String> {
    let program =
        std::env::current_exe().map_err(|error| format!("cannot start a server: {error}"))?;
    let stream = vyne_server::connect_or_start(socket, &program)?;
    let mut client = Client::greet(stream, Attach::Control, Capabilities::default())
        .map_err(|error| error.to_string())?;
    client.send(request).map_err(|error| error.to_string())?;
    loop {
        match client.receive(Duration::from_secs(10)) {
            Ok(ServerMessage::Message { .. }) => return Ok(client),
            Ok(ServerMessage::Error { text, .. }) => return Err(text),
            Ok(ServerMessage::Closed { .. }) => return Err("the server closed".to_owned()),
            Err(error) => return Err(error.to_string()),
            Ok(_) => {}
        }
    }
}

/// What Vyne's own run of Jujutsu says in the environment about what it is running for:
/// `VYNE_JJ_ROOT` and then `VYNE_JJ_PATH` and `VYNE_JJ_LABELS` (three lines) for a
/// conflict, or `VYNE_JJ_VERB` and `VYNE_JJ_REV` for a diff. Nothing if not set.
fn jj_context(names: &[&str]) -> Vec<String> {
    let found: Vec<Option<String>> = names.iter().map(|name| std::env::var(name).ok()).collect();
    // All of them are Vyne's own, or none is.
    if found.iter().any(Option::is_none) {
        return Vec::new();
    }
    found
        .into_iter()
        .flat_map(|value| {
            value
                .unwrap_or_default()
                .split('\n')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A place for the answer that only this user can enter, and the answer's file in it.
fn answer_place(name: &str) -> Result<(PathBuf, PathBuf), String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let answers = std::env::temp_dir().join(format!("vyne-{name}-{}-{nanos}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&answers)
        .map_err(|error| format!("cannot make a place for the answer: {error}"))?;
    let done = answers.join("done");
    Ok((answers, done))
}

pub fn mergetool(
    socket: &Path,
    [base, local, remote, merged]: [PathBuf; 4],
) -> Result<(), Failure> {
    let directory = std::env::current_dir().map_err(|error| error.to_string())?;
    let context = jj_context(&["VYNE_JJ_ROOT", "VYNE_JJ_PATH", "VYNE_JJ_LABELS"]);
    let request = |done: &Path| -> Result<Request, String> {
        Ok(Request::MergeTool {
            base: given(&directory, &base, "BASE", true)?,
            local: given(&directory, &local, "LOCAL", false)?,
            remote: given(&directory, &remote, "REMOTE", false)?,
            merged: given(&directory, &merged, "MERGED", false)?,
            done: done
                .to_str()
                .ok_or("the answer's path is not text")?
                .to_owned(),
            context: context.clone(),
        })
    };
    let (answers, done) = answer_place("mergetool")?;
    let result = request(&done)
        .map_err(Failure::from)
        .and_then(|request| wait(socket, &request, &done, "resolved", "git mergetool"));
    let _ = std::fs::remove_dir_all(&answers);
    result
}

/// A tree as the server is told it: an absolute directory that is not a link and holds
/// no link that points out of it.
fn tree(directory: &Path, path: &Path, what: &str) -> Result<String, String> {
    let full = std::path::absolute(directory.join(path))
        .map_err(|error| format!("bad {what} path: {error}"))?;
    let text = full
        .into_os_string()
        .into_string()
        .map_err(|_| format!("{what}'s path is not text"))?;
    vyne_server::check_tree(&text).map_err(|why| format!("{what}: {why}"))?;
    Ok(text)
}

pub fn diffedit(socket: &Path, [left, right]: [PathBuf; 2]) -> Result<(), Failure> {
    let directory = std::env::current_dir().map_err(|error| error.to_string())?;
    let context = jj_context(&["VYNE_JJ_ROOT", "VYNE_JJ_VERB", "VYNE_JJ_REV"]);
    let (left, right) = (
        tree(&directory, &left, "LEFT")?,
        tree(&directory, &right, "RIGHT")?,
    );
    let (answers, done) = answer_place("diffedit")?;
    let request = Request::DiffEdit {
        left,
        right,
        done: done
            .to_str()
            .ok_or_else(|| "the answer's path is not text".to_owned())?
            .to_owned(),
        context,
    };
    let result = wait(socket, &request, &done, "applied", "vyne diffedit");
    let _ = std::fs::remove_dir_all(&answers);
    result
}

/// Waits for the editor's answer: `ok` is the word that ends well, and `again` what to
/// run if there was no window to open.
fn wait(
    socket: &Path,
    request: &Request,
    done: &Path,
    ok: &str,
    again: &str,
) -> Result<(), Failure> {
    // No editor window may be open: one is asked for, if a window process runs.
    let started = Instant::now();
    let mut asked_for_window = false;
    let mut client = loop {
        match ask(socket, request.clone()) {
            Ok(client) => break client,
            Err(why) if why.contains("no editor window") && started.elapsed() < OPENING => {
                if !asked_for_window {
                    asked_for_window =
                        vyne_server::request_window(socket, None, None, WindowKind::Editor);
                    if !asked_for_window {
                        return Err(format!("{why}: start Vyne, then run {again} again").into());
                    }
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            Err(why) => return Err(why.into()),
        }
    };
    loop {
        if let Ok(text) = std::fs::read_to_string(done) {
            let text = text.trim();
            return match text {
                word if word == ok => Ok(()),
                "left" => Err("the conflict was left unresolved".to_owned().into()),
                "cancelled" => Err("the choice was cancelled".to_owned().into()),
                other => Err(other.trim_start_matches("error: ").to_owned().into()),
            };
        }
        match client.receive(POLL) {
            Err(ClientError::TimedOut) => {}
            Ok(ServerMessage::Closed { .. }) | Err(_) => {
                // It may have answered as it closed.
                if let Ok(text) = std::fs::read_to_string(done) {
                    return if text.trim() == ok {
                        Ok(())
                    } else {
                        Err(text.trim().to_owned().into())
                    };
                }
                return Err("the editor closed before it was answered".to_owned().into());
            }
            Ok(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_checked_before_the_editor_is_asked() {
        let directory = std::env::temp_dir().join(format!("vyne-mt-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("a"), "x").unwrap();
        std::os::unix::fs::symlink(directory.join("a"), directory.join("link")).unwrap();
        std::fs::create_dir_all(directory.join("sub")).unwrap();
        assert!(
            given(&directory, Path::new("a"), "LOCAL", false)
                .unwrap()
                .ends_with("/a")
        );
        assert!(
            given(&directory, Path::new("missing"), "LOCAL", false)
                .unwrap_err()
                .contains("does not exist")
        );
        assert!(given(&directory, Path::new("missing"), "BASE", true).is_ok());
        assert!(
            given(&directory, Path::new("link"), "LOCAL", false)
                .unwrap_err()
                .contains("link")
        );
        assert!(
            given(&directory, Path::new("sub"), "LOCAL", true)
                .unwrap_err()
                .contains("not a plain file")
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
