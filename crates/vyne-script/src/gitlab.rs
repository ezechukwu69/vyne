//! GitLab's backend of the `Forge` trait (R2): merge requests of gitlab.com and of a
//! self-hosted GitLab, through the same review screens as GitHub's. See
//! `docs/features/forge.md`. It sends the token only as `Authorization: Bearer`, takes it out
//! of whatever an error says, and cleans every string it reads (see `forge::clean`).
//!
//! What GitLab lacks is said and not faked: it has no review that holds comments until it is
//! submitted (each goes at once when the review is submitted), no "request changes" state,
//! and no viewed files (Vyne keeps them, see `pending.rs`).

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::forge::{
    At, ChangedFile, Check, Comment, CommitInfo, Event, Forge, Listed, MOST_COMMITS, MOST_FILES,
    MOST_THREADS, Merge, NewComment, Pull, REQUEST, Reply, Repo, Reviewer, Thread, clean, paged,
    percent, text, wait_words,
};
use crate::http::{self, Response};

pub(crate) struct GitLab {
    rest: String,
    token: String,
    repo: Repo,
    login: OnceLock<String>,
    kept: Mutex<Kept>,
}

/// What one review reads twice, read once.
#[derive(Default)]
struct Kept {
    /// The head of the merge request's current diff.
    head: Option<String>,
    discussions: Option<(Vec<Value>, bool)>,
}

impl GitLab {
    pub(crate) fn new(rest: String, token: String, repo: Repo) -> GitLab {
        GitLab {
            rest,
            token,
            repo,
            login: OnceLock::new(),
            kept: Mutex::new(Kept::default()),
        }
    }

