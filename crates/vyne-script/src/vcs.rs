//! What Git says of a repository, in the forms the `vc` package shows: where the
//! repository is and of which kind, `git status` as a list, and `git diff` as hunks.
//! The parsers are functions of bytes and text, so that they are tested alone. See
//! `docs/features/vc.md`.

use std::path::Path;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;

/// What `git status` says of one path.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    /// "ordinary", "renamed", "copied", "unmerged" or "untracked".
    kind: &'static str,
    /// Its state in the index and in the working tree, one letter each: `.` for none,
    /// `?` for a file Git does not know.
    index: char,
    worktree: char,
    path: String,
    /// Where a renamed or copied file came from.
    from: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Status {
    /// The branch, or none when the head is detached.
    head: Option<String>,
    oid: String,
    upstream: Option<String>,
    ahead: usize,
    behind: usize,
    entries: Vec<Entry>,
}

/// Reads `git status --porcelain=v2 -z --branch`, whose records end in a NUL and whose
/// paths are as they are on disk, so names with spaces or line breaks are whole.
/// Records it does not know are left out, as Git may add some.
fn parse_status(bytes: &[u8]) -> Status {
    let mut status = Status::default();
    let mut records = bytes
        .split(|&byte| byte == 0)
        .map(|record| String::from_utf8_lossy(record).into_owned());
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix("# ") {
            let (name, value) = header.split_once(' ').unwrap_or((header, ""));
            match name {
                "branch.oid" => status.oid = value.to_owned(),
                "branch.head" => status.head = Some(value.to_owned()).filter(|v| v != "(detached)"),
                "branch.upstream" => status.upstream = Some(value.to_owned()),
                "branch.ab" => {
                    let number = |sign: char, word: Option<&str>| {
                        word.and_then(|word| word.strip_prefix(sign)?.parse().ok())
                    };
                    let mut words = value.split(' ');
                    status.ahead = number('+', words.next()).unwrap_or(0);
                    status.behind = number('-', words.next()).unwrap_or(0);
                }
                _ => {}
            }
            continue;
        }
        // The path is the last field and may hold spaces, so only the fields before
        // it are split off.
        let (kind, fields) = match record.chars().next() {
            Some('1') => ("ordinary", 9),
            Some('2') => ("renamed", 10),
            Some('u') => ("unmerged", 11),
            Some('?') => ("untracked", 2),
            _ => continue,
        };
        let parts: Vec<&str> = record.splitn(fields, ' ').collect();
        let Some(&path) = parts.get(fields - 1) else {
            continue;
        };
        let mut states = parts.get(1).unwrap_or(&"..").chars();
        let (index, worktree) = if kind == "untracked" {
            ('?', '?')
        } else {
            (states.next().unwrap_or('.'), states.next().unwrap_or('.'))
        };
        let mut entry = Entry {
            kind,
            index,
            worktree,
            path: path.to_owned(),
            from: None,
        };
        if kind == "renamed" {
            // The score begins with R for a rename and C for a copy; the old name is the
            // next record.
            if parts[8].starts_with('C') {
                entry.kind = "copied";
            }
            entry.from = records.next();
        }
        status.entries.push(entry);
    }
    status
}

#[derive(Debug, PartialEq, Eq)]
struct DiffLine {
    /// ' ' for a line both have, '+' and '-' for added and removed, and '\\' for the
    /// note that the line before ends the file without a line break.
    kind: char,
    text: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Hunk {
    /// The `@@` line as it was.
    header: String,
    old: (usize, usize),
    new: (usize, usize),
    lines: Vec<DiffLine>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct FileDiff {
    /// None for a file that is new (old) or deleted (new).
    old: Option<String>,
    new: Option<String>,
    binary: bool,
    hunks: Vec<Hunk>,
}

/// A name from a `---`, `+++` or `rename` line: Git quotes names with odd characters,
/// and adds a tab after one with a space.
fn diff_name(text: &str) -> Option<String> {
    let text = text.trim_end_matches('\t');
    if text == "/dev/null" {
        return None;
    }
    let Some(quoted) = text.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else {
        return Some(text.to_owned());
    };
    let mut name = String::new();
    let mut characters = quoted.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            name.push(character);
            continue;
        }
        match characters.next() {
            Some('t') => name.push('\t'),
            Some('n') => name.push('\n'),
            Some(other) => name.push(other),
            None => {}
        }
    }
    Some(name)
}

