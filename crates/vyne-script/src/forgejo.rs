//! Forgejo's and Gitea's backend of the `Forge` trait (R3): pull requests of codeberg.org and
//! of a self-hosted Forgejo or Gitea, through the same review screens as GitHub's. Both
//! speak API v1 (`https://HOST/api/v1`), so one struct serves them, with the kind's name
//! kept for what it says. See `docs/features/forge.md`. The token is sent only as
//! `Authorization: token`, is taken out of whatever an error says, and every string read is
//! cleaned (see `forge::clean`).
//!
//! What the API lacks is said and not faked: no thread ids (a thread is the comments of one
//! path, side and line), no reply to a comment (a reply is a new comment on the same line),
//! no comment on a range (it goes on its last line), no resolving, and no viewed files
//! (Vyne keeps them, see `pending.rs`).

use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::forge::{
    At, ChangedFile, Check, Comment, CommitInfo, Event, Forge, Listed, MOST_COMMITS, MOST_FILES,
    MOST_THREADS, Merge, NewComment, Pull, REQUEST, Reply, Repo, Thread, clean, percent,
    reviewer_states, text, wait_words,
};
use crate::http::{self, Response};

/// What one review reads twice, read once.
#[derive(Default)]
struct Kept {
    reviews: Option<(Vec<Value>, bool)>,
}

pub(crate) struct Forgejo {
    rest: String,
    token: String,
    repo: Repo,
    /// "Forgejo" or "Gitea".
    name: &'static str,
    login: OnceLock<String>,
    kept: Mutex<Kept>,
}

impl Forgejo {
    pub(crate) fn new(rest: String, token: String, repo: Repo, kind: &str) -> Forgejo {
        let name = if kind == "gitea" { "Gitea" } else { "Forgejo" };
        Forgejo {
            rest,
            token,
            repo,
            name,
            login: OnceLock::new(),
            kept: Mutex::new(Kept::default()),
        }
    }

    fn raw(&self, method: &str, path: &str, body: &str) -> Result<Response, String> {
        let headers = [
            ("authorization".to_owned(), format!("token {}", self.token)),
            ("accept".to_owned(), "application/json".to_owned()),
            ("content-type".to_owned(), "application/json".to_owned()),
        ];
        http::request(
            method,
            &format!("{}{path}", self.rest),
            &headers,
            body.as_bytes(),
            REQUEST,
        )
        .map_err(|error| error.replace(&self.token, "[redacted]"))
    }

    /// The answer as JSON. A server may say what it was sent, so what it says is cleaned of
    /// the token too.
    fn value(&self, response: Response) -> Result<Value, String> {
        answer(self.name, &self.repo.host, response)
            .map_err(|error| error.replace(&self.token, "[redacted]"))
    }

    fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value, String> {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        self.value(self.raw(method, path, &body)?)
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        self.send("GET", path, &Value::Null)
    }

    /// `/repos/OWNER/NAME`, each name one path segment.
    fn prefix(&self) -> String {
        format!(
            "/repos/{}/{}",
            percent(&self.repo.owner),
            percent(&self.repo.name)
        )
    }

    /// The items of a list, up to `most`, and whether more were left. A server's page size
    /// is its own (Gitea's is at most 50 unless it is set otherwise), so a page is never
    /// taken to be the last because it is short: the list ends at an empty page, or where
    /// the server's own count or links say so.
    fn list(&self, path: &str, most: usize) -> Result<(Vec<Value>, bool), String> {
        let mut all: Vec<Value> = Vec::new();
        for page in 1.. {
            let joined = if path.contains('?') { '&' } else { '?' };
            let response = self.raw("GET", &format!("{path}{joined}limit=50&page={page}"), "")?;
            let headers = response.headers.clone();
            let got = self.value(response)?;
            let items = got.as_array().ok_or("The forge's answer is not a list")?;
            if items.is_empty() {
                break;
            }
            all.extend(items.iter().cloned());
            let more = more_after(&headers, all.len());
            if all.len() >= most {
                let cut = all.len() > most || more != Some(false);
                all.truncate(most);
                return Ok((all, cut));
            }
            if more == Some(false) {
                break;
            }
        }
        Ok((all, false))
    }

    fn reviews(&self, number: u64) -> Result<(Vec<Value>, bool), String> {
        if let Some(read) = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .reviews
            .clone()
        {
            return Ok(read);
        }
        let read = self.list(&format!("{}/pulls/{number}/reviews", self.prefix()), 1000)?;
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .reviews = Some(read.clone());
        Ok(read)
    }

