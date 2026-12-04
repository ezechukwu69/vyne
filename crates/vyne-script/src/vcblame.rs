//! Blame (M9, G11): which commit, author and age each line of a file has, from
//! `git blame --porcelain`, read on a task and parsed here. A line that the text of the
//! buffer changed, which is not saved, is blamed as not committed (Git is given the text
//! with `--contents`). Nothing is changed in the repository. See `docs/site/vc.md`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vcs::{full, resolve};

/// The most a blame prints, and the longest it takes.
const MOST: usize = 64 << 20;
const PATIENCE: Duration = Duration::from_secs(30);
/// The widest the author's name is written in the margin.
const AUTHOR: usize = 14;

/// What Git says of a commit that lines are blamed on.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Meta {
    author: String,
    time: i64,
    summary: String,
    /// The commit that had the line before, and the path it had there.
    previous: Option<(String, String)>,
    boundary: bool,
}

/// Lines `start..start + count` (from zero) that one commit is blamed for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    start: usize,
    count: usize,
    hash: String,
}

fn is_hash(word: &str) -> bool {
    matches!(word.len(), 40 | 64) && word.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The commit a record of the porcelain starts with, if the line is its first.
fn header(line: &str) -> Option<&str> {
    let mut words = line.split(' ');
    let hash = words.next().filter(|word| is_hash(word))?;
    let numbers = words.clone().count();
    (numbers >= 2 && words.all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())))
        .then_some(hash)
}

/// The lines of the file, those that each commit is blamed for and what is known of each.
fn parse(text: &str) -> (Vec<String>, Vec<Group>, HashMap<String, Meta>) {
    let mut metas: HashMap<String, Meta> = HashMap::new();
    let mut lines: Vec<String> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut current: Option<String> = None;
    for line in text.split('\n') {
        if let Some(content) = line.strip_prefix('\t') {
            let Some(hash) = current.take() else { continue };
            let at = lines.len();
            lines.push(content.trim_end_matches('\r').to_owned());
            match groups.last_mut() {
                Some(group) if group.hash == hash && group.start + group.count == at => {
                    group.count += 1
                }
                _ => groups.push(Group {
                    start: at,
                    count: 1,
                    hash,
                }),
            }
        } else if let Some(hash) = header(line) {
            metas.entry(hash.to_owned()).or_default();
            current = Some(hash.to_owned());
        } else if let Some(meta) = current.as_ref().and_then(|hash| metas.get_mut(hash)) {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "author" => value.clone_into(&mut meta.author),
                "author-time" => meta.time = value.parse().unwrap_or(0),
                "summary" => value.clone_into(&mut meta.summary),
                "previous" => {
                    meta.previous = value
                        .split_once(' ')
                        .filter(|(hash, _)| is_hash(hash))
                        .map(|(hash, path)| (hash.to_owned(), path.to_owned()));
                }
                "boundary" => meta.boundary = true,
                _ => {}
            }
        }
    }
    (lines, groups, metas)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The year, month (from 1) and day of a count of days since 1970, by Howard Hinnant's
/// algorithm.
fn civil(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as usize, day)
}

/// How long before `now` (seconds since 1970) a time was, in a few words: "40 min ago",
/// "3 h ago" on the same day, "yesterday", and otherwise the date, "2 Dec", with the year
/// if it is not this one. Days are those of UTC.
// shortcut: UTC's days, not the reader's; a commit close to midnight may read a day off.
pub(crate) fn age(now: i64, then: i64) -> String {
    let (today, day) = (now.div_euclid(86_400), then.div_euclid(86_400));
    let seconds = now - then;
    match today - day {
        0 if seconds < 60 => "just now".to_owned(),
        0 if seconds < 3600 => format!("{} min ago", seconds / 60),
        0 => format!("{} h ago", seconds / 3600),
        1 => "yesterday".to_owned(),
        _ => {
            let (year, month, number) = civil(day);
            let this_year = civil(today).0;
            if year == this_year {
                format!("{number} {}", MONTHS[month - 1])
            } else {
                format!("{number} {} {year}", MONTHS[month - 1])
            }
        }
    }
}

