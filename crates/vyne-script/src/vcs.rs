//! What Git says of a repository, in the forms the `vc` package shows: where the
//! repository is and of which kind, `git status` as a list, and `git diff` as hunks.
//! The parsers are functions of bytes and text, so that they are tested alone. See
//! `docs/features/vc.md`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use vyne_core::markdown::Rendered;
use vyne_core::{COMPARED_BYTES, diff};

use vyne_core::remote::{self, Name};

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
pub(crate) struct DiffLine {
    /// ' ' for a line both have, '+' and '-' for added and removed, and '\\' for the
    /// note that the line before ends the file without a line break.
    pub(crate) kind: char,
    pub(crate) text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Hunk {
    /// The `@@` line as it was.
    pub(crate) header: String,
    pub(crate) old: (usize, usize),
    pub(crate) new: (usize, usize),
    pub(crate) lines: Vec<DiffLine>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FileDiff {
    /// None for a file that is new (old) or deleted (new).
    pub(crate) old: Option<String>,
    pub(crate) new: Option<String>,
    pub(crate) binary: bool,
    pub(crate) hunks: Vec<Hunk>,
}

/// A name from a `---`, `+++` or `rename` line: Git quotes names with odd characters,
/// and adds a tab after one with a space.
fn diff_name(text: &str) -> Option<String> {
    let text = text.trim_end_matches('\t');
    if text == "/dev/null" {
        return None;
    }
    let Some(quoted) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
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
pub(crate) fn parse_diff(text: &str) -> Vec<FileDiff> {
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
            let (Some(old), Some(new)) =
                (parts.next().and_then(range), parts.next().and_then(range))
            else {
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
    if let Some(name) = Name::of(path) {
        return find_there(path, &name);
    }
    let root = path
        .ancestors()
        .find(|one| one.join(".jj").exists() || one.join(".git").exists())?;
    let kind = if root.join(".jj").exists() {
        "jj"
    } else {
        "git"
    };
    Some((root.to_str()?.to_owned(), kind))
}

/// As [`find`] on another machine, where only Git is looked for, once for a directory.
// shortcut: Jujutsu's repositories there are not looked for, and a repository made or
// removed while the editor runs is not noticed. Ask again after a while if that matters.
fn find_there(path: &Path, name: &Name) -> Option<(String, &'static str)> {
    static FOUND: Mutex<Vec<(PathBuf, Option<String>)>> = Mutex::new(Vec::new());
    let found = || FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    let known = found().iter().find(|(at, _)| at == path).cloned();
    let root = match known {
        Some((_, root)) => root,
        None => {
            // The directory above, if the name is of a file.
            let script = format!(
                r#"p={}
[ -d "$p" ] || p=$(dirname "$p")
cd "$p" && git rev-parse --show-toplevel"#,
                name.shell_path()
            );
            let out = crate::remote_directories::reach(name, &script).ok()?;
            let said = String::from_utf8(out.stdout).ok()?;
            let said = said.trim_end_matches(['\n', '\r']);
            let root = (out.code == 0 && said.starts_with('/'))
                .then(|| name.at(said).display().to_string());
            found().push((path.to_owned(), root.clone()));
            root
        }
    };
    Some((root?, "git"))
}

pub(crate) fn absolute(path: &str) -> Result<&Path, String> {
    let path = Path::new(path);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{} is not a full path", path.display()))
    }
}

/// Why a Git function is not run in a Jujutsu repository, colocated with Git or not: its
/// index, branches, stash and commits are Jujutsu's to change, and Git must not change
/// them behind its back.
pub(crate) const NOT_IN_JJ: &str = "This is a Jujutsu repository: Git's index, branches, stash and commits do not apply here, and Git is not run in it. ? in the status buffer lists what Jujutsu can do";

/// The repository path of a function of Git's: a full path, in a repository that is not
/// Jujutsu's.
pub(crate) fn full(path: &str) -> Result<&Path, String> {
    let path = absolute(path)?;
    match repository::jj_root(path) {
        Some(_) => Err(NOT_IN_JJ.to_owned()),
        None => Ok(path),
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

/// The diff of one file, which must be UTF-8: a patch is built from its text, and text
/// that was altered in reading would stage something else.
fn git_diff(root: &Path, path: &str, staged: bool) -> Result<Vec<FileDiff>, String> {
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
    let text =
        String::from_utf8(said).map_err(|_| format!("{path} is not UTF-8 text: stage it whole"))?;
    Ok(parse_diff(&text))
}

fn git_hunks(root: &Path, path: &str, staged: bool) -> Result<Vec<Hunk>, String> {
    Ok(git_diff(root, path, staged)?
        .into_iter()
        .flat_map(|file| file.hunks)
        .collect())
}

/// The hunks of a staged rename or copy: Git's diff of the old name and the new one with
/// renames found, so that a file moved without a change has none and one moved and edited
/// shows its edits, not the whole file as new.
fn renamed_hunks(root: &Path, from: &str, path: &str) -> Result<Vec<Hunk>, String> {
    let said = repository::query(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--cached",
            "-M",
            "-C",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-prefix",
            "--",
            inside(from)?,
            inside(path)?,
        ],
    )?;
    let text =
        String::from_utf8(said).map_err(|_| format!("{path} is not UTF-8 text: stage it whole"))?;
    Ok(parse_diff(&text)
        .into_iter()
        .flat_map(|file| file.hunks)
        .collect())
}

/// The most of a file that is read to be shown, as the status buffer shows files Git
/// has no diff for.
const PLAIN_FILE_BYTES: u64 = 512 * 1024;

/// The text of a plain file inside the repository: `None` for a link, a directory or a
/// file with a NUL, which are no text.
fn shown_text(root: &Path, path: &str) -> Result<Option<String>, String> {
    let file = root.join(inside(path)?);
    let kind =
        std::fs::symlink_metadata(&file).map_err(|error| format!("cannot read {path}: {error}"))?;
    if !kind.is_file() {
        return Ok(None);
    }
    if kind.len() > PLAIN_FILE_BYTES {
        return Err(format!("{path} is too large to show here: open it"));
    }
    let bytes = std::fs::read(&file).map_err(|error| format!("cannot read {path}: {error}"))?;
    if bytes.contains(&0) {
        return Ok(None);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| format!("{path} is not UTF-8 text"))
}

/// The one hunk of a file Git does not know, as `git diff` shows it once it is known
/// with `git add -N`: every line added. Binary files, links and empty ones have none.
fn untracked_hunks(root: &Path, path: &str) -> Result<Vec<Hunk>, String> {
    if !is_untracked(root, path)? {
        return Err(format!("{path} is not an untracked file"));
    }
    let Some(text) = shown_text(root, path)?.filter(|text| !text.is_empty()) else {
        return Ok(Vec::new());
    };
    let ends = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(&text);
    let mut lines: Vec<DiffLine> = body
        .split('\n')
        .map(|line| DiffLine {
            kind: '+',
            text: line.to_owned(),
        })
        .collect();
    let count = lines.len();
    if !ends {
        lines.push(DiffLine {
            kind: '\\',
            text: " No newline at end of file".to_owned(),
        });
    }
    let header = if count == 1 {
        "@@ -0,0 +1 @@".to_owned()
    } else {
        format!("@@ -0,0 +1,{count} @@")
    };
    Ok(vec![Hunk {
        header,
        old: (0, 0),
        new: (1, count),
        lines,
    }])
}

/// A hunk for each conflict in an unmerged file's working copy: the marker lines as
/// context, our side as removed lines and theirs as added ones (a diff3 base as context),
/// at the place of the markers, so that the conflicts show as changes between the sides.
fn unmerged_hunks(root: &Path, path: &str) -> Result<Vec<Hunk>, String> {
    let Some(text) = shown_text(root, path)? else {
        return Ok(Vec::new());
    };
    let (mut hunks, mut lines, mut state, mut start) = (Vec::new(), Vec::new(), 0, 0);
    for (at, line) in text.split('\n').enumerate() {
        let kind = match state {
            0 if line.starts_with("<<<<<<<") => {
                (state, start, lines) = (1, at + 1, Vec::new());
                ' '
            }
            1 | 2 if line.starts_with("|||||||") => {
                state = 2;
                ' '
            }
            1 | 2 if line.starts_with("=======") => {
                state = 3;
                ' '
            }
            3 if line.starts_with(">>>>>>>") => {
                state = 4;
                ' '
            }
            1 => '-',
            2 => ' ',
            3 => '+',
            _ => continue,
        };
        lines.push(DiffLine {
            kind,
            text: line.to_owned(),
        });
        if state == 4 {
            let old = lines.iter().filter(|line| line.kind != '+').count();
            let new = lines.iter().filter(|line| line.kind != '-').count();
            hunks.push(Hunk {
                header: format!(
                    "@@ -{start},{old} +{start},{new} @@ conflict {}",
                    hunks.len() + 1
                ),
                old: (start, old),
                new: (start, new),
                lines: std::mem::take(&mut lines),
            });
            state = 0;
        }
    }
    Ok(hunks)
}

/// The versions of a file, newest first: for each commit that changed it, rows of the full hash,
/// the short one, the author, the date, the subject and the file's name in that commit
/// (`--follow` goes back across renames).
fn file_versions(root: &Path, path: &str) -> Result<Vec<Vec<String>>, String> {
    let said = repository::query(
        root,
        &[
            "log",
            "--follow",
            "-M",
            "-100",
            "--no-color",
            "--name-status",
            "--format=%x01%H%x00%h%x00%an%x00%as%x00%s",
            "--",
            inside(path)?,
        ],
    )?;
    let mut rows = Vec::new();
    for entry in String::from_utf8_lossy(&said).split('\x01') {
        let mut lines = entry.lines();
        let fields: Vec<&str> = lines.next().unwrap_or_default().split('\0').collect();
        if fields.len() < 5 {
            continue;
        }
        let name = lines
            .filter_map(|line| line.split('\t').next_back())
            .find(|name| !name.is_empty())
            .unwrap_or(path);
        let mut row: Vec<String> = fields.iter().map(|field| (*field).to_owned()).collect();
        row.push(name.to_owned());
        rows.push(row);
    }
    Ok(rows)
}

/// A file's lines in a commit, drawn as `patch_lines` draws a review's: what the commit changed in
/// it, against its first parent (or nothing, for a first commit), or the whole file, each line
/// as text, faces, number in the old text and number in the new.
fn file_version_lines(
    root: &Path,
    rev: &str,
    path: &str,
    whole: bool,
) -> Result<Vec<Vec<String>>, String> {
    let rev = resolve(root, rev)?;
    let patch = if whole {
        let bytes = side_text(root, &Side::Rev(rev), inside(path)?)?;
        let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8 text"))?;
        let count = text.lines().count();
        let mut patch = format!("@@ -1,{count} +1,{count} @@\n");
        for line in text.lines() {
            patch.push(' ');
            patch.push_str(line);
            patch.push('\n');
        }
        patch
    } else {
        let before = resolve(root, &format!("{rev}^1")).or_else(|_| empty_tree(root))?;
        let said = repository::query(
            root,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-prefix",
                &before,
                &rev,
                "--",
                inside(path)?,
            ],
        )?;
        let text = String::from_utf8(said).map_err(|_| format!("{path} is not UTF-8 text"))?;
        text.find("@@")
            .map_or(String::new(), |at| text[at..].to_owned())
    };
    let lines = patch_lines(path, &patch);
    let skip = usize::from(whole);
    Ok(lines.into_iter().skip(skip).map(Vec::from).collect())
}

/// Puts a file back to the text it has in a commit, in the working tree only.
fn file_restore(root: &Path, rev: &str, path: &str) -> Result<String, String> {
    let rev = resolve(root, rev)?;
    let bytes = side_text(root, &Side::Rev(rev.clone()), inside(path)?)?;
    std::fs::write(root.join(path), bytes)
        .map_err(|error| format!("cannot write {path}: {error}"))?;
    Ok(rev)
}

/// A hunk as Scheme holds it: its `@@` line, its four numbers, then its lines.
pub(crate) fn hunk_row(hunk: &Hunk) -> Vec<String> {
    let mut row = vec![hunk.header.clone()];
    for number in [hunk.old.0, hunk.old.1, hunk.new.0, hunk.new.1] {
        row.push(number.to_string());
    }
    row.extend(
        hunk.lines
            .iter()
            .map(|line| format!("{}{}", line.kind, line.text)),
    );
    row
}

/// `+N -M` counts for every changed file, from one `git diff --numstat -z` for the index
/// and one for the working tree: rows of side ("staged"/"unstaged"), path, added and
/// removed ("-" for a file Git calls binary).
fn git_numstat(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    for (side, staged) in [("unstaged", false), ("staged", true)] {
        // The index's renames are found, so that a moved file counts its own changes.
        let mut arguments = vec!["diff", "--numstat", "-z", "--no-ext-diff"];
        arguments.push(if staged { "--cached" } else { "--no-renames" });
        if staged {
            arguments.push("-M");
        }
        let said = repository::query(root, &arguments)?;
        let mut records = said
            .split(|&byte| byte == 0)
            .filter(|record| !record.is_empty());
        while let Some(record) = records.next() {
            let text = String::from_utf8_lossy(record);
            let mut parts = text.splitn(3, '\t');
            if let (Some(added), Some(removed), Some(path)) =
                (parts.next(), parts.next(), parts.next())
            {
                // A rename has no path here: the old and the new name are the next two records.
                let path = if path.is_empty() {
                    records.next();
                    records.next().map_or(String::new(), |new| {
                        String::from_utf8_lossy(new).into_owned()
                    })
                } else {
                    path.to_owned()
                };
                rows.push(vec![
                    side.to_owned(),
                    path,
                    added.to_owned(),
                    removed.to_owned(),
                ]);
            }
        }
    }
    Ok(rows)
}

/// A face name as a `&'static str`: the names are those of a theme's faces, a small set,
/// so each is kept once.
fn interned(name: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{LazyLock, Mutex};
    static NAMES: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let mut names = NAMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&kept) = names.get(name) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(kept);
    kept
}

/// The lines of a hunk drawn for the status buffer: for each, its text and then its faces
/// as `start end face` triples (bytes from the line's start) joined by spaces.
pub(crate) fn hunk_draw(path: &str, lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (text, faces) in diff::hunk_lines(lines, grammar_of(path)) {
        out.push(text);
        let spec: Vec<String> = faces
            .iter()
            .map(|(r, face)| format!("{} {} {face}", r.start, r.end))
            .collect();
        out.push(spec.join(" "));
    }
    out
}

/// The lines of a forge's patch for a file (a pull request's `patch`, which starts at its
/// first `@@`), drawn as the status buffer draws hunks: for each line its text, its faces
/// as `hunk_draw` writes them, and its number in the old and in the new text ("" for
/// none). A hunk's `@@` line has no numbers and no faces.
pub(crate) fn patch_lines(path: &str, patch: &str) -> Vec<[String; 4]> {
    let mut out = Vec::new();
    let text = format!("diff --git a/x b/x\n{patch}");
    for hunk in parse_diff(&text).into_iter().flat_map(|file| file.hunks) {
        out.push([
            hunk.header.clone(),
            String::new(),
            String::new(),
            String::new(),
        ]);
        let lines: Vec<String> = hunk
            .lines
            .iter()
            .map(|l| format!("{}{}", l.kind, l.text))
            .collect();
        let (mut old, mut new) = (hunk.old.0, hunk.new.0);
        for (line, (drawn, faces)) in hunk
            .lines
            .iter()
            .zip(diff::hunk_lines(&lines, grammar_of(path)))
        {
            let take = |n: &mut usize| {
                *n += 1;
                (*n - 1).to_string()
            };
            let (o, n) = match line.kind {
                '-' => (take(&mut old), String::new()),
                '+' => (String::new(), take(&mut new)),
                '\\' => (String::new(), String::new()),
                _ => (take(&mut old), take(&mut new)),
            };
            // The line's number leads it, as the design's review has it; a face over the whole
            // line stays over the whole line.
            let shown = if n.is_empty() { &o } else { &n };
            let lead = format!("{shown:>4}");
            let whole = drawn.len();
            let spec: Vec<String> = faces
                .iter()
                .map(|(r, face)| {
                    let start = if r.start == 0 && r.end >= whole {
                        0
                    } else {
                        r.start + lead.len()
                    };
                    format!("{start} {} {face}", r.end + lead.len())
                })
                .collect();
            out.push([format!("{lead}{drawn}"), spec.join(" "), o, n]);
        }
    }
    out
}

/// Faces in the form of `hunk_draw`, over the lines of a text: `specs` is a line number and
/// a spec in turn.
pub(crate) fn faces_of_specs(
    text: &str,
    specs: &[String],
) -> Result<vyne_core::markdown::Faces, String> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
    let mut faces = Vec::new();
    for pair in specs.chunks(2) {
        let [line, spec] = pair else {
            return Err("specs are a line and its faces, in turn".to_owned());
        };
        let line: usize = line
            .parse()
            .map_err(|_| "a line number is a number".to_owned())?;
        let start = *starts.get(line).ok_or("no such line")?;
        let words: Vec<&str> = spec.split(' ').filter(|word| !word.is_empty()).collect();
        for triple in words.chunks(3) {
            let [from, to, face] = triple else {
                return Err("faces come as start, end and name".to_owned());
            };
            let (from, to): (usize, usize) = (
                from.parse().map_err(|_| "bad start")?,
                to.parse().map_err(|_| "bad end")?,
            );
            if start + to > text.len() {
                return Err("a face reaches past the text".to_owned());
            }
            faces.push((start + from..start + to, interned(face)));
        }
    }
    Ok(faces)
}

/// A name as a patch writes it, led by `a/` or `b/`: Git quotes those with a quote, a
/// backslash or a control character.
fn patch_name(side: &str, name: &str) -> String {
    if !name
        .chars()
        .any(|c| c == '"' || c == '\\' || c.is_control())
    {
        return format!("{side}/{name}");
    }
    let mut quoted = format!("\"{side}/");
    for c in name.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\t' => quoted.push_str("\\t"),
            '\n' => quoted.push_str("\\n"),
            c if c.is_control() => quoted.push_str(&format!("\\{:03o}", c as u32)),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// The patch for one hunk of a file that is in both sides of its diff: Git's headers
/// and the hunk with every line as it was, including a CR before the break and a note
/// that a line ends the file without one.
fn build_patch(path: &str, hunk: &Hunk) -> String {
    let (old, new) = (patch_name("a", path), patch_name("b", path));
    let mut patch = format!("diff --git {old} {new}\n--- {old}\n+++ {new}\n");
    patch.push_str(&hunk.header);
    patch.push('\n');
    for line in &hunk.lines {
        patch.push(line.kind);
        patch.push_str(&line.text);
        patch.push('\n');
    }
    patch
}

/// The hunk cut down to the changed lines at these offsets in its `lines`, the rest left
/// as Git's `add -p` leaves them. Applied forward (to the old side), an unchosen `+` is
/// dropped and an unchosen `-` is kept as context; applied with `--reverse` (to the new
/// side) it is the other way about, so that undoing the patch undoes just the chosen
/// lines. A note follows its line: dropped with it, kept with it as context.
fn line_hunk(hunk: &Hunk, chosen: &[usize], reverse: bool) -> Result<Hunk, String> {
    // A removed line that ends the old file without a break cannot stay as context with a
    // line chosen after it: the file would end there and go on. The change that gives
    // the line its break (the removal and the added line that replaces it) is staged
    // along with the lines after it, as it must be for them to make sense.
    let mut extended = chosen.to_vec();
    if !reverse {
        for (at, line) in hunk.lines.iter().enumerate() {
            let ends = hunk.lines.get(at + 1).is_some_and(|next| next.kind == '\\');
            let after = chosen.iter().any(|&one| {
                one > at + 1
                    && hunk
                        .lines
                        .get(one)
                        .is_some_and(|line| matches!(line.kind, '+' | '-'))
            });
            if line.kind == '-' && ends && after {
                extended.push(at);
                if hunk.lines.get(at + 2).is_some_and(|next| next.kind == '+') {
                    extended.push(at + 2);
                }
            }
        }
    }
    let chosen = extended.as_slice();
    let picked =
        |at: usize, line: &DiffLine| matches!(line.kind, '+' | '-') && chosen.contains(&at);
    if !hunk
        .lines
        .iter()
        .enumerate()
        .any(|(at, line)| picked(at, line))
    {
        return Err("No changed lines in the region".to_owned());
    }
    let (mut lines, mut dropped, mut old, mut new) = (Vec::new(), false, 0, 0);
    // The line before was made context, and with its note it ends the file.
    let (mut turned, mut ends) = (false, false);
    for (at, line) in hunk.lines.iter().enumerate() {
        let kind = match line.kind {
            '\\' if dropped => continue,
            '\\' => {
                ends |= turned;
                '\\'
            }
            '+' | '-' if picked(at, line) => line.kind,
            '+' if reverse => ' ',
            '-' if !reverse => ' ',
            '+' | '-' => {
                dropped = true;
                continue;
            }
            kind => kind,
        };
        if kind != '\\' {
            if ends {
                return Err(
                    "The last line has no break: choose the lines after it with it".to_owned(),
                );
            }
            turned = line.kind != kind;
        }
        dropped = false;
        old += usize::from(kind != '+' && kind != '\\');
        new += usize::from(kind != '-' && kind != '\\');
        lines.push(DiffLine {
            kind,
            text: line.text.clone(),
        });
    }
    // A side with no lines left starts at the line before, as Git writes it.
    let start = |(from, count): (usize, usize), now: usize| {
        if now == 0 && count > 0 {
            from.saturating_sub(1)
        } else {
            from
        }
    };
    let (old_at, new_at) = (start(hunk.old, old), start(hunk.new, new));
    let rest = hunk
        .header
        .get(2..)
        .and_then(|text| text.find("@@"))
        .map_or("", |at| &hunk.header[at + 4..]);
    Ok(Hunk {
        header: format!("@@ -{old_at},{old} +{new_at},{new} @@{rest}"),
        old: (old_at, old),
        new: (new_at, new),
        lines,
    })
}

/// A path inside the repository, as Git names it.
pub(crate) fn inside(path: &str) -> Result<&str, String> {
    let bad = path.is_empty()
        || path.starts_with('/')
        || path.split('/').any(|part| part == ".." || part == ".git");
    if bad {
        Err(format!("{path} is not a path in the repository"))
    } else {
        Ok(path)
    }
}

/// As [`apply_patch`], once, on another machine, where the patch is Git's input.
fn apply_there(root: &Path, patch: &str, flags: &[&str], check: bool) -> Result<(), String> {
    let mut git = repository::git(root);
    git.args(["apply", "--whitespace=nowarn"]).args(flags);
    if check {
        git.arg("--check");
    }
    git.arg("-");
    let git = repository::guard(git)?;
    let (machine, script) = repository::there(&git).ok_or("not on another machine")?;
    // Off a task, no login is waited for.
    if !crate::tasks::on_task() && !remote::connected(&machine) {
        return Err(format!("there is no connection to {} yet", machine.host));
    }
    let cancelled = || !crate::tasks::wanted();
    let patch = patch.as_bytes().to_vec();
    let out = remote::run(&machine, &script, patch, &cancelled, remote::PATIENCE)?;
    match out.code {
        0 => Ok(()),
        _ => Err(format!("Git failed: {}", out.problem())),
    }
}

/// Runs `git apply` of a patch twice: with `--check`, and then for real only if that
/// passed. The patch is a file of its own, as the runner gives Git no input.
fn apply_patch(root: &Path, patch: &str, flags: &[&str]) -> Result<(), String> {
    if Name::of(root).is_some() {
        return apply_there(root, patch, flags, true)
            .and_then(|()| apply_there(root, patch, flags, false));
    }
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let file = std::env::temp_dir().join(format!(
        "vyne-patch-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    {
        use std::io::Write;
        let mut made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .map_err(|error| format!("cannot write the patch: {error}"))?;
        made.write_all(patch.as_bytes())
            .map_err(|error| format!("cannot write the patch: {error}"))?;
    }
    let named = file.to_string_lossy().into_owned();
    let run = |check: bool| {
        let mut arguments = vec!["apply", "--whitespace=nowarn"];
        arguments.extend(flags);
        if check {
            arguments.push("--check");
        }
        arguments.push(&named);
        repository::query(root, &arguments)
    };
    let done = run(true).and_then(|_| run(false));
    let _ = std::fs::remove_file(&file);
    done.map(|_| ())
}

/// Stages, unstages or discards the hunk at `index` of a file's diff, `expected` being
/// the hunk as it was read: it is refused if the diff now holds another there.
fn apply_hunk(
    root: &Path,
    path: &str,
    staged: bool,
    index: usize,
    action: &str,
    expected: &[String],
    lines: Option<&[usize]>,
) -> Result<(), String> {
    inside(path)?;
    let (from_index, flags): (bool, &[&str]) = match (action, staged) {
        ("stage", false) => (false, &["--cached"]),
        ("unstage", true) => (true, &["--cached", "--reverse"]),
        ("discard", false) => (false, &["--reverse"]),
        ("discard", true) => (true, &["--index", "--reverse"]),
        ("stage", true) => return Err("That hunk is staged already".to_owned()),
        ("unstage", false) => return Err("That hunk is not staged".to_owned()),
        _ => return Err(format!("{action} is not stage, unstage or discard")),
    };
    // A hunk read from the working tree is not what the filter would store: the whole
    // file goes through it.
    if !from_index && repository::filtered(root, path)? {
        return Err(format!(
            "{path} goes through a filter, so a part of it would be stored wrong: act on the whole file"
        ));
    }
    // An untracked file is made known first, with no content (`git add -N`): its lines
    // are then staged as the lines of any file are.
    if action == "stage" && !staged && is_untracked(root, path)? {
        on_paths(root, &["add", "-N"], &[path.to_owned()])?;
    }
    let files = git_diff(root, path, from_index)?;
    let [file] = files.as_slice() else {
        return Err(format!(
            "{path} has no changes of that kind now: read again"
        ));
    };
    if file.binary {
        return Err(format!("{path} is binary: act on the whole file"));
    }
    // A deletion that is staged or discarded needs the file's lines in the index or the
    // working tree, which it has not: the whole file is the only way. Its lines can be
    // staged, one hunk or some lines at a time.
    if file.new.is_none() && action != "stage" {
        return Err(format!("{path} is deleted: act on the whole file"));
    }
    let Some(hunk) = file
        .hunks
        .get(index)
        .filter(|hunk| hunk_row(hunk) == expected)
    else {
        return Err(format!(
            "{path} changed since its diff was read: read again"
        ));
    };
    let done = match lines {
        None => apply_patch(root, &build_patch(path, hunk), flags),
        Some(chosen) => {
            let cut = line_hunk(hunk, chosen, flags.contains(&"--reverse"))?;
            apply_patch(root, &build_patch(path, &cut), flags)
        }
    };
    done?;
    // All of a new file unstaged, or all of a deletion staged, leaves an empty file in
    // the index, which is no longer wanted there: it goes, and the file is untracked or
    // deleted as Git shows it.
    let finished =
        (action == "unstage" && file.old.is_none()) || (action == "stage" && file.new.is_none());
    if finished && index_size(root, path) == Some(0) {
        on_paths(root, &["rm", "--cached", "-q", "-f"], &[path.to_owned()])?;
    }
    Ok(())
}

/// The size of a file's blob in the index.
fn index_size(root: &Path, path: &str) -> Option<u64> {
    let said = repository::query(root, &["cat-file", "-s", &format!(":{path}")]).ok()?;
    String::from_utf8_lossy(&said).trim().parse().ok()
}

/// Whether Git lists the path as an untracked file.
fn is_untracked(root: &Path, path: &str) -> Result<bool, String> {
    let listed = repository::query(
        root,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            inside(path)?,
        ],
    )?;
    Ok(listed.split(|&byte| byte == 0).next() == Some(path.as_bytes()))
}

fn paths_inside(paths: &[String]) -> Result<Vec<&str>, String> {
    paths.iter().map(|path| inside(path)).collect()
}

/// Runs Git with its arguments and then the paths, in batches.
fn on_paths(root: &Path, front: &[&str], paths: &[String]) -> Result<(), String> {
    for batch in paths_inside(paths)?.chunks(200) {
        let mut arguments = front.to_vec();
        arguments.push("--");
        arguments.extend(batch);
        repository::query(root, &arguments)?;
    }
    Ok(())
}

fn stage_files(root: &Path, paths: &[String]) -> Result<(), String> {
    on_paths(root, &["add"], paths)
}

fn unstage_files(root: &Path, paths: &[String]) -> Result<(), String> {
    if repository::query(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).is_ok() {
        on_paths(root, &["restore", "--staged"], paths)
    } else {
        on_paths(root, &["rm", "--cached", "-q"], paths)
    }
}

/// Puts back what the last commit, or the index, has of tracked files. A file that is
/// staged and new has no last commit to go back to: it leaves the index and is moved
/// to the trash when there is one, else removed.
fn discard_files(
    root: &Path,
    paths: &[String],
    staged: bool,
    trash: Option<&Path>,
) -> Result<(), String> {
    if !staged {
        return on_paths(root, &["restore", "--worktree"], paths);
    }
    let (mut known, mut new) = (Vec::new(), Vec::new());
    for path in paths_inside(paths)? {
        let in_head = repository::query(root, &["cat-file", "-e", &format!("HEAD:{path}")]).is_ok();
        if in_head { &mut known } else { &mut new }.push(path.to_owned());
    }
    if !known.is_empty() {
        on_paths(root, &["restore", "--staged", "--worktree"], &known)?;
    }
    if !new.is_empty() {
        on_paths(root, &["rm", "--cached", "-q", "-f"], &new)?;
        for path in &new {
            let file = root.join(path);
            if file.symlink_metadata().is_ok() {
                match trash {
                    Some(trash) => trash_into(trash, &file)?,
                    None => std::fs::remove_file(&file)
                        .map_err(|error| format!("cannot remove {path}: {error}"))?,
                }
            }
        }
    }
    Ok(())
}

/// Where the system keeps what is thrown away, when this machine has one and a file
/// of `root` can be moved there: the user's own `~/.Trash` on macOS and the freedesktop
/// trash elsewhere on Unix, both on the same disk as the repository (a rename moves the
/// file; none is copied). `setting` is "" for the system's, "none" for no trash, or a
/// directory to use as one (which the tests do).
fn trash_dir(root: &Path, setting: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    let dir = match setting {
        "none" => return None,
        "" => {
            let home = PathBuf::from(std::env::var_os("HOME")?);
            if cfg!(target_os = "macos") {
                home.join(".Trash")
            } else {
                let data = std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .unwrap_or_else(|| home.join(".local/share"));
                data.join("Trash")
            }
        }
        other => PathBuf::from(other),
    };
    if !dir.is_absolute() {
        return None;
    }
    // The freedesktop trash is made if it is not there; the macOS one never is, and a
    // program without leave to read it (a privacy setting) is told so here.
    if !cfg!(target_os = "macos") || !setting.is_empty() {
        std::fs::create_dir_all(dir.join("files")).ok()?;
        std::fs::create_dir_all(dir.join("info")).ok()?;
    }
    let (here, there) = (std::fs::metadata(root).ok()?, std::fs::metadata(&dir).ok()?);
    (here.dev() == there.dev() && std::fs::read_dir(&dir).is_ok()).then_some(dir)
}

/// Moves a file into a trash directory under a name nothing there has. In the
/// freedesktop layout (`files/` and `info/`, which a directory given by a setting has)
/// it leaves the `.trashinfo` file that says where it came from; the macOS trash is the
/// directory itself.
fn trash_into(trash: &Path, file: &Path) -> Result<(), String> {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("that file has no name")?;
    let layout = trash.join("files").is_dir();
    let into = if layout {
        trash.join("files")
    } else {
        trash.to_owned()
    };
    let mut target = into.join(name);
    let mut n = 1;
    while target.symlink_metadata().is_ok() {
        n += 1;
        target = into.join(format!("{name} {n}"));
    }
    if layout {
        let kept = target.file_name().and_then(|n| n.to_str()).unwrap_or(name);
        std::fs::write(
            trash.join("info").join(format!("{kept}.trashinfo")),
            format!("[Trash Info]\nPath={}\n", file.display()),
        )
        .map_err(|error| format!("cannot write the trash's note: {error}"))?;
    }
    // A rename that fails leaves the file where it is.
    std::fs::rename(file, &target)
        .map_err(|error| format!("cannot move {} to the trash: {error}", file.display()))
}

/// As `delete_untracked`, with each file moved to the trash instead of removed.
fn trash_untracked(root: &Path, paths: &[String], setting: &str) -> Result<(), String> {
    let trash = trash_dir(root, setting).ok_or("there is no trash to move the file to")?;
    for path in paths_inside(paths)? {
        if !is_untracked(root, path)? {
            return Err(format!("{path} is not an untracked file"));
        }
        trash_into(&trash, &root.join(path))?;
    }
    Ok(())
}

/// Removes files Git does not know. Each must be one it lists as untracked, so that
/// nothing tracked or ignored goes.
fn delete_untracked(root: &Path, paths: &[String]) -> Result<(), String> {
    for path in paths_inside(paths)? {
        let listed = repository::query(
            root,
            &[
                "ls-files",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                path,
            ],
        )?;
        if listed.split(|&byte| byte == 0).next() != Some(path.as_bytes()) {
            return Err(format!("{path} is not an untracked file"));
        }
        std::fs::remove_file(root.join(path))
            .map_err(|error| format!("cannot remove {path}: {error}"))?;
    }
    Ok(())
}

/// The recent commits as rows of abbreviated hash, subject and whole message, from
/// `log -z --format=%h%x1f%s%x1f%B`. A repository with no commits has none.
fn parse_recent(bytes: &[u8]) -> Vec<Vec<String>> {
    bytes
        .split(|&byte| byte == 0)
        .filter_map(|commit| {
            let text = String::from_utf8_lossy(commit);
            let mut parts = text.trim_start_matches('\n').splitn(3, '\x1f');
            let (hash, subject, body) = (parts.next()?, parts.next()?, parts.next()?);
            Some(vec![
                hash.to_owned(),
                subject.to_owned(),
                body.trim_end().to_owned(),
            ])
        })
        .collect()
}

fn git_recent(root: &Path, count: usize) -> Vec<Vec<String>> {
    let said = repository::query(
        root,
        &["log", &format!("-{count}"), "-z", "--format=%h%x1f%s%x1f%B"],
    );
    said.map(|bytes| parse_recent(&bytes)).unwrap_or_default()
}

/// The hooks Git would run: executable files, not `.sample`, in `core.hooksPath` or the
/// repository's `hooks`. The hardened Git is told `core.hooksPath=/dev/null` on its
/// command line, so the configured one is the last one set in any other scope (system,
/// global, local, worktree), with `~` expanded by `--path`.
fn git_hooks(root: &Path) -> Result<Vec<String>, String> {
    use std::os::unix::fs::PermissionsExt;
    let text = |said: Vec<u8>| String::from_utf8_lossy(&said).trim().to_owned();
    let all = [
        "config",
        "--show-scope",
        "--path",
        "--get-all",
        "core.hooksPath",
    ];
    // Git exits 1 when nothing is set.
    let configured = repository::query(root, &all).ok().and_then(|said| {
        text(said)
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(scope, path)| *scope != "command" && !path.is_empty())
            .map(|(_, path)| path.to_owned())
            .next_back()
    });
    let directory = match configured {
        Some(path) => path,
        None => {
            let common = repository::query(root, &["rev-parse", "--git-common-dir"])?;
            format!("{}/hooks", text(common))
        }
    };
    let mut found: Vec<String> = match Name::of(root) {
        Some(machine) => hooks_there(&machine, &directory)?,
        None => std::fs::read_dir(root.join(directory))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                let executable = entry
                    .metadata()
                    .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0);
                executable && !entry.file_name().to_string_lossy().ends_with(".sample")
            })
            .filter_map(|entry| entry.path().to_str().map(str::to_owned))
            .collect(),
    };
    found.sort();
    // And those the settings give, which are no files and `core.hooksPath` does not reach.
    let listing = repository::settings(root, &crate::tasks::wanted)?;
    found.extend(
        board_core::git::set_hooks(&listing)
            .into_iter()
            .filter(|name| {
                setting_lines(&listing, &format!("hook.{name}.command"))
                    .next()
                    .is_some()
            })
            .map(|name| format!("hook.{name}")),
    );
    Ok(found)
}

