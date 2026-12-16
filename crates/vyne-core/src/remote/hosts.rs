//! The machines Vyne remembers: hosts saved by name (`remote:NAME`) and the key file given
//! for a quick `ssh:user@host`. One small JSON file in the state directory, which holds no
//! password or passphrase: those stay with ssh-agent and the prompt. See
//! `docs/site/remote.md`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::{Name, word};

/// A machine kept. `name` is empty for one remembered from a quick `ssh:`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    #[serde(default)]
    pub name: String,
    /// `ssh`, or `tailscale` for `tailscale ssh`.
    pub method: String,
    pub host: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub port: Option<u16>,
    /// The private key ssh is given with `-i`, as a whole path.
    #[serde(default)]
    pub identity: String,
}

impl Host {
    /// The remote name of its home directory, `/method:user@host#port:`.
    #[must_use]
    pub fn place(&self) -> String {
        Name {
            method: self.method.clone(),
            user: (!self.user.is_empty()).then(|| self.user.clone()),
            host: self.host.clone(),
            port: self.port,
            path: String::new(),
        }
        .prefix()
    }

    /// What lists and `remote:` call it: its name, or its place for one remembered.
    #[must_use]
    pub fn key(&self) -> String {
        if self.name.is_empty() {
            self.place()
        } else {
            self.name.clone()
        }
    }
}

const FILE: &str = "remote-hosts.json";

/// The hosts as last read or written, with the file they came from.
static HOSTS: Mutex<Option<(PathBuf, Vec<Host>)>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    crate::state_directory().map(|directory| directory.join(FILE))
}

/// The hosts held for `path`, read from it unless they are held already.
fn held<'a>(held: &'a mut Option<(PathBuf, Vec<Host>)>, path: &PathBuf) -> &'a mut Vec<Host> {
    if held.as_ref().is_none_or(|(from, _)| from != path) {
        // A file that cannot be read is no hosts; it is not written over until a change.
        let hosts: Vec<Host> = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let hosts = hosts.into_iter().filter(|h| check(h).is_ok()).collect();
        *held = Some((path.clone(), hosts));
    }
    &mut held.as_mut().expect("just filled").1
}

/// The hosts kept, in the order they were added.
#[must_use]
pub fn hosts() -> Vec<Host> {
    let Some(path) = file() else {
        return Vec::new();
    };
    held(
        &mut HOSTS.lock().unwrap_or_else(PoisonError::into_inner),
        &path,
    )
    .clone()
}

/// Changes the hosts and keeps them, all under one lock, so that two changes at once
/// lose neither. Nothing is written if `edit` fails.
fn change<T>(edit: impl FnOnce(&mut Vec<Host>) -> Result<T, String>) -> Result<T, String> {
    let path = file().ok_or("there is no state directory to keep hosts in")?;
    let mut lock = HOSTS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut hosts = held(&mut lock, &path).clone();
    let out = edit(&mut hosts)?;
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_vec_pretty(&hosts).map_err(|e| e.to_string())?;
    // Beside it, then renamed over it: a crash leaves the old list whole.
    let new = path.with_extension("json.new");
    std::fs::write(&new, text).map_err(|e| format!("cannot keep the hosts: {e}"))?;
    std::fs::rename(&new, &path).map_err(|e| format!("cannot keep the hosts: {e}"))?;
    *lock = Some((path, hosts));
    Ok(out)
}

/// The key file as a whole path, `~/` taken from the home directory, if it is a file.
fn identity(text: &str) -> Result<String, String> {
    let text = text.trim();
    let path = match text.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").ok_or("there is no home")?).join(rest),
        None => PathBuf::from(text),
    };
    if !path.is_absolute() || text.chars().any(char::is_control) {
        return Err(format!("{text:?} is not the whole path of a key file"));
    }
    if !path.is_file() {
        return Err(format!("there is no key file at {}", path.display()));
    }
    // Picked from ~/.ssh beside the private key, the likeliest wrong answer.
    if path.extension().is_some_and(|e| e == "pub") {
        return Err(format!(
            "{} is a public key: give the private key beside it",
            path.display()
        ));
    }
    path.into_os_string()
        .into_string()
        .map_err(|_| "the key file's path is not text".to_owned())
}