    fn checks(&self, sha: &str) -> Result<Vec<Check>, String> {
        let got = self.get(&format!(
            "{}/commits/{}/status?limit=50",
            self.prefix(),
            percent(sha)
        ))?;
        Ok(got["statuses"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|status| {
                let state = match text(&status["status"]) {
                    state if state.is_empty() => text(&status["state"]),
                    state => state,
                };
                Check {
                    name: text(&status["context"]),
                    state: if state == "error" {
                        "failure".to_owned()
                    } else {
                        state
                    },
                    id: String::new(),
                    url: text(&status["target_url"]),
                    seconds: String::new(),
                }
            })
            .collect())
    }

    /// The head of your latest review that was submitted, if you made one.
    fn reviewed(&self, number: u64) -> Result<Option<String>, String> {
        let me = self.login()?;
        let (reviews, _) = self.reviews(number)?;
        Ok(reviews
            .iter()
            .rfind(|review| {
                text(&review["user"]["login"]) == me
                    && !matches!(
                        text(&review["state"]).as_str(),
                        "PENDING" | "REQUEST_REVIEW"
                    )
            })
            .map(|review| text(&review["commit_id"]))
            .filter(|sha| !sha.is_empty()))
    }

    /// The patch of every file of a pull request, by path, from its `.diff`.
    fn patches(&self, number: u64) -> Result<Vec<(String, String)>, String> {
        let response = self.raw("GET", &format!("{}/pulls/{number}.diff", self.prefix()), "")?;
        if !(200..300).contains(&response.status) {
            return Err(self
                .value(response)
                .err()
                .unwrap_or_else(|| format!("{} answered no diff", self.name)));
        }
        Ok(split_diff(&clean(&String::from_utf8_lossy(&response.body))))
    }
}

/// Whether the server has more after `have` items: by its count of them (`x-total-count`),
/// else by its links, else not known.
fn more_after(headers: &[(String, String)], have: usize) -> Option<bool> {
    let header = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    };
    if let Some(total) =
        header("x-total-count").and_then(|total| total.trim().parse::<usize>().ok())
    {
        return Some(have < total);
    }
    header("link").map(|link| link.contains("rel=\"next\""))
}

/// What the API says is wrong: its `message`, with the reasons of `errors` if it lists any,
/// on one line.
fn said(value: &Value) -> String {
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
    said.replace('\n', " ").chars().take(300).collect()
}

/// The answer as JSON, or why there is none. Never holds the token.
fn answer(name: &str, host: &str, response: Response) -> Result<Value, String> {
    let header = |key: &str| {
        response
            .headers
            .iter()
            .find(|(found, _)| found == key)
            .map(|(_, value)| value.as_str())
    };
    match response.status {
        200..=299 if response.body.iter().all(u8::is_ascii_whitespace) => Ok(Value::Null),
        200..=299 => serde_json::from_slice(&response.body)
            .map_err(|_| format!("{name}'s answer could not be read")),
        401 => Err(format!(
            "{name} did not accept the token: sign in again (tea login add, or keep a new token in the keychain: \
             service vyne-forge, account {host})"
        )),
        status @ (403 | 429)
            if status == 429
                || header("x-ratelimit-remaining") == Some("0")
                || header("retry-after").is_some() =>
        {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let seconds = header("retry-after")
                .and_then(|text| text.trim().parse::<u64>().ok())
                .or_else(|| {
                    Some(
                        header("x-ratelimit-reset")?
                            .trim()
                            .parse::<u64>()
                            .ok()?
                            .saturating_sub(now),
                    )
                });
            Err(match seconds {
                Some(seconds) => format!(
                    "{name}'s rate limit is reached: try again in {}",
                    wait_words(seconds)
                ),
                None => format!("{name}'s rate limit is reached: try again later"),
            })
        }
        403 | 404 => Err(format!(
            "{name} has no such pull request, or the token cannot see it"
        )),
        status => {
            let said =
                said(&serde_json::from_slice::<Value>(&response.body).unwrap_or(Value::Null));
            Err(if said.is_empty() {
                format!("{name} answered {status}")
            } else {
                format!("{name} answered {status}: {said}")
            })
        }
    }
}