/// The hook files of a repository on another machine, as their names here.
fn hooks_there(root: &Name, directory: &str) -> Result<Vec<String>, String> {
    let script = format!(
        "cd {} && for f in {}/*; do if [ -f \"$f\" ] && [ -x \"$f\" ]; then printf '%s\\n' \"$f\"; fi; done",
        root.shell_path(),
        remote::quote(directory),
    );
    let out = run_there(root, &script)?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|file| !file.ends_with(".sample"))
        .map(|file| match file.starts_with('/') {
            true => root.at(file),
            false => root.at(&format!("{}/{file}", root.path.trim_end_matches('/'))),
        })
        .filter_map(|file| file.to_str().map(str::to_owned))
        .collect())
}

/// Runs a script on the machine of `root` and says why if it fails. Off a task no login
/// is waited for.
fn run_there(root: &Name, script: &str) -> Result<remote::Output, String> {
    if !crate::tasks::on_task() && !remote::connected(root) {
        return Err(format!("there is no connection to {} yet", root.host));
    }
    let cancelled = || !crate::tasks::wanted();
    let out = remote::run(root, script, Vec::new(), &cancelled, repository::PATIENCE)?;
    match out.code {
        0 => Ok(out),
        _ => Err(out.problem()),
    }
}

/// Whether a push of the repository would run a hook: the file `pre-push`, or one the
/// settings give for that event.
pub(crate) fn pushes_run_a_hook(root: &Path) -> Result<bool, String> {
    let hooks = git_hooks(root)?;
    let listing = repository::settings(root, &crate::tasks::wanted)?;
    Ok(hooks.iter().any(|hook| match hook.starts_with("hook.") {
        true => setting_lines(&listing, &format!("{hook}.event"))
            .any(|line| line.ends_with("= pre-push")),
        false => hook.ends_with("/pre-push"),
    }))
}