    fn raw(&self, method: &str, path: &str, body: &str) -> Result<Response, String> {
        let headers = [
            ("authorization".to_owned(), format!("Bearer {}", self.token)),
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

    /// GitLab's answer as JSON. A server may say what it was sent, so what it says is
    /// cleaned of the token too.
    fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value, String> {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        answer(&self.repo.host, self.raw(method, path, &body)?)
            .map_err(|error| error.replace(&self.token, "[redacted]"))
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        self.send("GET", path, &Value::Null)
    }

    fn project(&self) -> String {
        percent(&format!("{}/{}", self.repo.owner, self.repo.name))
    }

    /// The path of a merge request.
    fn mr(&self, number: u64) -> String {
        format!("/projects/{}/merge_requests/{number}", self.project())
    }

    fn pages(&self, path: &str, per: usize, most: usize) -> Result<(Vec<Value>, bool), String> {
        paged(|path| self.get(path), path, per, most)
    }

    fn discussions(&self, number: u64) -> Result<(Vec<Value>, bool), String> {
        if let Some(read) = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .discussions
            .clone()
        {
            return Ok(read);
        }
        let read = self.pages(
            &format!("{}/discussions", self.mr(number)),
            100,
            MOST_THREADS,
        )?;
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .discussions = Some(read.clone());
        Ok(read)
    }

    /// The head of the merge request's current diff.
    fn head(&self, number: u64) -> Result<String, String> {
        if let Some(head) = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .head
            .clone()
        {
            return Ok(head);
        }
        let got = self.get(&self.mr(number))?;
        Ok(refs(&got).0)
    }

    fn checks(&self, number: u64, got: &Value) -> Result<Vec<Check>, String> {
        let pipeline = match got["head_pipeline"]["id"].as_u64() {
            Some(id) => Some(id),
            None => {
                let list = self.get(&format!("{}/pipelines", self.mr(number)))?;
                list.as_array()
                    .and_then(|list| list.first())
                    .and_then(|first| first["id"].as_u64())
            }
        };
        let Some(pipeline) = pipeline else {
            return Ok(Vec::new());
        };
        let (jobs, _) = self.pages(
            &format!("/projects/{}/pipelines/{pipeline}/jobs", self.project()),
            100,
            200,
        )?;
        Ok(jobs
            .iter()
            .map(|job| Check {
                name: text(&job["name"]),
                state: job_state(&text(&job["status"])),
                id: job["id"]
                    .as_u64()
                    .map_or_else(String::new, |id| id.to_string()),
                url: text(&job["web_url"]),
                seconds: job["duration"]
                    .as_f64()
                    .map_or_else(String::new, |seconds| format!("{seconds:.0}")),
            })
            .collect())
    }

    /// GitLab keeps no reviewed commit: it is the head of the version of the diff that was
    /// current when you last approved or wrote a note, if you did.
    fn reviewed(&self, number: u64) -> Result<Option<String>, String> {
        let me = self.login()?;
        let (discussions, _) = self.discussions(number)?;
        let last = discussions
            .iter()
            .flat_map(|discussion| {
                discussion["notes"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
            })
            .filter(|note| {
                text(&note["author"]["username"]) == me
                    && (note["system"].as_bool() != Some(true)
                        || text(&note["body"]).starts_with("approved this merge request"))
            })
            .map(|note| text(&note["created_at"]))
            .max();
        let Some(last) = last else { return Ok(None) };
        let (versions, _) = self.pages(&format!("{}/versions", self.mr(number)), 100, 200)?;
        // Newest first. One older than any version, or without a commit, is "unknown".
        Ok(Some(
            versions
                .iter()
                .find(|version| text(&version["created_at"]) <= last)
                .map(|version| text(&version["head_commit_sha"]))
                .filter(|sha| !sha.is_empty())
                .unwrap_or_else(|| "unknown".to_owned()),
        ))
    }

    /// `at` with the base and start of the current diff where none were kept.
    fn completed(&self, number: u64, at: &At) -> Result<At, String> {
        if !at.base.is_empty() && !at.start.is_empty() {
            return Ok(at.clone());
        }
        let got = self.get(&self.mr(number))?;
        let (_, base, start) = refs(&got);
        Ok(At {
            head: at.head.clone(),
            base,
            start,
        })
    }

    fn note(&self, number: u64, body: &str) -> Result<(), String> {
        self.send(
            "POST",
            &format!("{}/notes", self.mr(number)),
            &json!({"body": body}),
        )
        .map(drop)
    }

    #[allow(clippy::too_many_arguments)]
    fn send_review(
        &self,
        number: u64,
        at: &At,
        event: Event,
        body: &str,
        comments: &[NewComment],
        replies: &[Reply],
        sent: &mut dyn FnMut(&str),
        done: &mut usize,
    ) -> Result<(), String> {
        let prefix = self.mr(number);
        for reply in replies {
            let path = format!(
                "{prefix}/discussions/{}/notes",
                percent(split_id(&reply.thread)?.1)
            );
            self.send("POST", &path, &json!({"body": reply.body}))
                .map_err(|error| format!("A reply was not sent: {error}"))?;
            sent(&reply.id);
            *done += 1;
        }
        if !comments.is_empty() {
            let at = self.completed(number, at)?;
            let files = self.files(number)?.items;
            for comment in comments {
                let file = files.iter().find(|file| file.path == comment.path);
                let position = position(&at, file, comment);
                self.send(
                    "POST",
                    &format!("{prefix}/discussions"),
                    &json!({"body": comment.body, "position": position}),
                )
                .map_err(|error| format!("A comment was not sent: {error}"))?;
                sent(&comment.id);
                *done += 1;
            }
        }
        match event {
            Event::Comment => {
                if !body.is_empty() {
                    self.note(number, body)?;
                }
            }
            Event::Approve => {
                if !body.is_empty() {
                    self.note(number, body)?;
                }
                self.send(
                    "POST",
                    &format!("{prefix}/approve"),
                    &json!({"sha": at.head}),
                )?;
            }
            Event::RequestChanges => {
                self.note(number, body)?;
                // Not approved by you is no failure: GitLab says 404 (or 401) then.
                let response = self.raw("POST", &format!("{prefix}/unapprove"), "")?;
                if !matches!(response.status, 401 | 404) {
                    answer(&self.repo.host, response)
                        .map_err(|error| error.replace(&self.token, "[redacted]"))?;
                }
            }
        }
        Ok(())
    }
}

/// The head, base and start shas of a merge request's current diff.
fn refs(got: &Value) -> (String, String, String) {
    let head = match text(&got["diff_refs"]["head_sha"]) {
        head if head.is_empty() => text(&got["sha"]),
        head => head,
    };
    (
        head,
        text(&got["diff_refs"]["base_sha"]),
        text(&got["diff_refs"]["start_sha"]),
    )
}

/// A thread's id is the merge request's number and GitLab's id of the discussion (hex),
/// as the discussion is found by both.
fn split_id(id: &str) -> Result<(u64, &str), String> {
    id.split_once(':')
        .and_then(|(number, discussion)| Some((number.parse().ok()?, discussion)))
        .ok_or_else(|| format!("{id:?} is not a thread of a merge request"))
}

/// A job's status in the words the screen marks.
fn job_state(status: &str) -> String {
    match status {
        "failed" => "failure",
        "canceled" | "canceling" => "cancelled",
        other => other,
    }
    .to_owned()
}

/// What GitLab says is wrong: its `message` (a text, a list, or a table of fields) or
/// `error`, on one line.
fn said(value: &Value) -> String {
    let one = |value: &Value| match value {
        Value::String(text) => clean(text),
        other => clean(&other.to_string()),
    };
    let said = match (&value["message"], &value["error"]) {
        (Value::Null, Value::Null) => String::new(),
        (Value::Null, error) => one(error),
        (Value::Array(list), _) => list.iter().map(one).collect::<Vec<_>>().join("; "),
        (Value::Object(table), _) => table
            .iter()
            .map(|(field, what)| format!("{field} {}", one(what)))
            .collect::<Vec<_>>()
            .join("; "),
        (message, _) => one(message),
    };
    said.replace('\n', " ").chars().take(300).collect()
}

/// GitLab's answer as JSON, or why there is none. Never holds the token.
fn answer(host: &str, response: Response) -> Result<Value, String> {
    let header = |name: &str| {
        response
            .headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    match response.status {
        200..=299 if response.body.iter().all(u8::is_ascii_whitespace) => Ok(Value::Null),
        200..=299 => serde_json::from_slice(&response.body)
            .map_err(|_| "GitLab's answer could not be read".to_owned()),
        401 => Err(format!(
            "GitLab did not accept the token: sign in again (glab auth login --hostname {host})"
        )),
        status @ (403 | 429)
            if status == 429
                || header("ratelimit-remaining") == Some("0")
                || header("retry-after").is_some() =>
        {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let seconds = header("retry-after")
                .and_then(|text| text.trim().parse::<u64>().ok())
                .or_else(|| {
                    Some(
                        header("ratelimit-reset")?
                            .trim()
                            .parse::<u64>()
                            .ok()?
                            .saturating_sub(now),
                    )
                });
            Err(match seconds {
                Some(seconds) => format!(
                    "GitLab's rate limit is reached: try again in {}",
                    wait_words(seconds)
                ),
                None => "GitLab's rate limit is reached: try again later".to_owned(),
            })
        }
        403 | 404 => Err("GitLab has no such merge request, or the token cannot see it".to_owned()),
        status => {
            let said =
                said(&serde_json::from_slice::<Value>(&response.body).unwrap_or(Value::Null));
            Err(if said.is_empty() {
                format!("GitLab answered {status}")
            } else {
                format!("GitLab answered {status}: {said}")
            })
        }
    }
}

/// A row of a file's diff, as GitLab numbers it: both counters, where an added line holds
/// the old counter's next number and a removed line the new counter's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// '+', '-' or ' '.
    pub kind: char,
    pub old: u64,
    pub new: u64,
}

impl Row {
    fn old_line(&self) -> Option<u64> {
        (self.kind != '+').then_some(self.old)
    }

    fn new_line(&self) -> Option<u64> {
        (self.kind != '-').then_some(self.new)
    }
}

/// The rows of a GitLab diff, which holds hunks from their `@@` line on.
pub(crate) fn walk(patch: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut inside = false;
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("@@ -") {
            let number = |text: &str| {
                text.split([',', ' '])
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0)
            };
            old = number(rest);
            new = number(rest.split_once(" +").map_or("", |(_, after)| after));
            inside = true;
        } else if inside {
            let kind = match line.chars().next() {
                Some('+') => '+',
                Some('-') => '-',
                Some('\\') => continue,
                _ => ' ',
            };
            rows.push(Row { kind, old, new });
            if kind != '+' {
                old += 1;
            }
            if kind != '-' {
                new += 1;
            }
        }
    }
    rows
}

/// The row a comment names: a line of the new text (RIGHT) or the old (LEFT).
fn row_at(rows: &[Row], side: &str, line: u64) -> Option<Row> {
    rows.iter().copied().find(|row| {
        if side == "LEFT" {
            row.old_line() == Some(line)
        } else {
            row.new_line() == Some(line)
        }
    })
}

/// SHA-1 as hex, which GitLab's line codes use (`sha1(path)_old_new`).
fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

/// Where a comment goes in a merge request's diff, as GitLab's `position`: the commits it
/// was begun against, the file's paths, and the line's number in the new text and (for an
/// unchanged line, which GitLab wants both of) in the old; for a range, `line_range`. The
/// `file` is the one the comment is on, if it is still among the changes: it gives the
/// old path of a renamed file and the other number of an unchanged line.
pub(crate) fn position(at: &At, file: Option<&ChangedFile>, comment: &NewComment) -> Value {
    let rows = file
        .and_then(|file| file.patch.as_deref())
        .map(walk)
        .unwrap_or_default();
    let old_path = file
        .map(|file| file.previous.as_str())
        .filter(|previous| !previous.is_empty())
        .unwrap_or(&comment.path);
    let end = row_at(&rows, &comment.side, comment.line);
    let mut position = json!({
        "position_type": "text", "base_sha": at.base, "start_sha": at.start, "head_sha": at.head,
        "old_path": old_path, "new_path": comment.path,
    });
    // A row found says both its numbers; one not found, only the side's own.
    let (old, new) = match end {
        Some(row) => (row.old_line(), row.new_line()),
        None if comment.side == "LEFT" => (Some(comment.line), None),
        None => (None, Some(comment.line)),
    };
    if let Some(old) = old {
        position["old_line"] = json!(old);
    }
    if let Some(new) = new {
        position["new_line"] = json!(new);
    }
    if let Some(start) = comment.start_line {
        let side = comment.start_side.as_deref().unwrap_or("RIGHT");
        let begin = row_at(&rows, side, start).unwrap_or(Row {
            kind: if side == "LEFT" { '-' } else { '+' },
            old: start,
            new: start,
        });
        let end = end.unwrap_or(Row {
            kind: if comment.side == "LEFT" { '-' } else { '+' },
            old: comment.line,
            new: comment.line,
        });
        let code = |row: Row| {
            let mut one = json!({
                "type": if row.kind == '-' { "old" } else { "new" },
                "line_code": format!("{}_{}_{}", sha1_hex(comment.path.as_bytes()), row.old, row.new),
            });
            if let Some(old) = row.old_line() {
                one["old_line"] = json!(old);
            }
            if let Some(new) = row.new_line() {
                one["new_line"] = json!(new);
            }
            one
        };
        position["line_range"] = json!({"start": code(begin), "end": code(end)});
    }
    position
}

/// One file of a diff as GitLab lists it (a merge request's, a commit's or a comparison's).
fn changed_file(file: &Value) -> ChangedFile {
    let diff = text(&file["diff"]);
    let diff = diff.trim_end_matches('\n');
    let (additions, deletions) = count(diff);
    let (new, old) = (text(&file["new_path"]), text(&file["old_path"]));
    let renamed = file["renamed_file"].as_bool() == Some(true);
    ChangedFile {
        status: if file["new_file"].as_bool() == Some(true) {
            "added"
        } else if file["deleted_file"].as_bool() == Some(true) {
            "removed"
        } else if renamed {
            "renamed"
        } else {
            "modified"
        }
        .to_owned(),
        previous: if renamed && old != new {
            old
        } else {
            String::new()
        },
        path: new,
        additions,
        deletions,
        // A binary file, one too large and one collapsed have no text.
        patch: (!diff.is_empty()).then(|| diff.to_owned()),
    }
}

/// The reviewers GitLab says: who is asked, and who has approved.
fn reviewers(got: &Value, approved: &[String]) -> Vec<Reviewer> {
    let mut found: Vec<Reviewer> = approved
        .iter()
        .map(|login| Reviewer {
            login: login.clone(),
            state: "approved".to_owned(),
        })
        .collect();
    for user in got["reviewers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let login = text(&user["username"]);
        if !login.is_empty() && !approved.contains(&login) {
            found.push(Reviewer {
                login,
                state: "requested".to_owned(),
            });
        }
    }
    found
}

/// What GitLab says of whether a merge request can be merged, in a few words.
fn merge_of(got: &Value) -> Merge {
    let status = match text(&got["detailed_merge_status"]).as_str() {
        "" if got["has_conflicts"].as_bool() == Some(true) => "conflict".to_owned(),
        "" => match text(&got["merge_status"]).as_str() {
            "can_be_merged" => "mergeable".to_owned(),
            "cannot_be_merged" => "conflict".to_owned(),
            _ => "checking".to_owned(),
        },
        other => other.to_owned(),
    };
    let (state, words) = match status.as_str() {
        "mergeable" => ("ready", "Can be merged".to_owned()),
        "checking" | "unchecked" | "preparing" | "approvals_syncing" => (
            "unknown",
            "GitLab is still working out whether it can be merged".to_owned(),
        ),
        "conflict" => ("blocked", "Cannot be merged: it has conflicts".to_owned()),
        "need_rebase" => (
            "blocked",
            "Cannot be merged yet: the branch must be rebased".to_owned(),
        ),
        "ci_must_pass" => (
            "blocked",
            "Cannot be merged yet: the pipeline must pass".to_owned(),
        ),
        "not_approved" => (
            "blocked",
            "Cannot be merged yet: it needs approval".to_owned(),
        ),
        "discussions_not_resolved" => (
            "blocked",
            "Cannot be merged yet: threads are not resolved".to_owned(),
        ),
        "draft_status" => ("blocked", "Cannot be merged yet: it is a draft".to_owned()),
        other => (
            "blocked",
            format!("Cannot be merged yet: {}", other.replace('_', " ")),
        ),
    };
    Merge {
        state: state.to_owned(),
        words,
    }
}

pub(crate) fn count(patch: &str) -> (u64, u64) {
    let rows = walk(patch);
    let of = |kind| rows.iter().filter(|row| row.kind == kind).count() as u64;
    (of('+'), of('-'))
}

impl Forge for GitLab {
    fn login(&self) -> Result<String, String> {
        if let Some(login) = self.login.get() {
            return Ok(login.clone());
        }
        let login = text(&self.get("/user")?["username"]);
        Ok(self.login.get_or_init(|| login).clone())
    }

