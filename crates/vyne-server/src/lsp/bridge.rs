//! Servers that work together: one's requests passed to a partner and the answers
//! passed back, and the finding of what one loads of another's.
//!
//! The one that asks waits for each answer, so each is given one, empty if the
//! partner cannot say.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{SHUTDOWN, Servers};

/// The most requests under way between servers at once.
const BETWEEN: usize = 1000;

/// A request of a server's that another is to answer.
struct Asking {
    /// The link of the one that asked, and what it calls the request.
    link: u64,
    number: Value,
    partner: String,
    /// The notification the answer goes back as.
    reply: String,
}

#[derive(Default)]
pub(super) struct Bridge {
    /// Those whose partners have not been given them, each with the command to run.
    held: Vec<(Asking, Value)>,
    /// Those a partner is working on, by the number asked under, with its link.
    sent: BTreeMap<u64, (u64, Asking)>,
}

impl Servers {
    /// Takes the notification by which a server has another answer, if `method` is
    /// the one its declaration names. Says whether it was.
    pub(super) fn forwarded(&mut self, link: u64, method: &str, params: &Value) -> bool {
        let of = |client: &&super::Client| client.link.as_ref().is_some_and(|l| l.id == link);
        let server = self.clients.iter().find(of).map(|client| &client.server);
        let Some(forward) = server.and_then(|server| server.forward.as_ref()) else {
            return false;
        };
        if forward.notification != method {
            return false;
        }
        let Some([number, command, argument]) = params[0].as_array().map(Vec::as_slice) else {
            return true;
        };
        let asking = Asking {
            link,
            number: number.clone(),
            partner: forward.partner.clone(),
            reply: forward.reply.clone(),
        };
        let run = json!({ "command": forward.command, "arguments": [command, argument] });
        match self.bridge.held.len() + self.bridge.sent.len() < BETWEEN {
            true => self.bridge.held.push((asking, run)),
            false => self.say_back(asking, Value::Null),
        }
        true
    }

    /// Gives partners that are ready what waits for them, and answers what none is
    /// left to.
    pub(super) fn pass_on(&mut self) {
        let gone: Vec<u64> = self
            .bridge
            .sent
            .iter()
            .filter(|(_, (partner, _))| !self.linked(*partner))
            .map(|(&id, _)| id)
            .collect();
        for id in gone {
            if let Some((_, asking)) = self.bridge.sent.remove(&id) {
                self.say_back(asking, Value::Null);
            }
        }
        for (asking, run) in std::mem::take(&mut self.bridge.held) {
            let of =
                |client: &&super::Client| client.link.as_ref().is_some_and(|l| l.id == asking.link);
            let Some(asker) = self.clients.iter().find(of) else {
                continue;
            };
            // The partner that has a document of the one that asks.
            let mut partners = self.clients.iter().enumerate().filter(|(_, one)| {
                let shared = |buffer| one.documents.contains_key(buffer);
                one.server.name == asking.partner && asker.documents.keys().any(shared)
            });
            let found = partners.next().map(|(index, one)| {
                let ready = one.link.is_some() && one.abilities.is_some();
                let coming = one.link.is_some() || one.retry.is_some();
                (index, ready, coming)
            });
            match found {
                Some((index, true, _)) => {
                    self.last += 1;
                    let id = SHUTDOWN + self.last;
                    if let Some(link) = &mut self.clients[index].link {
                        let method = "workspace/executeCommand";
                        link.send(&json!({
                            "jsonrpc": "2.0", "id": id, "method": method, "params": run,
                        }));
                        self.bridge.sent.insert(id, (link.id, asking));
                    }
                }
                Some((_, false, true)) => self.bridge.held.push((asking, run)),
                _ => self.say_back(asking, Value::Null),
            }
        }
    }

    /// Takes a partner's answer to what was passed to it, if that is what this is.
    pub(super) fn answered_between(&mut self, id: u64, message: &Value) -> bool {
        let Some((_, asking)) = self.bridge.sent.remove(&id) else {
            return false;
        };
        self.say_back(asking, message["result"]["body"].clone());
        true
    }

    fn linked(&self, link: u64) -> bool {
        let mut links = self.clients.iter().filter_map(|one| one.link.as_ref());
        links.any(|one| one.id == link)
    }

    fn say_back(&mut self, asking: Asking, body: Value) {
        let mut links = self.clients.iter_mut().filter_map(|one| one.link.as_mut());
        if let Some(link) = links.find(|one| one.id == asking.link) {
            link.notify(&asking.reply, json!([[asking.number, body]]));
        }
    }
}

/// How options name the directory of a package: the one a program on the path is
/// part of.
const PACKAGE: &str = "${package-of:";

/// The options with each `${package-of:program}` replaced by that directory.
pub(super) fn resolved(options: &str) -> Result<String, String> {
    placed(options, env::var_os("PATH").as_deref())
}

fn placed(options: &str, path: Option<&OsStr>) -> Result<String, String> {
    let mut parts = options.split(PACKAGE);
    let mut whole = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (program, rest) = part
            .split_once('}')
            .ok_or_else(|| format!("{PACKAGE} is not closed"))?;
        let found = package(program, path)
            .ok_or_else(|| format!("there is no package of a program {program} on the path"))?;
        // As it is written within a string of JSON.
        let written = Value::String(found.to_string_lossy().into_owned()).to_string();
        whole.push_str(&written[1..written.len() - 1]);
        whole.push_str(rest);
    }
    Ok(whole)
}

/// The nearest directory above what a program on the path really is that describes a
/// package.
fn package(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let mut places = env::split_paths(path?);
    let real = places.find_map(|place| fs::canonicalize(place.join(program)).ok())?;
    let above = real.ancestors().skip(1);
    let mut packages = above.filter(|directory| directory.join("package.json").is_file());
    packages.next().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_package_is_found_from_the_program_that_links_into_it() {
        let root = env::temp_dir().join(format!("vyne-package-{}", std::process::id()));
        let (bin, package) = (root.join("bin"), root.join("lib/the \"one\""));
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(package.join("bin")).unwrap();
        fs::write(package.join("package.json"), "{}").unwrap();
        fs::write(package.join("bin/run.js"), "").unwrap();
        symlink(package.join("bin/run.js"), bin.join("run")).unwrap();
        let path = Some(bin.as_os_str());

        let options = placed("{\"at\": \"${package-of:run}\"}", path).unwrap();
        let read: Value = serde_json::from_str(&options).unwrap();
        let real = fs::canonicalize(&package).unwrap();
        assert_eq!(read["at"].as_str(), real.to_str());
        assert!(placed("${package-of:absent}", path).is_err());
        assert!(placed("${package-of:run", path).is_err());
        assert_eq!(placed("{}", None).unwrap(), "{}");
        fs::remove_dir_all(root).unwrap();
    }
}
