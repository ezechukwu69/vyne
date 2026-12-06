//! A pending review (R1b): the comments and replies a user has written for a pull request
//! and not yet submitted. They are kept in a file in the repository's own git directory,
//! `vyne/review-OWNER-REPO-N.json`, so that they survive a restart, and nothing is sent
//! to the forge until the user submits them. The file holds what the user wrote and the
//! commit the review began against: nothing secret, never the token.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::forge::{NewComment, Reply, name_ok};
use crate::repository;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Pending {
    /// The commit the review was begun against, which its comments are placed on.
    pub head: String,
    /// GitLab places a comment against the base and start of the diff as well as its head;
    /// they are kept when the review begins. Empty for GitHub, and in files made before.
    pub base: String,
    pub start: String,
    /// The summary, as written for the submission.
    pub body: String,
    /// The number of the next id.
    pub next: u64,
    pub comments: Vec<NewComment>,
    pub replies: Vec<Reply>,
    /// The files marked viewed, kept here by a forge whose API keeps none (GitLab).
    pub viewed: Vec<String>,
}

impl Pending {
    pub(crate) fn is_empty(&self) -> bool {
        self.comments.is_empty() && self.replies.is_empty()
    }

    /// Holds nothing at all: a file that is no longer needed.
    pub(crate) fn is_blank(&self) -> bool {
        self.is_empty() && self.viewed.is_empty() && self.body.is_empty()
    }

    fn id(&mut self, kind: char) -> String {
        self.next += 1;
        format!("{kind}{}", self.next)
    }

    pub(crate) fn add_comment(&mut self, mut comment: NewComment) -> String {
        comment.id = self.id('c');
        let id = comment.id.clone();
        self.comments.push(comment);
        id
    }

    pub(crate) fn add_reply(&mut self, mut reply: Reply) -> String {
        reply.id = self.id('r');
        let id = reply.id.clone();
        self.replies.push(reply);
        id
    }

    /// Takes a comment or a reply out by its id; whether there was one.
    pub(crate) fn remove(&mut self, id: &str) -> bool {
        let before = self.comments.len() + self.replies.len();
        self.comments.retain(|comment| comment.id != id);
        self.replies.retain(|reply| reply.id != id);
        before != self.comments.len() + self.replies.len()
    }

    fn to_json(&self) -> Value {
        let comments: Vec<Value> = self
            .comments
            .iter()
            .map(|c| {
                json!({"id": c.id, "path": c.path, "line": c.line, "side": c.side,
                       "start_line": c.start_line, "start_side": c.start_side, "body": c.body,
                       "by": c.by})
            })
            .collect();
        let replies: Vec<Value> = self
            .replies
            .iter()
            .map(|r| json!({"id": r.id, "thread": r.thread, "to": r.to, "body": r.body}))
            .collect();
        json!({"version": 1, "head": self.head, "base": self.base, "start": self.start,
               "body": self.body, "next": self.next, "comments": comments, "replies": replies,
               "viewed": self.viewed})
    }