    fn pull_for_branch(&self, branch: &str) -> Result<Option<u64>, String> {
        let path = format!(
            "/projects/{}/merge_requests?state=opened&source_branch={}&per_page=5",
            self.project(),
            percent(branch)
        );
        let got = self.get(&path)?;
        Ok(got
            .as_array()
            .and_then(|list| list.first())
            .and_then(|pull| pull["iid"].as_u64()))
    }

    fn pull(&self, number: u64) -> Result<Pull, String> {
        let got = self.get(&self.mr(number))?;
        let (head, base, start) = refs(&got);
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .head = Some(head.clone());
        let mut pull = Pull {
            number,
            title: text(&got["title"]),
            body: text(&got["description"]),
            author: text(&got["author"]["username"]),
            state: match text(&got["state"]).as_str() {
                "opened" | "locked" => "open".to_owned(),
                other => other.to_owned(),
            },
            draft: got["draft"].as_bool() == Some(true)
                || got["work_in_progress"].as_bool() == Some(true),
            base_ref: text(&got["target_branch"]),
            base_sha: base,
            start_sha: start,
            head_ref: text(&got["source_branch"]),
            head_sha: head,
            url: text(&got["web_url"]),
            labels: got["labels"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(text)
                .collect(),
            merge: merge_of(&got),
            ..Pull::default()
        };
        // Who approved is a call of its own; where it is refused, only who is asked shows.
        let approved: Vec<String> = self
            .get(&format!("{}/approvals", self.mr(number)))
            .ok()
            .map(|got| {
                got["approved_by"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .map(|one| text(&one["user"]["username"]))
                    .collect()
            })
            .unwrap_or_default();
        pull.reviewers = reviewers(&got, &approved);
        match self.checks(number, &got) {
            Ok(checks) => pull.checks = checks,
            Err(error) => pull
                .notes
                .push(format!("The checks could not be read: {error}")),
        }
        let (commits, cut) =
            self.pages(&format!("{}/commits", self.mr(number)), 100, MOST_COMMITS)?;
        // GitLab lists the newest first; the screen counts from the oldest.
        pull.commits = commits
            .iter()
            .rev()
            .map(|commit| CommitInfo {
                sha: text(&commit["id"]),
                subject: text(&commit["title"]),
                author: text(&commit["author_name"]),
            })
            .collect();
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
        Ok(pull)
    }

    fn files(&self, number: u64) -> Result<Listed<ChangedFile>, String> {
        let (diffs, cut) = self.pages(&format!("{}/diffs", self.mr(number)), 100, MOST_FILES)?;
        let items = diffs.iter().map(changed_file).collect();
        Ok(Listed { items, cut })
    }

    fn threads(&self, number: u64) -> Result<Listed<Thread>, String> {
        let head = self.head(number)?;
        let (discussions, cut) = self.discussions(number)?;
        let mut threads = Vec::new();
        for discussion in &discussions {
            let notes: Vec<&Value> = discussion["notes"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter(|note| note["system"].as_bool() != Some(true))
                .collect();
            let Some(first) = notes.first() else { continue };
            let comments = notes
                .iter()
                .map(|note| Comment {
                    author: text(&note["author"]["username"]),
                    body: text(&note["body"]),
                    created: text(&note["created_at"]),
                    number: note["id"].as_u64().unwrap_or(0),
                })
                .collect();
            let resolvable: Vec<&&Value> = notes
                .iter()
                .filter(|note| note["resolvable"].as_bool() == Some(true))
                .collect();
            let mut thread = Thread {
                id: format!("{number}:{}", text(&discussion["id"])),
                path: String::new(),
                line: None,
                start_line: None,
                side: String::new(),
                outdated: false,
                resolved: !resolvable.is_empty()
                    && resolvable
                        .iter()
                        .all(|note| note["resolved"].as_bool() == Some(true)),
                comments,
            };
            let at = &first["position"];
            // Only a note on text of the diff is a thread on a line; any other is general.
            if text(&at["position_type"]) == "text" {
                let (new, old) = (at["new_line"].as_u64(), at["old_line"].as_u64());
                thread.path = match text(&at["new_path"]) {
                    path if path.is_empty()
                        || (new.is_none() && !text(&at["old_path"]).is_empty()) =>
                    {
                        text(&at["old_path"])
                    }
                    path => path,
                };
                thread.side = if new.is_some() { "RIGHT" } else { "LEFT" }.to_owned();
                thread.line = new.or(old);
                let start = &at["line_range"]["start"];
                let first_line = if text(&start["type"]) == "old" {
                    start["old_line"].as_u64()
                } else {
                    start["new_line"].as_u64()
                };
                thread.start_line = first_line.filter(|first| Some(*first) != thread.line);
                thread.outdated =
                    !text(&at["head_sha"]).is_empty() && text(&at["head_sha"]) != head;
            }
            threads.push(thread);
        }
        Ok(Listed {
            items: threads,
            cut,
        })
    }

    fn viewed(&self, _number: u64) -> Result<Vec<String>, String> {
        Err("GitLab keeps no viewed files: Vyne keeps them with your pending review".to_owned())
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
        if event == Event::RequestChanges && body.is_empty() {
            return Err(
                "GitLab has no request-changes state: that choice posts your summary as a note and removes your approval, so write a summary"
                    .to_owned(),
            );
        }
        let mut done = 0;
        self.send_review(number, at, event, body, comments, replies, sent, &mut done)
            .map_err(|error| {
                let already = if done > 0 {
                    format!(" ({done} comments and replies were already sent)")
                } else {
                    String::new()
                };
                format!("The review was not sent: {error}{already}")
            })
    }

    fn resolve(&self, thread: &str, resolved: bool) -> Result<(), String> {
        let (number, thread) = split_id(thread)?;
        let path = format!("{}/discussions/{}", self.mr(number), percent(thread));
        self.send("PUT", &path, &json!({"resolved": resolved}))
            .map(drop)
    }

    fn mark_viewed(&self, _number: u64, _path: &str, _viewed: bool) -> Result<(), String> {
        Err("GitLab keeps no viewed files: Vyne keeps them with your pending review".to_owned())
    }

    fn commit_files(&self, sha: &str) -> Result<Listed<ChangedFile>, String> {
        let (diffs, cut) = self.pages(
            &format!(
                "/projects/{}/repository/commits/{}/diff",
                self.project(),
                percent(sha)
            ),
            100,
            MOST_FILES,
        )?;
        Ok(Listed {
            items: diffs.iter().map(changed_file).collect(),
            cut,
        })
    }

    /// `straight` compares the two commits themselves, not from their merge base.
    fn compare_files(&self, from: &str, to: &str) -> Result<Listed<ChangedFile>, String> {
        let got = self.get(&format!(
            "/projects/{}/repository/compare?from={}&to={}&straight=true",
            self.project(),
            percent(from),
            percent(to)
        ))?;
        let diffs = got["diffs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        Ok(Listed {
            items: diffs.iter().map(changed_file).collect(),
            cut: got["compare_timeout"].as_bool() == Some(true),
        })
    }

    /// A job's trace, which is plain text.
    fn rerun(&self, failed: &[Check]) -> Result<String, String> {
        let jobs: Vec<&str> = failed
            .iter()
            .map(|check| check.id.as_str())
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            .collect();
        if jobs.is_empty() {
            return Err("none of the failed checks is a job".to_owned());
        }
        for job in &jobs {
            let path = format!("/projects/{}/jobs/{job}/retry", self.project());
            self.send("POST", &path, &Value::Null)?;
        }
        Ok(format!(
            "Asked GitLab to retry {} job{}",
            jobs.len(),
            if jobs.len() == 1 { "" } else { "s" }
        ))
    }

    fn check_log(&self, check: &Check) -> Result<String, String> {
        if check.id.is_empty() || !check.id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("this check has no log to read".to_owned());
        }
        let response = self.raw(
            "GET",
            &format!("/projects/{}/jobs/{}/trace", self.project(), check.id),
            "",
        )?;
        if (200..300).contains(&response.status) {
            Ok(String::from_utf8_lossy(&response.body).into_owned())
        } else {
            Err(answer(&self.repo.host, response)
                .err()
                .unwrap_or_else(|| "GitLab answered no log".to_owned())
                .replace(&self.token, "[redacted]"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "@@ -1,3 +1,5 @@\n fn a() {}\n-fn b() {}\n+fn b() { 1 }\n+fn c() {}\n fn d() {}\n\\ No newline at end of file\n@@ -20,2 +22,2 @@\n x\n-y\n+z";

    fn at() -> At {
        At {
            head: "h".to_owned(),
            base: "b".to_owned(),
            start: "s".to_owned(),
        }
    }

    fn comment(side: &str, line: u64, start: Option<(u64, &str)>) -> NewComment {
        NewComment {
            id: "c1".to_owned(),
            path: "src/lib.rs".to_owned(),
            line,
            side: side.to_owned(),
            start_line: start.map(|(line, _)| line),
            start_side: start.map(|(_, side)| side.to_owned()),
            body: "b".to_owned(),
            by: String::new(),
        }
    }

    fn file(previous: &str) -> ChangedFile {
        ChangedFile {
            path: "src/lib.rs".to_owned(),
            previous: previous.to_owned(),
            status: "modified".to_owned(),
            additions: 0,
            deletions: 0,
            patch: Some(DIFF.to_owned()),
        }
    }

    #[test]
    fn a_diff_is_walked_as_gitlab_numbers_it() {
        let rows = walk(DIFF);
        let kinds: String = rows.iter().map(|row| row.kind).collect();
        assert_eq!(kinds, " -++  -+");
        assert_eq!(
            rows[0],
            Row {
                kind: ' ',
                old: 1,
                new: 1
            }
        );
        // A removed line holds the new counter, an added line the old one.
        assert_eq!(
            rows[1],
            Row {
                kind: '-',
                old: 2,
                new: 2
            }
        );
        assert_eq!(
            rows[2],
            Row {
                kind: '+',
                old: 3,
                new: 2
            }
        );
        assert_eq!(
            rows[3],
            Row {
                kind: '+',
                old: 3,
                new: 3
            }
        );
        assert_eq!(
            rows[4],
            Row {
                kind: ' ',
                old: 3,
                new: 4
            }
        );
        // The second hunk restarts at its own numbers; the "no newline" marker is no row.
        assert_eq!(
            rows[5],
            Row {
                kind: ' ',
                old: 20,
                new: 22
            }
        );
        assert_eq!(count(DIFF), (3, 2));
        assert_eq!(count("@@ -0,0 +1 @@\n+x"), (1, 0));
    }

    #[test]
    fn sha1_is_sha1() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn a_position_names_the_commits_the_paths_and_the_lines() {
        // An added line has only a number in the new text; the file's old path is its own.
        let added = position(&at(), Some(&file("")), &comment("RIGHT", 3, None));
        assert_eq!(
            added,
            json!({"position_type": "text", "base_sha": "b", "start_sha": "s", "head_sha": "h",
                   "old_path": "src/lib.rs", "new_path": "src/lib.rs", "new_line": 3})
        );
        // An unchanged line has both, which GitLab asks for; a removed line only the old.
        let context = position(&at(), Some(&file("")), &comment("RIGHT", 4, None));
        assert_eq!(
            (context["old_line"].clone(), context["new_line"].clone()),
            (json!(3), json!(4))
        );
        let removed = position(&at(), Some(&file("")), &comment("LEFT", 2, None));
        assert_eq!(
            (
                removed["old_line"].clone(),
                removed.get("new_line").cloned()
            ),
            (json!(2), None)
        );
        // A renamed file's comment has its old path; a file no longer among the changes, the
        // line as given.
        assert_eq!(
            position(&at(), Some(&file("old.rs")), &comment("RIGHT", 3, None))["old_path"],
            "old.rs"
        );
        let gone = position(&at(), None, &comment("RIGHT", 9, None));
        assert_eq!(
            (gone["new_line"].clone(), gone.get("old_line").cloned()),
            (json!(9), None)
        );
    }

    #[test]
    fn a_range_has_a_start_and_an_end_with_their_line_codes() {
        let range = position(
            &at(),
            Some(&file("")),
            &comment("RIGHT", 3, Some((2, "RIGHT"))),
        );
        let code = |old, new| format!("{}_{old}_{new}", sha1_hex(b"src/lib.rs"));
        assert_eq!(range["new_line"], 3);
        assert_eq!(
            range["line_range"],
            json!({"start": {"type": "new", "new_line": 2, "line_code": code(3, 2)},
                   "end": {"type": "new", "new_line": 3, "line_code": code(3, 3)}})
        );
        // It may start on a removed line.
        let mixed = position(
            &at(),
            Some(&file("")),
            &comment("RIGHT", 3, Some((2, "LEFT"))),
        );
        assert_eq!(
            mixed["line_range"]["start"],
            json!({"type": "old", "old_line": 2, "line_code": code(2, 2)})
        );
    }

    #[test]
    fn errors_are_plain_and_say_when_to_try_again() {
        let said = |status, headers: &[(&str, &str)], body: &str| {
            answer(
                "gl.example",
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
        assert!(said(401, &[], "{}").contains("glab auth login --hostname gl.example"));
        assert!(said(429, &[("retry-after", "600")], "{}").contains("10 minutes"));
        assert!(said(403, &[("ratelimit-remaining", "0")], "{}").contains("try again later"));
        assert!(said(404, &[], "{}").contains("no such merge request"));
        assert!(said(403, &[], "{}").contains("no such merge request"));
        assert_eq!(
            said(422, &[], r#"{"message":"Validation \u001b[1mfailed"}"#),
            "GitLab answered 422: Validation failed"
        );
        assert_eq!(
            said(400, &[], r#"{"message":{"base":["is bad"]}}"#),
            r#"GitLab answered 400: base ["is bad"]"#
        );
        assert_eq!(
            said(400, &[], r#"{"error":"sha is required"}"#),
            "GitLab answered 400: sha is required"
        );
    }
}