/// The patches of a unified diff of several files, as `git diff` writes it, by the path
/// the file has now: each from its first `@@` on. A file with no hunk (binary, a pure
/// rename or mode change) has none.
// shortcut: a path git quotes (a non-ASCII or special name) is not matched, so that file
// shows as having no text changes; fix when a forge's diff is seen quoting them.
pub(crate) fn split_diff(diff: &str) -> Vec<(String, String)> {
    let mut sections: Vec<Vec<&str>> = Vec::new();
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            sections.push(Vec::new());
        }
        if let Some(section) = sections.last_mut() {
            section.push(line);
        }
    }
    sections
        .into_iter()
        .filter_map(|lines| {
            let at = lines.iter().position(|line| line.starts_with("@@ "));
            let head = &lines[..at.unwrap_or(lines.len())];
            let path = head
                .iter()
                .find_map(|line| line.strip_prefix("rename to "))
                .or_else(|| head.iter().find_map(|line| line.strip_prefix("+++ b/")))
                .or_else(|| head.iter().find_map(|line| line.strip_prefix("--- a/")))
                .map(str::to_owned)
                .or_else(|| header_path(lines.first()?))?;
            let patch = at.map(|at| lines[at..].join("\n").trim_end_matches('\n').to_owned());
            Some((path, patch.unwrap_or_default()))
        })
        .collect()
}

/// The new path of `diff --git a/P b/Q`: where the halves are the same file, else after
/// the last ` b/`.
fn header_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("diff --git a/")?;
    let mut last = None;
    for (at, _) in rest.match_indices(" b/") {
        let (old, new) = (&rest[..at], &rest[at + 3..]);
        if old == new {
            return Some(new.to_owned());
        }
        last = Some(new.to_owned());
    }
    last
}

/// A comment on a pull request's review as the API gives it, read for grouping.
#[derive(Debug)]
struct Raw {
    id: u64,
    path: String,
    body: String,
    author: String,
    created: String,
    /// The side and line it is on; none when it has no place in the diff as it is.
    place: Option<(&'static str, u64)>,
    commit: String,
    resolved: bool,
}

impl Raw {
    /// A review's comment: `position` is the line in the new file and `original_position`
    /// in the old, each 0 when the comment is not on that side.
    // assumed from Gitea's `PullReviewComment` (`position` is `LineNum`, `original_position`
    // `OldLineNum`), not checked against a running server.
    fn read(comment: &Value) -> Raw {
        let (new, old) = (
            comment["position"].as_u64().unwrap_or(0),
            comment["original_position"].as_u64().unwrap_or(0),
        );
        Raw {
            id: comment["id"].as_u64().unwrap_or(0),
            path: text(&comment["path"]),
            body: text(&comment["body"]),
            author: text(&comment["user"]["login"]),
            created: text(&comment["created_at"]),
            place: if new > 0 {
                Some(("RIGHT", new))
            } else if old > 0 {
                Some(("LEFT", old))
            } else {
                None
            },
            commit: text(&comment["commit_id"]),
            resolved: comment["resolver"].is_object(),
        }
    }
}

/// Threads from the comments of the reviews: the API has none, so the comments on one
/// path, side and line make one (and those of a path that have no line, from one commit,
/// are an outdated one). A thread is resolved when one of its comments has a resolver.
fn group(mut raws: Vec<Raw>) -> Vec<Thread> {
    raws.sort_by_key(|raw| raw.id);
    let mut threads: Vec<Thread> = Vec::new();
    for raw in raws {
        let id = match raw.place {
            Some((side, line)) => format!("{side}:{line}:{}", raw.path),
            None => format!("outdated:{}:{}", raw.commit, raw.path),
        };
        let comment = Comment {
            author: raw.author,
            body: raw.body,
            created: raw.created,
            number: raw.id,
        };
        match threads.iter_mut().find(|thread| thread.id == id) {
            Some(thread) => {
                thread.resolved |= raw.resolved;
                thread.comments.push(comment);
            }
            None => threads.push(Thread {
                id,
                path: raw.path,
                line: raw.place.map(|(_, line)| line),
                start_line: None,
                side: raw.place.map_or("", |(side, _)| side).to_owned(),
                outdated: raw.place.is_none(),
                resolved: raw.resolved,
                comments: vec![comment],
            }),
        }
    }
    threads
}

/// Where a reply goes: a line of a path, or the pull request's general conversation.
#[derive(Debug, PartialEq, Eq)]
enum Target<'a> {
    Line {
        path: &'a str,
        side: &'a str,
        line: u64,
    },
    General,
}