/// The lines, as `name = value`, of the settings listed whose name starts so.
fn setting_lines<'a>(listing: &'a [u8], start: &'a str) -> impl Iterator<Item = String> + 'a {
    // A scope and then a name with its value, turn about.
    listing
        .split(|&byte| byte == 0)
        .skip(1)
        .step_by(2)
        .map(String::from_utf8_lossy)
        .filter(move |setting| setting.starts_with(start))
        .map(|setting| setting.replacen('\n', " = ", 1))
}

/// Writes a message into the repository's own directory, where Git keeps its own, and
/// returns the path. Only the names a commit and a review's comments use are written.
fn write_message(root: &Path, name: &str, text: &str) -> Result<String, String> {
    if ![
        "COMMIT_EDITMSG",
        "VYNE_COMMIT_MSG",
        "REVIEW_EDITMSG",
        "FORGE_EDITMSG",
    ]
    .contains(&name)
    {
        return Err(format!("{name} is not a file of a commit"));
    }
    let directory = repository::query(root, &["rev-parse", "--absolute-git-dir"])?;
    let path = Path::new(String::from_utf8_lossy(&directory).trim()).join(name);
    std::fs::write(&path, text).map_err(|error| format!("cannot write {name}: {error}"))?;
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "the path is not text".to_owned())
}

