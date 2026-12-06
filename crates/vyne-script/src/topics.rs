//! Issues, pull requests and notifications (M26, from M9's R5 and R6): what a forge says
//! of them, read into a store in the repository's git directory (`vyne/forge/`), so that
//! lists open with no network, and the writes a user asks for. Only GitHub has them yet.
//! Every string from a forge is cleaned as it is read; the token stays in `forge.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::forge::{
    Forge, GitHub, Located, ago, clean, connect, in_task, locate, name_ok, percent, record,
    root_of, text,
};
use crate::{pending, repository};

/// The most issues and pull requests one refresh reads.
const MOST_TOPICS: usize = 1000;
const MOST_COMMENTS: usize = 500;

// The store is JSON as it is written:
// {"since": the newest change read, "fetched": seconds since 1970 of the last refresh,
//  "login": the user's, "topics": {number: topic}, "comments": {number: [comment]},
//  "notifications": [notification]}.
// A topic: number, pull, title, body, author, state (open, closed, merged), draft, labels,
// assignees, updated, created, url, and for an open pull request checks (success, failure,
// pending), review (approved, changes, required, requested of you), head and base.

/// The directory of the store, shared by the repository's worktrees.
pub(crate) fn directory(root: &Path) -> Result<PathBuf, String> {
    let said = repository::query(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    Ok(Path::new(String::from_utf8_lossy(&said).trim()).join("vyne/forge"))
}

pub(crate) fn file_of(root: &Path, owner: &str, repo: &str) -> Result<PathBuf, String> {
    if !owner.split('/').all(name_ok) || !name_ok(repo) {
        return Err("not the name of a repository".to_owned());
    }
    Ok(directory(root)?.join(format!("{}-{repo}.json", owner.replace('/', "_"))))
}

/// The store in a file; empty if there is none or it cannot be read (it is only a cache).
pub(crate) fn load(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub(crate) fn save(path: &Path, store: &Value) -> Result<(), String> {
    pending::write_private(path, store.to_string().as_bytes())
}

/// Text a user was writing for a forge, kept until it is sent or thrown away, so that it
/// survives a restart and a refusal. An empty `body` forgets it.
pub(crate) fn keep_draft(root: &Path, key: &str, body: &str) -> Result<(), String> {
    let path = directory(root)?.join("drafts.json");
    let mut drafts = drafts(&path)?;
    if body.is_empty() {
        drafts.remove(key);
    } else {
        drafts.insert(key.to_owned(), body.to_owned());
    }
    let bytes = serde_json::to_vec(&drafts).map_err(|error| error.to_string())?;
    pending::write_private(&path, &bytes)
}

pub(crate) fn draft(root: &Path, key: &str) -> Result<String, String> {
    let path = directory(root)?.join("drafts.json");
    Ok(drafts(&path)?.remove(key).unwrap_or_default())
}

/// A file that cannot be read is said, never written over.
fn drafts(path: &Path) -> Result<BTreeMap<String, String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| format!("{} is not what Vyne wrote: move it away", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// One line of a forge's text.
fn line(value: &Value) -> String {
    text(value).replace('\n', " ")
}

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn names(value: &Value, key: &str) -> Vec<String> {
    list(value).iter().map(|one| line(&one[key])).collect()
}

fn topic(got: &Value) -> Value {
    let merged = got["pull_request"]["merged_at"].is_string() || got["merged"] == json!(true);
    let state = if merged {
        "merged".to_owned()
    } else {
        line(&got["state"])
    };
    json!({
        "number": got["number"].as_u64().unwrap_or(0),
        "pull": got.get("pull_request").is_some() || got.get("head").is_some(),
        "title": line(&got["title"]),
        "body": text(&got["body"]),
        "author": line(&got["user"]["login"]),
        "state": state,
        "draft": got["draft"] == json!(true),
        "labels": names(&got["labels"], "name"),
        "assignees": names(&got["assignees"], "login"),
        "updated": line(&got["updated_at"]),
        "created": line(&got["created_at"]),
        "url": line(&got["html_url"]),
    })
}

/// What only the pull requests' query says is kept until it says it again.
const FACTS: [&str; 4] = ["checks", "review", "head", "base"];

fn keep_topic(store: &mut Value, mut now: Value) {
    let number = now["number"].as_u64().unwrap_or(0).to_string();
    let old = store["topics"][&number].clone();
    if old.is_object() {
        for fact in FACTS {
            now[fact] = old[fact].clone();
        }
        if now["updated"] != old["updated"]
            && let Some(comments) = store["comments"].as_object_mut()
        {
            comments.remove(&number);
        }
    }
    store["topics"][number] = now;
}

/// What a pull request's list row needs beyond what the list of issues says, in one query.
const PULLS: &str = "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){pullRequests(states:OPEN,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number isDraft reviewDecision headRefName baseRefName reviewRequests(first:20){nodes{requestedReviewer{... on User{login}}}} commits(last:1){nodes{commit{statusCheckRollup{state}}}}}}}}";

fn add_pull_facts(store: &mut Value, got: &Value) {
    let login = store["login"].clone();
    for node in list(&got["data"]["repository"]["pullRequests"]["nodes"]) {
        let number = node["number"].as_u64().unwrap_or(0).to_string();
        if !store["topics"][&number].is_object() {
            continue;
        }
        let rollup = &node["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"];
        let checks = match line(rollup).as_str() {
            "SUCCESS" => "success",
            "FAILURE" | "ERROR" => "failure",
            "PENDING" | "EXPECTED" => "pending",
            _ => "",
        };
        let asked = list(&node["reviewRequests"]["nodes"])
            .iter()
            .any(|one| login == line(&one["requestedReviewer"]["login"]).as_str());
        let review = match line(&node["reviewDecision"]).as_str() {
            _ if asked => "requested",
            "APPROVED" => "approved",
            "CHANGES_REQUESTED" => "changes",
            "REVIEW_REQUIRED" => "required",
            _ => "",
        };
        let found = &mut store["topics"][number];
        found["draft"] = json!(node["isDraft"] == json!(true));
        found["head"] = json!(line(&node["headRefName"]));
        found["base"] = json!(line(&node["baseRefName"]));
        found["checks"] = json!(checks);
        found["review"] = json!(review);
    }
}

fn notification(got: &Value) -> Value {
    let url = line(&got["subject"]["url"]);
    let number = url
        .rsplit('/')
        .next()
        .and_then(|last| last.parse::<u64>().ok());
    json!({
        "id": line(&got["id"]),
        // GitHub's word: review_requested, mention, comment, state_change and so on.
        "reason": line(&got["reason"]),
        "unread": got["unread"] == json!(true),
        "repo": line(&got["repository"]["full_name"]),
        "number": number.unwrap_or(0),
        "pull": line(&got["subject"]["type"]) == "PullRequest",
        "title": line(&got["subject"]["title"]),
        "updated": line(&got["updated_at"]),
    })
}

/// A new pull request.
pub(crate) struct NewPull<'a> {
    pub head: &'a str,
    pub base: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub draft: bool,
}

impl GitHub {
    /// Reads what changed since the last time into the store.
    pub(crate) fn refresh(&self, store: &mut Value) -> Result<(), String> {
        store["login"] = json!(Forge::login(self)?);
        let mut newest = store["since"].as_str().unwrap_or_default().to_owned();
        let since = if newest.is_empty() {
            // The first time, what is open: the closed past of a repository can be long.
            "state=open".to_owned()
        } else {
            format!("state=all&since={}", percent(&newest))
        };
        let path = format!(
            "{}/issues?{since}&sort=updated&direction=desc",
            self.prefix()
        );
        let (found, cut) = self.pages(&path, 100, MOST_TOPICS)?;
        for got in &found {
            let now = topic(got);
            let updated = now["updated"].as_str().unwrap_or_default();
            // A cut list is the newest part: do not skip the rest next time.
            if !cut && updated > newest.as_str() {
                updated.clone_into(&mut newest);
            }
            keep_topic(store, now);
        }
        store["since"] = json!(newest);
        let (owner, name) = (&self.repo.owner, &self.repo.name);
        let got = self.graph(PULLS, &json!({"owner": owner, "name": name}))?;
        add_pull_facts(store, &got);
        Ok(())
    }

    /// The comments of an issue or pull request, oldest first, and it as it is now.
    pub(crate) fn read_topic(&self, store: &mut Value, number: u64) -> Result<(), String> {
        let got = self.get(&format!("{}/issues/{number}", self.prefix()))?;
        keep_topic(store, topic(&got));
        let path = format!("{}/issues/{number}/comments", self.prefix());
        let (found, _) = self.pages(&path, 100, MOST_COMMENTS)?;
        let comments: Vec<Value> = found
            .iter()
            .map(|got| {
                json!({"author": line(&got["user"]["login"]),
                       "created": line(&got["created_at"]), "body": text(&got["body"])})
            })
            .collect();
        store["comments"][number.to_string()] = json!(comments);
        Ok(())
    }

    pub(crate) fn read_notifications(&self) -> Result<Vec<Value>, String> {
        let got = self
            .get("/notifications?all=true&per_page=50")
            .map_err(|error| {
                if error.contains("403") || error.contains("not accessible") {
                    format!("{error} (notifications need a classic token or gh's sign-in)")
                } else {
                    error
                }
            })?;
        Ok(list(&got).iter().map(notification).collect())
    }

    pub(crate) fn create_issue(&self, title: &str, body: &str) -> Result<u64, String> {
        let sent = json!({"title": title, "body": body});
        let got = self.post(&format!("{}/issues", self.prefix()), &sent)?;
        got["number"]
            .as_u64()
            .ok_or_else(|| "GitHub did not say the issue's number".to_owned())
    }

    pub(crate) fn comment(&self, number: u64, body: &str) -> Result<(), String> {
        let path = format!("{}/issues/{number}/comments", self.prefix());
        self.post(&path, &json!({"body": body})).map(drop)
    }

    /// Changes fields of an issue or pull request: title, body, state, labels, assignees.
    pub(crate) fn change(&self, number: u64, fields: &Value) -> Result<(), String> {
        let url = format!("{}{}/issues/{number}", self.rest, self.prefix());
        self.send("PATCH", &url, &fields.to_string()).map(drop)
    }

    pub(crate) fn create_pull(&self, new: &NewPull<'_>) -> Result<u64, String> {
        let sent = json!({"head": new.head, "base": new.base, "title": new.title,
                          "body": new.body, "draft": new.draft});
        let got = self.post(&format!("{}/pulls", self.prefix()), &sent)?;
        got["number"]
            .as_u64()
            .ok_or_else(|| "GitHub did not say the pull request's number".to_owned())
    }

    pub(crate) fn request_reviewers(&self, number: u64, who: &[String]) -> Result<(), String> {
        let path = format!("{}/pulls/{number}/requested_reviewers", self.prefix());
        self.post(&path, &json!({"reviewers": who})).map(drop)
    }

    /// Merges the pull request as it was seen: `sha` is its head then, and GitHub refuses
    /// if it has moved.
    pub(crate) fn merge(
        &self,
        number: u64,
        method: &str,
        sha: &str,
        title: &str,
        message: &str,
    ) -> Result<(), String> {
        let mut sent = json!({"merge_method": method, "sha": sha});
        if !title.is_empty() {
            sent["commit_title"] = json!(title);
            sent["commit_message"] = json!(message);
        }
        let url = format!("{}{}/pulls/{number}/merge", self.rest, self.prefix());
        self.send("PUT", &url, &sent.to_string()).map(drop)
    }

    pub(crate) fn delete_branch(&self, name: &str) -> Result<(), String> {
        let path: Vec<String> = name.split('/').map(percent).collect();
        let url = format!(
            "{}{}/git/refs/heads/{}",
            self.rest,
            self.prefix(),
            path.join("/")
        );
        self.send("DELETE", &url, "").map(drop)
    }

    /// "done" takes a notification off the list, "read" only marks it, "mute" ignores its
    /// thread from now on.
    pub(crate) fn notification_act(&self, id: &str, what: &str) -> Result<(), String> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("not a notification".to_owned());
        }
        let thread = format!("{}/notifications/threads/{id}", self.rest);
        match what {
            "done" => self.send("DELETE", &thread, "").map(drop),
            "read" => self.send("PATCH", &thread, "").map(drop),
            "mute" => {
                let url = format!("{thread}/subscription");
                self.send("PUT", &url, &json!({"ignored": true}).to_string())
                    .map(drop)
            }
            other => Err(format!("{other:?} is not done to a notification")),
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn str_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(str_of).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn fields(value: &Value, names: &[&str]) -> Vec<String> {
    names.iter().map(|name| str_of(&value[*name])).collect()
}

fn how_long(time: &Value) -> String {
    ago(
        time.as_str().unwrap_or_default(),
        i64::try_from(now()).unwrap_or(0),
    )
}

/// The fields of a "topic" record, then how long ago it changed.
fn topic_record(out: &mut Vec<String>, topic: &Value) {
    let mut said = fields(
        topic,
        &[
            "number",
            "pull",
            "title",
            "author",
            "state",
            "draft",
            "checks",
            "review",
            "labels",
            "assignees",
            "head",
            "base",
            "url",
            "body",
        ],
    );
    said.push(how_long(&topic["updated"]));
    said.push(how_long(&topic["created"]));
    record(out, "topic", &said);
}

/// "repo" (kind, host, owner, name, how long since the last refresh or "", the user's
/// login, the branch), then every "topic" newest first and every "note".
fn encode(located: &Located, store: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let fetched = store["fetched"].as_u64().unwrap_or(0);
    let since = match now().saturating_sub(fetched) {
        _ if fetched == 0 => String::new(),
        0..=59 => "just now".to_owned(),
        past @ 60..=3599 => format!("{} min ago", past / 60),
        past @ 3600..=86_399 => format!("{} h ago", past / 3600),
        past => format!("{} days ago", past / 86_400),
    };
    let repo = &located.repo;
    record(
        &mut out,
        "repo",
        &[
            located.kind.to_owned(),
            repo.host.clone(),
            repo.owner.clone(),
            repo.name.clone(),
            since,
            str_of(&store["login"]),
            located.branch.clone(),
        ],
    );
    let mut topics: Vec<&Value> = store["topics"]
        .as_object()
        .map(|all| all.values().collect())
        .unwrap_or_default();
    topics.sort_by(|a, b| str_of(&b["updated"]).cmp(&str_of(&a["updated"])));
    for topic in topics {
        topic_record(&mut out, topic);
    }
    for note in list(&store["notifications"]) {
        let mut said = fields(
            note,
            &["id", "reason", "unread", "repo", "number", "pull", "title"],
        );
        said.push(how_long(&note["updated"]));
        record(&mut out, "note", &said);
    }
    out
}

fn encode_topic(store: &Value, number: u64) -> Result<Vec<String>, String> {
    let key = number.to_string();
    let topic = &store["topics"][&key];
    if !topic.is_object() {
        return Err(format!(
            "#{number} is not in the local store yet: press g to read it"
        ));
    }
    let mut out = Vec::new();
    topic_record(&mut out, topic);
    for comment in list(&store["comments"][&key]) {
        let said = [
            str_of(&comment["author"]),
            how_long(&comment["created"]),
            str_of(&comment["body"]),
        ];
        record(&mut out, "comment", &said);
    }
    Ok(out)
}

/// The store of a repository, where it is, and which repository it is. No network.
fn stored(root: &Path, hosts: &str) -> Result<(Located, PathBuf, Value), String> {
    let located = locate(root, hosts)?;
    let path = file_of(root, &located.repo.owner, &located.repo.name)?;
    let store = load(&path);
    Ok((located, path, store))
}

/// One refresh or write at a time, so that two do not write over each other's store.
static WRITING: Mutex<()> = Mutex::new(());

fn with_github<T>(
    root: &Path,
    hosts: &str,
    base: &str,
    then: impl FnOnce(&GitHub, &Located, &mut Value) -> Result<T, String>,
) -> Result<T, String> {
    let (located, forge) = connect(root, hosts, base)?;
    let github = forge.github().ok_or_else(|| {
        format!(
            "issues, pull request lists and notifications are not built for {} yet: only GitHub",
            located.kind
        )
    })?;
    let _held = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let path = file_of(root, &located.repo.owner, &located.repo.name)?;
    let mut store = load(&path);
    let done = then(github, &located, &mut store);
    // Kept even when it failed part way: what was read is still true.
    save(&path, &store)?;
    done
}

/// One write the user asked for, `action` with its arguments; says what was done, and the
/// number of what it made or changed.
fn act(
    github: &GitHub,
    located: &Located,
    store: &mut Value,
    action: &str,
    number: u64,
    [a, b, c]: [&str; 3],
) -> Result<(String, u64), String> {
    let name = format!("#{number}");
    let required = |text: &str, what: &str| {
        if text.trim().is_empty() {
            Err(format!("there is no {what}"))
        } else {
            Ok(())
        }
    };
    let (said, number) = match action {
        "issue" => {
            required(a, "title")?;
            let made = github.create_issue(a, b)?;
            (format!("Opened issue #{made}"), made)
        }
        "comment" => {
            required(a, "text to send")?;
            github.comment(number, a)?;
            (format!("Commented on {name}"), number)
        }
        "edit" => {
            required(a, "title")?;
            github.change(number, &json!({"title": a, "body": b}))?;
            (format!("Edited {name}"), number)
        }
        "state" => {
            github.change(number, &json!({"state": a}))?;
            let done = if a == "open" { "Reopened" } else { "Closed" };
            (format!("{done} {name}"), number)
        }
        "labels" => {
            github.change(number, &json!({"labels": words(a)}))?;
            (format!("Set the labels of {name}"), number)
        }
        "assign" => {
            github.change(number, &json!({"assignees": words(a)}))?;
            (format!("Assigned {name}"), number)
        }
        "reviewers" => {
            github.request_reviewers(number, &words(a))?;
            (format!("Asked for reviews of {name}"), number)
        }
        // c is "HEAD BASE draft-or-ready".
        "pull" => {
            required(a, "title")?;
            let mut said = c.split(' ');
            let (head, onto) = (said.next().unwrap_or(""), said.next().unwrap_or(""));
            required(head, "branch")?;
            required(onto, "base branch")?;
            let made = github.create_pull(&NewPull {
                head,
                base: onto,
                title: a,
                body: b,
                draft: said.next() == Some("draft"),
            })?;
            (format!("Opened pull request #{made}"), made)
        }
        // a is the method, b the head seen, c the commit message (title, then the rest).
        "merge" => {
            required(b, "head commit")?;
            let (title, message) = c.split_once('\n').unwrap_or((c, ""));
            github.merge(number, a, b, title, message.trim())?;
            (format!("Merged {name}"), number)
        }
        "delete-branch" => {
            github.delete_branch(a)?;
            return Ok((
                format!("Deleted the branch {a} on {}", located.repo.host),
                0,
            ));
        }
        "note-done" | "note-read" | "note-mute" => {
            let what = &action["note-".len()..];
            github.notification_act(a, what)?;
            if let Some(notes) = store["notifications"].as_array_mut() {
                if what == "done" {
                    notes.retain(|note| note["id"] != a);
                } else {
                    for note in notes.iter_mut().filter(|note| note["id"] == a) {
                        note["unread"] = json!(false);
                    }
                }
            }
            return Ok((String::new(), 0));
        }
        other => return Err(format!("{other:?} is not something done on a forge")),
    };
    // What the forge now says; the write stands whether or not this reads.
    let _ = github.read_topic(store, number);
    Ok((said, number))
}

fn said(root: &Path, arguments: &[&str]) -> String {
    repository::query(root, arguments)
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .unwrap_or_default()
}

/// What a new pull request starts from: the branch, the base it goes to, whether the
/// remote has the branch as it is here, a title and a body from the commits, and the
/// repository's template. No network.
fn pull_draft(root: &Path, hosts: &str) -> Result<Vec<String>, String> {
    let located = locate(root, hosts)?;
    if located.branch.is_empty() {
        return Err("the head is detached: a pull request is opened from a branch".to_owned());
    }
    let remote = &located.remote;
    let head = said(root, &["rev-parse", "--verify", "-q", "HEAD"]);
    let tracked = format!("refs/remotes/{remote}/{}", located.upstream);
    let pushed = !head.is_empty() && said(root, &["rev-parse", "--verify", "-q", &tracked]) == head;
    let default = format!("refs/remotes/{remote}/HEAD");
    let base = said(root, &["symbolic-ref", "--short", "-q", &default]);
    let base = base
        .strip_prefix(&format!("{remote}/"))
        .unwrap_or("main")
        .to_owned();
    let range = format!("refs/remotes/{remote}/{base}..HEAD");
    let commits = said(
        root,
        &["log", "--no-color", "--format=%s", "-n", "50", &range],
    );
    let commits: Vec<String> = commits.lines().map(clean).collect();
    // One commit names the pull request and its text is the body; more are listed.
    let (title, mut body) = match commits.as_slice() {
        [one] => (
            one.clone(),
            clean(&said(root, &["log", "--format=%b", "-n", "1"])),
        ),
        more => (
            located.branch.clone(),
            more.iter()
                .rev()
                .map(|subject| format!("- {subject}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    };
    // Only a plain file of the repository, never one a link points to elsewhere.
    let template = root.join(".github/pull_request_template.md");
    let plain = std::fs::symlink_metadata(&template)
        .is_ok_and(|found| found.is_file() && found.len() < 64 * 1024)
        && std::fs::symlink_metadata(root.join(".github")).is_ok_and(|found| found.is_dir());
    if plain && let Ok(template) = std::fs::read_to_string(&template) {
        body = format!("{body}\n\n{}", clean(&template)).trim().to_owned();
    }
    Ok(vec![
        located.upstream.clone(),
        base,
        if pushed { "yes" } else { "" }.to_owned(),
        title,
        body,
        remote.clone(),
        located.branch,
    ])
}

/// What merging needs to be asked about: the head as it is now, the title, the base and
/// head branches, whether the forge says it can, the checks, and the commits' subjects.
fn merge_facts(root: &Path, hosts: &str, base: &str, number: u64) -> Result<Vec<String>, String> {
    let (_, forge) = connect(root, hosts, base)?;
    let pull = forge.pull(number)?;
    let passed = pull
        .checks
        .iter()
        .filter(|check| matches!(check.state.as_str(), "success" | "neutral" | "skipped"))
        .count();
    let commits: Vec<String> = pull
        .commits
        .iter()
        .map(|commit| format!("* {}", commit.subject))
        .collect();
    Ok(vec![
        pull.head_sha,
        pull.title.replace('\n', " "),
        pull.base_ref,
        pull.head_ref,
        pull.merge.words,
        format!("{passed} of {} checks passing", pull.checks.len()),
        commits.join("\n"),
    ])
}

/// Fetches a pull request's head into the branch pr-N and switches to it.
fn checkout(root: &Path, hosts: &str, number: u64) -> Result<String, String> {
    let located = locate(root, hosts)?;
    let line =
        crate::vcremote::command(root, "pr-fetch", &[], &located.remote, &number.to_string())?;
    let branch = format!("pr-{number}");
    let mut fetch = std::process::Command::new(&line[1]);
    fetch.args(&line[2..]);
    let fetched = repository::run(fetch, 1 << 20, std::time::Duration::from_secs(120));
    // Git refuses to fetch into the branch checked out: it is brought up to date instead.
    if said(root, &["symbolic-ref", "--short", "-q", "HEAD"]) == branch {
        return Err(format!(
            "{branch} is checked out: pull it to get new commits"
        ));
    }
    fetched?;
    let mut switch = repository::git(root);
    switch.args(["switch", "--no-guess", &branch]);
    repository::run(switch, 1 << 16, std::time::Duration::from_secs(60))?;
    Ok(format!("Checked out #{number} as {branch}"))
}

/// "GitHub #214 title" for the pull request of the branch checked out, from the store
/// alone, or "".
fn pull_line(root: &Path, hosts: &str) -> String {
    let Ok((located, _, store)) = stored(root, hosts) else {
        return String::new();
    };
    let named: Option<u64> = located
        .branch
        .strip_prefix("pr-")
        .and_then(|number| number.parse().ok());
    let found = store["topics"].as_object().and_then(|all| {
        all.values().find(|topic| {
            topic["pull"] == json!(true)
                && topic["state"] == "open"
                && (named.is_some_and(|number| topic["number"] == json!(number))
                    || topic["head"] == located.upstream.as_str())
        })
    });
    found.map_or_else(String::new, |topic| {
        let name = match located.kind {
            "github" => "GitHub",
            other => other,
        };
        format!(
            "{name} #{} {}",
            str_of(&topic["number"]),
            str_of(&topic["title"])
        )
    })
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("forge-pull-draft", |root: String, hosts: String| {
        pull_draft(root_of(&root)?, &hosts)
    });
    engine.register_fn("forge-pull-line", |root: String, hosts: String| {
        root_of(&root).map_or_else(|_| String::new(), |root| pull_line(root, &hosts))
    });
    engine.register_fn(
        "forge-merge-facts",
        |root: String, hosts: String, base: String, number: usize| {
            in_task("forge-merge-facts")?;
            merge_facts(root_of(&root)?, &hosts, &base, number as u64)
        },
    );
    engine.register_fn(
        "forge-checkout",
        |root: String, hosts: String, number: usize| {
            in_task("forge-checkout")?;
            checkout(root_of(&root)?, &hosts, number as u64)
        },
    );
    // What the local store holds of the repository's forge. No network.
    engine.register_fn("forge-cached", |root: String, hosts: String| {
        let (located, _, store) = stored(root_of(&root)?, &hosts)?;
        Ok::<_, String>(encode(&located, &store))
    });
    // Reads what changed since the last time into the store, or the notifications.
    engine.register_fn(
        "forge-refresh",
        |root: String, hosts: String, base: String, what: String| {
            in_task("forge-refresh")?;
            let root = root_of(&root)?;
            with_github(root, &hosts, &base, |github, _, store| {
                if what == "notifications" {
                    store["notifications"] = json!(github.read_notifications()?);
                } else {
                    github.refresh(store)?;
                    store["fetched"] = json!(now());
                }
                Ok(())
            })?;
            let (located, _, store) = stored(root, &hosts)?;
            Ok::<_, String>(encode(&located, &store))
        },
    );
    // A "topic" and its "comment"s from the store.
    engine.register_fn(
        "forge-topic-cached",
        |root: String, hosts: String, number: usize| {
            let (_, _, store) = stored(root_of(&root)?, &hosts)?;
            encode_topic(&store, number as u64)
        },
    );
    // The same, read from the forge first.
    engine.register_fn(
        "forge-topic",
        |root: String, hosts: String, base: String, number: usize| {
            in_task("forge-topic")?;
            with_github(root_of(&root)?, &hosts, &base, |github, _, store| {
                github.read_topic(store, number as u64)?;
                encode_topic(store, number as u64)
            })
        },
    );
    // Writes to the forge: only ever from a key the user pressed for it.
    engine.register_fn(
        "forge-act",
        |root: String,
         hosts: String,
         base: String,
         action: String,
         number: usize,
         a: String,
         b: String,
         c: String| {
            in_task("forge-act")?;
            with_github(root_of(&root)?, &hosts, &base, |github, located, store| {
                let args = [a.as_str(), b.as_str(), c.as_str()];
                let (said, made) = act(github, located, store, &action, number as u64, args)?;
                Ok(vec![said, made.to_string()])
            })
        },
    );
    engine.register_fn("forge-draft", |root: String, key: String| {
        draft(root_of(&root)?, &key)
    });
    engine.register_fn("forge-draft!", |root: String, key: String, body: String| {
        keep_draft(root_of(&root)?, &key, &body)
    });
}

/// A list typed as "a, b c".
pub(crate) fn words(typed: &str) -> Vec<String> {
    typed
        .split([',', ' '])
        .map(|word| clean(word.trim().trim_start_matches('@')))
        .filter(|word| !word.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forges_topic_is_read_cleaned() {
        let got = json!({"number": 5, "title": "a\u{1b}[31m\nb", "user": {"login": "ann"},
            "state": "closed", "pull_request": {"merged_at": "2026-01-01T00:00:00Z"},
            "labels": [{"name": "bug"}], "assignees": []});
        let read = topic(&got);
        assert_eq!(read["title"], "a b");
        assert_eq!(read["pull"], true);
        assert_eq!(read["state"], "merged");
        assert_eq!(read["labels"], json!(["bug"]));
        assert_eq!(words(" ann, @bo  "), ["ann", "bo"]);
    }
}