fn target_of<'a>(name: &str, id: &'a str) -> Result<Target<'a>, String> {
    if id.starts_with("review:") {
        return Ok(Target::General);
    }
    if id.starts_with("outdated:") {
        return Err(format!(
            "{name} has no reply to a comment: it takes a comment on a line of the diff as it is now, and this one's line has gone"
        ));
    }
    let mut parts = id.splitn(3, ':');
    match (
        parts.next(),
        parts.next().and_then(|line| line.parse().ok()),
        parts.next(),
    ) {
        (Some(side @ ("RIGHT" | "LEFT")), Some(line), Some(path)) => {
            Ok(Target::Line { path, side, line })
        }
        _ => Err(format!("{id:?} is not a thread of {name}")),
    }
}

/// A review's comment as the API takes it: the line in the new text (`new_position`) or in
/// the old (`old_position`). It has no range: one is put on its last line, with its lines
/// said first.
fn review_comment(path: &str, side: &str, line: u64, first: Option<u64>, body: &str) -> Value {
    let body = match first {
        Some(first) if first != line => format!("(lines {first} to {line})\n{body}"),
        _ => body.to_owned(),
    };
    let key = if side == "LEFT" {
        "old_position"
    } else {
        "new_position"
    };
    json!({"path": path, "body": body, key: line})
}

impl Forge for Forgejo {
    fn login(&self) -> Result<String, String> {
        if let Some(login) = self.login.get() {
            return Ok(login.clone());
        }
        let login = text(&self.get("/user")?["login"]);
        Ok(self.login.get_or_init(|| login).clone())
    }

    fn pull_for_branch(&self, branch: &str) -> Result<Option<u64>, String> {
        let (pulls, _) = self.list(&format!("{}/pulls?state=open", self.prefix()), 1000)?;
        // A pull request from a fork has the same branch name in another repository.
        let mine = format!("{}/{}", self.repo.owner, self.repo.name).to_lowercase();
        Ok(pulls
            .iter()
            .find(|pull| {
                text(&pull["head"]["ref"]) == branch
                    && text(&pull["head"]["repo"]["full_name"]).to_lowercase() == mine
            })
            .and_then(|pull| pull["number"].as_u64()))
    }