/// `-12,3` or `+12`, which is a count of one.
fn range(text: &str) -> Option<(usize, usize)> {
    let text = text.trim_start_matches(['-', '+']);
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// Reads the output of `git diff --no-color --no-prefix`. A hunk takes as many lines as
/// its header counts, so a removed line that begins `-- ` is not taken for a header.
fn parse_diff(text: &str) -> Vec<FileDiff> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut files: Vec<FileDiff> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        if line.starts_with("diff --git ") {
            files.push(FileDiff::default());
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if let Some(name) = line.strip_prefix("--- ") {
            file.old = diff_name(name);
        } else if let Some(name) = line.strip_prefix("+++ ") {
            file.new = diff_name(name);
        } else if let Some(name) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            file.old = diff_name(name);
        } else if let Some(name) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            file.new = diff_name(name);
        } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            file.binary = true;
        } else if let Some(rest) = line.strip_prefix("@@ ") {
            let mut parts = rest.splitn(3, ' ');
            let (Some(old), Some(new)) = (
                parts.next().and_then(range),
                parts.next().and_then(range),
            ) else {
                continue;
            };
            let mut hunk = Hunk {
                header: line.to_owned(),
                old,
                new,
                lines: Vec::new(),
            };
            let (mut old_left, mut new_left) = (old.1, new.1);
            while at < lines.len() {
                let text = lines[at];
                let kind = text.chars().next().unwrap_or('\n');
                let counts = match kind {
                    ' ' if old_left > 0 && new_left > 0 => (1, 1),
                    '-' if old_left > 0 => (1, 0),
                    '+' if new_left > 0 => (0, 1),
                    '\\' => (0, 0),
                    _ => break,
                };
                old_left -= counts.0;
                new_left -= counts.1;
                hunk.lines.push(DiffLine {
                    kind,
                    text: text[1..].to_owned(),
                });
                at += 1;
            }
            file.hunks.push(hunk);
        }
    }
    files
}

/// The repository a path is in: its root, and "git", or "jj" if there is a `.jj`
/// (a repository with both is Jujutsu's).
fn find(path: &Path) -> Option<(String, &'static str)> {
    let root = path
        .ancestors()
        .find(|one| one.join(".jj").exists() || one.join(".git").exists())?;
    let kind = if root.join(".jj").exists() { "jj" } else { "git" };
    Some((root.to_str()?.to_owned(), kind))
}

fn full(path: &str) -> Result<&Path, String> {
    let path = Path::new(path);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{} is not a full path", path.display()))
    }
}

fn git_status(root: &Path) -> Result<Status, String> {
    let said = repository::query(
        root,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
        ],
    )?;
    Ok(parse_status(&said))
}

