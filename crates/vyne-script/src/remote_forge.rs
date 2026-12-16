//! Reading a repository on GitHub or GitLab without cloning it (M23): names such as
//! `/github:owner/repo:/path`, with `ref@` before the repository for a branch, tag or
//! commit. The user's own `gh` and `glab` ask the API with their logins, and are never
//! prompted. Nothing can be written, and no shell or program runs there.

use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use vyne_core::remote::{At, Name};

use crate::repository;

/// The largest answer taken.
const MOST: usize = 16 << 20;
const PATIENCE: Duration = Duration::from_secs(30);

/// An entry of a directory: its name, whether it is a directory, and its size if told.
pub struct Entry {
    pub name: String,
    pub directory: bool,
    pub size: u64,
}

/// What asks a forge's tool: the program and its arguments, to what it prints.
type Ask<'a> = &'a dyn Fn(&str, &[String]) -> Result<Vec<u8>, String>;

fn tool(program: &str, arguments: &[String]) -> Result<Vec<u8>, String> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GLAB_NO_PROMPT", "1")
        // `glab` would else take its host from the repository it is run in.
        .current_dir(std::env::temp_dir());
    repository::run(command, MOST, PATIENCE)
}

/// Everything but what a URL takes as it is, and `/` if `parts`.
fn encoded(text: &str, parts: bool) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b) || (parts && b == b'/');
    text.bytes()
        .map(|b| match plain(b) {
            true => char::from(b).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect()
}

/// The path in the repository: no `/` at either end, and nothing that climbs out of it.
fn within(name: &Name) -> Result<&str, String> {
    let path = name.path.trim_matches('/');
    match path.split('/').any(|part| part == "." || part == "..") {
        true => Err("a path in a repository has no . or .. in it".to_owned()),
        false => Ok(path),
    }
}

/// The host and the repository: a first part with a dot, before at least two more, is a
/// host other than the one the tool uses by default.
fn hosted(text: &str) -> (Option<&str>, &str) {
    match text.split_once('/') {
        Some((host, rest)) if host.contains('.') && rest.contains('/') => (Some(host), rest),
        _ => (None, text),
    }
}

/// `api`, the host if one is named, the options, then what is asked for.
fn arguments(host: Option<&str>, more: &[&str], url: &str) -> Vec<String> {
    let mut arguments = vec!["api"];
    if let Some(host) = host {
        arguments.extend(["--hostname", host]);
    }
    arguments.extend(more);
    arguments.push(url);
    arguments.into_iter().map(str::to_owned).collect()
}

fn missing(error: &str) -> bool {
    error.contains("404")
}

/// What is at a name, with the files of a directory.
enum Found {
    Nothing,
    Directory(Vec<Entry>),
    File(Vec<u8>),
}

fn entries(listed: &[Value], directory: &str) -> Vec<Entry> {
    listed
        .iter()
        .filter_map(|entry| {
            let name = entry["name"].as_str()?;
            // Names from the other side are names and nothing else.
            let fine = !matches!(name, "" | "." | "..")
                && !name.chars().any(|c| c == '/' || c.is_control());
            fine.then(|| Entry {
                name: name.to_owned(),
                directory: entry["type"].as_str() == Some(directory),
                size: entry["size"].as_u64().unwrap_or(0),
            })
        })
        .collect()
}

fn github(name: &Name, ask: Ask) -> Result<Found, String> {
    let path = within(name)?;
    let (host, repository) = hosted(&name.host);
    let mut url = format!("repos/{repository}/contents/{}", encoded(path, true));
    if let Some(reference) = &name.user {
        url.push_str(&format!("?ref={}", encoded(reference, false)));
    }
    let api = |more: &[&str]| ask("gh", &arguments(host, more, &url));
    let said = match api(&[]) {
        Ok(said) => said,
        Err(why) if missing(&why) && !path.is_empty() => return Ok(Found::Nothing),
        Err(why) => return Err(why),
    };
    match serde_json::from_slice(&said).map_err(|why| why.to_string())? {
        Value::Array(listed) => Ok(Found::Directory(entries(&listed, "dir"))),
        about if about["type"] == "file" => {
            api(&["-H", "Accept: application/vnd.github.raw+json"]).map(Found::File)
        }
        _ => Err("only files and directories of a repository can be read".to_owned()),
    }
}

fn gitlab(name: &Name, ask: Ask) -> Result<Found, String> {
    let path = within(name)?;
    let (host, repository) = hosted(&name.host);
    let project = encoded(repository, false);
    let reference = encoded(name.user.as_deref().unwrap_or("HEAD"), false);
    let api = |url: String, more: &[&str]| ask("glab", &arguments(host, more, &url));
    if !path.is_empty() {
        let file = encoded(path, false);
        let url = format!("projects/{project}/repository/files/{file}/raw?ref={reference}");
        match api(url, &[]) {
            Ok(bytes) => return Ok(Found::File(bytes)),
            Err(why) if missing(&why) => {}
            Err(why) => return Err(why),
        }
    }
    let url = format!(
        "projects/{project}/repository/tree?per_page=100&ref={reference}&path={}",
        encoded(path, false)
    );
    let said = match api(url, &["--paginate"]) {
        Ok(said) => said,
        Err(why) if missing(&why) && !path.is_empty() => return Ok(Found::Nothing),
        Err(why) => return Err(why),
    };
    // One array for each page.
    let mut listed = Vec::new();
    for page in serde_json::Deserializer::from_slice(&said).into_iter::<Vec<Value>>() {
        listed.extend(page.map_err(|why| why.to_string())?);
    }
    Ok(match listed.is_empty() && !path.is_empty() {
        true => Found::Nothing,
        false => Found::Directory(entries(&listed, "tree")),
    })
}

fn find(name: &Name, ask: Ask) -> Result<Found, String> {
    match name.method.as_str() {
        "github" => github(name, ask),
        _ => gitlab(name, ask),
    }
}

/// As `vyne_core::remote::read`, for a repository on a forge.
pub fn read(name: &Name) -> Result<(std::path::PathBuf, At), String> {
    let at = match find(name, &tool)? {
        Found::Nothing => At::Nothing,
        Found::Directory(_) => At::Directory,
        Found::File(bytes) => At::File(bytes),
    };
    let path = within(name)?;
    Ok((name.at(&format!("/{path}")), at))
}

/// What is in a directory of a repository on a forge, none if there is no such one.
pub fn list(name: &Name) -> Result<Vec<Entry>, String> {
    match find(name, &tool)? {
        Found::Directory(entries) => Ok(entries),
        Found::Nothing => Ok(Vec::new()),
        Found::File(_) => Err("it is not a directory".to_owned()),
    }
}

/// What the file prompt offers at `/`: the hosts of the user's ssh config, the machines
/// of their tailnet, the hosts kept for `remote:NAME` (as the names they stand for) and
/// their GitHub login. Each is a directory's name, without the `/`.
pub fn machines() -> Vec<String> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let text = |path: &str| std::fs::read_to_string(home.join(path)).unwrap_or_default();
    let mut status = Command::new("tailscale");
    status.args(["status", "--json"]);
    // No tailscale, or one that does not answer, is no machines of its.
    let status = repository::run(status, MOST, Duration::from_secs(2)).unwrap_or_default();
    let mut found = offered(&text(".ssh/config"), &status, &text(".config/gh/hosts.yml"));
    let kept = vyne_core::remote::hosts::hosts().into_iter();
    found.extend(
        kept.filter(|h| !h.name.is_empty())
            .map(|h| h.place()[1..].to_owned()),
    );
    found.sort();
    found.dedup();
    found
}