    fn from_json(value: &Value) -> Option<Pending> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let comments = value["comments"]
            .as_array()?
            .iter()
            .map(|c| {
                Some(NewComment {
                    id: text(&c["id"])?,
                    path: text(&c["path"])?,
                    line: c["line"].as_u64()?,
                    side: text(&c["side"])?,
                    start_line: c["start_line"].as_u64(),
                    start_side: text(&c["start_side"]),
                    body: text(&c["body"])?,
                    by: text(&c["by"]).unwrap_or_default(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let replies = value["replies"]
            .as_array()?
            .iter()
            .map(|r| {
                Some(Reply {
                    id: text(&r["id"])?,
                    thread: text(&r["thread"])?,
                    to: r["to"].as_u64()?,
                    body: text(&r["body"])?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Pending {
            head: text(&value["head"])?,
            body: text(&value["body"])?,
            next: value["next"].as_u64()?,
            comments,
            replies,
            // Absent from the files R1b made.
            base: text(&value["base"]).unwrap_or_default(),
            start: text(&value["start"]).unwrap_or_default(),
            viewed: value["viewed"]
                .as_array()
                .map(|list| list.iter().filter_map(text).collect())
                .unwrap_or_default(),
        })
    }
}

/// Where the pending review of a pull request is kept.
pub(crate) fn file_of(
    root: &Path,
    owner: &str,
    repo: &str,
    number: u64,
) -> Result<PathBuf, String> {
    if !owner.split('/').all(name_ok) || !name_ok(repo) {
        return Err("not the name of a repository".to_owned());
    }
    let directory = repository::query(root, &["rev-parse", "--absolute-git-dir"])?;
    let directory = Path::new(String::from_utf8_lossy(&directory).trim()).join("vyne");
    Ok(directory.join(format!(
        "review-{}-{repo}-{number}.json",
        owner.replace('/', "_")
    )))
}

/// The pending review in a file, or none if there is none.
pub(crate) fn load(path: &Path) -> Result<Option<Pending>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| Pending::from_json(&value))
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{} is not a pending review Vyne wrote: move it away to begin another",
                path.display()
            )
        })
}

/// Writes it whole, by a new temporary file that replaces the old, so that a crash leaves
/// one or the other.
pub(crate) fn save(path: &Path, pending: &Pending) -> Result<(), String> {
    write_private(path, pending.to_json().to_string().as_bytes())
}

/// A file only the user may read, written whole in the same way, in a directory of theirs.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let directory = path.parent().ok_or("no directory")?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
        .map_err(|error| format!("cannot make {}: {error}", directory.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("no name")?;
    let temporary = directory.join(format!("{name}.{}.{stamp}.tmp", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("cannot keep the pending review: {error}"));
    }
    Ok(())
}

pub(crate) fn clear(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// Where a comment goes in a pull request's diff.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Anchor {
    pub line: u64,
    pub side: &'static str,
    pub start_line: Option<u64>,
    pub start_side: Option<&'static str>,
}

/// A drawn row's place: a line of the new text if it has a number there ("RIGHT": the
/// added lines and the context), else of the old ("LEFT": the removed lines). A hunk's
/// heading has neither, and is no place for a comment.
fn place(old: &str, new: &str) -> Result<(u64, &'static str), String> {
    if let Ok(line) = new.parse() {
        Ok((line, "RIGHT"))
    } else if let Ok(line) = old.parse() {
        Ok((line, "LEFT"))
    } else {
        Err("a comment is on a line of the changes, not on a heading".to_owned())
    }
}

/// The place of a comment on one row, or on the rows from the first to the last, given
/// each one's number in the old and in the new text.
pub(crate) fn anchor(first: (&str, &str), last: (&str, &str)) -> Result<Anchor, String> {
    let (line, side) = place(last.0, last.1)?;
    let (start, start_side) = place(first.0, first.1)?;
    if (start, start_side) == (line, side) {
        return Ok(Anchor {
            line,
            side,
            start_line: None,
            start_side: None,
        });
    }
    Ok(Anchor {
        line,
        side,
        start_line: Some(start),
        start_side: Some(start_side),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(path: &str, line: u64) -> NewComment {
        NewComment {
            id: String::new(),
            path: path.to_owned(),
            line,
            side: "RIGHT".to_owned(),
            start_line: Some(line - 1),
            start_side: Some("RIGHT".to_owned()),
            body: "a\n\"quoted\" \u{1f600}".to_owned(),
            by: String::new(),
        }
    }

    #[test]
    fn a_pending_review_is_kept_and_read_back() {
        let directory = std::env::temp_dir().join(format!("vyne-pending-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let path = directory.join("vyne").join("review-o-r-7.json");
        assert_eq!(load(&path), Ok(None));
        let mut pending = Pending {
            head: "abc".to_owned(),
            base: "b1".to_owned(),
            start: "s1".to_owned(),
            body: "Looks good".to_owned(),
            viewed: vec!["src/a.rs".to_owned()],
            ..Pending::default()
        };
        assert_eq!(pending.add_comment(comment("src/a.rs", 5)), "c1");
        assert_eq!(
            pending.add_reply(Reply {
                id: String::new(),
                thread: "T1".to_owned(),
                to: 101,
                body: "yes".to_owned()
            }),
            "r2"
        );
        save(&path, &pending).unwrap();
        let read = load(&path).unwrap().unwrap();
        assert_eq!(read, pending);
        // Nothing but the file is left beside it, and only its owner may read it.
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&path).unwrap().permissions(),
        );
        assert_eq!(mode & 0o077, 0);
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        // A file R1b made, with none of the newer keys, is read as it was.
        std::fs::write(
            &path,
            r#"{"version":1,"head":"h","body":"","next":0,"comments":[],"replies":[]}"#,
        )
        .unwrap();
        let old = load(&path).unwrap().unwrap();
        assert!(old.base.is_empty() && old.viewed.is_empty() && old.is_blank() && old.head == "h");
        let mut read = read;
        assert!(read.remove("c1") && !read.remove("c1") && read.remove("r2") && read.is_empty());
        std::fs::write(&path, "not json").unwrap();
        assert!(load(&path).unwrap_err().contains("not a pending review"));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_row_is_placed_on_its_side() {
        // A context line has both numbers, an added line only the new, a removed one only the old.
        let right = Anchor {
            line: 4,
            side: "RIGHT",
            start_line: None,
            start_side: None,
        };
        assert_eq!(anchor(("3", "4"), ("3", "4")), Ok(right));
        assert_eq!(anchor(("", "5"), ("", "5")).unwrap().side, "RIGHT");
        assert_eq!(
            anchor(("2", ""), ("2", "")),
            Ok(Anchor {
                line: 2,
                side: "LEFT",
                start_line: None,
                start_side: None
            })
        );
        // A range runs from the first row to the last, and may start on the other side.
        assert_eq!(
            anchor(("", "5"), ("", "8")),
            Ok(Anchor {
                line: 8,
                side: "RIGHT",
                start_line: Some(5),
                start_side: Some("RIGHT")
            })
        );
        assert_eq!(
            anchor(("2", ""), ("4", "6")),
            Ok(Anchor {
                line: 6,
                side: "RIGHT",
                start_line: Some(2),
                start_side: Some("LEFT")
            })
        );
        // A hunk's heading has no numbers.
        assert!(anchor(("", ""), ("", "5")).is_err() && anchor(("", "5"), ("", "")).is_err());
    }
}