    fn pull(&self, number: u64) -> Result<Pull, String> {
        let got = self.get(&format!("{}/pulls/{number}", self.prefix()))?;
        let title = text(&got["title"]);
        let mut pull = Pull {
            number,
            body: text(&got["body"]),
            author: text(&got["user"]["login"]),
            state: if got["merged"].as_bool() == Some(true) {
                "merged".to_owned()
            } else {
                text(&got["state"])
            },
            draft: got["draft"].as_bool() == Some(true)
                || ["wip:", "[wip]"]
                    .iter()
                    .any(|mark| title.to_lowercase().starts_with(mark)),
            base_ref: text(&got["base"]["ref"]),
            base_sha: text(&got["base"]["sha"]),
            start_sha: text(&got["merge_base"]),
            head_ref: text(&got["head"]["ref"]),
            head_sha: text(&got["head"]["sha"]),
            url: text(&got["html_url"]),
            title,
            labels: got["labels"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|label| text(&label["name"]))
                .collect(),
            merge: match got["mergeable"].as_bool() {
                Some(true) => Merge {
                    state: "ready".to_owned(),
                    words: "Can be merged".to_owned(),
                },
                Some(false) => Merge {
                    state: "blocked".to_owned(),
                    words: format!(
                        "Cannot be merged yet: it has conflicts, or the branch's rules are not met ({} does not say which)",
                        self.name
                    ),
                },
                None => Merge {
                    state: "unknown".to_owned(),
                    words: format!("{} does not say whether it can be merged", self.name),
                },
            },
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
        let (commits, cut) = self.list(
            &format!("{}/pulls/{number}/commits", self.prefix()),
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
        // The screen counts from the oldest; the API's order is not documented, so the head
        // commit says which end it is.
        if pull
            .commits
            .first()
            .is_some_and(|first| first.sha == pull.head_sha)
        {
            pull.commits.reverse();
        }
        if cut {
            pull.notes
                .push(format!("Only the first {MOST_COMMITS} commits are read."));
        }
        match self.reviewed(number) {
            Ok(sha) => pull.reviewed_sha = sha,
            Err(error) => pull
                .notes
                .push(format!("Your last review could not be read: {error}")),
        }
        let said: Vec<(String, String)> = self
            .reviews(number)
            .map(|(reviews, _)| {
                reviews
                    .iter()
                    .map(|review| (text(&review["user"]["login"]), text(&review["state"])))
                    .collect()
            })
            .unwrap_or_default();
        pull.reviewers = reviewer_states(&said, &requested);
        Ok(pull)
    }

    /// A commit's changes, from its `.diff`: the files are named by the diff alone, so a
    /// rename shows as the new name.
    fn commit_files(&self, sha: &str) -> Result<Listed<ChangedFile>, String> {
        let response = self.raw(
            "GET",
            &format!("{}/git/commits/{}.diff", self.prefix(), percent(sha)),
            "",
        )?;
        if !(200..300).contains(&response.status) {
            return Err(self
                .value(response)
                .err()
                .unwrap_or_else(|| format!("{} answered no diff", self.name)));
        }
        let patches = split_diff(&clean(&String::from_utf8_lossy(&response.body)));
        let cut = patches.len() > MOST_FILES;
        let items = patches
            .into_iter()
            .take(MOST_FILES)
            .map(|(path, patch)| {
                let (additions, deletions) = crate::gitlab::count(&patch);
                ChangedFile {
                    path,
                    previous: String::new(),
                    status: "modified".to_owned(),
                    additions,
                    deletions,
                    patch: (!patch.is_empty()).then_some(patch),
                }
            })
            .collect();
        Ok(Listed { items, cut })
    }

    // check_log and compare_files stay as the trait has them: a status has no log, and
    // Forgejo's API names no direct comparison of two commits.

    fn files(&self, number: u64) -> Result<Listed<ChangedFile>, String> {
        let (files, cut) = self.list(
            &format!("{}/pulls/{number}/files", self.prefix()),
            MOST_FILES,
        )?;
        let patches = self
            .patches(number)
            .map_err(|error| format!("The changes could not be read: {error}"))?;
        let items = files
            .iter()
            .map(|file| {
                let path = text(&file["filename"]);
                ChangedFile {
                    previous: text(&file["previous_filename"]),
                    status: match text(&file["status"]).as_str() {
                        "deleted" => "removed".to_owned(),
                        other => other.to_owned(),
                    },
                    additions: file["additions"].as_u64().unwrap_or(0),
                    deletions: file["deletions"].as_u64().unwrap_or(0),
                    patch: patches
                        .iter()
                        .find(|(name, patch)| *name == path && !patch.is_empty())
                        .map(|(_, patch)| patch.clone()),
                    path,
                }
            })
            .collect();
        Ok(Listed { items, cut })
    }

    fn threads(&self, number: u64) -> Result<Listed<Thread>, String> {
        let (reviews, _) = self.reviews(number)?;
        let mut general = Vec::new();
        let mut raws = Vec::new();
        for review in &reviews {
            if text(&review["state"]) == "PENDING" {
                continue;
            }
            let id = review["id"].as_u64().unwrap_or(0);
            let body = text(&review["body"]);
            if !body.is_empty() {
                general.push(Thread {
                    id: format!("review:{id}"),
                    path: String::new(),
                    line: None,
                    start_line: None,
                    side: String::new(),
                    outdated: false,
                    resolved: false,
                    comments: vec![Comment {
                        author: text(&review["user"]["login"]),
                        body,
                        created: text(&review["submitted_at"]),
                        number: id,
                    }],
                });
            }
            if review["comments_count"].as_u64() == Some(0) {
                continue;
            }
            let got = self.get(&format!(
                "{}/pulls/{number}/reviews/{id}/comments",
                self.prefix()
            ))?;
            raws.extend(
                got.as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .map(Raw::read),
            );
        }
        let mut items = general;
        items.extend(group(raws));
        let cut = items.len() > MOST_THREADS;
        items.truncate(MOST_THREADS);
        Ok(Listed { items, cut })
    }

    fn viewed(&self, _number: u64) -> Result<Vec<String>, String> {
        Err(format!(
            "{} keeps no viewed files: Vyne keeps them with your pending review",
            self.name
        ))
    }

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
        // All the replies are placed before anything is sent.
        let mut lines = Vec::new();
        let mut general = Vec::new();
        for reply in replies {
            match target_of(self.name, &reply.thread)? {
                Target::Line { path, side, line } => {
                    lines.push(review_comment(path, side, line, None, &reply.body))
                }
                Target::General => general.push(reply),
            }
        }
        let mut done = 0;
        let prefix = self.prefix();
        // A reply to a review's own text goes to the pull request's conversation, at once.
        for reply in general {
            self.send(
                "POST",
                &format!("{prefix}/issues/{number}/comments"),
                &json!({"body": reply.body}),
            )
            .map_err(|error| format!("A reply was not sent: {error}"))?;
            sent(&reply.id);
            done += 1;
        }
        if event == Event::Comment && body.is_empty() && comments.is_empty() && lines.is_empty() {
            return Ok(());
        }
        lines.extend(comments.iter().map(|comment| {
            review_comment(
                &comment.path,
                &comment.side,
                comment.line,
                comment.start_line,
                &comment.body,
            )
        }));
        let event = match event {
            Event::Comment => "COMMENT",
            Event::Approve => "APPROVED",
            Event::RequestChanges => "REQUEST_CHANGES",
        };
        let mut review = json!({"commit_id": at.head, "event": event, "comments": lines});
        if !body.is_empty() {
            review["body"] = json!(body);
        }
        self.send("POST", &format!("{prefix}/pulls/{number}/reviews"), &review)
            .map_err(|error| {
                let already = if done > 0 {
                    format!(" ({done} replies were already sent)")
                } else {
                    String::new()
                };
                format!("The review was not sent: {error}{already}")
            })?;
        Ok(())
    }

    fn resolve(&self, _thread: &str, _resolved: bool) -> Result<(), String> {
        Err(format!(
            "{}'s API has no way to resolve a conversation: do it on the pull request's page",
            self.name
        ))
    }

    fn mark_viewed(&self, _number: u64, _path: &str, _viewed: bool) -> Result<(), String> {
        Err(format!(
            "{} keeps no viewed files: Vyne keeps them with your pending review",
            self.name
        ))
    }
}

// Signing in with `tea`.

/// The most of tea's configuration read.
const MOST_CONFIG: u64 = 1 << 20;

/// What a file holds, if it is a regular file that is `uid`'s own and that no one else may
/// write: a configuration someone else could have put a token in is not trusted.
fn private_text(path: &Path, uid: u32) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return None;
    }
    let mut said = String::new();
    file.take(MOST_CONFIG).read_to_string(&mut said).ok()?;
    Some(said)
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or_default();
    authority
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The token of the login for `host` in the text of tea's `config.yml`.
// shortcut: only the lines of `logins:` that tea writes are read (a `- ` starts an entry,
// `url:` and `token:` are its keys), not YAML in general; fix if tea's format changes.
fn tea_token(config: &str, host: &str) -> Option<String> {
    let unquote = |value: &str| value.trim().trim_matches(['"', '\'']).to_owned();
    let mut entries: Vec<(String, String)> = Vec::new();
    let (mut url, mut token) = (String::new(), String::new());
    let mut inside = false;
    let flush = |entries: &mut Vec<(String, String)>, url: &mut String, token: &mut String| {
        entries.push((std::mem::take(url), std::mem::take(token)));
    };
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t']) && !trimmed.starts_with('-') {
            flush(&mut entries, &mut url, &mut token);
            inside = trimmed == "logins:";
            continue;
        }
        if !inside {
            continue;
        }
        let mut key = trimmed;
        if let Some(rest) = trimmed.strip_prefix('-') {
            flush(&mut entries, &mut url, &mut token);
            key = rest.trim_start();
        }
        match key.split_once(':') {
            Some(("url", value)) => url = unquote(value),
            Some(("token", value)) => token = unquote(value),
            _ => {}
        }
    }
    flush(&mut entries, &mut url, &mut token);
    entries
        .into_iter()
        .find(|(url, token)| {
            host_of(url) == host && !token.is_empty() && token.chars().all(|c| c.is_ascii_graphic())
        })
        .map(|(_, token)| token)
}