fn staged_diff(root: &Path) -> Result<String, String> {
    let said = repository::query(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
        ],
    )?;
    Ok(String::from_utf8_lossy(&said).into_owned())
}

// G5: diff views. A diff is made of the two texts of each changed file, so that
// `diff::between` colours it as every other diff of Vyne is coloured.

/// The most files whose changes are read and shown, and the most text of them.
const SHOWN_FILES: usize = 50;
const SHOWN_BYTES: usize = 2 << 20;

/// Where one side of a diff reads a file from.
enum Side {
    Rev(String),
    Index,
    Worktree,
}

/// A revision is not an option: Git would take a name with a leading dash for one.
pub(crate) fn revision(rev: &str) -> Result<&str, String> {
    if rev.is_empty() || rev.starts_with('-') || rev.contains(['\0', '\n']) {
        return Err(format!("{rev:?} is not a revision"));
    }
    Ok(rev)
}

pub(crate) fn text_of(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// The commit a name stands for, as its full hash.
pub(crate) fn resolve(root: &Path, rev: &str) -> Result<String, String> {
    let named = format!("{}^{{commit}}", revision(rev)?);
    repository::query(root, &["rev-parse", "--verify", "--quiet", &named])
        .map(text_of)
        .map_err(|_| format!("{rev} is not a commit"))
}

/// What the branch is compared with for what is its own, and where it left that: the
/// upstream, else `origin/HEAD`, else `main` or `master` (or their `origin/` ones). The
/// name and the merge base's hash. It is an error to be on that branch itself, with nothing
/// to be compared with.
fn integration_base(root: &Path) -> Result<Vec<String>, String> {
    let asked = |arguments: &[&str]| repository::query(root, arguments).map(text_of).ok();
    let named = asked(&[
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{upstream}",
    ])
    .filter(|name| !name.is_empty())
    .or_else(|| asked(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]))
    .or_else(|| {
        ["main", "master", "origin/main", "origin/master"]
            .into_iter()
            .find(|name| resolve(root, name).is_ok())
            .map(str::to_owned)
    })
    .ok_or("This branch has no upstream, and there is no main or master to compare with")?;
    let (target, head) = (resolve(root, &named)?, resolve(root, "HEAD")?);
    if asked(&["rev-parse", "--abbrev-ref", "HEAD"])
        .is_some_and(|branch| named.ends_with(&format!("/{branch}")) || named == branch)
        && target == head
    {
        return Err(format!(
            "This is {named} itself: there is nothing else to compare it with"
        ));
    }
    let base = text_of(repository::query(root, &["merge-base", &target, &head])?);
    Ok(vec![named, base])
}

