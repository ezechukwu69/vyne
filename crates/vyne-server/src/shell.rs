//! What the user's shell sets up. A window opened from the Finder, the Dock or a menu
//! has only what the system gives every program, whose `PATH` lacks what profiles add:
//! most language servers, debuggers and agents would not be found.

use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};

/// How long a shell has to be ready: a slow profile takes seconds on a busy machine.
const PATIENCE: Duration = Duration::from_secs(10);

/// What is the shell's own, or its terminal's, and not for another program.
const ITS_OWN: [&str; 5] = ["_", "SHLVL", "PWD", "OLDPWD", "TERM"];

type Variables = Vec<(OsString, OsString)>;

/// The variables of the user's login shell if this was not started from a terminal,
/// which has them already, or why they cannot be had.
pub(crate) fn environment() -> Result<Variables, String> {
    let shell = env::var_os("SHELL").filter(|shell| Path::new(shell).is_absolute());
    match shell {
        Some(shell) if env::var_os("TERM").is_none() => read(Path::new(&shell), PATIENCE),
        _ => Ok(Variables::new()),
    }
}

/// Runs a shell as a terminal would, since `PATH` is as often set for those alone, and
/// reads what it has set. What its profile prints is told apart by a mark.
fn read(shell: &Path, patience: Duration) -> Result<Variables, String> {
    let failed = |why: &str| format!("cannot read the settings of {}: {why}", shell.display());
    let mark = format!("vyne-environment-{}", std::process::id());
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c"])
        .arg(format!(
            "echo; echo {mark}; /usr/bin/env -0; echo; echo {mark}"
        ))
        .current_dir(env::var_os("HOME").unwrap_or_else(|| "/".into()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|error| failed(&error.to_string()))?;
    let group = Pid::from_child(&child);
    let (send, said) = mpsc::channel();
    let out = child.stdout.take();
    thread::spawn(move || {
        let _ = send.send(out.and_then(|out| between(BufReader::new(out), mark.as_bytes())));
        let _ = child.wait();
    });
    match said.recv_timeout(patience) {
        Ok(Some(said)) => Ok(variables(&said)),
        Ok(None) => Err(failed("it ended without saying them")),
        Err(_) => {
            let _ = kill_process_group(group, Signal::KILL);
            Err(failed("it took too long"))
        }
    }
}

/// What is between two lines that are the mark. It is not read to the end, which does not
/// come while something a profile started has the output open.
fn between(from: impl BufRead, mark: &[u8]) -> Option<Vec<u8>> {
    let mut lines = from.split(b'\n').map_while(Result::ok);
    lines.find(|line| line == mark)?;
    let mut found = Vec::new();
    for line in lines {
        if line == mark {
            return Some(found);
        }
        found.extend(line);
        found.push(b'\n');
    }
    None
}

fn variables(said: &[u8]) -> Variables {
    said.split(|&byte| byte == 0)
        .filter_map(|one| {
            let equals = one.iter().position(|&byte| byte == b'=')?;
            let (name, value) = (&one[..equals], &one[equals + 1..]);
            let own = ITS_OWN.iter().any(|own| own.as_bytes() == name);
            let of = |bytes| OsStr::from_bytes(bytes).to_owned();
            (!own && !name.is_empty()).then(|| (of(name), of(value)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    use super::*;

    /// Reads from a shell that is this script, which gets the command as `$4`.
    fn from(test: &str, script: &str, patience: Duration) -> Result<Variables, String> {
        let name = format!("vyne-shell-{test}-{}", std::process::id());
        let path = env::temp_dir().join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let read = read(&path, patience);
        fs::remove_file(path).unwrap();
        read
    }

    #[test]
    fn what_a_profile_sets_is_read_past_what_it_prints_and_leaves_running() {
        let script = "echo welcome; export GREETING='one\ntwo=2' PATH=\"/mine:$PATH\"\n\
                      sleep 20 & eval \"$4\"";
        let started = Instant::now();
        let found = from("read", script, PATIENCE).unwrap();
        assert!(started.elapsed() < PATIENCE);
        let value = |name: &str| {
            let found = found.iter().find(|(one, _)| one == name);
            found.map(|(_, value)| value.to_str().unwrap())
        };
        assert_eq!(value("GREETING"), Some("one\ntwo=2"));
        assert!(value("PATH").unwrap().starts_with("/mine:"));
        assert_eq!(value("PWD"), None);
    }

    #[test]
    fn a_shell_that_hangs_or_fails_is_given_up() {
        let hung = from("hang", "sleep 20", Duration::from_millis(300)).unwrap_err();
        assert!(hung.contains("too long"), "{hung}");
        let failed = from("fail", "exit 1", PATIENCE).unwrap_err();
        assert!(failed.contains("without saying"), "{failed}");
        assert!(read(Path::new("/no/such/shell"), PATIENCE).is_err());
    }
}