fn tea_files() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute());
    let mut files = Vec::new();
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
    {
        files.push(config.join("tea/config.yml"));
    }
    if let Some(home) = home {
        files.push(home.join(".config/tea/config.yml"));
        if cfg!(target_os = "macos") {
            files.push(home.join("Library/Application Support/tea/config.yml"));
        }
    }
    files
}

/// The token `tea` holds for a host, from its configuration file (it has no command that
/// prints one), if the file is yours and no one else's to write.
pub(crate) fn token_from_tea(host: &str) -> Option<String> {
    let uid = rustix::process::geteuid().as_raw();
    tea_files()
        .iter()
        .find_map(|file| tea_token(&private_text(file, uid)?, host))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const DIFF: &str = "diff --git a/src/lib.rs b/src/lib.rs\nindex 1..2 100644\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n\
diff --git a/img.png b/img.png\nnew file mode 100644\nindex 0..1\nBinary files /dev/null and b/img.png differ\n\
diff --git a/old name.rs b/new name.rs\nsimilarity index 90%\nrename from old name.rs\nrename to new name.rs\nindex 1..2 100644\n--- a/old name.rs\n+++ b/new name.rs\n@@ -1 +1 @@\n-x\n+y\n\
diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\nindex 1..0\n--- a/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-z\n\
diff --git a/mode.sh b/mode.sh\nold mode 100644\nnew mode 100755\n";

    #[test]
    fn a_diff_is_split_by_file_and_hunk() {
        let parts = split_diff(DIFF);
        let names: Vec<&str> = parts.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            names,
            ["src/lib.rs", "img.png", "new name.rs", "gone.rs", "mode.sh"]
        );
        assert_eq!(parts[0].1, "@@ -1,2 +1,2 @@\n a\n-b\n+c");
        // No hunk: no patch (a binary file, a mode change).
        assert_eq!((parts[1].1.as_str(), parts[4].1.as_str()), ("", ""));
        assert_eq!(parts[2].1, "@@ -1 +1 @@\n-x\n+y");
        // A removed file is named by its old path.
        assert_eq!(parts[3].1, "@@ -1 +0,0 @@\n-z");
        assert!(split_diff("").is_empty() && split_diff("not a diff\n").is_empty());
    }

    #[test]
    fn a_header_alone_names_the_file() {
        assert_eq!(header_path("diff --git a/x b/x"), Some("x".to_owned()));
        assert_eq!(
            header_path("diff --git a/a b/b b/a b/b"),
            Some("a b/b".to_owned())
        );
        assert_eq!(
            header_path("diff --git a/o.rs b/n.rs"),
            Some("n.rs".to_owned())
        );
        assert_eq!(header_path("diff --git x"), None);
    }

    fn raw(
        id: u64,
        path: &str,
        place: Option<(&'static str, u64)>,
        commit: &str,
        resolved: bool,
    ) -> Raw {
        Raw {
            id,
            path: path.to_owned(),
            body: format!("c{id}"),
            author: "a".to_owned(),
            created: String::new(),
            place,
            commit: commit.to_owned(),
            resolved,
        }
    }

    #[test]
    fn comments_on_one_line_make_a_thread() {
        let threads = group(vec![
            raw(3, "a.rs", Some(("RIGHT", 2)), "h", false),
            raw(1, "a.rs", Some(("RIGHT", 2)), "h", true),
            raw(2, "a.rs", Some(("LEFT", 2)), "h", false),
            raw(4, "b.rs", Some(("RIGHT", 2)), "h", false),
            raw(5, "a.rs", None, "old", false),
            raw(6, "a.rs", None, "old", false),
            raw(7, "a.rs", None, "older", false),
        ]);
        let shape: Vec<(&str, usize, bool, bool)> = threads
            .iter()
            .map(|t| (t.id.as_str(), t.comments.len(), t.resolved, t.outdated))
            .collect();
        assert_eq!(
            shape,
            [
                ("RIGHT:2:a.rs", 2, true, false),
                ("LEFT:2:a.rs", 1, false, false),
                ("RIGHT:2:b.rs", 1, false, false),
                ("outdated:old:a.rs", 2, false, true),
                ("outdated:older:a.rs", 1, false, true),
            ]
        );
        // Oldest first within a thread, and the line and side kept.
        assert_eq!(
            threads[0]
                .comments
                .iter()
                .map(|c| c.number)
                .collect::<Vec<_>>(),
            [1, 3]
        );
        assert_eq!(
            (threads[0].line, threads[0].side.as_str()),
            (Some(2), "RIGHT")
        );
        assert_eq!((threads[3].line, threads[3].side.as_str()), (None, ""));
    }

    #[test]
    fn a_comment_is_on_the_new_side_unless_only_the_old_has_a_line() {
        let place = |position: u64, original: u64| {
            Raw::read(
                &json!({"id": 1, "path": "p", "position": position, "original_position": original}),
            )
            .place
        };
        assert_eq!(place(4, 0), Some(("RIGHT", 4)));
        assert_eq!(place(0, 3), Some(("LEFT", 3)));
        assert_eq!(place(0, 0), None);
        assert!(Raw::read(&json!({"resolver": {"login": "x"}})).resolved);
        assert!(!Raw::read(&json!({"resolver": null})).resolved);
    }

    #[test]
    fn a_reply_names_where_it_goes() {
        assert_eq!(
            target_of("Gitea", "RIGHT:12:src/a:b.rs"),
            Ok(Target::Line {
                path: "src/a:b.rs",
                side: "RIGHT",
                line: 12
            })
        );
        assert_eq!(target_of("Gitea", "review:9"), Ok(Target::General));
        assert!(
            target_of("Gitea", "outdated:c:a.rs")
                .unwrap_err()
                .contains("has no reply")
        );
        assert!(target_of("Gitea", "UP:1:a").is_err() && target_of("Gitea", "RIGHT:x:a").is_err());
        let one = review_comment("a.rs", "LEFT", 5, None, "hi");
        assert_eq!(
            one,
            json!({"path": "a.rs", "body": "hi", "old_position": 5})
        );
        let range = review_comment("a.rs", "RIGHT", 5, Some(3), "hi");
        assert_eq!(
            range,
            json!({"path": "a.rs", "body": "(lines 3 to 5)\nhi", "new_position": 5})
        );
    }

    #[test]
    fn a_list_ends_by_its_count_or_its_links() {
        let headers = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        assert_eq!(
            more_after(&headers(&[("x-total-count", "103")]), 50),
            Some(true)
        );
        assert_eq!(
            more_after(&headers(&[("x-total-count", "103")]), 103),
            Some(false)
        );
        assert_eq!(
            more_after(
                &headers(&[("link", "<u>; rel=\"next\", <u>; rel=\"last\"")]),
                50
            ),
            Some(true)
        );
        assert_eq!(
            more_after(&headers(&[("link", "<u>; rel=\"prev\"")]), 100),
            Some(false)
        );
        assert_eq!(more_after(&headers(&[]), 50), None);
    }

    #[test]
    fn errors_are_plain_and_say_when_to_try_again() {
        let said = |status, headers: &[(&str, &str)], body: &str| {
            answer(
                "Gitea",
                "git.example",
                Response {
                    status,
                    headers: headers
                        .iter()
                        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                        .collect(),
                    body: body.as_bytes().to_vec(),
                },
            )
            .unwrap_err()
        };
        assert!(said(401, &[], "{}").contains("account git.example"));
        assert!(said(429, &[("retry-after", "600")], "{}").contains("10 minutes"));
        assert!(said(403, &[("x-ratelimit-remaining", "0")], "{}").contains("try again later"));
        assert!(said(404, &[], "{}").contains("no such pull request"));
        assert_eq!(
            said(
                422,
                &[],
                r#"{"message":"bad \u001b[1mline","errors":["x is wrong"]}"#
            ),
            "Gitea answered 422: bad line; x is wrong"
        );
    }

    fn scratch(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("vyne-tea-test-{}-{name}", std::process::id()));
        std::fs::write(&path, "logins:\n").unwrap();
        path
    }

    const TEA: &str = "logins:\n    - name: codeberg.org\n      url: https://codeberg.org\n      token: abc123\n      default: true\n      user: me\n    - name: work\n      url: \"https://Git.Example.com:3000/\"\n      token: 'def456'\n      user: me\n    - name: nokey\n      url: https://nokey.example\n      token: \"\"\npreferences:\n    editor: false\n    url: https://other.example\n    token: nope\n";

    #[test]
    fn tea_config_gives_the_token_of_the_login_for_a_host() {
        assert_eq!(tea_token(TEA, "codeberg.org"), Some("abc123".to_owned()));
        assert_eq!(
            tea_token(TEA, "git.example.com:3000"),
            Some("def456".to_owned())
        );
        // Not a host that is only a prefix, one with an empty token, or keys outside `logins`.
        assert_eq!(tea_token(TEA, "codeberg"), None);
        assert_eq!(tea_token(TEA, "nokey.example"), None);
        assert_eq!(tea_token(TEA, "other.example"), None);
        assert_eq!(tea_token("", "codeberg.org"), None);
    }

    #[test]
    fn tea_config_is_read_only_if_it_is_yours_and_no_one_elses_to_write() {
        let path = scratch("perm");
        let uid = rustix::process::geteuid().as_raw();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(private_text(&path, uid).as_deref(), Some("logins:\n"));
        // Someone else's file, a file others may write, a directory and no file.
        assert_eq!(private_text(&path, uid.wrapping_add(1)), None);
        for mode in [0o620, 0o602, 0o666] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(private_text(&path, uid), None, "{mode:o}");
        }
        assert_eq!(private_text(&std::env::temp_dir(), uid), None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(private_text(&path, uid), None);
    }
}
