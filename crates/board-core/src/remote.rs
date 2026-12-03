//! A remote host the board reaches over the system's OpenSSH.

use serde::{Deserialize, Serialize};

/// How to authenticate. Passwords are never stored: with `Default`, OpenSSH uses the
/// user's own configuration, keys and agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "path", rename_all = "snake_case")]
pub enum Auth {
    /// Whatever the user's `ssh_config`, agent and default keys say.
    #[default]
    Default,
    /// This private key file.
    Key(String),
}

/// SSH config of one remote: host, port, user, auth and an optional jump host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub auth: Auth,
    /// As `ssh -J` takes it: `[user@]host[:port]`.
    #[serde(default)]
    pub jump: Option<String>,
}

impl Remote {
    /// Whether the fields are fit to hand to `ssh` as arguments: none empty, none
    /// starting with `-` (which `ssh` would read as an option) and no whitespace.
    pub fn check(&self) -> Result<(), String> {
        let texts = [
            ("name", Some(&self.name)),
            ("host", Some(&self.host)),
            ("user", self.user.as_ref()),
            ("jump host", self.jump.as_ref()),
        ];
        for (what, text) in texts {
            let Some(text) = text else { continue };
            if text.is_empty() || text.starts_with('-') || text.chars().any(char::is_whitespace) {
                return Err(format!(
                    "the {what} is empty, starts with `-` or has spaces"
                ));
            }
        }
        if let Auth::Key(path) = &self.auth
            && (path.is_empty() || path.starts_with('-'))
        {
            return Err("the key file is empty or starts with `-`".to_owned());
        }
        if self.port == Some(0) {
            return Err("the port is 0".to_owned());
        }
        Ok(())
    }
}
