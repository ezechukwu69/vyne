//! Code review on a forge (R1a, the reading half): the `Forge` trait, GitHub's backend,
//! the choice of forge from a repository's remote, and where its token comes from.
//! The review screens only use the trait. See `docs/features/forge.md`.
//!
//! Everything a forge says is untrusted: every string is cleaned of escapes and control
//! characters as it is read (see [`clean`]), nothing is evaluated, and nothing it names
//! (an image, a link) is fetched. The reading half sends only GETs and GraphQL queries.
//! The writes (R1b) are sent only by the calls the user's own key presses make: submitting
//! a pending review (kept in a file, see `pending.rs`), resolving a thread, marking a file
//! viewed.

use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::http::{self, Options, Response};
use crate::pending::{self, Pending};
use crate::{repository, vcs};

/// The most files and commits read, which a pull request past them is told of.
pub(crate) const MOST_FILES: usize = 3000;
pub(crate) const MOST_COMMITS: usize = 250;
pub(crate) const MOST_THREADS: usize = 1000;
/// The most lines of patches drawn in all: a file past them is shown as a heading.
const SHOWN_LINES: usize = 20_000;
const SERVICE: &str = "vyne-forge";
pub(crate) const REQUEST: Options = Options {
    timeout: Duration::from_secs(30),
    max_bytes: 32 << 20,
};

/// A repository on a forge, as its remote names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Repo {
    pub host: String,
    /// More than one name for a forge that nests groups.
    pub owner: String,
    pub name: String,
}

#[derive(Debug, Default)]
pub(crate) struct Check {
    pub name: String,
    /// The conclusion of a finished check ("success", "failure"...), else its status
    /// ("queued", "in_progress").
    pub state: String,
    /// What its log is asked by (a check run's or a job's number); empty if it has none.
    pub id: String,
    /// Its page on the forge, or empty.
    pub url: String,
    /// How many seconds it ran, or empty if the forge does not say.
    pub seconds: String,
}

/// Someone asked to review, or who has: "approved", "changes" (asked for changes) or
/// "requested" (asked, and has not answered since).
/// The sha of your last review, and each reviewer's login and state.
type Reviews = (Option<String>, Vec<(String, String)>);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reviewer {
    pub login: String,
    pub state: String,
}

/// Whether the pull request can be merged, in the forge's own words: "ready", "blocked" or
/// "unknown" (the forge has not worked it out yet).
#[derive(Debug, Default)]
pub(crate) struct Merge {
    pub state: String,
    pub words: String,
}

#[derive(Debug)]
pub(crate) struct CommitInfo {
    pub sha: String,
    pub subject: String,
    pub author: String,
}

/// A pull request's header.
#[derive(Debug, Default)]
pub(crate) struct Pull {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub author: String,
    /// "open", "closed" or "merged".
    pub state: String,
    pub draft: bool,
    pub base_ref: String,
    pub base_sha: String,
    /// Where the merge base starts, which GitLab places a comment against; none for GitHub.
    pub start_sha: String,
    pub head_ref: String,
    pub head_sha: String,
    pub url: String,
    pub checks: Vec<Check>,
    pub commits: Vec<CommitInfo>,
    /// The head of the signed-in user's latest review, if they made one.
    pub reviewed_sha: Option<String>,
    pub reviewers: Vec<Reviewer>,
    pub labels: Vec<String>,
    pub merge: Merge,
    /// What could not be read or was cut short, said to the reader.
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct ChangedFile {
    pub path: String,
    pub previous: String,
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
    /// The unified diff from its first `@@`; none for a binary file or a diff too large.
    pub patch: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Comment {
    pub author: String,
    pub body: String,
    pub created: String,
    /// The forge's number of the comment, which a reply names.
    pub number: u64,
}

#[derive(Debug)]
pub(crate) struct Thread {
    pub id: String,
    pub path: String,
    /// The line in the file as it is now ("RIGHT") or was ("LEFT"); none when the
    /// thread is outdated.
    pub line: Option<u64>,
    pub start_line: Option<u64>,
    pub side: String,
    pub outdated: bool,
    pub resolved: bool,
    pub comments: Vec<Comment>,
}

/// How a review is submitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Comment,
    Approve,
    RequestChanges,
}

impl Event {
    pub(crate) fn parse(text: &str) -> Result<Event, String> {
        match text {
            "comment" => Ok(Event::Comment),
            "approve" => Ok(Event::Approve),
            "request-changes" => Ok(Event::RequestChanges),
            other => Err(format!(
                "{other:?} is not a way to submit a review: comment, approve or request-changes"
            )),
        }
    }
}

/// A comment on a line (or on the lines from `start_line` to `line`) of a file's diff,
/// kept in a pending review until it is submitted. `side` is "RIGHT" for the new text and
/// "LEFT" for the old.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewComment {
    pub id: String,
    pub path: String,
    pub line: u64,
    pub side: String,
    pub start_line: Option<u64>,
    pub start_side: Option<String>,
    pub body: String,
    /// The agent that drafted it, or empty for the user's own.
    pub by: String,
}

/// A reply to a thread, named by the thread and the number of its first comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub id: String,
    pub thread: String,
    pub to: u64,
    pub body: String,
}

/// The commits a review was begun against: `head` is what its comments are placed on, and
/// GitLab also names the base and start of the diff they are placed in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct At {
    pub head: String,
    pub base: String,
    pub start: String,
}

/// What was read, and whether there was more than it was willing to read.
#[derive(Debug, Default)]
pub(crate) struct Listed<T> {
    pub items: Vec<T>,
    pub cut: bool,
}

/// What reviewing a pull request needs of a forge, the reads (R1a) and the writes (R1b):
/// a review of comments and replies, resolving, viewed files. GitLab (R2) and Forgejo and
/// Gitea (R3) implement the same trait. Every method waits for the network, so it is
/// called in a task. A forge says plainly what it lacks.
pub(crate) trait Forge {
    /// The backend of issues, pull requests and notifications (`topics.rs`), which only
    /// GitHub has yet.
    fn github(&self) -> Option<&GitHub> {
        None
    }
    /// The login of whoever the token is for.
    fn login(&self) -> Result<String, String>;
    /// The number of the open pull request whose head is the branch, if any.
    fn pull_for_branch(&self, branch: &str) -> Result<Option<u64>, String>;
    /// A pull request's header, with its checks, commits and the head of the signed-in
    /// user's latest review.
    fn pull(&self, number: u64) -> Result<Pull, String>;
    fn files(&self, number: u64) -> Result<Listed<ChangedFile>, String>;
    fn threads(&self, number: u64) -> Result<Listed<Thread>, String>;
    /// The paths of the files the signed-in user has marked viewed.
    fn viewed(&self, number: u64) -> Result<Vec<String>, String>;
    /// Sends the replies, each at once (a forge has no pending form for them; `sent` is
    /// told the id of each as it goes), then the comments, in the way `event` says. GitHub
    /// sends them as one review of the commit `at.head`; GitLab has no such review, so it
    /// sends each comment at once too, and tells `sent` the id of each.
    #[allow(clippy::too_many_arguments)]
    fn submit_review(
        &self,
        number: u64,
        at: &At,
        event: Event,
        body: &str,
        comments: &[NewComment],
        replies: &[Reply],
        sent: &mut dyn FnMut(&str),
    ) -> Result<(), String>;
    /// Resolves a thread, or reopens it. A thread's id says all a forge needs to find it
    /// (GitLab's names the merge request too).
    fn resolve(&self, thread: &str, resolved: bool) -> Result<(), String>;
    /// Marks a file of the pull request viewed, or not.
    fn mark_viewed(&self, number: u64, path: &str, viewed: bool) -> Result<(), String>;
    /// The log of a check, as text (cleaned by the caller). A forge that keeps none says so.
    fn check_log(&self, _check: &Check) -> Result<String, String> {
        Err("this forge keeps no logs of its checks".to_owned())
    }
    /// Starts the failed checks again, and says what was started.
    fn rerun(&self, _failed: &[Check]) -> Result<String, String> {
        Err("this forge's API cannot re-run checks: open their pages with o".to_owned())
    }
    /// What one commit of the pull request changed.
    fn commit_files(&self, sha: &str) -> Result<Listed<ChangedFile>, String>;
    /// What changed from one commit to another, directly (not from their merge base), or
    /// why that cannot be told.
    fn compare_files(&self, _from: &str, _to: &str) -> Result<Listed<ChangedFile>, String> {
        Err("this forge's API cannot compare two commits".to_owned())
    }
}