/// Whether a host may be kept: names that no command line can take amiss.
fn check(host: &Host) -> Result<(), String> {
    let named = host.name.is_empty()
        || (host.name.len() <= 64
            && !host.name.starts_with(['-', '.'])
            && host
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')));
    if !named {
        return Err(format!(
            "{:?} is not a name for a host: use letters, digits, . _ and -",
            host.name
        ));
    }
    if !matches!(host.method.as_str(), "ssh" | "tailscale") {
        return Err(format!("{:?} is neither ssh nor tailscale", host.method));
    }
    if !word(&host.host) {
        return Err(format!("{:?} is not a host", host.host));
    }
    if !(host.user.is_empty() || word(&host.user)) {
        return Err(format!("{:?} is not a user", host.user));
    }
    if host.port == Some(0) {
        return Err("0 is not a port".to_owned());
    }
    Ok(())
}

/// Adds a host, or puts it in the place of the one kept under `key`. Its key file must be
/// there. Says why it cannot.
pub fn save(key: &str, mut host: Host) -> Result<Host, String> {
    host.name = host.name.trim().to_owned();
    host.host = host.host.trim().to_owned();
    host.user = host.user.trim().to_owned();
    if host.name.is_empty() {
        return Err("a host needs a name, for remote:NAME".to_owned());
    }
    check(&host)?;
    if host.identity.trim().is_empty() {
        host.identity.clear();
    } else {
        host.identity = identity(&host.identity)?;
    }
    change(|hosts| {
        if hosts.iter().any(|h| h.name == host.name && h.key() != key) {
            return Err(format!("there is already a host named {}", host.name));
        }
        match hosts.iter().position(|h| h.key() == key) {
            Some(at) => hosts[at] = host.clone(),
            None => hosts.push(host.clone()),
        }
        Ok(host)
    })
}

/// Forgets the host kept under `key`. Whether there was one.
pub fn remove(key: &str) -> Result<bool, String> {
    if !hosts().iter().any(|h| h.key() == key) {
        return Ok(false);
    }
    change(|hosts| {
        let before = hosts.len();
        hosts.retain(|h| h.key() != key);
        Ok(hosts.len() < before)
    })
}

/// The machine of a remote name, without the path.
fn place_of(name: &Name) -> String {
    Name {
        path: String::new(),
        ..name.clone()
    }
    .prefix()
}

/// Remembers the key file for the machine of a remote name: in the hosts that reach it,
/// or as a host of its own with no name. Returns the whole path kept.
pub fn remember(name: &Name, key_file: &str) -> Result<String, String> {
    let path = identity(key_file)?;
    let place = place_of(name);
    change(|hosts| {
        let mut found = false;
        for host in hosts.iter_mut().filter(|h| h.place() == place) {
            host.identity.clone_from(&path);
            found = true;
        }
        if !found {
            let host = Host {
                method: name.method.clone(),
                host: name.host.clone(),
                user: name.user.clone().unwrap_or_default(),
                port: name.port,
                identity: path.clone(),
                ..Host::default()
            };
            check(&host)?;
            hosts.push(host);
        }
        Ok(path)
    })
}

/// The key file kept for the machine of a remote name, if any. Only for ssh: `tailscale
/// ssh` logs in as the tailnet allows.
#[must_use]
pub(super) fn identity_of(name: &Name) -> Option<String> {
    if name.method != "ssh" {
        return None;
    }
    let place = place_of(name);
    hosts()
        .into_iter()
        .find(|h| h.place() == place && !h.identity.is_empty())
        .map(|h| h.identity)
}

/// Whether the prompt of a command takes text typed as `ssh:user@host` or `remote:NAME`
/// though nothing it lists matches: only those that open what is typed, not every list.
pub fn takes_place(command: &str, text: &str) -> bool {
    let text = text.trim();
    matches!(
        command,
        "execute-extended-command" | "project-switch-project"
    ) && ["ssh:", "remote:", "/remote:"]
        .iter()
        .any(|form| text.starts_with(form))
}

/// The remote name that a place typed as `ssh:user@host[:port]`, `remote:NAME[:path]`, or a
/// file prompt's `/ssh:user@host` (no path yet) stands for; `None` for any other text,
/// which is a name of its own. `ssh:` with no port takes the one remembered for that
/// user and host. A `remote:` name that is not kept is an error.
pub fn target(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if let Some(rest) = text
        .strip_prefix("remote:")
        .or_else(|| text.strip_prefix("/remote:"))
    {
        let (name, path) = rest.split_once(':').unwrap_or((rest, ""));
        let host = hosts()
            .into_iter()
            .find(|h| !h.name.is_empty() && h.name == name)
            .ok_or_else(|| format!("there is no remote host named {name:?}"))?;
        return Ok(Some(format!("{}{path}", host.place())));
    }
    // `/ssh:user@host`, which a file prompt makes of `ssh:` typed: its home.
    for method in ["ssh", "tailscale"] {
        if let Some(rest) = text.strip_prefix(&format!("/{method}:")) {
            if rest.contains(':') {
                return Ok(None);
            }
            let name = format!("/{method}:{rest}:");
            return match Name::parse(&name) {
                Some(_) => Ok(Some(name)),
                None => Err(format!("{text:?} is not a machine")),
            };
        }
    }
    let Some(rest) = text.strip_prefix("ssh:") else {
        return Ok(None);
    };
    // `user@host:22`: a port; `user@host:/path` or `user@host:dir`: a path.
    let (at, after) = rest.split_once(':').unwrap_or((rest, ""));
    let (port, path) = match after.parse::<u16>() {
        Ok(port) => (Some(port), ""),
        Err(_) => (None, after),
    };
    let name = Name::parse(&format!("/ssh:{at}:{path}"))
        .ok_or_else(|| format!("{text:?} is not ssh:user@host"))?;
    let port = port.or(name.port).or_else(|| {
        hosts()
            .into_iter()
            .find(|h| {
                h.method == "ssh"
                    && h.host == name.host
                    && h.user == name.user.clone().unwrap_or_default()
            })
            .and_then(|h| h.port)
    });
    let name = Name { port, ..name };
    Ok(Some(name.at(&name.path).to_string_lossy().into_owned()))
}

/// Whether ssh's complaint means the machine wants a key it was not given.
#[must_use]
pub fn wants_key(said: &str) -> bool {
    let lower = said.to_lowercase();
    lower.contains("permission denied (publickey")
        || lower.contains("too many authentication failures")
}

/// The machine whose login wanted a key, for the editor to ask about.
static WANTED: Mutex<Option<Name>> = Mutex::new(None);
static ASK: AtomicBool = AtomicBool::new(false);

/// Has the editor asked for a key file for the machine of `name`, as a refused login does.
#[doc(hidden)]
pub fn want_key(name: &Name) {
    *WANTED.lock().unwrap_or_else(PoisonError::into_inner) = Some(name.clone());
    ASK.store(true, Ordering::SeqCst);
}

/// Whether a login has wanted a key since this was last asked: the server then has the
/// editor ask for one.
#[must_use]
pub fn key_question() -> bool {
    ASK.swap(false, Ordering::SeqCst)
}

/// The remote name whose login wanted a key, taken once.
#[must_use]
pub fn key_wanted() -> Option<Name> {
    WANTED.lock().unwrap_or_else(PoisonError::into_inner).take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let directory = std::env::temp_dir().join(format!("vyne-hosts-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&directory);
            crate::keep_state_in(directory);
        });
    }

    fn text(path: &std::path::Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn places_typed_become_remote_names() {
        state();
        let of = |typed| target(typed).unwrap();
        assert_eq!(
            of("ssh:root@1.2.3.4"),
            Some("/ssh:root@1.2.3.4:".to_owned())
        );
        assert_eq!(
            of("ssh:root@1.2.3.4:2222"),
            Some("/ssh:root@1.2.3.4#2222:".to_owned())
        );
        assert_eq!(of("ssh:box:/etc"), Some("/ssh:box:/etc".to_owned()));
        assert_eq!(
            of("/ssh:root@1.2.3.4"),
            Some("/ssh:root@1.2.3.4:".to_owned())
        );
        // A name with its path is a name already: `22` is a file in the home there.
        assert_eq!(of("/ssh:host:22"), None);
        assert_eq!(of("/home/me/file"), None);
        assert!(target("ssh:-oProxyCommand=x").is_err());
        assert!(target("remote:nowhere-at-all").is_err());
    }

    #[test]
    fn hosts_are_kept_and_reached_by_name() {
        state();
        let key = std::env::temp_dir().join(format!("vyne-key-{}", std::process::id()));
        std::fs::write(&key, "not a key").unwrap();
        let host = Host {
            name: "work".to_owned(),
            method: "ssh".to_owned(),
            host: "10.0.0.4".to_owned(),
            user: "root".to_owned(),
            port: Some(2200),
            identity: text(&key),
        };
        save("", host.clone()).unwrap();
        assert!(hosts().contains(&host));
        assert_eq!(
            target("remote:work").unwrap(),
            Some("/ssh:root@10.0.0.4#2200:".to_owned())
        );
        // The port is remembered for the next quick ssh: to the same user and host.
        assert_eq!(
            target("ssh:root@10.0.0.4").unwrap(),
            Some("/ssh:root@10.0.0.4#2200:".to_owned())
        );
        let name = Name::parse("/ssh:root@10.0.0.4#2200:/srv").unwrap();
        assert_eq!(identity_of(&name), Some(text(&key)));
        let argv = super::super::argv(&name, false, "true").unwrap();
        assert!(argv.windows(2).any(|w| w[0] == "-i" && w[1] == text(&key)));
        // tailscale ssh logs in as the tailnet allows: no key is given to it.
        let tail = Host {
            name: "tail".to_owned(),
            method: "tailscale".to_owned(),
            ..host.clone()
        };
        save("", tail).unwrap();
        let there = Name::parse("/tailscale:root@10.0.0.4#2200:").unwrap();
        let argv = super::super::argv(&there, false, "true").unwrap();
        assert!(!argv.iter().any(|word| word == "-i"));
        assert!(remove("tail").unwrap());
        let twin = Host {
            identity: String::new(),
            ..host.clone()
        };
        assert!(save("", twin).is_err(), "two hosts of one name");
        let bad = Host {
            name: "x".to_owned(),
            host: "-oEvil".to_owned(),
            ..host
        };
        assert!(save("", bad).is_err());
        assert!(remove("work").unwrap());
        assert!(!hosts().iter().any(|h| h.name == "work"));
        // A quick ssh: remembers its key as a host with no name.
        let quick = Name::parse("/ssh:me@box:").unwrap();
        remember(&quick, &text(&key)).unwrap();
        assert_eq!(identity_of(&quick), Some(text(&key)));
        assert!(remember(&quick, "/no/such/key").is_err());
        let public = key.with_extension("pub");
        std::fs::write(&public, "ssh-ed25519 AAAA not a key").unwrap();
        assert!(remember(&quick, &text(&public)).is_err(), "a public key");
        assert!(remove("/ssh:me@box:").unwrap());
    }

    #[test]
    fn only_prompts_that_open_a_place_take_one_typed() {
        assert!(takes_place("execute-extended-command", "ssh:me@192.0.2.7"));
        assert!(takes_place("project-switch-project", " remote:work"));
        assert!(!takes_place("execute-extended-command", "sshx"));
        assert!(!takes_place("load-theme", "ssh:me@192.0.2.7"));
    }

    #[test]
    fn a_refused_key_is_told_from_other_failures() {
        assert!(wants_key("root@1.2.3.4: Permission denied (publickey)."));
        assert!(wants_key(
            "Received disconnect: Too many authentication failures"
        ));
        assert!(!wants_key(
            "ssh: connect to host x port 22: Connection refused"
        ));
    }
}