fn git_hunks(root: &Path, path: &str, staged: bool) -> Result<Vec<Hunk>, String> {
    let mut arguments = vec![
        "-c",
        "core.quotePath=false",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-prefix",
        "--no-renames",
    ];
    if staged {
        arguments.push("--cached");
    }
    arguments.extend(["--", path]);
    let said = repository::query(root, &arguments)?;
    let files = parse_diff(&String::from_utf8_lossy(&said));
    Ok(files.into_iter().flat_map(|file| file.hunks).collect())
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-root", |path: String| {
        let found = find(full(&path)?);
        Ok::<_, String>(found.map(|(root, kind)| vec![root, kind.to_owned()]))
    });
    // The head's row comes first: branch ("" if detached), commit, upstream ("" if
    // none), ahead and behind. Then a row for each path.
    engine.register_fn("vc-git-status", |root: String| {
        let status = git_status(full(&root)?)?;
        let mut rows = vec![vec![
            status.head.unwrap_or_default(),
            status.oid,
            status.upstream.unwrap_or_default(),
            status.ahead.to_string(),
            status.behind.to_string(),
        ]];
        for entry in status.entries {
            rows.push(vec![
                entry.kind.to_owned(),
                entry.index.to_string(),
                entry.worktree.to_string(),
                entry.path,
                entry.from.unwrap_or_default(),
            ]);
        }
        Ok::<_, String>(rows)
    });
    // A row for each hunk: its `@@` line, the old start and count, the new start and
    // count, and then its lines, each led by its sign.
    engine.register_fn("vc-git-file-hunks", |root: String, path: String, staged: bool| {
        let hunks = git_hunks(full(&root)?, &path, staged)?;
        Ok::<_, String>(
            hunks
                .into_iter()
                .map(|hunk| {
                    let mut row = vec![hunk.header];
                    for number in [hunk.old.0, hunk.old.1, hunk.new.0, hunk.new.1] {
                        row.push(number.to_string());
                    }
                    row.extend(hunk.lines.iter().map(|line| format!("{}{}", line.kind, line.text)));
                    row
                })
                .collect::<Vec<_>>(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reads_the_branch_and_each_kind_of_path() {
        let said = "# branch.oid abc123\0# branch.head main\0# branch.upstream origin/main\0\
                    # branch.ab +2 -1\0\
                    1 .M N... 100644 100644 100644 aaa bbb my file.txt\0\
                    1 A. N... 000000 100644 100644 000 bbb new\nline\0\
                    2 R. N... 100644 100644 100644 aaa bbb R100 to name\0from name\0\
                    2 C. N... 100644 100644 100644 aaa bbb C75 copy\0source\0\
                    u UU N... 100644 100644 100644 100644 a b c both.rs\0\
                    ? loose file\0! ignored\0";
        let status = parse_status(said.as_bytes());
        assert_eq!(status.head.as_deref(), Some("main"));
        assert_eq!(status.oid, "abc123");
        assert_eq!(status.upstream.as_deref(), Some("origin/main"));
        assert_eq!((status.ahead, status.behind), (2, 1));
        let shown: Vec<_> = status
            .entries
            .iter()
            .map(|e| (e.kind, e.index, e.worktree, e.path.as_str(), e.from.as_deref()))
            .collect();
        assert_eq!(
            shown,
            [
                ("ordinary", '.', 'M', "my file.txt", None),
                ("ordinary", 'A', '.', "new\nline", None),
                ("renamed", 'R', '.', "to name", Some("from name")),
                ("copied", 'C', '.', "copy", Some("source")),
                ("unmerged", 'U', 'U', "both.rs", None),
                ("untracked", '?', '?', "loose file", None),
            ]
        );
    }

    #[test]
    fn status_of_a_detached_head_without_an_upstream() {
        let status = parse_status(b"# branch.oid abc\0# branch.head (detached)\0");
        assert_eq!(status.head, None);
        assert_eq!(status.upstream, None);
        assert_eq!((status.ahead, status.behind), (0, 0));
        assert!(status.entries.is_empty());
        // A new repository has no commit.
        let status = parse_status(b"# branch.oid (initial)\0# branch.head main\0");
        assert_eq!(status.oid, "(initial)");
    }

    #[test]
    fn diff_of_a_change_with_two_hunks_and_a_missing_final_newline() {
        let text = "diff --git a.txt a.txt\nindex 1..2 100644\n--- a.txt\n+++ a.txt\n\
                    @@ -1,3 +1,3 @@ fn one\n a\n--- b\n+b2\n c\n\
                    @@ -9 +9 @@\n-last\n\\ No newline at end of file\n+end\n\\ No newline at end of file\n";
        let files = parse_diff(text);
        assert_eq!(files.len(), 1);
        let hunks = &files[0].hunks;
        assert_eq!(files[0].old.as_deref(), Some("a.txt"));
        assert_eq!(hunks.len(), 2);
        assert_eq!((hunks[0].old, hunks[0].new), ((1, 3), (1, 3)));
        // A removed line that reads `-- b` is a line, not a header.
        let kinds: String = hunks[0].lines.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, " -+ ");
        assert_eq!(hunks[0].lines[1].text, "-- b");
        assert_eq!((hunks[1].old, hunks[1].new), ((9, 1), (9, 1)));
        let kinds: String = hunks[1].lines.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, "-\\+\\");
    }

    #[test]
    fn diff_of_new_deleted_renamed_and_binary_files() {
        let text = "diff --git n n\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ n\n\
                    @@ -0,0 +1,2 @@\n+x\n+y\n\
                    diff --git d d\ndeleted file mode 100644\n--- d\n+++ /dev/null\n\
                    @@ -1 +0,0 @@\n-gone\n\
                    diff --git old new\nsimilarity index 90%\nrename from old\nrename to new\n\
                    --- old\n+++ new\n@@ -1 +1 @@\n-a\n+b\n\
                    diff --git \"q\\\"uote\" \"q\\\"uote\"\n--- \"q\\\"uote\"\n+++ \"q\\\"uote\"\n\
                    diff --git pic pic\nBinary files pic and pic differ\n\
                    diff --git sp\\ ace sp\\ ace\n--- my file\t\n+++ my file\t\n";
        let files = parse_diff(text);
        assert_eq!(files.len(), 6);
        assert_eq!((files[0].old.clone(), files[0].new.as_deref()), (None, Some("n")));
        assert_eq!(files[0].hunks[0].lines.len(), 2);
        assert_eq!((files[1].old.as_deref(), files[1].new.clone()), (Some("d"), None));
        assert_eq!(files[2].old.as_deref(), Some("old"));
        assert_eq!(files[2].new.as_deref(), Some("new"));
        assert_eq!(files[3].new.as_deref(), Some("q\"uote"));
        assert!(files[4].binary && files[4].hunks.is_empty());
        assert_eq!(files[5].new.as_deref(), Some("my file"));
    }
}