/// Text that may be shown: with its escape sequences and control characters taken out
/// (line breaks stay, a tab is a space), and the characters that reorder or hide text.
pub(crate) fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for d in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(d) = chars.next() {
                        if d == '\u{7}' {
                            break;
                        }
                        if d == '\u{1b}' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' => out.push('\n'),
            '\t' => out.push(' '),
            c if c.is_control() => {}
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn name_ok(text: &str) -> bool {
    !text.is_empty()
        && text != "."
        && text != ".."
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The host, owner and name in a remote's URL: `https://host/o/r(.git)`,
/// `ssh://git@host(:port)/o/r`, `git@host:o/r.git`. A user name or password is dropped,
/// and a port is kept only for https.
// shortcut: an https port stays in the host, so a setting names it with its port; a
// bracketed IPv6 host is not read.
pub(crate) fn parse_remote(url: &str) -> Option<Repo> {
    let url = url.trim();
    let (host, path) = if let Some(rest) = ["https://", "ssh://", "git://"]
        .iter()
        .find_map(|scheme| url.strip_prefix(scheme))
    {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        let host = if url.starts_with("https://") {
            host
        } else {
            host.split(':').next()?
        };
        (host, path)
    } else {
        let (left, path) = url.split_once(':')?;
        if left.contains('/') || path.starts_with("//") {
            return None;
        }
        (left.rsplit('@').next()?, path)
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        || host.starts_with(['-', '.'])
    {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 2 || !parts.iter().all(|part| name_ok(part)) {
        return None;
    }
    let (name, owner) = parts.split_last()?;
    Some(Repo {
        host,
        owner: owner.join("/"),
        name: (*name).to_owned(),
    })
}

/// What kind of forge a host is: those Vyne knows, then those the `forge-hosts` setting
/// names (`host=kind` separated by commas; the kinds are github, gitlab, forgejo and
/// gitea). codeberg.org is a Forgejo.
pub(crate) fn kind_of(host: &str, setting: &str) -> Result<&'static str, String> {
    let named = setting
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case(host))
        .map(|(_, kind)| kind.trim().to_ascii_lowercase());
    let kind = match (named.as_deref(), host) {
        (Some(kind), _) => kind.to_owned(),
        (None, "github.com") => "github".to_owned(),
        (None, "gitlab.com") => "gitlab".to_owned(),
        (None, "codeberg.org") => "forgejo".to_owned(),
        (None, _) => {
            return Err(format!(
                "no forge for {host}: the forge-hosts setting says what a host is"
            ));
        }
    };
    match kind.as_str() {
        "github" => Ok("github"),
        "gitlab" => Ok("gitlab"),
        "forgejo" => Ok("forgejo"),
        "gitea" => Ok("gitea"),
        other => Err(format!(
            "forge-hosts says {host} is {other:?}: use github, gitlab, forgejo or gitea"
        )),
    }
}

/// Where a repository's pull requests are: its remote, and the branch of it that the
/// current branch follows.
#[derive(Debug)]
pub(crate) struct Located {
    pub repo: Repo,
    pub kind: &'static str,
    /// The current branch, "" when the head is detached.
    pub branch: String,
    /// The branch on the remote it follows, else its own name.
    pub upstream: String,
    pub remote: String,
}

fn git_line(root: &Path, arguments: &[&str]) -> Option<String> {
    let said = repository::query(root, arguments).ok()?;
    let said = String::from_utf8_lossy(&said).trim().to_owned();
    Some(said).filter(|said| !said.is_empty())
}

pub(crate) fn locate(root: &Path, hosts: &str) -> Result<Located, String> {
    let branch = git_line(root, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    let config = |key: &str| {
        (!branch.is_empty())
            .then(|| {
                git_line(
                    root,
                    &["config", "--get", &format!("branch.{branch}.{key}")],
                )
            })
            .flatten()
    };
    let remote = config("remote").filter(|remote| remote != "." && !remote.starts_with('-'));
    let remote = remote.unwrap_or_else(|| "origin".to_owned());
    let url = git_line(root, &["remote", "get-url", "--", &remote])
        .ok_or_else(|| format!("the repository has no remote called {remote}"))?;
    let repo =
        parse_remote(&url).ok_or_else(|| format!("the remote {remote} is not a URL of a forge"))?;
    let kind = kind_of(&repo.host, hosts)?;
    let upstream = config("merge")
        .map(|merge| {
            merge
                .strip_prefix("refs/heads/")
                .unwrap_or(&merge)
                .to_owned()
        })
        .unwrap_or_else(|| branch.clone());
    Ok(Located {
        repo,
        kind,
        branch,
        upstream,
        remote,
    })
}

/// A token for tests, used only with a base on this machine, so that no test touches
/// the keychain or `gh`, and the token cannot be sent anywhere else.
static TEST_TOKEN: Mutex<Option<String>> = Mutex::new(None);

fn loopback(base: &str) -> bool {
    ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|start| {
            base.strip_prefix(start)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']))
        })
}

/// The token `gh` (GitHub) or `glab` (GitLab) holds for a host, if it is there and signed
/// in. It has a few seconds, no input, and never asks anything.
fn token_from_tool(host: &str, kind: &str) -> Option<String> {
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    {
        return None;
    }
    let mut ask;
    if kind == "gitlab" {
        ask = Command::new("glab");
        ask.args(["config", "get", "token", "--host", host])
            .env("NO_PROMPT", "1");
    } else {
        ask = Command::new("gh");
        ask.args(["auth", "token", "--hostname", host])
            .env("GH_PROMPT_DISABLED", "1");
    }
    let said = repository::run(ask, 4096, Duration::from_secs(5)).ok()?;
    let token = String::from_utf8(said).ok()?.trim().to_owned();
    (!token.is_empty() && token.chars().all(|c| c.is_ascii_graphic())).then_some(token)
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn token_from_keychain(host: &str) -> Option<String> {
    let token = keyring::Entry::new(SERVICE, host)
        .ok()?
        .get_password()
        .ok()?;
    Some(token.trim().to_owned()).filter(|token| !token.is_empty())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn token_from_keychain(_: &str) -> Option<String> {
    None
}

/// The names of the environment variables that may hold a token for a host, first the one
/// that is for this host alone, then the usual one of a forge's own site. A variable of a
/// forge's own site is never sent to another host.
fn env_names(host: &str) -> Vec<String> {
    let host_part: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let mut names = vec![format!("VYNE_FORGE_TOKEN_{host_part}")];
    match host {
        "github.com" => names.extend(["GH_TOKEN".to_owned(), "GITHUB_TOKEN".to_owned()]),
        "gitlab.com" => names.push("GITLAB_TOKEN".to_owned()),
        _ => {}
    }
    names
}

/// The first of a host's variables that holds a token, as `get` reads them.
fn token_from_env(host: &str, get: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    env_names(host).iter().find_map(|name| {
        let token = get(name)?.trim().to_owned();
        (!token.is_empty() && token.chars().all(|c| c.is_ascii_graphic())).then_some(token)
    })
}

fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The token for a host: an environment variable (see [`env_names`]), `gh`'s, `glab`'s or
/// `tea`'s, else the keychain's (service `vyne-forge`, account the host). It never leaves
/// Rust.
fn token_for(host: &str, kind: &str, testing: bool) -> Result<String, String> {
    if testing {
        let kept = TEST_TOKEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        return kept.clone().ok_or_else(|| not_signed_in(host, kind));
    }
    let forgejo = matches!(kind, "forgejo" | "gitea");
    token_from_env(host, &process_env)
        .or_else(|| {
            if forgejo {
                crate::forgejo::token_from_tea(host)
            } else {
                token_from_tool(host, kind)
            }
        })
        .or_else(|| token_from_keychain(host))
        .ok_or_else(|| not_signed_in(host, kind))
}

/// What is said when there is no token; the review screen opens its sign-in screen on a
/// message that begins "not signed in to ".
fn not_signed_in(host: &str, kind: &str) -> String {
    format!(
        "not signed in to {host}: {}, or keep a token in the keychain (service {SERVICE}, account {host}), or in the variable {}",
        login_command(host, kind),
        env_names(host)[0]
    )
}

/// Tries a token that was typed and, if the forge knows whose it is, keeps it in the
/// system keychain (under a test base, in memory instead). Says who it is for. The token
/// is in no message: an error from the forge is cleaned of it first.
pub(crate) fn keep_token(
    root: &Path,
    hosts: &str,
    base: &str,
    typed: &str,
) -> Result<String, String> {
    let token = typed.trim();
    if token.is_empty() || token.len() > 512 || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(
            "that is not a token: it has no spaces and no other letters than ASCII".to_owned(),
        );
    }
    let (located, forge) = connect_as(root, hosts, base, Some(token.to_owned()))?;
    let login = forge
        .login()
        .map_err(|error| error.replace(token, "(the token)"))?;
    if base.is_empty() {
        keep_in_keychain(&located.repo.host, token)?;
    } else {
        *TEST_TOKEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(token.to_owned());
    }
    Ok(login)
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn keep_in_keychain(host: &str, token: &str) -> Result<(), String> {
    keyring::Entry::new(SERVICE, host)
        .and_then(|entry| entry.set_password(token))
        .map_err(|error| format!("the keychain would not keep it: {error}"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn keep_in_keychain(_: &str, _: &str) -> Result<(), String> {
    Err("this system has no keychain to keep it in: set the variable instead".to_owned())
}

/// What a forge's own tool is run as to sign in.
fn login_command(host: &str, kind: &str) -> String {
    match kind {
        "gitlab" => format!("run glab auth login --hostname {host}"),
        "forgejo" | "gitea" => "run tea login add".to_owned(),
        _ => format!("run gh auth login --hostname {host}"),
    }
}

/// The forge of a repository's remote, with the token it is asked with.
pub(crate) fn connect(
    root: &Path,
    hosts: &str,
    base: &str,
) -> Result<(Located, Box<dyn Forge>), String> {
    connect_as(root, hosts, base, None)
}

/// As `connect`, with a token typed to be tried before it is kept.
fn connect_as(
    root: &Path,
    hosts: &str,
    base: &str,
    typed: Option<String>,
) -> Result<(Located, Box<dyn Forge>), String> {
    let located = locate(root, hosts)?;
    let testing = !base.is_empty();
    if testing && !loopback(base) {
        return Err(
            "vc-forge-base is for a server on this machine: http://127.0.0.1 or http://localhost"
                .to_owned(),
        );
    }
    let token = match typed {
        Some(token) => token,
        None => token_for(&located.repo.host, located.kind, testing)?,
    };
    if matches!(located.kind, "forgejo" | "gitea") {
        if located.repo.owner.contains('/') {
            return Err(format!(
                "{} has no groups inside groups: {}/{} is not a repository there",
                located.kind, located.repo.owner, located.repo.name
            ));
        }
        let rest = if testing {
            base.trim_end_matches('/').to_owned()
        } else {
            format!("https://{}/api/v1", located.repo.host)
        };
        let forgejo = crate::forgejo::Forgejo::new(rest, token, located.repo.clone(), located.kind);
        return Ok((located, Box::new(forgejo)));
    }
    if located.kind == "gitlab" {
        let rest = if testing {
            base.trim_end_matches('/').to_owned()
        } else {
            format!("https://{}/api/v4", located.repo.host)
        };
        let gitlab = crate::gitlab::GitLab::new(rest, token, located.repo.clone());
        return Ok((located, Box::new(gitlab)));
    }
    let (rest, graphql) = if testing {
        let base = base.trim_end_matches('/');
        (base.to_owned(), format!("{base}/graphql"))
    } else if located.repo.host == "github.com" {
        (
            "https://api.github.com".to_owned(),
            "https://api.github.com/graphql".to_owned(),
        )
    } else {
        let host = &located.repo.host;
        (
            format!("https://{host}/api/v3"),
            format!("https://{host}/api/graphql"),
        )
    };
    let github = GitHub {
        rest,
        graphql,
        token,
        repo: located.repo.clone(),
        login: OnceLock::new(),
    };
    Ok((located, Box::new(github)))
}

pub(crate) struct GitHub {
    pub(crate) rest: String,
    graphql: String,
    token: String,
    pub(crate) repo: Repo,
    login: OnceLock<String>,
}

pub(crate) fn text(value: &Value) -> String {
    clean(value.as_str().unwrap_or_default())
}

pub(crate) fn percent(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn wait_words(seconds: u64) -> String {
    if seconds < 120 {
        format!("{seconds} seconds")
    } else {
        format!("{} minutes", seconds.div_ceil(60))
    }
}

/// GitHub's answer as JSON, or why there is none. Never holds the token.
fn answer(response: Response) -> Result<Value, String> {
    let header = |name: &str| {
        response
            .headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    match response.status {
        200..=299 if response.body.is_empty() => Ok(Value::Null),
        200..=299 => serde_json::from_slice(&response.body)
            .map_err(|_| "GitHub's answer could not be read".to_owned()),
        401 => Err("GitHub did not accept the token: sign in again (gh auth login)".to_owned()),
        403 | 429
            if header("x-ratelimit-remaining") == Some("0") || header("retry-after").is_some() =>
        {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let seconds = header("retry-after")
                .and_then(|text| text.trim().parse::<u64>().ok())
                .or_else(|| {
                    let at = header("x-ratelimit-reset")?.trim().parse::<u64>().ok()?;
                    Some(at.saturating_sub(now))
                });
            Err(match seconds {
                Some(seconds) => format!(
                    "GitHub's rate limit is reached: try again in {}",
                    wait_words(seconds)
                ),
                None => "GitHub's rate limit is reached: try again later".to_owned(),
            })
        }
        404 => Err("GitHub has no such pull request, or the token cannot see it".to_owned()),
        status => {
            // What it says, with the reasons a refusal lists ("line must be part of the diff").
            let value = serde_json::from_slice::<Value>(&response.body).unwrap_or(Value::Null);
            let mut said = text(&value["message"]);
            for error in value["errors"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .take(5)
            {
                let detail = match error {
                    Value::String(detail) => clean(detail),
                    other => text(&other["message"]),
                };
                if !detail.is_empty() {
                    said.push_str("; ");
                    said.push_str(&detail);
                }
            }
            let said: String = said.replace('\n', " ").chars().take(300).collect();
            Err(if said.is_empty() {
                format!("GitHub answered {status}")
            } else {
                format!("GitHub answered {status}: {said}")
            })
        }
    }
}

/// The items of a list that comes in pages of `per`, up to `most`, and whether more were
/// left, each page read by `get`.
pub(crate) fn paged(
    get: impl Fn(&str) -> Result<Value, String>,
    path: &str,
    per: usize,
    most: usize,
) -> Result<(Vec<Value>, bool), String> {
    let mut all: Vec<Value> = Vec::new();
    for page in 1.. {
        let joined = if path.contains('?') { '&' } else { '?' };
        let got = get(&format!("{path}{joined}per_page={per}&page={page}"))?;
        let items = got.as_array().ok_or("The forge's answer is not a list")?;
        let full = items.len() >= per;
        all.extend(items.iter().cloned());
        if all.len() >= most {
            let more = all.len() > most || full;
            all.truncate(most);
            return Ok((all, more));
        }
        if !full {
            break;
        }
    }
    Ok((all, false))
}

impl GitHub {
    pub(crate) fn send(&self, method: &str, url: &str, body: &str) -> Result<Value, String> {
        let headers = [
            ("authorization".to_owned(), format!("Bearer {}", self.token)),
            (
                "accept".to_owned(),
                "application/vnd.github+json".to_owned(),
            ),
            ("x-github-api-version".to_owned(), "2022-11-28".to_owned()),
            ("content-type".to_owned(), "application/json".to_owned()),
        ];
        // A server may say what it was sent, so what it says is cleaned of the token too.
        answer(http::request(
            method,
            url,
            &headers,
            body.as_bytes(),
            REQUEST,
        )?)
        .map_err(|error| error.replace(&self.token, "[redacted]"))
    }

    pub(crate) fn get(&self, path: &str) -> Result<Value, String> {
        self.send("GET", &format!("{}{path}", self.rest), "")
    }

    pub(crate) fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.send("POST", &format!("{}{path}", self.rest), &body.to_string())
    }

    /// A GraphQL query or mutation. Its values are variables, never part of its text.
    pub(crate) fn graph(&self, query: &str, variables: &Value) -> Result<Value, String> {
        let body = json!({"query": query, "variables": variables});
        let got = self.send("POST", &self.graphql, &body.to_string())?;
        if let Some(first) = got["errors"].as_array().and_then(|errors| errors.first()) {
            let said: String = text(&first["message"])
                .replace('\n', " ")
                .chars()
                .take(200)
                .collect();
            return Err(format!("GitHub's request failed: {said}"));
        }
        Ok(got)
    }

    pub(crate) fn prefix(&self) -> String {
        format!("/repos/{}/{}", self.repo.owner, self.repo.name)
    }

    /// The items of a list that comes in pages of `per`, up to `most`, and whether more
    /// were left.
    pub(crate) fn pages(
        &self,
        path: &str,
        per: usize,
        most: usize,
    ) -> Result<(Vec<Value>, bool), String> {
        paged(|path| self.get(path), path, per, most)
    }

    fn checks(&self, sha: &str) -> Result<Vec<Check>, String> {
        let got = self.get(&format!(
            "{}/commits/{}/check-runs?per_page=100",
            self.prefix(),
            percent(sha)
        ))?;
        Ok(got["check_runs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|run| {
                let status = text(&run["status"]);
                let state = if status == "completed" {
                    text(&run["conclusion"])
                } else {
                    status
                };
                Check {
                    name: text(&run["name"]),
                    state,
                    id: run["id"]
                        .as_u64()
                        .map_or_else(String::new, |id| id.to_string()),
                    url: text(&run["html_url"]),
                    seconds: unix_of(&text(&run["started_at"]))
                        .zip(unix_of(&text(&run["completed_at"])))
                        .map_or_else(String::new, |(from, to)| (to - from).max(0).to_string()),
                }
            })
            .collect())
    }

    /// The commit of your latest review, and who has approved or asked for changes.
    fn reviews(&self, number: u64) -> Result<Reviews, String> {
        let me = self.login()?;
        let (reviews, _) = self.pages(
            &format!("{}/pulls/{number}/reviews", self.prefix()),
            100,
            1000,
        )?;
        let mine = reviews
            .iter()
            .rfind(|review| {
                text(&review["user"]["login"]) == me && text(&review["state"]) != "PENDING"
            })
            .map(|review| text(&review["commit_id"]))
            .filter(|sha| !sha.is_empty());
        let said = reviews
            .iter()
            .map(|review| (text(&review["user"]["login"]), text(&review["state"])))
            .collect();
        Ok((mine, said))
    }

    /// A text the forge keeps at a path (a job's log), which is not JSON.
    fn raw(&self, path: &str) -> Result<String, String> {
        let headers = [
            ("authorization".to_owned(), format!("Bearer {}", self.token)),
            (
                "accept".to_owned(),
                "application/vnd.github+json".to_owned(),
            ),
            ("x-github-api-version".to_owned(), "2022-11-28".to_owned()),
        ];
        let response = http::request(
            "GET",
            &format!("{}{path}", self.rest),
            &headers,
            b"",
            REQUEST,
        )
        .map_err(|error| error.replace(&self.token, "[redacted]"))?;
        if (200..300).contains(&response.status) {
            Ok(String::from_utf8_lossy(&response.body).into_owned())
        } else {
            Err(answer(response)
                .err()
                .unwrap_or_else(|| "GitHub answered no log".to_owned()))
        }
    }
}

/// The files of a commit or a comparison: both answer with a `files` list.
fn listed_files(got: &Value) -> Listed<ChangedFile> {
    let files = got["files"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    Listed {
        // GitHub lists at most 300 files of a commit.
        cut: files.len() >= 300,
        items: files.iter().map(changed_file).collect(),
    }
}

fn changed_file(file: &Value) -> ChangedFile {
    ChangedFile {
        path: text(&file["filename"]),
        previous: text(&file["previous_filename"]),
        status: text(&file["status"]),
        additions: file["additions"].as_u64().unwrap_or(0),
        deletions: file["deletions"].as_u64().unwrap_or(0),
        patch: file["patch"].as_str().map(clean),
    }
}

/// Who has approved or asked for changes (a review's last word on it counts, and one that
/// only comments or was dismissed says nothing), and who is asked and has not answered:
/// asking again after a review makes the reviewer "requested". `said` is each review's
/// author and state, oldest first, in GitHub's words or Forgejo's.
pub(crate) fn reviewer_states(said: &[(String, String)], requested: &[String]) -> Vec<Reviewer> {
    let mut found: Vec<Reviewer> = Vec::new();
    for (login, state) in said {
        let state = match state.as_str() {
            "APPROVED" => "approved",
            "CHANGES_REQUESTED" | "REQUEST_CHANGES" => "changes",
            "DISMISSED" => "",
            _ => continue,
        };
        found.retain(|one| one.login != *login);
        if !state.is_empty() && !login.is_empty() {
            found.push(Reviewer {
                login: login.clone(),
                state: state.to_owned(),
            });
        }
    }
    for login in requested {
        found.retain(|one| one.login != *login);
        if !login.is_empty() {
            found.push(Reviewer {
                login: login.clone(),
                state: "requested".to_owned(),
            });
        }
    }
    found
}

/// What GitHub says of whether a pull request can be merged, in a few words.
fn github_merge(got: &Value) -> Merge {
    let base = text(&got["base"]["ref"]);
    let (state, words) = match (
        got["mergeable"].as_bool(),
        text(&got["mergeable_state"]).as_str(),
    ) {
        (None, _) | (_, "unknown") => (
            "unknown",
            "GitHub is still working out whether it can be merged".to_owned(),
        ),
        (_, "clean" | "has_hooks") => ("ready", "Can be merged".to_owned()),
        (_, "unstable") => (
            "ready",
            "Can be merged, though some checks are not passing".to_owned(),
        ),
        (_, "behind") => (
            "blocked",
            format!("Cannot be merged yet: the branch is behind {base}"),
        ),
        (_, "dirty") => (
            "blocked",
            format!("Cannot be merged: it has conflicts with {base}"),
        ),
        (_, "draft") => ("blocked", "Cannot be merged yet: it is a draft".to_owned()),
        (_, "blocked") => (
            "blocked",
            "Cannot be merged yet: checks or reviews the branch requires are missing".to_owned(),
        ),
        (_, other) => (
            "blocked",
            format!("Cannot be merged yet: {}", other.replace('_', " ")),
        ),
    };
    Merge {
        state: state.to_owned(),
        words,
    }
}

impl Forge for GitHub {
    fn github(&self) -> Option<&GitHub> {
        Some(self)
    }

    fn login(&self) -> Result<String, String> {
        if let Some(login) = self.login.get() {
            return Ok(login.clone());
        }
        let login = text(&self.get("/user")?["login"]);
        Ok(self.login.get_or_init(|| login).clone())
    }

    fn pull_for_branch(&self, branch: &str) -> Result<Option<u64>, String> {
        let head = percent(&format!("{}:{branch}", self.repo.owner));
        let got = self.get(&format!(
            "{}/pulls?state=open&head={head}&per_page=5",
            self.prefix()
        ))?;
        Ok(got
            .as_array()
            .and_then(|list| list.first())
            .and_then(|pull| pull["number"].as_u64()))
    }

    fn pull(&self, number: u64) -> Result<Pull, String> {
        let got = self.get(&format!("{}/pulls/{number}", self.prefix()))?;
        let mut pull = Pull {
            number,
            title: text(&got["title"]),
            body: text(&got["body"]),
            author: text(&got["user"]["login"]),
            state: if got["merged"].as_bool() == Some(true) {
                "merged".to_owned()
            } else {
                text(&got["state"])
            },
            draft: got["draft"].as_bool() == Some(true),
            base_ref: text(&got["base"]["ref"]),
            base_sha: text(&got["base"]["sha"]),
            start_sha: String::new(),
            head_ref: text(&got["head"]["ref"]),
            head_sha: text(&got["head"]["sha"]),
            url: text(&got["html_url"]),
            labels: got["labels"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|label| text(&label["name"]))
                .collect(),
            merge: github_merge(&got),
            ..Pull::default()
        };
        let requested: Vec<String> = got["requested_reviewers"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|user| text(&user["login"]))
            .collect();
        match self.checks(&pull.head_sha) {
            Ok(checks) => pull.checks = checks,
            Err(error) => pull
                .notes
                .push(format!("The checks could not be read: {error}")),
        }
        let (commits, cut) = self.pages(
            &format!("{}/pulls/{number}/commits", self.prefix()),
            100,
            MOST_COMMITS,
        )?;
        pull.commits = commits
            .iter()
            .map(|commit| CommitInfo {
                sha: text(&commit["sha"]),
                subject: text(&commit["commit"]["message"])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                author: match text(&commit["author"]["login"]) {
                    login if login.is_empty() => text(&commit["commit"]["author"]["name"]),
                    login => login,
                },
            })
            .collect();
        if cut {
            pull.notes
                .push(format!("Only the first {MOST_COMMITS} commits are read."));
        }
        match self.reviews(number) {
            Ok((sha, said)) => {
                pull.reviewed_sha = sha;
                pull.reviewers = reviewer_states(&said, &requested);
            }
            Err(error) => {
                pull.reviewers = reviewer_states(&[], &requested);
                pull.notes
                    .push(format!("Your last review could not be read: {error}"));
            }
        }
        Ok(pull)
    }

    fn files(&self, number: u64) -> Result<Listed<ChangedFile>, String> {
        let (files, cut) = self.pages(
            &format!("{}/pulls/{number}/files", self.prefix()),
            100,
            MOST_FILES,
        )?;
        let items = files.iter().map(changed_file).collect();
        Ok(Listed { items, cut })
    }

    fn commit_files(&self, sha: &str) -> Result<Listed<ChangedFile>, String> {
        let got = self.get(&format!("{}/commits/{}", self.prefix(), percent(sha)))?;
        Ok(listed_files(&got))
    }

    /// Only when the first commit is still an ancestor of the second is GitHub's comparison
    /// (from their merge base) what changed between them; after a force-push it is not.
    fn compare_files(&self, from: &str, to: &str) -> Result<Listed<ChangedFile>, String> {
        let got = self.get(&format!(
            "{}/compare/{}...{}",
            self.prefix(),
            percent(from),
            percent(to)
        ))?;
        if text(&got["merge_base_commit"]["sha"]) != from {
            return Err("the pull request was force-pushed since your review, so the commit you reviewed is not part of its history now and GitHub cannot tell what changed since it".to_owned());
        }
        Ok(listed_files(&got))
    }

    /// Re-runs the failed jobs of each Actions run that a failed check belongs to.
    fn rerun(&self, failed: &[Check]) -> Result<String, String> {
        let mut runs: Vec<&str> = failed
            .iter()
            .filter_map(|check| check.url.split_once("/actions/runs/"))
            .filter_map(|(_, rest)| rest.split('/').next())
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            .collect();
        runs.sort_unstable();
        runs.dedup();
        if runs.is_empty() {
            return Err("none of the failed checks is a run of GitHub Actions".to_owned());
        }
        for run in &runs {
            let path = format!("{}/actions/runs/{run}/rerun-failed-jobs", self.prefix());
            self.post(&path, &json!({}))?;
        }
        Ok(format!(
            "Asked GitHub to re-run the failed jobs of {} run{}",
            runs.len(),
            if runs.len() == 1 { "" } else { "s" }
        ))
    }

    /// The log of the job that ran a check (a check run is a job's number); else what the
    /// check says of itself, with its annotations, which stand for the errors it found.
    fn check_log(&self, check: &Check) -> Result<String, String> {
        if check.id.is_empty() || !check.id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("this check has no log to read".to_owned());
        }
        let prefix = self.prefix();
        if let Ok(log) = self.raw(&format!("{prefix}/actions/jobs/{}/logs", check.id))
            && !log.trim().is_empty()
        {
            return Ok(log);
        }
        let run = self.get(&format!("{prefix}/check-runs/{}", check.id))?;
        let mut out = String::new();
        for part in ["title", "summary", "text"] {
            let said = text(&run["output"][part]);
            if !said.is_empty() {
                out.push_str(&said);
                out.push('\n');
            }
        }
        if let Ok(notes) = self.get(&format!(
            "{prefix}/check-runs/{}/annotations?per_page=50",
            check.id
        )) {
            for note in notes.as_array().map(Vec::as_slice).unwrap_or_default() {
                let level = match text(&note["annotation_level"]).as_str() {
                    "failure" => "error",
                    "warning" => "warning",
                    _ => "note",
                };
                out.push_str(&format!(
                    "{level}: {}\n  --> {}:{}\n",
                    text(&note["message"]).replace('\n', " "),
                    text(&note["path"]),
                    note["start_line"].as_u64().unwrap_or(0)
                ));
            }
        }
        if out.trim().is_empty() {
            Err("GitHub keeps no log for this check (it did not run as an Actions job): open it on its page".to_owned())
        } else {
            Ok(out)
        }
    }

    fn threads(&self, number: u64) -> Result<Listed<Thread>, String> {
        const QUERY: &str = "query($owner:String!,$name:String!,$number:Int!,$after:String){\
            repository(owner:$owner,name:$name){pullRequest(number:$number){\
            reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor}\
            nodes{id isResolved isOutdated path line startLine diffSide \
            comments(first:50){nodes{databaseId body createdAt author{login}}}}}}}}";
        let mut threads = Vec::new();
        let mut after = Value::Null;
        loop {
            let got = self.graph(QUERY, &json!({
                "owner": self.repo.owner, "name": self.repo.name, "number": number, "after": after}))?;
            let page = &got["data"]["repository"]["pullRequest"]["reviewThreads"];
            let nodes = page["nodes"]
                .as_array()
                .ok_or("GitHub has no review threads for that pull request")?;
            for node in nodes {
                threads.push(Thread {
                    id: text(&node["id"]),
                    path: text(&node["path"]),
                    line: node["line"].as_u64(),
                    start_line: node["startLine"].as_u64(),
                    side: text(&node["diffSide"]),
                    outdated: node["isOutdated"].as_bool() == Some(true),
                    resolved: node["isResolved"].as_bool() == Some(true),
                    comments: node["comments"]["nodes"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                        .iter()
                        .map(|comment| Comment {
                            author: text(&comment["author"]["login"]),
                            body: text(&comment["body"]),
                            created: text(&comment["createdAt"]),
                            number: comment["databaseId"].as_u64().unwrap_or(0),
                        })
                        .collect(),
                });
            }
            if threads.len() >= MOST_THREADS {
                threads.truncate(MOST_THREADS);
                return Ok(Listed {
                    items: threads,
                    cut: true,
                });
            }
            if page["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
                return Ok(Listed {
                    items: threads,
                    cut: false,
                });
            }
            after = page["pageInfo"]["endCursor"].clone();
        }
    }

    fn viewed(&self, number: u64) -> Result<Vec<String>, String> {
        const QUERY: &str = "query($owner:String!,$name:String!,$number:Int!,$after:String){\
            repository(owner:$owner,name:$name){pullRequest(number:$number){\
            files(first:100,after:$after){pageInfo{hasNextPage endCursor}\
            nodes{path viewerViewedState}}}}}";
        let mut viewed = Vec::new();
        let (mut after, mut seen) = (Value::Null, 0);
        loop {
            let got = self.graph(QUERY, &json!({
                "owner": self.repo.owner, "name": self.repo.name, "number": number, "after": after}))?;
            let page = &got["data"]["repository"]["pullRequest"]["files"];
            let nodes = page["nodes"]
                .as_array()
                .ok_or("GitHub has no files for that pull request")?;
            seen += nodes.len();
            viewed.extend(
                nodes
                    .iter()
                    .filter(|node| node["viewerViewedState"] == "VIEWED")
                    .map(|node| text(&node["path"])),
            );
            if seen >= MOST_FILES || page["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
                return Ok(viewed);
            }
            after = page["pageInfo"]["endCursor"].clone();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_review(
        &self,
        number: u64,
        at: &At,
        event: Event,
        body: &str,
        comments: &[NewComment],
        replies: &[Reply],
        sent: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        let sha = at.head.as_str();
        let mut done = 0;
        for reply in replies {
            let path = format!(
                "{}/pulls/{number}/comments/{}/replies",
                self.prefix(),
                reply.to
            );
            self.post(&path, &json!({"body": reply.body}))
                .map_err(|error| format!("A reply was not sent: {error}"))?;
            sent(&reply.id);
            done += 1;
        }
        // GitHub refuses a review of comments that has nothing in it.
        if event == Event::Comment && body.is_empty() && comments.is_empty() {
            return Ok(());
        }
        let comments: Vec<Value> = comments
            .iter()
            .map(|comment| {
                let mut one = json!({"path": comment.path, "line": comment.line, "side": comment.side, "body": comment.body});
                if let (Some(start), Some(side)) = (comment.start_line, &comment.start_side) {
                    one["start_line"] = json!(start);
                    one["start_side"] = json!(side);
                }
                one
            })
            .collect();
        let event = match event {
            Event::Comment => "COMMENT",
            Event::Approve => "APPROVE",
            Event::RequestChanges => "REQUEST_CHANGES",
        };
        let mut review = json!({"commit_id": sha, "event": event, "comments": comments});
        if !body.is_empty() {
            review["body"] = json!(body);
        }
        self.post(
            &format!("{}/pulls/{number}/reviews", self.prefix()),
            &review,
        )
        .map_err(|error| {
            let sent = if done > 0 {
                format!(" ({done} replies were already sent)")
            } else {
                String::new()
            };
            format!("The review was not sent: {error}{sent}")
        })?;
        Ok(())
    }

    fn resolve(&self, thread: &str, resolved: bool) -> Result<(), String> {
        let query = if resolved {
            "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{id}}}"
        } else {
            "mutation($id:ID!){unresolveReviewThread(input:{threadId:$id}){thread{id}}}"
        };
        self.graph(query, &json!({"id": thread})).map(drop)
    }

    fn mark_viewed(&self, number: u64, path: &str, viewed: bool) -> Result<(), String> {
        let node = text(&self.get(&format!("{}/pulls/{number}", self.prefix()))?["node_id"]);
        if node.is_empty() {
            return Err("GitHub did not name the pull request".to_owned());
        }
        let query = if viewed {
            "mutation($pr:ID!,$path:String!){markFileAsViewed(input:{pullRequestId:$pr,path:$path}){pullRequest{id}}}"
        } else {
            "mutation($pr:ID!,$path:String!){unmarkFileAsViewed(input:{pullRequestId:$pr,path:$path}){pullRequest{id}}}"
        };
        self.graph(query, &json!({"pr": node, "path": path}))
            .map(drop)
    }
}

/// Records for Scheme as flat strings, since a task may return only strings: a kind, the
/// number of fields, then the fields.
pub(crate) fn record(out: &mut Vec<String>, kind: &str, fields: &[String]) {
    out.push(kind.to_owned());
    out.push(fields.len().to_string());
    out.extend_from_slice(fields);
}

fn encode(
    login: &str,
    pull: &Pull,
    files: &Listed<ChangedFile>,
    threads: &Listed<Thread>,
    viewed: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    let said = |text: &str| text.to_owned();
    // "none": no review of yours; "unknown": its head is no longer among the commits.
    let since = match &pull.reviewed_sha {
        None => "none".to_owned(),
        Some(sha) => match pull.commits.iter().position(|commit| &commit.sha == sha) {
            Some(at) => (pull.commits.len() - at - 1).to_string(),
            None => "unknown".to_owned(),
        },
    };
    record(
        &mut out,
        "pull",
        &[
            pull.number.to_string(),
            said(&pull.title),
            said(&pull.author),
            said(&pull.state),
            pull.draft.to_string(),
            said(&pull.base_ref),
            said(&pull.head_ref),
            said(&pull.head_sha),
            said(&pull.url),
            said(&pull.body),
            since,
            said(login),
            said(&pull.base_sha),
            said(&pull.start_sha),
            pull.reviewed_sha.clone().unwrap_or_default(),
        ],
    );
    for reviewer in &pull.reviewers {
        record(
            &mut out,
            "reviewer",
            &[said(&reviewer.login), said(&reviewer.state)],
        );
    }
    for label in &pull.labels {
        record(&mut out, "label", &[said(label)]);
    }
    record(
        &mut out,
        "merge",
        &[said(&pull.merge.state), said(&pull.merge.words)],
    );
    for check in &pull.checks {
        record(
            &mut out,
            "check",
            &[
                said(&check.name),
                said(&check.state),
                said(&check.id),
                said(&check.url),
                said(&check.seconds),
            ],
        );
    }
    for commit in &pull.commits {
        record(
            &mut out,
            "commit",
            &[
                said(&commit.sha),
                said(&commit.subject),
                said(&commit.author),
            ],
        );
    }
    out.extend(encode_files(files, threads, viewed, pull.notes.clone()));
    out
}

/// The "file", "line", "thread" and "note" records of changes, each thread placed on the
/// drawn line it is on.
fn encode_files(
    files: &Listed<ChangedFile>,
    threads: &Listed<Thread>,
    viewed: &[String],
    mut notes: Vec<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let said = |text: &str| text.to_owned();
    if files.cut {
        notes.push(format!("Only the first {MOST_FILES} files are read."));
    }
    if threads.cut {
        notes.push(format!(
            "Only the first {MOST_THREADS} review threads are read."
        ));
    }
    // Each file's drawn lines, to put a thread on the line it is on.
    let mut drawn: Vec<(&str, Vec<[String; 4]>)> = Vec::new();
    let mut budget = SHOWN_LINES;
    for file in &files.items {
        let lines = match &file.patch {
            Some(patch) if budget > 0 => vcs::patch_lines(&file.path, patch),
            _ => Vec::new(),
        };
        let shown = if file.patch.is_none() {
            "none"
        } else if lines.is_empty() {
            "left-out"
        } else {
            "patch"
        };
        budget = budget.saturating_sub(lines.len());
        record(
            &mut out,
            "file",
            &[
                said(&file.path),
                said(&file.previous),
                said(&file.status),
                file.additions.to_string(),
                file.deletions.to_string(),
                shown.to_owned(),
                if viewed.contains(&file.path) {
                    "viewed".to_owned()
                } else {
                    String::new()
                },
            ],
        );
        for line in &lines {
            record(&mut out, "line", line);
        }
        drawn.push((&file.path, lines));
    }
    for thread in &threads.items {
        let side = if thread.side == "LEFT" { 2 } else { 3 };
        let at = match (thread.line, thread.outdated) {
            (Some(line), false) => drawn
                .iter()
                .find(|(path, _)| *path == thread.path)
                .and_then(|(_, lines)| lines.iter().position(|row| row[side] == line.to_string())),
            _ => None,
        };
        let mut fields = vec![
            said(&thread.id),
            said(&thread.path),
            at.map_or_else(String::new, |at| at.to_string()),
            thread
                .line
                .map_or_else(String::new, |line| line.to_string()),
            thread
                .start_line
                .map_or_else(String::new, |line| line.to_string()),
            said(&thread.side),
            thread.outdated.to_string(),
            thread.resolved.to_string(),
            thread
                .comments
                .first()
                .map_or_else(String::new, |first| first.number.to_string()),
        ];
        for comment in &thread.comments {
            fields.extend([
                said(&comment.author),
                said(&comment.body),
                said(&comment.created),
            ]);
        }
        record(&mut out, "thread", &fields);
    }
    for note in notes {
        record(&mut out, "note", &[note]);
    }
    out
}

const MOST_LOG_LINES: usize = 5000;
const MOST_PROBLEMS: usize = 40;

/// A line of a log without the time a CI service puts in front of it.
fn unstamped(line: &str) -> &str {
    let bytes = line.as_bytes();
    if bytes.len() > 21
        && bytes[4] == b'-'
        && bytes[10] == b'T'
        && let Some(at) = line.find("Z ").filter(|at| *at <= 32)
    {
        return &line[at + 2..];
    }
    line
}

/// Whether text is `path:line` or `path:line:column`.
fn located(text: &str) -> bool {
    let mut parts = text.split(':');
    let path = parts.next().unwrap_or_default();
    let numbers: Vec<&str> = parts.collect();
    !path.is_empty()
        && !path.contains(char::is_whitespace)
        && (1..=2).contains(&numbers.len())
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A log read for what went wrong: records "log" (the lines in all, the lines kept), then
/// "problem" (error or warning, what it says, and where, as `path:line:column` or empty),
/// errors first, found by the words error and warning that compilers and CI services
/// begin a line with, and the `-->` line of rustc under it; then a "line" for each of the
/// last lines. The log is only read: nothing in it is run or fetched, and the places it
/// names are only looked for among the files of the pull request.
pub(crate) fn digest(log: &str) -> Vec<String> {
    let lines: Vec<&str> = log.lines().map(unstamped).collect();
    let mut problems: Vec<[String; 3]> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let (kind, said) = if let Some(rest) = trimmed.strip_prefix("##[error]") {
            ("error", rest.trim())
        } else if let Some(rest) = trimmed.strip_prefix("##[warning]") {
            ("warning", rest.trim())
        } else if let Some(mark) = [": error", ": warning"].iter().find(|mark| {
            trimmed
                .find(**mark)
                .is_some_and(|at| located(&trimmed[..at]))
        }) {
            let at = trimmed.find(*mark).unwrap_or_default();
            let kind = if *mark == ": error" {
                "error"
            } else {
                "warning"
            };
            let place = trimmed[..at].to_owned();
            let said = trimmed[at + mark.len()..]
                .trim_start_matches(|c: char| c == ':' || c.is_whitespace());
            problems.push([kind.to_owned(), said.chars().take(200).collect(), place]);
            continue;
        } else {
            let lower = trimmed.to_ascii_lowercase();
            let starts = |word: &str| {
                lower
                    .strip_prefix(word)
                    .is_some_and(|rest| rest.starts_with([':', '[', ' ']))
            };
            // The word is dropped, with its colon: the screen says it already.
            let after = |word: &str| {
                let rest = &trimmed[word.len()..];
                match rest.chars().next() {
                    Some(':' | ' ') => rest.trim_start_matches([':', ' ']),
                    _ => trimmed,
                }
            };
            if starts("error") {
                ("error", after("error"))
            } else if starts("warning") {
                ("warning", after("warning"))
            } else {
                continue;
            }
        };
        let place = lines[at + 1..lines.len().min(at + 4)]
            .iter()
            .find_map(|next| next.trim().strip_prefix("--> "))
            .map(|place| place.trim().to_owned())
            .filter(|place| located(place))
            .unwrap_or_default();
        problems.push([kind.to_owned(), said.chars().take(200).collect(), place]);
    }
    problems.dedup();
    problems.sort_by_key(|problem| problem[0] != "error");
    problems.truncate(MOST_PROBLEMS);
    let kept = &lines[lines.len().saturating_sub(MOST_LOG_LINES)..];
    let mut out = Vec::new();
    record(
        &mut out,
        "log",
        &[lines.len().to_string(), kept.len().to_string()],
    );
    for problem in &problems {
        record(&mut out, "problem", problem);
    }
    for line in kept {
        record(&mut out, "line", &[(*line).to_owned()]);
    }
    out
}

/// A forge whose API keeps no viewed files has them kept by Vyne, with the pending review.
fn keeps_viewed(kind: &str) -> bool {
    matches!(kind, "gitlab" | "forgejo" | "gitea")
}

/// A call that waits for the network may only be made in a task.
pub(crate) fn in_task(name: &str) -> Result<(), String> {
    if crate::tasks::on_task() {
        Ok(())
    } else {
        Err(format!(
            "{name} waits for the network: call it in a task (see start-task!), never in a command"
        ))
    }
}

pub(crate) fn root_of(root: &str) -> Result<&Path, String> {
    let path = Path::new(root);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err("a root is a full path".to_owned())
    }
}

/// Seconds since 1970 of an RFC 3339 time, or `None` if it is not one.
fn unix_of(time: &str) -> Option<i64> {
    let number = |from: usize, to: usize| -> Option<i64> { time.get(from..to)?.parse().ok() };
    let bytes = time.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[13] != b':' {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let rest = time
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match rest.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let zone = |from: usize, to: usize| -> Option<i64> { rest.get(from..to)?.parse().ok() };
            let seconds = zone(1, 3)? * 3600 + zone(4, 6)? * 60;
            if sign == '-' { -seconds } else { seconds }
        }
        _ => 0,
    };
    // Days from the civil date, by Howard Hinnant's algorithm.
    let (year, month) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = year.div_euclid(400);
    let in_era = year - era * 400;
    let in_year = (153 * month + 2) / 5 + day - 1;
    let days = era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + in_year - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// How long before `now` (seconds since 1970) a time was, in a few words; its date when it
/// is a month or more ago, or when it is not a time.
pub(crate) fn ago(created: &str, now: i64) -> String {
    let date = || created.chars().take(10).collect::<String>();
    let Some(then) = unix_of(created) else {
        return date();
    };
    let seconds = now - then;
    let (count, unit) = match seconds {
        ..=59 => return "just now".to_owned(),
        60..=3599 => (seconds / 60, "minute"),
        3600..=86_399 => (seconds / 3600, "hour"),
        86_400..=172_799 => return "yesterday".to_owned(),
        172_800..=2_591_999 => (seconds / 86_400, "day"),
        _ => return date(),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

pub(crate) fn register(engine: &mut Engine) {
    // How long ago a time the forge gave was ("2 hours ago"), for the review's threads.
    engine.register_fn("forge-ago", |created: String| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0));
        ago(&created, now)
    });
    engine.register_fn("forge-of", |root: String, hosts: String| {
        let found = locate(root_of(&root)?, &hosts)?;
        let Located {
            repo,
            kind,
            branch,
            upstream,
            ..
        } = found;
        Ok::<_, String>(vec![
            kind.to_owned(),
            repo.host,
            repo.owner,
            repo.name,
            branch,
            upstream,
        ])
    });
    engine.register_fn(
        "forge-pull-for-branch",
        |root: String, hosts: String, base: String| {
            in_task("forge-pull-for-branch")?;
            let (located, forge) = connect(root_of(&root)?, &hosts, &base)?;
            if located.upstream.is_empty() {
                return Err(
                    "the head is detached: there is no branch whose pull request to find"
                        .to_owned(),
                );
            }
            let found = forge.pull_for_branch(&located.upstream)?;
            Ok::<_, String>(found.map_or_else(String::new, |number| number.to_string()))
        },
    );
    engine.register_fn(
        "forge-review",
        |root: String, hosts: String, base: String, number: usize| {
            in_task("forge-review")?;
            let root = root_of(&root)?;
            let (located, forge) = connect(root, &hosts, &base)?;
            let mut pull = forge.pull(number as u64)?;
            let files = forge.files(number as u64)?;
            let threads = forge.threads(number as u64)?;
            let viewed = if keeps_viewed(located.kind) {
                pending::file_of(root, &located.repo.owner, &located.repo.name, number as u64)
                    .and_then(|path| pending::load(&path))
                    .map(|kept| kept.map(|kept| kept.viewed).unwrap_or_default())
            } else {
                forge.viewed(number as u64)
            }
            .unwrap_or_else(|error| {
                pull.notes
                    .push(format!("The files you viewed could not be read: {error}"));
                Vec::new()
            });
            Ok::<_, String>(encode(
                &forge.login().unwrap_or_default(),
                &pull,
                &files,
                &threads,
                &viewed,
            ))
        },
    );
    // What changed in one commit of a pull request (`kind` "commit", `from` its hash), or
    // from one commit to another (`kind` "since": `from` is the commit of your review and
    // `to` the head), as the "file", "line" and "note" records of forge-review, with no
    // threads, which are on the whole pull request's lines and not on these.
    engine.register_fn(
        "forge-changes",
        |root: String, hosts: String, base: String, kind: String, from: String, to: String| {
            in_task("forge-changes")?;
            let (_, forge) = connect(root_of(&root)?, &hosts, &base)?;
            let sha_ok = |sha: &str| {
                (1..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit())
            };
            if !sha_ok(&from) || (kind == "since" && !sha_ok(&to)) {
                return Err("a commit is named by its hash".to_owned());
            }
            let files = match kind.as_str() {
                "commit" => forge.commit_files(&from)?,
                "since" => forge.compare_files(&from, &to)?,
                other => {
                    return Err(format!(
                        "{other:?} is not a kind of changes: commit or since"
                    ));
                }
            };
            Ok::<_, String>(encode_files(
                &files,
                &Listed {
                    items: Vec::new(),
                    cut: false,
                },
                &[],
                Vec::new(),
            ))
        },
    );
    // The log of a check, by the id forge-review gives it, read for its errors: see
    // `digest`.
    engine.register_fn(
        "forge-check-log",
        |root: String, hosts: String, base: String, id: String| {
            in_task("forge-check-log")?;
            let (_, forge) = connect(root_of(&root)?, &hosts, &base)?;
            let log = forge.check_log(&Check {
                id,
                ..Check::default()
            })?;
            Ok::<_, String>(digest(&clean(&log)))
        },
    );
    // Tries a token that was typed, and keeps it in the keychain; says whose it is.
    engine.register_fn(
        "forge-keep-token",
        |root: String, hosts: String, base: String, token: String| {
            in_task("forge-keep-token")?;
            keep_token(root_of(&root)?, &hosts, &base, &token)
        },
    );
    // Starts failed checks again, given their ids and pages in turn; says what was started.
    engine.register_fn(
        "forge-check-rerun",
        |root: String, hosts: String, base: String, ids: Vec<String>, urls: Vec<String>| {
            in_task("forge-check-rerun")?;
            let (_, forge) = connect(root_of(&root)?, &hosts, &base)?;
            let failed: Vec<Check> = ids
                .into_iter()
                .zip(urls)
                .map(|(id, url)| Check {
                    id,
                    url,
                    ..Check::default()
                })
                .collect();
            forge.rerun(&failed)
        },
    );
    // Where a token for the repository's forge may come from, and which of those hold one
    // now: records "forge" (kind, host, the command that signs in with its own tool),
    // "env" (variable, "set" or "not set"), "tool" (its name, state) and "keychain"
    // (service, account, state, the command that keeps a token there, or empty). Only
    // whether there is a token is said, never the token.
    engine.register_fn(
        "forge-signin",
        |root: String, hosts: String, base: String| {
            let found = locate(root_of(&root)?, &hosts)?;
            let testing = !base.is_empty();
            let host = found.repo.host.clone();
            let has = |token: Option<String>| {
                if testing {
                    "not asked"
                } else if token.is_some() {
                    "has a token"
                } else {
                    "has no token"
                }
            };
            let mut out = Vec::new();
            record(
                &mut out,
                "forge",
                &[
                    found.kind.to_owned(),
                    host.clone(),
                    login_command(&host, found.kind),
                ],
            );
            for name in env_names(&host) {
                let set =
                    !testing && process_env(&name).is_some_and(|value| !value.trim().is_empty());
                record(
                    &mut out,
                    "env",
                    &[
                        name,
                        if testing {
                            "not asked"
                        } else if set {
                            "set"
                        } else {
                            "not set"
                        }
                        .to_owned(),
                    ],
                );
            }
            let (tool, state) = match found.kind {
                "gitlab" => (
                    "glab",
                    if testing {
                        None
                    } else {
                        token_from_tool(&host, "gitlab")
                    },
                ),
                "forgejo" | "gitea" => (
                    "tea",
                    if testing {
                        None
                    } else {
                        crate::forgejo::token_from_tea(&host)
                    },
                ),
                _ => (
                    "gh",
                    if testing {
                        None
                    } else {
                        token_from_tool(&host, "github")
                    },
                ),
            };
            record(&mut out, "tool", &[tool.to_owned(), has(state).to_owned()]);
            record(
                &mut out,
                "keychain",
                &[
                    SERVICE.to_owned(),
                    host.clone(),
                    has(if testing {
                        None
                    } else {
                        token_from_keychain(&host)
                    })
                    .to_owned(),
                    if cfg!(target_os = "macos") {
                        format!("security add-generic-password -s {SERVICE} -a {host} -w")
                    } else {
                        String::new()
                    },
                ],
            );
            Ok::<_, String>(out)
        },
    );
    // Where a comment on the rows from a first to a last goes: line, side, and for more
    // than a row the first line and its side, as numbers in the old and new text.
    engine.register_fn(
        "forge-anchor",
        |first_old: String, first_new: String, last_old: String, last_new: String| {
            let found = pending::anchor((&first_old, &first_new), (&last_old, &last_new))?;
            Ok::<_, String>(vec![
                found.line.to_string(),
                found.side.to_owned(),
                found
                    .start_line
                    .map_or_else(String::new, |line| line.to_string()),
                found.start_side.unwrap_or_default().to_owned(),
            ])
        },
    );
    // The pending review's file, which is local: see pending.rs. `op` is "load", "comment"
    // (fields: head, path, line, side, first line, first side, text), "reply" (head,
    // thread, number of its first comment, text), "body" (head, text), "begin" (head, base,
    // start: kept the first time) or "remove" (id).
    engine.register_fn(
        "forge-pending",
        |root: String,
         owner: String,
         repo: String,
         number: usize,
         op: String,
         fields: Vec<String>| {
            let path = pending::file_of(root_of(&root)?, &owner, &repo, number as u64)?;
            let mut pending = pending::load(&path)?;
            if op == "load" {
                let mut out = Vec::new();
                if let Some(pending) = pending {
                    record(&mut out, "pending", &[pending.head, clean(&pending.body)]);
                    for c in pending.comments {
                        let line = c.line.to_string();
                        let start = c
                            .start_line
                            .map_or_else(String::new, |line| line.to_string());
                        record(
                            &mut out,
                            "comment",
                            &[
                                c.id,
                                c.path,
                                line,
                                c.side,
                                start,
                                c.start_side.unwrap_or_default(),
                                clean(&c.body),
                                clean(&c.by),
                            ],
                        );
                    }
                    for r in pending.replies {
                        record(
                            &mut out,
                            "reply",
                            &[r.id, r.thread, r.to.to_string(), clean(&r.body)],
                        );
                    }
                }
                return Ok::<_, String>(out);
            }
            let field = |at: usize| {
                fields
                    .get(at)
                    .cloned()
                    .ok_or_else(|| format!("{op} needs more fields"))
            };
            let number_of = |at: usize| {
                field(at)?
                    .parse::<u64>()
                    .map_err(|_| "not a number".to_owned())
            };
            if op == "remove" {
                if let Some(pending) = pending.as_mut()
                    && pending.remove(&field(0)?)
                {
                    pending::save(&path, pending)?;
                }
                return Ok(Vec::new());
            }
            let mut now = pending.unwrap_or_default();
            if now.head.is_empty() {
                now.head = field(0)?;
                if op == "begin" {
                    // GitLab places a comment against the diff's base and start too.
                    now.base = fields.get(1).cloned().unwrap_or_default();
                    now.start = fields.get(2).cloned().unwrap_or_default();
                }
            }
            let made = match op.as_str() {
                // The review begins: its commits are kept, and nothing else.
                "begin" => String::new(),
                "comment" => {
                    let start = field(4)?;
                    now.add_comment(NewComment {
                        id: String::new(),
                        path: field(1)?,
                        line: number_of(2)?,
                        side: field(3)?,
                        start_line: start.parse().ok(),
                        start_side: if start.is_empty() {
                            None
                        } else {
                            Some(field(5)?)
                        },
                        body: field(6)?,
                        by: String::new(),
                    })
                }
                "reply" => now.add_reply(Reply {
                    id: String::new(),
                    thread: field(1)?,
                    to: number_of(2)?,
                    body: field(3)?,
                }),
                "body" => {
                    now.body = field(1)?;
                    String::new()
                }
                other => return Err(format!("{other:?} is not an operation on a pending review")),
            };
            pending::save(&path, &now)?;
            Ok(vec![made])
        },
    );
    // Submits the pending review of a pull request: its replies, each at once, then its
    // comments and summary as one review of the commit it was begun against. `current` is
    // the head the screen shows, to say if the pull request has moved. A failure leaves the
    // file as it was, but for the replies already sent. Returns what to say.
    engine.register_fn(
        "forge-submit",
        |root: String, hosts: String, base: String, number: usize, event: String, current: String| {
            in_task("forge-submit")?;
            let event = Event::parse(&event)?;
            let root = root_of(&root)?;
            let (located, forge) = connect(root, &hosts, &base)?;
            let path = pending::file_of(root, &located.repo.owner, &located.repo.name, number as u64)?;
            let mut review = pending::load(&path)?.unwrap_or_default();
            let body = review.body.trim().to_owned();
            if event == Event::Comment && body.is_empty() && review.is_empty() {
                return Err("There is nothing to submit: write a comment, a reply or a summary first".to_owned());
            }
            let head = if review.head.is_empty() { current.clone() } else { review.head.clone() };
            let at = At { head: head.clone(), base: review.base.clone(), start: review.start.clone() };
            let (comments, replies) = (review.comments.len(), review.replies.len());
            review.body = body.clone();
            let (sending_comments, sending_replies) = (review.comments.clone(), review.replies.clone());
            forge
                .submit_review(number as u64, &at, event, &body, &sending_comments, &sending_replies, &mut |id| {
                    // A reply or comment that has gone must not go twice if the review is sent again.
                    if review.remove(id) {
                        let _ = pending::save(&path, &review);
                    }
                })?;
            // The files marked viewed are kept: they are Vyne's own on a forge that keeps none.
            if review.viewed.is_empty() {
                pending::clear(&path);
            } else {
                let kept = Pending { viewed: std::mem::take(&mut review.viewed), ..Pending::default() };
                pending::save(&path, &kept)?;
            }
            let words = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
            let mut said = format!(
                "Submitted: {}, {}",
                words(comments, "comment", "comments"),
                words(replies, "reply", "replies")
            );
            if !current.is_empty() && current != head {
                let short: String = head.chars().take(7).collect();
                said.push_str(&format!(". The pull request has moved on since this review began: its comments are placed on {short}"));
            }
            Ok::<_, String>(vec![said])
        },
    );
    // Resolves (`resolved` "true") or reopens a thread, by the forge's name for it.
    engine.register_fn(
        "forge-resolve",
        |root: String, hosts: String, base: String, thread: String, resolved: String| {
            in_task("forge-resolve")?;
            let (_, forge) = connect(root_of(&root)?, &hosts, &base)?;
            forge.resolve(&thread, resolved == "true")
        },
    );
    // Marks a file of a pull request viewed (`viewed` "true") or not. A forge that keeps no
    // viewed files has it kept in the pending review's file, and nothing is sent.
    engine.register_fn(
        "forge-viewed",
        |root: String, hosts: String, base: String, number: usize, path: String, viewed: String| {
            in_task("forge-viewed")?;
            let root = root_of(&root)?;
            let located = locate(root, &hosts)?;
            if keeps_viewed(located.kind) {
                let file =
                    pending::file_of(root, &located.repo.owner, &located.repo.name, number as u64)?;
                let mut now = pending::load(&file)?.unwrap_or_default();
                now.viewed.retain(|kept| *kept != path);
                if viewed == "true" {
                    now.viewed.push(path);
                }
                return if now.is_blank() {
                    pending::clear(&file);
                    Ok(())
                } else {
                    pending::save(&file, &now)
                };
            }
            let (_, forge) = connect(root, &hosts, &base)?;
            forge.mark_viewed(number as u64, &path, viewed == "true")
        },
    );
    // Only a server on this machine is ever asked with it.
    engine.register_fn("%forge-test-token!", |token: String| {
        *TEST_TOKEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(token);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewers_are_the_last_word_of_each_and_asking_again_wins() {
        let said = |login: &str, state: &str| (login.to_owned(), state.to_owned());
        let found = reviewer_states(
            &[
                said("ada", "APPROVED"),
                said("ben", "CHANGES_REQUESTED"),
                said("ben", "COMMENTED"),
                said("cy", "APPROVED"),
                said("cy", "DISMISSED"),
                said("di", "APPROVED"),
            ],
            &["di".to_owned(), "eve".to_owned()],
        );
        let pairs: Vec<(&str, &str)> = found
            .iter()
            .map(|one| (one.login.as_str(), one.state.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("ada", "approved"),
                ("ben", "changes"),
                ("di", "requested"),
                ("eve", "requested")
            ]
        );
    }

    #[test]
    fn a_log_is_read_for_its_errors_and_where_they_are() {
        let log = "2026-12-01T10:00:00.1234567Z Compiling x\n\
2026-12-01T10:00:01.0000000Z warning: unused import: `std::fs`\n\
2026-12-01T10:00:01.0000000Z   --> src/vcs.rs:4:5\n\
error: this `if` has identical blocks\n\
  --> crates/a/src/vcs.rs:91:5\n\
src/main.rs:7:3: error: expected ;\n\
##[error]Process completed with exit code 1.\n\
an errored line is not an error\n";
        let records = digest(log);
        let flat: Vec<&str> = records.iter().map(String::as_str).collect();
        assert_eq!(&flat[..4], ["log", "2", "8", "8"]);
        let problems: Vec<&[&str]> = flat[4..]
            .chunks(5)
            .take_while(|chunk| chunk[0] == "problem")
            .map(|chunk| &chunk[2..])
            .collect();
        assert_eq!(
            problems,
            [
                &[
                    "error",
                    "this `if` has identical blocks",
                    "crates/a/src/vcs.rs:91:5"
                ][..],
                &["error", "expected ;", "src/main.rs:7:3"][..],
                &["error", "Process completed with exit code 1.", ""][..],
                &["warning", "unused import: `std::fs`", "src/vcs.rs:4:5"][..],
            ]
        );
        assert!(
            records
                .iter()
                .filter(|text| text.as_str() == "line")
                .count()
                == 8
        );
    }

    #[test]
    fn a_token_variable_belongs_to_its_host() {
        let get = |set: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                set.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            }
        };
        let env = get(&[
            ("GH_TOKEN", " ghp_x \n"),
            ("GITLAB_TOKEN", "glpat_y"),
            ("VYNE_FORGE_TOKEN_GIT_EXAMPLE_ORG", "mine"),
        ]);
        assert_eq!(token_from_env("github.com", &env).as_deref(), Some("ghp_x"));
        // gitlab.com's variable is not sent to a self-hosted GitLab, nor GitHub's to another host.
        assert_eq!(
            token_from_env("git.example.org", &env).as_deref(),
            Some("mine")
        );
        assert_eq!(
            token_from_env("gitlab.com", &env).as_deref(),
            Some("glpat_y")
        );
        assert_eq!(token_from_env("ghe.example.org", &env), None);
        assert_eq!(
            env_names("git.example.org"),
            ["VYNE_FORGE_TOKEN_GIT_EXAMPLE_ORG"]
        );
        let spaced = get(&[("GH_TOKEN", "has space")]);
        assert_eq!(token_from_env("github.com", &spaced), None);
    }

    #[test]
    fn no_token_is_said_in_words_the_sign_in_screen_knows() {
        let said = not_signed_in("git.example.org", "gitlab");
        assert!(
            said.starts_with("not signed in to git.example.org: run glab auth login"),
            "{said}"
        );
        assert!(said.contains("VYNE_FORGE_TOKEN_GIT_EXAMPLE_ORG"), "{said}");
    }

    #[test]
    fn what_github_says_of_merging_is_said_in_words() {
        let merge = |mergeable: Value, state: &str| {
            github_merge(
                &json!({"mergeable": mergeable, "mergeable_state": state, "base": {"ref": "main"}}),
            )
        };
        assert_eq!(merge(json!(true), "clean").state, "ready");
        assert_eq!(merge(Value::Null, "unknown").state, "unknown");
        let behind = merge(json!(true), "behind");
        assert_eq!(
            (behind.state.as_str(), behind.words.contains("behind main")),
            ("blocked", true)
        );
        assert!(
            merge(json!(false), "dirty")
                .words
                .contains("conflicts with main")
        );
    }

    #[test]
    fn a_time_is_said_as_how_long_ago() {
        // 2026-12-03T12:00:00Z.
        let now = unix_of("2026-12-03T12:00:00Z").unwrap();
        assert_eq!(now, 1_796_299_200);
        assert_eq!(ago("2026-12-03T11:59:30Z", now), "just now");
        assert_eq!(ago("2026-12-03T11:59:00Z", now), "1 minute ago");
        assert_eq!(ago("2026-12-03T10:00:00.123Z", now), "2 hours ago");
        assert_eq!(ago("2026-12-03T14:00:00+02:00", now), "just now");
        assert_eq!(ago("2026-12-02T10:00:00Z", now), "yesterday");
        assert_eq!(ago("2026-11-28T10:00:00Z", now), "5 days ago");
        assert_eq!(ago("2026-10-01T10:00:00Z", now), "2026-10-01");
        assert_eq!(ago("soon", now), "soon");
    }

    fn repo(url: &str) -> Option<(String, String, String)> {
        parse_remote(url).map(|r| (r.host, r.owner, r.name))
    }

    fn found(host: &str, owner: &str, name: &str) -> Option<(String, String, String)> {
        Some((host.to_owned(), owner.to_owned(), name.to_owned()))
    }

    #[test]
    fn remotes_are_read_in_every_form() {
        for url in [
            "https://github.com/o/r.git",
            "https://github.com/o/r",
            "https://github.com/o/r/",
            "https://user:secret@github.com/o/r.git",
            "git@github.com:o/r.git",
            "github.com:o/r",
            "ssh://git@github.com/o/r",
            "ssh://git@github.com:2222/o/r.git",
            "git://github.com/o/r.git",
        ] {
            assert_eq!(repo(url), found("github.com", "o", "r"), "{url}");
        }
        assert_eq!(
            repo("https://ghe.corp.example:8443/team/app.git"),
            found("ghe.corp.example:8443", "team", "app")
        );
        assert_eq!(
            repo("https://gitlab.com/a/b/c.git"),
            found("gitlab.com", "a/b", "c")
        );
        for url in [
            "",
            "/a/b",
            "./a:b/c",
            "https://github.com/o",
            "https://github.com/o/../r",
            "file:///a/b",
            "https://-x.com/o/r",
        ] {
            assert_eq!(repo(url), None, "{url}");
        }
    }

    #[test]
    fn the_forge_is_chosen_from_the_host() {
        assert_eq!(kind_of("github.com", ""), Ok("github"));
        assert_eq!(
            kind_of("ghe.example.com", "ghe.example.com = GitHub, x.org=gitlab"),
            Ok("github")
        );
        assert_eq!(kind_of("gitlab.com", ""), Ok("gitlab"));
        assert_eq!(
            kind_of("git.corp.example", "git.corp.example=GitLab"),
            Ok("gitlab")
        );
        assert_eq!(kind_of("codeberg.org", ""), Ok("forgejo"));
        assert_eq!(
            kind_of("git.corp.example", "git.corp.example = Gitea"),
            Ok("gitea")
        );
        assert!(
            kind_of("x.org", "")
                .unwrap_err()
                .contains("no forge for x.org")
        );
        assert!(
            kind_of("x.org", "x.org=svn")
                .unwrap_err()
                .contains("use github")
        );
    }

    #[test]
    fn forge_text_loses_escapes_and_controls() {
        assert_eq!(
            clean("a\u{1b}[31mred\u{1b}[0m b\u{7}c\r\nd\te"),
            "ared bc\nd e"
        );
        assert_eq!(
            clean("x\u{1b}]0;title\u{7}y\u{1b}]8;;http://e\u{1b}\\z"),
            "xyz"
        );
        assert_eq!(clean("a\u{202e}b\u{200b}c\u{9b}d"), "abcd");
    }

    #[test]
    fn only_this_machine_is_a_test_base() {
        assert!(
            loopback("http://127.0.0.1:9/x")
                && loopback("http://localhost")
                && loopback("http://[::1]:1")
        );
        assert!(
            !loopback("http://127.0.0.1.evil.com/")
                && !loopback("https://127.0.0.1")
                && !loopback("http://example.com")
        );
    }

    #[test]
    fn a_rate_limit_says_when_to_try_again_and_no_token() {
        let said = |status, headers: &[(&str, &str)]| {
            answer(Response {
                status,
                headers: headers
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
                body: br#"{"message":"API rate limit exceeded"}"#.to_vec(),
            })
            .unwrap_err()
        };
        assert!(
            said(
                403,
                &[("x-ratelimit-remaining", "0"), ("retry-after", "30")]
            )
            .contains("30 seconds")
        );
        assert!(said(429, &[("retry-after", "600")]).contains("10 minutes"));
        assert!(said(403, &[]).contains("GitHub answered 403: API rate limit exceeded"));
    }
}