/// The tree with nothing in it, which a first commit is a change from.
fn empty_tree(root: &Path) -> Result<String, String> {
    repository::query(root, &["hash-object", "-t", "tree", "--stdin"]).map(text_of)
}

fn head_or_empty(root: &Path) -> Result<String, String> {
    resolve(root, "HEAD").or_else(|_| empty_tree(root))
}

/// A file's text on a side. "Git printed too much" is a file past the size limit.
fn side_text(root: &Path, side: &Side, path: &str) -> Result<Vec<u8>, String> {
    match side {
        Side::Worktree => {
            let full = root.join(inside(path)?);
            let size = std::fs::metadata(&full)
                .map_err(|error| error.to_string())?
                .len();
            if usize::try_from(size).is_ok_and(|size| size > COMPARED_BYTES) {
                return Err("Git printed too much".to_owned());
            }
            std::fs::read(&full).map_err(|error| format!("cannot read {path}: {error}"))
        }
        Side::Index => repository::query(root, &["cat-file", "blob", &format!(":{path}")]),
        Side::Rev(rev) => repository::query(root, &["cat-file", "blob", &format!("{rev}:{path}")]),
    }
}

/// The files that differ between two sides, as status letter, old path and new path.
fn changed_files(
    root: &Path,
    old: &Side,
    new: &Side,
    paths: &[String],
) -> Result<Vec<(char, String, String)>, String> {
    let mut arguments: Vec<&str> = vec![
        "-c",
        "core.quotePath=false",
        "diff",
        "--name-status",
        "-z",
        "-M",
        "--no-ext-diff",
        "--no-color",
    ];
    match (old, new) {
        (Side::Rev(a), Side::Rev(b)) => arguments.extend([a.as_str(), b.as_str()]),
        (Side::Rev(a), Side::Index) => arguments.extend(["--cached", a.as_str()]),
        (Side::Rev(a), Side::Worktree) => arguments.push(a.as_str()),
        (Side::Index, Side::Worktree) => {}
        _ => return Err("those two cannot be compared".to_owned()),
    }
    arguments.push("--");
    arguments.extend(paths.iter().map(String::as_str));
    let said = repository::query(root, &arguments)?;
    let mut fields = said
        .split(|&byte| byte == 0)
        .map(|field| String::from_utf8_lossy(field).into_owned());
    let mut found = Vec::new();
    while let Some(status) = fields.next().filter(|status| !status.is_empty()) {
        let letter = status.chars().next().unwrap_or('M');
        let first = fields.next().unwrap_or_default();
        let second = if matches!(letter, 'R' | 'C') {
            fields.next().unwrap_or_default()
        } else {
            first.clone()
        };
        found.push((letter, first, second));
    }
    Ok(found)
}

/// What is left of the limits as files are read.
struct Budget {
    files: usize,
    bytes: usize,
    /// `-w`: changes of spacing alone are not shown.
    ignore_space: bool,
}

/// `after` with the lines that differ from `before` in spacing alone put back as `before`
/// has them, so that a diff of the two shows only the other changes (as `git diff -w`).
fn without_space_changes(before: &str, after: &str) -> String {
    let squeeze = |text: &str| -> String {
        text.split_inclusive('\n')
            .map(|line| {
                line.chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>()
                    + "\n"
            })
            .collect()
    };
    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let new: Vec<&str> = after.split_inclusive('\n').collect();
    let (mut old_at, mut out) = (0, String::new());
    for change in diff::line_changes(&squeeze(before), &squeeze(after)) {
        out.extend(old[old_at..change.old.start].iter().copied());
        out.extend(new[change.new.clone()].iter().copied());
        old_at = change.old.end;
    }
    out.extend(old[old_at..].iter().copied());
    out
}

