//! The hosts kept for `remote:NAME` and the key files of quick `ssh:` connections, as
//! Scheme sees them. The store and its checks are `vyne_core::remote::hosts`; the panel and
//! the commands are `remote.scm`. See `docs/site/remote.md`.

use vyne_core::remote::Name;
use vyne_core::remote::hosts::{self, Host};

/// The remote name a place typed stands for, or `#f` for text that is a name already.
pub fn remote_target(text: String) -> Result<Option<String>, String> {
    hosts::target(&text)
}

/// The machine of a place on ssh or tailscale, as its home there (`/ssh:user@host#port:`)
/// and what its workspace is called: a kept host's name, else `user@host`. `None` for a
/// place of this machine or of a forge, which has no shell.
pub fn remote_machine(place: String) -> Option<Vec<String>> {
    let name = Name::parse(&place).filter(|n| matches!(n.method.as_str(), "ssh" | "tailscale"))?;
    let home = Name {
        path: String::new(),
        ..name.clone()
    }
    .prefix();
    let called = hosts::hosts()
        .into_iter()
        .find(|h| !h.name.is_empty() && h.place() == home)
        .map_or_else(
            || {
                name.user
                    .map_or(name.host.clone(), |u| format!("{u}@{}", name.host))
            },
            |h| h.name,
        );
    Some(vec![home, called])
}

/// The hosts kept, each as its key, name, transport, user, host, port and key file.
pub fn remote_saved_hosts() -> Vec<Vec<String>> {
    hosts::hosts()
        .into_iter()
        .map(|h| {
            let port = h.port.map_or(String::new(), |p| p.to_string());
            vec![h.key(), h.name, h.method, h.user, h.host, port, h.identity]
        })
        .collect()
}

/// Saves a host in the place of the one kept under `key` ("" for a new one). Returns its
/// key.
pub fn remote_host_save(
    key: String,
    name: String,
    method: String,
    user: String,
    host: String,
    port: String,
    identity: String,
) -> Result<String, String> {
    let port = match port.trim() {
        "" => None,
        typed => Some(
            typed
                .parse::<u16>()
                .map_err(|_| format!("{typed:?} is not a port"))?,
        ),
    };
    let host = Host {
        name,
        method,
        host,
        user,
        port,
        identity,
    };
    hosts::save(&key, host).map(|h| h.key())
}

/// Forgets the host kept under `key`. Whether there was one.
pub fn remote_host_remove(key: String) -> Result<bool, String> {
    hosts::remove(&key)
}

/// The remote name whose login wanted a key file, taken once, with the folder to look for
/// one in (`~/.ssh/` as a whole path); `#f` if none did.
pub fn remote_key_wanted() -> Option<Vec<String>> {
    let name = hosts::key_wanted()?;
    let folder = std::env::var("HOME").map_or("/".to_owned(), |home| format!("{home}/.ssh/"));
    Some(vec![
        name.at(&name.path).to_string_lossy().into_owned(),
        folder,
    ])
}

/// Keeps a key file for the machine of a remote name. Returns its whole path.
pub fn remote_key_remember(name: String, key_file: String) -> Result<String, String> {
    let name = Name::parse(&name).ok_or_else(|| format!("{name:?} is not on another machine"))?;
    hosts::remember(&name, &key_file)
}