/// The number of the pull request a commit's subject names: "Merge pull request #12 from
/// ..." or one that ends "(#12)", as a squash merge's does.
fn pull_number(subject: &str) -> Option<u64> {
    let digits = |text: &str| -> Option<u64> {
        let end = text
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len());
        text[..end].parse().ok()
    };
    if let Some(rest) = subject.strip_prefix("Merge pull request #") {
        return digits(rest);
    }
    let body = subject.trim_end().strip_suffix(')')?;
    let (_, number) = body.rsplit_once("(#")?;
    number
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| number.parse().ok())
        .flatten()
}

fn fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    let mut shown: String = if count > width {
        text.chars().take(width - 1).chain(['…']).collect()
    } else {
        text.to_owned()
    };
    shown.extend(std::iter::repeat_n(' ', width - shown.chars().count()));
    shown
}

fn pad(text: &str, width: usize) -> String {
    let mut shown = text.to_owned();
    shown.extend(std::iter::repeat_n(
        ' ',
        width.saturating_sub(text.chars().count()),
    ));
    shown
}

/// A file's blame as rows: first the lines of the file, then one row that is the margin
/// of a line that begins no group (blank, as wide as the others), then a row for each
/// group: its first line (from zero), how many lines, the commit's full and short hash,
/// the author, the age, the pull request ("" if none is known), the subject, the commit
/// the lines were before (full hash, "" if none) and the path they had there, "boundary"
/// or "uncommitted" or "", and the margin of its first line.
fn rows(text: &str, now: i64) -> Vec<Vec<String>> {
    let (lines, groups, metas) = parse(text);
    struct Row {
        group: Group,
        short: String,
        author: String,
        age: String,
        pull: String,
        meta: Meta,
        flag: &'static str,
    }
    let shown: Vec<Row> = groups
        .into_iter()
        .map(|group| {
            let meta = metas.get(&group.hash).cloned().unwrap_or_default();
            let uncommitted = group.hash.bytes().all(|b| b == b'0');
            let flag = if uncommitted {
                "uncommitted"
            } else if meta.boundary {
                "boundary"
            } else {
                ""
            };
            Row {
                short: if uncommitted {
                    "0000000".to_owned()
                } else {
                    group.hash.chars().take(7).collect()
                },
                author: if uncommitted {
                    "not committed".to_owned()
                } else {
                    meta.author.clone()
                },
                age: if uncommitted {
                    String::new()
                } else {
                    age(now, meta.time)
                },
                pull: pull_number(&meta.summary).map_or_else(String::new, |n| format!("#{n}")),
                group,
                meta,
                flag,
            }
        })
        .collect();
    let author_width = shown
        .iter()
        .map(|row| row.author.chars().count())
        .max()
        .unwrap_or(0)
        .min(AUTHOR);
    let age_width = shown
        .iter()
        .map(|row| row.age.chars().count())
        .max()
        .unwrap_or(0);
    let pull_width = shown
        .iter()
        .map(|row| row.pull.chars().count())
        .max()
        .unwrap_or(0);
    let margin = |short: &str, author: &str, age: &str, pull: &str| {
        format!(
            "{} {} {} {}  ",
            pad(short, 7),
            fit(author, author_width),
            pad(age, age_width),
            pad(pull, pull_width)
        )
    };
    let mut out = vec![lines, vec![margin("", "", "", "")]];
    for row in shown {
        let (previous, path) = row.meta.previous.clone().unwrap_or_default();
        out.push(vec![
            row.group.start.to_string(),
            row.group.count.to_string(),
            row.group.hash.clone(),
            row.short.clone(),
            row.author.clone(),
            row.age.clone(),
            row.pull.clone(),
            row.meta.summary.clone(),
            previous,
            path,
            row.flag.to_owned(),
            margin(&row.short, &row.author, &row.age, &row.pull),
        ]);
    }
    out
}

/// A path as a repository holds it: not empty, not a full path or out of the repository,
/// and not one with a line break.
fn repository_path(path: &str) -> Result<&str, String> {
    let bad = path.is_empty()
        || path.contains(['\0', '\n'])
        || Path::new(path).is_absolute()
        || Path::new(path)
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir));
    if bad {
        Err(format!("{path:?} is not a path in the repository"))
    } else {
        Ok(path)
    }
}