fn row(status: char, from: &str, to: &str, kind: &str, old: String, new: String) -> [String; 6] {
    [
        status.to_string(),
        from.to_owned(),
        to.to_owned(),
        kind.to_owned(),
        old,
        new,
    ]
}

/// A row of six strings for each file that differs: its status letter, old path, new
/// path, then "text" with the two texts, "note" with a note in the place of the first,
/// or "left-out", a file past the limits that is not read.
fn file_rows(
    root: &Path,
    old: &Side,
    new: &Side,
    paths: &[String],
    budget: &mut Budget,
) -> Result<Vec<String>, String> {
    let mut rows = Vec::new();
    for (status, from, to) in changed_files(root, old, new, paths)? {
        let made = if budget.files == 0 || budget.bytes == 0 {
            row(status, &from, &to, "left-out", String::new(), String::new())
        } else {
            budget.files -= 1;
            let before = if status == 'A' {
                Ok(Vec::new())
            } else {
                side_text(root, old, &from)
            };
            let after = if status == 'D' {
                Ok(Vec::new())
            } else {
                side_text(root, new, &to)
            };
            let note = |text: &str| row(status, &from, &to, "note", text.to_owned(), String::new());
            match (before, after) {
                (Err(error), _) | (_, Err(error)) if error.contains("too much") => {
                    note("Too large to compare (over 4 MB)")
                }
                (Err(error), _) | (_, Err(error)) => note(&error),
                (Ok(before), Ok(after)) => {
                    budget.bytes = budget.bytes.saturating_sub(before.len() + after.len());
                    match (String::from_utf8(before), String::from_utf8(after)) {
                        (Ok(before), Ok(after))
                            if !before.contains('\0') && !after.contains('\0') =>
                        {
                            let after = if budget.ignore_space {
                                without_space_changes(&before, &after)
                            } else {
                                after
                            };
                            row(status, &from, &to, "text", before, after)
                        }
                        _ => note("Binary file differs"),
                    }
                }
            }
        };
        rows.extend(made);
    }
    Ok(rows)
}

/// A commit's header, as `git log` writes it, in the place of a file's row.
fn commit_rows(root: &Path, hash: &str) -> Result<Vec<String>, String> {
    let said = repository::query(
        root,
        &[
            "show",
            "-s",
            "--no-color",
            "--date=iso",
            "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n%w(0,4,4)%B",
            hash,
        ],
    )?;
    Ok(row(' ', "", "", "commit", text_of(said), String::new()).into())
}

