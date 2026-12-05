//! What outside programs may do through the server's API (M10): the grants the user
//! has given, kept in a file of the state directory that only they can read.
//!
//! The socket is the user's alone, so this holds programs that use the API to what
//! they were granted; it is not a sandbox against other programs the user runs.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use crate::file::state_directory;

/// One kind of thing a caller may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    /// List commands and buffers, and read their text.
    Read,
    /// Open files, edit buffers and undo those edits.
    Edit,
    /// Run a command line as a compilation.
    Run,
    /// Evaluate Scheme and run any command, which can do everything above.
    Eval,
}

impl Scope {
    const ALL: [Self; 4] = [Self::Read, Self::Edit, Self::Run, Self::Eval];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Run => "run",
            Self::Eval => "eval",
        }
    }
}

/// The scopes written as names with commas or spaces between them.
pub fn scopes(written: &str) -> Result<BTreeSet<Scope>, String> {
    written
        .split([',', ' '])
        .filter(|name| !name.is_empty())
        .map(|name| {
            let found = Scope::ALL.into_iter().find(|scope| scope.name() == name);
            found.ok_or_else(|| format!("no permission is named {name}: read, edit, run, eval"))
        })
        .collect()
}

/// What one caller was granted, under the token it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub name: String,
    pub scopes: BTreeSet<Scope>,
    pub token: String,
}

fn path() -> io::Result<PathBuf> {
    let state = state_directory().ok_or_else(|| io::Error::other("there is no state directory"))?;
    Ok(state.join("outside-access"))
}

/// The grants given; none if there is no file of them.
#[must_use]
pub fn grants() -> Vec<Grant> {
    let text = path().and_then(fs::read_to_string).unwrap_or_default();
    let parsed = text.lines().filter_map(|line| {
        let mut parts = line.splitn(3, '\t');
        let (token, allowed, name) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Grant {
            token: token.to_owned(),
            scopes: scopes(allowed).ok()?,
            name: name.to_owned(),
        })
    });
    parsed.collect()
}

fn keep(grants: &[Grant]) -> io::Result<()> {
    let path = path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let beside = path.with_extension("tmp");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&beside)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    for grant in grants {
        let allowed: Vec<&str> = grant.scopes.iter().map(|scope| scope.name()).collect();
        writeln!(
            file,
            "{}\t{}\t{}",
            grant.token,
            allowed.join(","),
            grant.name
        )?;
    }
    fs::rename(beside, path)
}

/// Grants `allowed` to the caller named `name`, in place of what it had, and gives the
/// new token it is to show.
pub fn grant(name: &str, allowed: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
        return Err("the name must be 1 to 64 characters on one line".to_owned());
    }
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|error| format!("cannot make a token: {error}"))?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut all = grants();
    all.retain(|grant| grant.name != name);
    all.push(Grant {
        name: name.to_owned(),
        scopes: scopes(allowed)?,
        token: token.clone(),
    });
    keep(&all).map_err(|error| format!("cannot keep the grant: {error}"))?;
    Ok(token)
}

/// Takes back what `name` was granted; false if it had nothing.
pub fn revoke(name: &str) -> Result<bool, String> {
    let mut all = grants();
    let before = all.len();
    all.retain(|grant| grant.name != name);
    keep(&all).map_err(|error| format!("cannot keep the grants: {error}"))?;
    Ok(all.len() != before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_permissions_are_read() {
        let both = scopes("read, edit").unwrap();
        assert_eq!(
            both.into_iter().collect::<Vec<_>>(),
            [Scope::Read, Scope::Edit]
        );
        assert!(scopes("root").is_err());
    }
}