fn offered(ssh: &str, tailscale: &[u8], gh: &str) -> Vec<String> {
    let hosts = ssh.lines().filter_map(|line| {
        let (key, rest) = line.trim().split_once([' ', '\t', '='])?;
        key.eq_ignore_ascii_case("host").then_some(rest)
    });
    let hosts = hosts
        .flat_map(str::split_whitespace)
        .filter(|host| !host.contains(['*', '?', '!']))
        .map(|host| format!("ssh:{host}:"));
    let status: Value = serde_json::from_slice(tailscale).unwrap_or(Value::Null);
    let peers = status["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|all| all.values());
    // Phones and televisions take no shell.
    let peers =
        peers.filter(|peer| !matches!(peer["OS"].as_str(), Some("iOS" | "android" | "tvOS")));
    let peers = peers.filter_map(|peer| {
        let host = peer["DNSName"].as_str()?.split('.').next()?;
        Some(format!("tailscale:{host}:"))
    });
    let mut found: Vec<String> = hosts.chain(peers).collect();
    // A name from a file or a program is offered only if it reads as one.
    found.retain(|name| Name::parse(&format!("/{name}")).is_some());
    let github = gh.lines().skip_while(|line| *line != "github.com:").skip(1);
    let login = github
        .take_while(|line| line.starts_with(' '))
        .find_map(|line| line.trim().strip_prefix("user: "));
    found.extend(login.map(|login| format!("github:{login}")));
    found.sort();
    found.dedup();
    found
}

/// The repositories (`name:`) and subgroups (`name`) after `/github:owner/` or
/// `/gitlab:group/`, none if `directory` is not such a beginning of a name.
pub fn repositories(directory: &str) -> Option<Result<Vec<String>, String>> {
    owned(directory, &tool)
}

fn owned(directory: &str, ask: Ask) -> Option<Result<Vec<String>, String>> {
    let (method, owner) = directory
        .strip_prefix('/')?
        .strip_suffix('/')?
        .split_once(':')?;
    // Not an option to the tool, not a climb, and no repository named yet.
    let owner_like = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
    if !matches!(method, "github" | "gitlab")
        || owner.is_empty()
        || owner.starts_with(['-', '.', '/'])
        || owner.contains("..")
        || !owner.chars().all(owner_like)
    {
        return None;
    }
    let named = |said: &[u8], key: &str, end: &str| -> Result<Vec<String>, String> {
        let mut found = Vec::new();
        // One array for each page.
        for page in serde_json::Deserializer::from_slice(said).into_iter::<Vec<Value>>() {
            let page = page.map_err(|why| why.to_string())?;
            let names = page.iter().filter_map(|one| one[key].as_str());
            let fine =
                |name: &&str| !name.is_empty() && name.chars().all(|c| owner_like(c) && c != '/');
            found.extend(names.filter(fine).map(|name| format!("{name}{end}")));
        }
        Ok(found)
    };
    Some((|| {
        if method == "github" {
            let said = ask(
                "gh",
                &["repo", "list", owner, "--limit", "1000", "--json", "name"].map(str::to_owned),
            )?;
            return named(&said, "name", ":");
        }
        let (host, group) = match owner.split_once('/') {
            Some((host, group)) if host.contains('.') => (Some(host), group),
            _ => (None, owner),
        };
        let group = encoded(group, false);
        let api = |what: String| ask("glab", &arguments(host, &["--paginate"], &what));
        match api(format!("groups/{group}/projects?per_page=100")) {
            Ok(said) => {
                let mut found = named(&said, "path", ":")?;
                let groups = api(format!("groups/{group}/subgroups?per_page=100"))?;
                found.extend(named(&groups, "path", "")?);
                Ok(found)
            }
            // Not a group: a person.
            Err(why) if missing(&why) => named(
                &api(format!("users/{group}/projects?per_page=100"))?,
                "path",
                ":",
            ),
            Err(why) => Err(why),
        }
    })())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_asked_of_the_api_and_names_are_encoded() {
        let name = Name::parse("/github:feature/x@o/r:/a b/c?d").unwrap();
        let ask = |program: &str, arguments: &[String]| {
            assert_eq!(program, "gh");
            let url = arguments.last().unwrap();
            assert_eq!(url, "repos/o/r/contents/a%20b/c%3Fd?ref=feature%2Fx");
            match arguments.len() {
                2 => Ok(br#"{"type":"file"}"#.to_vec()),
                _ => Ok(b"raw".to_vec()),
            }
        };
        assert!(matches!(find(&name, &ask), Ok(Found::File(b)) if b == b"raw"));
        let gone = |_: &str, _: &[String]| Err("gh: Not Found (HTTP 404)".to_owned());
        assert!(matches!(find(&name, &gone), Ok(Found::Nothing)));

        let name = Name::parse("/gitlab:group/sub/project:/").unwrap();
        let ask = |program: &str, arguments: &[String]| {
            assert_eq!(program, "glab");
            let url = arguments.last().unwrap();
            assert!(url.starts_with("projects/group%2Fsub%2Fproject/repository/tree?"));
            Ok(br#"[{"name":"src","type":"tree"}][{"name":"a/b","type":"blob"}]"#.to_vec())
        };
        let Ok(Found::Directory(listed)) = find(&name, &ask) else {
            panic!("a directory");
        };
        assert_eq!(listed.len(), 1, "a name with a / is left out");
        assert!(listed[0].directory && listed[0].name == "src");
        let climbing = Name::parse("/github:o/r:/../x").unwrap();
        assert!(find(&climbing, &gone).is_err());
    }

    #[test]
    fn machines_logins_and_repositories_are_offered() {
        let ssh = "Host *\n  User x\nHost web db\nhost=box\nHost -o !no\n";
        let tailnet = br#"{"Peer":{"k":{"DNSName":"vps.tail1.ts.net."},"p":{"DNSName":"phone.t.ts.net.","OS":"iOS"}}}"#;
        let gh = "other.host:\n    user: no\ngithub.com:\n    users:\n    user: me\n";
        assert_eq!(
            offered(ssh, tailnet, gh),
            [
                "github:me",
                "ssh:box:",
                "ssh:db:",
                "ssh:web:",
                "tailscale:vps:"
            ]
        );

        let ask = |_: &str, arguments: &[String]| {
            assert_eq!(arguments[2], "me");
            Ok(br#"[{"name":"vyne"},{"name":"a/b"}]"#.to_vec())
        };
        assert_eq!(
            owned("/github:me/", &ask),
            Some(Ok(vec!["vyne:".to_owned()]))
        );
        let person = |_: &str, arguments: &[String]| match arguments.last().unwrap() {
            url if url.starts_with("groups/") => Err("404 Not Found".to_owned()),
            _ => Ok(br#"[{"path":"tool"}]"#.to_vec()),
        };
        assert_eq!(
            owned("/gitlab:me/", &person),
            Some(Ok(vec!["tool:".to_owned()]))
        );
        for not in ["/", "/github:", "/github:-x/", "/github:o/r:/", "/tmp/"] {
            assert!(owned(not, &ask).is_none(), "{not}");
        }
    }

    #[test]
    #[ignore = "asks github.com and gitlab.com with the user's gh and glab"]
    fn a_public_repository_is_read() {
        let name = Name::parse("/github:rust-lang/rustlings:/README.md").unwrap();
        assert!(matches!(read(&name), Ok((_, At::File(_)))));
        let top = Name::parse("/github:rust-lang/rustlings:/").unwrap();
        assert!(list(&top).unwrap().iter().any(|e| e.name == "README.md"));
        let name = Name::parse("/gitlab:gitlab.com/gitlab-org/cli:/README.md").unwrap();
        assert!(matches!(read(&name), Ok((_, At::File(_)))));
        let top = Name::parse("/gitlab:gitlab.com/gitlab-org/cli:/").unwrap();
        assert!(list(&top).unwrap().iter().any(|e| e.name == "README.md"));
    }
}