/// A file kept in a directory only its owner reaches, which is taken away with it.
struct Kept(PathBuf);

impl Kept {
    fn new(text: &str) -> Result<Self, String> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "vyne-blame-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .map_err(|error| format!("cannot keep the text: {error}"))?;
        let kept = Self(directory.join("contents"));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&kept.0)
            .map_err(|error| format!("cannot keep the text: {error}"))?;
        file.write_all(text.as_bytes())
            .map_err(|error| format!("cannot keep the text: {error}"))?;
        Ok(kept)
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(directory) = self.0.parent() {
            let _ = std::fs::remove_dir(directory);
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0))
}

/// The blame of a file of the repository at a revision ("" for HEAD), or, if `contents`
/// is not empty, of that text taken as the file's, which marks the lines it changed as
/// not committed.
fn blame(root: &Path, path: &str, rev: &str, contents: &str) -> Result<Vec<Vec<String>>, String> {
    let path = repository_path(path)?;
    let hash = if rev.is_empty() {
        None
    } else {
        Some(resolve(root, rev)?)
    };
    let kept = if contents.is_empty() {
        None
    } else {
        Some(Kept::new(contents)?)
    };
    let mut git = repository::git(root);
    git.args(["blame", "--porcelain"]);
    if let Some(kept) = &kept {
        git.arg("--contents").arg(&kept.0);
    }
    if let Some(hash) = &hash {
        git.arg(hash);
    }
    git.args(["--", path]);
    let said = repository::run(git, MOST, PATIENCE).map_err(|why| {
        if why.contains("no such path")
            || why.contains("no such ref")
            || why.contains("bad revision")
        {
            format!("{path} has no history here: it is not in a commit yet")
        } else {
            why
        }
    })?;
    Ok(rows(&String::from_utf8_lossy(&said), now()))
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn(
        "vc-git-blame",
        |root: String, path: String, rev: String, contents: String| {
            blame(full(&root)?, &path, &rev, &contents)
        },
    );
    engine.register_fn("vc-blame-age", |now: i64, then: i64| age(now, then));
    engine.register_fn("vc-blame-pull-of", |subject: String| {
        pull_number(&subject).map_or_else(String::new, |n| format!("#{n}"))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "a41c2e9aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "7be0d11bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn porcelain() -> String {
        format!(
            "{A} 1 1 2\nauthor sam\nauthor-mail <s@x>\nauthor-time 1000\nauthor-tz +0000\nsummary feat: first (#214)\nboundary\nfilename f\n\tone\n\
             {A} 2 2\n\ttwo\n\
             {B} 3 3 1\nauthor ada\nauthor-time 2000\nsummary fix: it\nprevious {A} f\nfilename f\n\tthree\n\
             {A} 4 4 1\n\tfour\n"
        )
    }

    #[test]
    fn the_porcelain_gives_lines_and_the_groups_of_each_commit() {
        let (lines, groups, metas) = parse(&porcelain());
        assert_eq!(lines, ["one", "two", "three", "four"]);
        let spans: Vec<_> = groups
            .iter()
            .map(|g| (g.start, g.count, &g.hash[..7]))
            .collect();
        assert_eq!(
            spans,
            [(0, 2, "a41c2e9"), (2, 1, "7be0d11"), (3, 1, "a41c2e9")]
        );
        assert_eq!(metas[A].author, "sam");
        assert!(metas[A].boundary);
        assert_eq!(metas[B].previous, Some((A.to_owned(), "f".to_owned())));
        assert_eq!(metas[B].time, 2000);
    }

    #[test]
    fn rows_have_the_margin_flag_and_pull_request() {
        let all = rows(&porcelain(), 1000 + 86_400 * 400);
        assert_eq!(all[0], ["one", "two", "three", "four"]);
        assert_eq!(all.len(), 5);
        let first = &all[2];
        assert_eq!(
            (
                first[0].as_str(),
                first[1].as_str(),
                first[3].as_str(),
                first[6].as_str(),
                first[10].as_str()
            ),
            ("0", "2", "a41c2e9", "#214", "boundary")
        );
        assert_eq!(all[3][8], A);
        // Every margin is as wide as the blank one.
        let width = all[1][0].chars().count();
        assert!(all[2..].iter().all(|row| row[11].chars().count() == width));
        assert!(all[3][11].starts_with("7be0d11 ada "));
    }

    #[test]
    fn lines_not_committed_are_said_so() {
        let zero = "0".repeat(40);
        let text = format!(
            "{zero} 1 1 1\nauthor Not Committed Yet\nauthor-time 5\nsummary Version of f from f\nfilename f\n\tnew\n"
        );
        let all = rows(&text, 100);
        assert_eq!(all[2][10], "uncommitted");
        assert_eq!(all[2][4], "not committed");
        assert_eq!(all[2][5], "");
    }

    #[test]
    fn ages_are_in_a_few_words() {
        // 2026-12-04 12:00 UTC.
        let now = 1_796_385_600;
        assert_eq!(age(now, now - 10), "just now");
        assert_eq!(age(now, now - 40 * 60), "40 min ago");
        assert_eq!(age(now, now - 3 * 3600), "3 h ago");
        assert_eq!(age(now, now - 86_400), "yesterday");
        assert_eq!(age(now, now - 2 * 86_400), "2 Dec");
        assert_eq!(age(now, now - 400 * 86_400), "30 Oct 2025");
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn a_pull_request_is_named_by_the_subject() {
        assert_eq!(pull_number("fix: a thing (#219)"), Some(219));
        assert_eq!(pull_number("Merge pull request #7 from a/b"), Some(7));
        assert_eq!(pull_number("fix: a thing"), None);
        assert_eq!(pull_number("fix (#x)"), None);
        assert_eq!(pull_number("fix (#)"), None);
    }

    #[test]
    fn a_path_outside_the_repository_is_refused() {
        for path in ["", "/etc/passwd", "../x", "a/../../x", "a\nb"] {
            assert!(repository_path(path).is_err(), "{path}");
        }
        assert!(repository_path("src/a.rs").is_ok());
    }

    #[test]
    fn a_file_with_no_lines_has_no_groups() {
        let all = rows("", 0);
        assert_eq!(all.len(), 2);
        assert!(all[0].is_empty());
    }

    fn git(root: &Path, arguments: &[&str]) -> String {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    #[test]
    fn a_file_is_blamed_at_a_revision_and_with_unsaved_text() {
        let root = std::env::temp_dir().join(format!("vyne-blame-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let commit = |text: &str, who: &str, message: &str| {
            std::fs::write(root.join("f.txt"), text).unwrap();
            git(&root, &["add", "f.txt"]);
            git(
                &root,
                &[
                    "commit",
                    "-q",
                    "--author",
                    &format!("{who} <{who}@x>"),
                    "-m",
                    message,
                ],
            );
        };
        commit("one\ntwo\n", "sam", "first (#1)");
        commit("one\ntwo\nthree\n", "ada", "second");
        commit("ONE\ntwo\nthree\n", "ben", "third");
        let at = blame(&root, "f.txt", "", "").unwrap();
        assert_eq!(at[0], ["ONE", "two", "three"]);
        let who: Vec<_> = at[2..]
            .iter()
            .map(|row| (row[0].as_str(), row[1].as_str(), row[4].as_str()))
            .collect();
        assert_eq!(
            who,
            [("0", "1", "ben"), ("1", "1", "sam"), ("2", "1", "ada")]
        );
        assert_eq!(at[3][6], "#1");
        assert_eq!(at[3][10], "boundary");
        // The commit before the one that changed line one: it is named, with the path.
        let before = blame(&root, "f.txt", &at[2][8], "").unwrap();
        assert_eq!(before[0], ["one", "two", "three"]);
        assert_eq!(before[2][4], "sam");
        // A line typed and not saved is not committed.
        let typed = blame(&root, "f.txt", "", "ONE\ntwo\nthree\nfour\n").unwrap();
        let last = typed.last().unwrap();
        assert_eq!(
            (last[0].as_str(), last[10].as_str(), last[4].as_str()),
            ("3", "uncommitted", "not committed")
        );
        // A file with no history, and a path out of the repository.
        std::fs::write(root.join("new.txt"), "x\n").unwrap();
        assert!(
            blame(&root, "new.txt", "", "")
                .unwrap_err()
                .contains("no history")
        );
        assert!(blame(&root, "../f.txt", "", "").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