/// The rows of a view of changes: "unstaged", "staged", "worktree" (against HEAD),
/// "commit" and "range" (named by `spec`), and "history", the last commits that
/// changed the file `spec`. Only the paths given, if any.
fn git_diff_rows(
    root: &Path,
    kind: &str,
    spec: &str,
    paths: &[String],
    options: &[String],
) -> Result<Vec<String>, String> {
    if let Some(other) = options.iter().find(|option| *option != "-w") {
        return Err(format!("{other} is not a switch of a diff"));
    }
    let mut budget = Budget {
        files: SHOWN_FILES,
        bytes: SHOWN_BYTES,
        ignore_space: !options.is_empty(),
    };
    let mut rows = Vec::new();
    let of_commit =
        |hash: &str, paths: &[String], budget: &mut Budget| -> Result<Vec<String>, String> {
            let before = resolve(root, &format!("{hash}^1")).or_else(|_| empty_tree(root))?;
            let mut rows = commit_rows(root, hash)?;
            rows.extend(file_rows(
                root,
                &Side::Rev(before),
                &Side::Rev(hash.to_owned()),
                paths,
                budget,
            )?);
            Ok(rows)
        };
    match kind {
        "unstaged" => rows = file_rows(root, &Side::Index, &Side::Worktree, paths, &mut budget)?,
        "staged" => {
            rows = file_rows(
                root,
                &Side::Rev(head_or_empty(root)?),
                &Side::Index,
                paths,
                &mut budget,
            )?;
        }
        "worktree" => {
            rows = file_rows(
                root,
                &Side::Rev(head_or_empty(root)?),
                &Side::Worktree,
                paths,
                &mut budget,
            )?;
        }
        "commit" => rows = of_commit(&resolve(root, spec)?, paths, &mut budget)?,
        "range" => {
            let (from, to, merge_base) = match spec.split_once("...") {
                Some((from, to)) => (from, to, true),
                None => {
                    let (from, to) = spec.split_once("..").ok_or("A range is written A..B")?;
                    (from, to, false)
                }
            };
            let (from, to) = (resolve(root, from)?, resolve(root, to)?);
            let from = if merge_base {
                text_of(repository::query(root, &["merge-base", &from, &to])?)
            } else {
                from
            };
            rows = file_rows(root, &Side::Rev(from), &Side::Rev(to), paths, &mut budget)?;
        }
        "history" => {
            // `--follow` goes back across renames: each commit says the names the file had in it
            // and before it, and the commit's diff is limited to those.
            let said = repository::query(
                root,
                &[
                    "log",
                    "--follow",
                    "-M",
                    "-20",
                    "--name-status",
                    "--format=%x01%H",
                    "--",
                    inside(spec)?,
                ],
            )?;
            for entry in text_of(said).split('\x01').filter(|e| !e.trim().is_empty()) {
                let mut lines = entry.lines();
                let hash = lines.next().unwrap_or_default().trim();
                let mut names: Vec<String> = lines
                    .flat_map(|line| {
                        line.split('\t')
                            .skip(1)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .collect();
                if names.is_empty() {
                    names.push(spec.to_owned());
                }
                if !rows.is_empty() {
                    rows.extend(row(' ', "", "", "gap", String::new(), String::new()));
                }
                rows.extend(of_commit(hash, &names, &mut budget)?);
            }
        }
        _ => return Err(format!("{kind} is not a kind of diff")),
    }
    Ok(rows)
}

/// The grammar for a file's name, if Vyne has one.
pub(crate) fn grammar_of(path: &str) -> Option<&'static vyne_syntax::Language> {
    let name = match path.rsplit_once('.')?.1 {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" => "typescript",
        "tsx" => "tsx",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" | "cxx" => "cpp",
        "css" => "css",
        "json" => "json",
        "md" => "markdown",
        "sh" | "bash" => "bash",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "vue" => "vue",
        "scm" => "scheme",
        "dart" => "dart",
        _ => return None,
    };
    vyne_syntax::language(name)
}

/// The text and faces of the rows of `git_diff_rows`: each text file as `diff::between`
/// writes it, one after another, a note under the heading of one that cannot be shown,
/// and one line for each file left out, which a line at the top counts.
pub(crate) fn render_rows(rows: &[String]) -> Rendered {
    render_rows_marked(rows).0
}

/// As [`render_rows`], with the line each file's heading is on, in the order of the files
/// (not a commit's header or a gap).
pub(crate) fn render_rows_marked(rows: &[String]) -> (Rendered, Vec<usize>) {
    let mut starts = Vec::new();
    let mut out = Rendered {
        text: String::new(),
        faces: Vec::new(),
    };
    let add = |out: &mut Rendered, text: &str, faces: &[&'static str]| {
        let range = out.text.len()..out.text.len() + text.len();
        out.faces
            .extend(faces.iter().map(|&face| (range.clone(), face)));
        out.text.push_str(text);
    };
    let left = rows
        .as_chunks::<6>()
        .0
        .iter()
        .filter(|row| row[3] == "left-out")
        .count();
    if left > 0 {
        let said = format!(
            "{left} more file{} left out, shown as headings only: past {SHOWN_FILES} files or {} MB of text; RET on one reads it\n\n",
            if left == 1 { "" } else { "s" },
            SHOWN_BYTES >> 20
        );
        add(&mut out, &said, &["muted"]);
    }
    if rows.is_empty() {
        add(&mut out, "No differences\n", &["muted"]);
    }
    for row in rows.as_chunks::<6>().0 {
        if !matches!(row[3].as_str(), "commit" | "gap") {
            starts.push(out.text.matches('\n').count());
        }
        let label = match (row[0].as_str(), row[1] == row[2]) {
            ("A", _) => format!("{}  (added)", row[2]),
            ("D", _) => format!("{}  (deleted)", row[1]),
            (_, false) => format!("{} → {}", row[1], row[2]),
            _ => row[2].clone(),
        };
        match row[3].as_str() {
            "text" => {
                let shown =
                    diff::between(&label, &row[4], &row[5], diff::CONTEXT, grammar_of(&row[2]));
                let at = out.text.len();
                out.faces.extend(
                    shown
                        .faces
                        .into_iter()
                        .map(|(r, face)| (r.start + at..r.end + at, face)),
                );
                out.text.push_str(&shown.text);
            }
            "note" => {
                add(&mut out, &format!("▾ {label}"), &["text", "diff-heading"]);
                out.text.push('\n');
                add(&mut out, &format!("  {}\n", row[4]), &["muted"]);
            }
            "left-out" => {
                add(&mut out, &format!("▸ {label}"), &["text", "diff-heading"]);
                out.text.push('\n');
            }
            "gap" => out.text.push('\n'),
            _ => {
                add(&mut out, &format!("{}\n\n", row[4]), &["muted"]);
            }
        }
    }
    (out, starts)
}

/// The line to put the cursor on for the file `file`: its heading, or, given `new_line`, the
/// heading of its changed part that holds that line of the new text.
pub(crate) fn focus_line(text: &str, starts: &[usize], file: usize, new_line: usize) -> usize {
    let Some(&first) = starts.get(file) else {
        return 0;
    };
    let end = starts.get(file + 1).copied().unwrap_or(usize::MAX);
    let mut found = first;
    for (at, line) in text
        .lines()
        .enumerate()
        .skip(first + 1)
        .take(end.saturating_sub(first + 1))
    {
        let from = line.strip_prefix("▾ line").and_then(|rest| {
            let digits: String = rest
                .trim_start_matches('s')
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse::<usize>().ok()
        });
        if from.is_some_and(|from| from <= new_line) {
            found = at;
        }
    }
    found
}

/// A path with the home directory written `~`, for showing: a path elsewhere is as it was.
fn under_home(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let home = home.trim_end_matches('/');
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => path.to_owned(),
    }
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-home-path", |path: String| under_home(&path));
    engine.register_fn("vc-root", |path: String| {
        let found = find(absolute(&path)?);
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
    engine.register_fn(
        "vc-git-file-hunks",
        |root: String, path: String, staged: bool| {
            let hunks = git_hunks(full(&root)?, &path, staged)?;
            Ok::<_, String>(
                hunks
                    .into_iter()
                    .map(|hunk| hunk_row(&hunk))
                    .collect::<Vec<_>>(),
            )
        },
    );
    engine.register_fn("vc-git-file-versions", |root: String, path: String| {
        file_versions(full(&root)?, &path)
    });
    engine.register_fn(
        "vc-git-file-version-lines",
        |root: String, rev: String, path: String, whole: bool| {
            file_version_lines(full(&root)?, &rev, &path, whole)
        },
    );
    engine.register_fn(
        "vc-git-file-restore",
        |root: String, rev: String, path: String| file_restore(full(&root)?, &rev, &path),
    );
    // The functions below change the repository. A hunk is named by its place in the
    // file's diff and the hunk as it was read (a row of vc-git-file-hunks); each path is
    // as the repository names it.
    engine.register_fn(
        "vc-git-apply-hunk",
        |root: String,
         path: String,
         staged: bool,
         index: usize,
         action: String,
         expected: Vec<String>| {
            apply_hunk(full(&root)?, &path, staged, index, &action, &expected, None)
        },
    );
    // As vc-git-apply-hunk, for only the changed lines at these places in the hunk's
    // lines (0 is the first line after the five numbers of its row).
    engine.register_fn(
        "vc-git-apply-lines",
        |root: String,
         path: String,
         staged: bool,
         index: usize,
         action: String,
         expected: Vec<String>,
         lines: Vec<usize>| {
            apply_hunk(
                full(&root)?,
                &path,
                staged,
                index,
                &action,
                &expected,
                Some(&lines),
            )
        },
    );
    // A row for each of the latest commits: hash, subject, whole message.
    engine.register_fn("vc-git-recent", |root: String, count: usize| {
        Ok::<_, String>(git_recent(full(&root)?, count))
    });
    // Rows of side, path, added and removed lines: see `git_numstat`.
    engine.register_fn("vc-git-numstat", |root: String| git_numstat(full(&root)?));
    // Text and faces of a hunk's lines (rows of vc-git-file-hunks, from the sixth): see `hunk_draw`.
    engine.register_fn("vc-hunk-draw", |path: String, lines: Vec<String>| {
        hunk_draw(&path, &lines)
    });
    engine.register_fn("vc-git-hooks", |root: String| git_hooks(full(&root)?));
    engine.register_fn("vc-git-hook-text", |root: String, path: String| {
        if !git_hooks(full(&root)?)?.contains(&path) {
            return Err(format!("{path} is not a hook of the repository"));
        }
        if path.starts_with("hook.") {
            let listing = repository::settings(full(&root)?, &crate::tasks::wanted)?;
            let said: Vec<String> = setting_lines(&listing, &format!("{path}.")).collect();
            return Ok(said.join("\n"));
        }
        let read = match Name::parse(&path) {
            Some(there) => run_there(&there, &format!("cat {}", there.shell_path()))?.stdout,
            None => std::fs::read(&path).map_err(|error| format!("cannot read {path}: {error}"))?,
        };
        Ok(String::from_utf8_lossy(&read).into_owned())
    });
    engine.register_fn(
        "vc-git-write-message",
        |root: String, name: String, text: String| write_message(full(&root)?, &name, &text),
    );
    // The rows of a view of changes (see `git_diff_rows`), six strings for each, flat.
    // It asks Git for many things: call it in a task.
    engine.register_fn(
        "vc-git-diff",
        |root: String, kind: String, spec: String, paths: Vec<String>| {
            git_diff_rows(full(&root)?, &kind, &spec, &paths, &[])
        },
    );
    // As vc-git-diff, with the switches of the diff menu: "-w" leaves out changes of spacing.
    engine.register_fn(
        "vc-git-diff-with",
        |root: String, kind: String, spec: String, paths: Vec<String>, options: Vec<String>| {
            git_diff_rows(full(&root)?, &kind, &spec, &paths, &options)
        },
    );
    // The new text of a file with one hunk of the change from the old reverted, or with
    // only that hunk of it left, and how many hunks there are: ("reverted" or "kept", the
    // text, the count). The hunks are those a diff buffer shows, counted from 0.
    engine.register_fn(
        "vc-diff-hunk-text",
        |old: String, new: String, hunk: i64, mode: String| {
            let hunk = usize::try_from(hunk).map_err(|_| "no such hunk".to_owned())?;
            let revert = match mode.as_str() {
                "revert" => true,
                "keep" => false,
                other => return Err(format!("{other} is not a way to take a hunk")),
            };
            let (text, count) =
                diff::with_hunks(&old, &new, diff::CONTEXT, &|at| (at == hunk) != revert);
            if hunk >= count {
                return Err("no such hunk".to_owned());
            }
            Ok(vec![text, count.to_string()])
        },
    );
    // What this branch is compared with for the changes that are its own: the upstream,
    // else the default branch, then the commit they have in common with it: the name
    // and the hash.
    engine.register_fn("vc-git-integration-base", |root: String| {
        integration_base(full(&root)?)
    });
    engine.register_fn("vc-git-staged-diff", |root: String| {
        staged_diff(full(&root)?)
    });
    engine.register_fn("vc-git-stage-files", |root: String, paths: Vec<String>| {
        stage_files(full(&root)?, &paths)
    });
    engine.register_fn(
        "vc-git-unstage-files",
        |root: String, paths: Vec<String>| unstage_files(full(&root)?, &paths),
    );
    engine.register_fn(
        "vc-git-discard-files",
        |root: String, paths: Vec<String>, staged: bool| {
            discard_files(full(&root)?, &paths, staged, None)
        },
    );
    // The hunks Git has no plain diff for, as rows like those of vc-git-file-hunks: see
    // `renamed_hunks`, `untracked_hunks` and `unmerged_hunks`.
    engine.register_fn(
        "vc-git-renamed-hunks",
        |root: String, from: String, path: String| {
            let hunks = renamed_hunks(full(&root)?, &from, &path)?;
            Ok::<_, String>(hunks.iter().map(hunk_row).collect::<Vec<_>>())
        },
    );
    engine.register_fn("vc-git-untracked-hunks", |root: String, path: String| {
        let hunks = untracked_hunks(full(&root)?, &path)?;
        Ok::<_, String>(hunks.iter().map(hunk_row).collect::<Vec<_>>())
    });
    engine.register_fn("vc-git-unmerged-hunks", |root: String, path: String| {
        let hunks = unmerged_hunks(full(&root)?, &path)?;
        Ok::<_, String>(hunks.iter().map(hunk_row).collect::<Vec<_>>())
    });
    // Whether files of the repository can be moved to the trash, by the setting that
    // names it ("" for the system's, "none" or a directory), and moving them there.
    engine.register_fn("vc-git-trash-ready", |root: String, setting: String| {
        Ok::<_, String>(trash_dir(full(&root)?, &setting).is_some())
    });
    engine.register_fn(
        "vc-git-trash-untracked",
        |root: String, paths: Vec<String>, setting: String| {
            trash_untracked(full(&root)?, &paths, &setting)
        },
    );
    // As vc-git-discard-files of staged changes, a new file going to the trash if there is one.
    engine.register_fn(
        "vc-git-discard-staged",
        |root: String, paths: Vec<String>, setting: String| {
            let root = full(&root)?;
            discard_files(root, &paths, true, trash_dir(root, &setting).as_deref())
        },
    );
    engine.register_fn(
        "vc-git-delete-untracked",
        |root: String, paths: Vec<String>| delete_untracked(full(&root)?, &paths),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_commits_are_read_from_hash_subject_and_message() {
        let said = "abc1234\x1ffirst\x1ffirst\n\nbody line\n\0def5678\x1fsecond\x1fsecond\n\0";
        assert_eq!(
            parse_recent(said.as_bytes()),
            [
                ["abc1234", "first", "first\n\nbody line"],
                ["def5678", "second", "second"]
            ]
        );
        assert!(parse_recent(b"").is_empty());
    }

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
            .map(|e| {
                (
                    e.kind,
                    e.index,
                    e.worktree,
                    e.path.as_str(),
                    e.from.as_deref(),
                )
            })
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
        assert_eq!(
            (files[0].old.clone(), files[0].new.as_deref()),
            (None, Some("n"))
        );
        assert_eq!(files[0].hunks[0].lines.len(), 2);
        assert_eq!(
            (files[1].old.as_deref(), files[1].new.clone()),
            (Some("d"), None)
        );
        assert_eq!(files[2].old.as_deref(), Some("old"));
        assert_eq!(files[2].new.as_deref(), Some("new"));
        assert_eq!(files[3].new.as_deref(), Some("q\"uote"));
        assert!(files[4].binary && files[4].hunks.is_empty());
        assert_eq!(files[5].new.as_deref(), Some("my file"));
    }

    fn hunks_of(text: &str) -> Vec<Hunk> {
        parse_diff(text).remove(0).hunks
    }

    #[test]
    fn a_patch_keeps_crlf_and_the_missing_final_newline() {
        let text = "diff --git f f\n--- f\n+++ f\n@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n\
                    @@ -9 +9 @@\n-last\n\\ No newline at end of file\n+end\n\\ No newline at end of file\n";
        let hunks = hunks_of(text);
        assert_eq!(
            build_patch("f", &hunks[0]),
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n"
        );
        assert_eq!(
            build_patch("my \"f\"", &hunks[1]),
            "diff --git \"a/my \\\"f\\\"\" \"b/my \\\"f\\\"\"\n--- \"a/my \\\"f\\\"\"\n+++ \"b/my \\\"f\\\"\"\n\
             @@ -9 +9 @@\n-last\n\\ No newline at end of file\n+end\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn adjacent_hunks_each_make_a_patch_of_their_own() {
        let text = "diff --git f f\n--- f\n+++ f\n@@ -1,2 +1,2 @@\n-a\n+A\n b\n@@ -3,2 +3,2 @@\n c\n-d\n+D\n";
        let hunks = hunks_of(text);
        let first = build_patch("f", &hunks[0]);
        let last = build_patch("f", &hunks[1]);
        assert!(first.ends_with("@@ -1,2 +1,2 @@\n-a\n+A\n b\n") && !first.contains("+D"));
        assert!(last.ends_with("@@ -3,2 +3,2 @@\n c\n-d\n+D\n") && !last.contains("+A"));
        assert_eq!(hunk_row(&hunks[1])[1..5], ["3", "2", "3", "2"]);
    }

    /// The body of the patch for the lines chosen of the only hunk of a diff.
    fn cut(text: &str, chosen: &[usize], reverse: bool) -> Result<String, String> {
        let hunk = hunks_of(text).remove(0);
        let patch = build_patch("f", &line_hunk(&hunk, chosen, reverse)?);
        Ok(patch.split_once("+++ b/f\n").unwrap().1.to_owned())
    }

    const MIX: &str =
        "diff --git f f\n--- f\n+++ f\n@@ -1,4 +1,5 @@ fn x\n a\n-b\n+B\n+C\n c\n d\n";

    #[test]
    fn a_line_patch_keeps_the_chosen_lines_forward() {
        // Lines: 0 a, 1 -b, 2 +B, 3 +C, 4 c, 5 d.
        assert_eq!(
            cut(MIX, &[2], false).unwrap(),
            "@@ -1,4 +1,5 @@ fn x\n a\n b\n+B\n c\n d\n"
        );
        assert_eq!(
            cut(MIX, &[1], false).unwrap(),
            "@@ -1,4 +1,3 @@ fn x\n a\n-b\n c\n d\n"
        );
        assert_eq!(
            cut(MIX, &[1, 3], false).unwrap(),
            "@@ -1,4 +1,4 @@ fn x\n a\n-b\n+C\n c\n d\n"
        );
        assert_eq!(
            cut(MIX, &[3], false).unwrap(),
            "@@ -1,4 +1,5 @@ fn x\n a\n b\n+C\n c\n d\n"
        );
    }

    #[test]
    fn a_line_patch_keeps_the_chosen_lines_in_reverse() {
        // Reversed, an unchosen + stays as context and an unchosen - goes.
        assert_eq!(
            cut(MIX, &[3], true).unwrap(),
            "@@ -1,4 +1,5 @@ fn x\n a\n B\n+C\n c\n d\n"
        );
        assert_eq!(
            cut(MIX, &[1], true).unwrap(),
            "@@ -1,6 +1,5 @@ fn x\n a\n-b\n B\n C\n c\n d\n"
        );
    }

    #[test]
    fn a_line_patch_refuses_no_changed_line_and_keeps_crlf() {
        assert_eq!(
            cut(MIX, &[0, 4, 9], false).unwrap_err(),
            "No changed lines in the region"
        );
        let crlf = "diff --git f f\n--- f\n+++ f\n@@ -1,2 +1,2 @@\n a\r\n-b\r\n+B\r\n";
        assert_eq!(
            cut(crlf, &[2], false).unwrap(),
            "@@ -1,2 +1,3 @@\n a\r\n b\r\n+B\r\n"
        );
    }

    #[test]
    fn a_note_follows_its_line() {
        let text = "diff --git f f\n--- f\n+++ f\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+B\n\\ No newline at end of file\n";
        // Only the + chosen: the - would be context that ends the file and has a line after
        // it, so the change that gives the line its break is taken along.
        assert_eq!(
            cut(text, &[3], false).unwrap(),
            cut(text, &[1, 3], false).unwrap()
        );
        assert_eq!(
            cut(text, &[1, 3], false).unwrap(),
            cut(text, &[1, 2, 3, 4], false).unwrap()
        );
        // Only the - chosen: the dropped + takes its note with it.
        assert_eq!(
            cut(text, &[1], false).unwrap(),
            "@@ -1,2 +1,1 @@\n a\n-b\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn paths_that_leave_the_repository_are_refused() {
        for bad in ["", "/etc/passwd", "../x", "a/../b", ".git/config"] {
            assert!(inside(bad).is_err(), "{bad}");
        }
        assert!(inside("src/a b.rs").is_ok());
    }

    fn strings(row: [&str; 6]) -> Vec<String> {
        row.iter().map(|&text| text.to_owned()).collect()
    }

    #[test]
    fn rows_are_drawn_file_after_file_with_notes_and_a_count_of_those_left_out() {
        let rows = [
            strings(["", "", "", "commit", "commit abc", ""]),
            strings(["M", "a.rs", "a.rs", "text", "fn a() {}\n", "fn b() {}\n"]),
            strings(["R", "x", "y", "note", "Binary file differs", ""]),
            strings(["A", "n", "n", "left-out", "", ""]),
        ]
        .concat();
        let drawn = render_rows(&rows);
        assert!(
            drawn.text.starts_with("1 more file left out"),
            "{}",
            drawn.text
        );
        let after = drawn.text.split("commit abc\n\n").nth(1).unwrap();
        assert!(after.starts_with("▾ a.rs  ▎1  ┆1\n▾ line 1\n"), "{after}");
        assert!(
            after.ends_with("▾ x → y\n  Binary file differs\n▸ n  (added)\n"),
            "{after}"
        );
        // diff.rs's word face is on the one word that differs, past the commit header.
        let words: Vec<&str> = drawn
            .faces
            .iter()
            .filter(|(_, face)| *face == "diff-added-word")
            .map(|(range, _)| &drawn.text[range.clone()])
            .collect();
        assert_eq!(words, ["b"]);
        assert_eq!(render_rows(&[]).text, "No differences\n");
    }

    #[test]
    fn a_hunk_is_drawn_a_line_for_a_line_with_its_faces() {
        let lines: Vec<String> = [
            "-let a = 1;",
            "+let a = 2;",
            " done",
            "\\ No newline at end of file",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let drawn = hunk_draw("x.rs", &lines);
        assert_eq!(drawn.len(), 8);
        assert_eq!(drawn[0], "  − let a = 1;");
        assert_eq!(drawn[2], "  + let a = 2;");
        assert_eq!(drawn[4], "    done");
        assert_eq!(drawn[6], "  \\ No newline at end of file");
        // The word that differs has its face, over the line's.
        assert!(
            drawn[3].contains("diff-added-word") && drawn[3].contains("diff-added"),
            "{}",
            drawn[3]
        );
        // Specs of lines become faces over the text, from each line's start.
        let text = drawn
            .iter()
            .step_by(2)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        let faces = faces_of_specs(&text, &["1".to_owned(), "0 3 diff-added".to_owned()]).unwrap();
        let start = drawn[0].len() + 1;
        assert_eq!(faces, [(start..start + 3, "diff-added")]);
        assert!(faces_of_specs(&text, &["9".to_owned(), "0 1 x".to_owned()]).is_err());
    }
}
