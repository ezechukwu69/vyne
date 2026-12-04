//! Jujutsu in the `vc` package (M9, J1 and J2): what `jj` says of a repository as the
//! status, the log with its graph, the operations, the bookmarks and the workspaces,
//! and the lines that run the verbs that change it. A read is asked with templates, each
//! field and record set apart by a control character, and never from the human output;
//! it is run by `repository::jj`, which leaves the user's configuration out, takes no
//! snapshot and records no operation. The parsers are functions of text, so that they are
//! tested alone. See `docs/site/vc.md`.

use std::ops::Range;
use std::path::Path;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository::{self, fileset};
use crate::vcs::{FileDiff, absolute, hunk_draw, hunk_row, parse_diff};

const FIELD: char = '\x1f';
const RECORD: char = '\x1e';

/// One change as a line of a template: the record mark, then the change's id, how many
/// characters of it are enough to tell it from the others, the start of its commit id,
/// all of it, its bookmarks, whether it has a conflict, is empty, is the working copy or
/// is divergent, and the first line of its description.
const CHANGE: &str = r#""\x1e" ++ change_id ++ "\x1f" ++ change_id.shortest().prefix().len() ++ "\x1f" ++ commit_id.short(8) ++ "\x1f" ++ commit_id ++ "\x1f" ++ separate("\x1d", local_bookmarks.join("\x1d"), remote_bookmarks.filter(|b| b.remote() != "git").join("\x1d")) ++ "\x1f" ++ if(conflict, "1", "0") ++ "\x1f" ++ if(empty, "1", "0") ++ "\x1f" ++ if(current_working_copy, "1", "0") ++ "\x1f" ++ if(divergent, "1", "0") ++ "\x1f" ++ description.first_line() ++ "\n""#;

/// How many changes of the log are read at most, and the longest revset.
const MOST_LOG: usize = 2000;
const MOST_FILES: usize = 400;

#[derive(Debug, Default, PartialEq, Eq, Clone)]
struct Change {
    id: String,
    /// The characters of the id that tell it from every other.
    unique: usize,
    short: String,
    commit: String,
    bookmarks: Vec<String>,
    conflict: bool,
    empty: bool,
    working: bool,
    divergent: bool,
    description: String,
}

/// The change a line of the `CHANGE` template says, after its record mark.
fn parse_change(text: &str) -> Option<Change> {
    let mut parts = text.splitn(10, FIELD);
    let mut next = || parts.next();
    let id = next()?.to_owned();
    let unique = next()?.parse().ok()?;
    let short = next()?.to_owned();
    let commit = next()?.to_owned();
    let bookmarks = next()?
        .split('\x1d')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    let flag = |text: Option<&str>| text.map(|text| text == "1");
    let conflict = flag(next())?;
    let empty = flag(next())?;
    let working = flag(next())?;
    let divergent = flag(next())?;
    let description = next()?.trim_end().to_owned();
    Some(Change {
        id,
        unique,
        short,
        commit,
        bookmarks,
        conflict,
        empty,
        working,
        divergent,
        description,
    })
}

/// A line of text with the faces of its parts, as bytes from its start.
#[derive(Default)]
struct Drawn {
    text: String,
    faces: Vec<(Range<usize>, &'static str)>,
}

impl Drawn {
    fn put(&mut self, text: &str, face: &'static str) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        if !face.is_empty() {
            self.faces.push((start..self.text.len(), face));
        }
    }

    /// The faces as `start end face` triples joined by spaces, as the status buffer takes.
    fn spec(&self) -> String {
        let triples: Vec<String> = self
            .faces
            .iter()
            .map(|(range, face)| format!("{} {} {face}", range.start, range.end))
            .collect();
        triples.join(" ")
    }
}

/// A change drawn as the status and the log show it: the id with the characters that tell
/// it apart standing out, the start of its commit, its bookmarks, "conflict" and its
/// description.
fn draw_change(lead: &str, lead_face: &'static str, change: &Change) -> Drawn {
    let mut line = Drawn::default();
    line.put(lead, lead_face);
    let id: String = change.id.chars().take(8).collect();
    let unique = change.unique.min(id.len());
    line.put(&id[..unique], "keyword");
    line.put(&id[unique..], "subtle");
    line.put(" ", "");
    line.put(&change.short, "muted");
    line.put("  ", "");
    for name in &change.bookmarks {
        line.put(name, "success");
        line.put(" ", "");
    }
    if change.conflict {
        line.put("conflict", "error");
        line.put("  ", "");
    }
    if change.divergent {
        line.put("divergent", "warning");
        line.put("  ", "");
    }
    if change.description.is_empty() {
        line.put("(no description set)", "warning");
    } else {
        if change.empty {
            line.put("(empty) ", "muted");
        }
        line.put(&change.description, "");
    }
    line
}

/// What a line of the log is: a change with the graph before it, or only the graph (its
/// joins, and the `~` where the revisions go on beyond what is shown).
#[derive(Debug, PartialEq, Eq)]
enum Line {
    Node(String, Change),
    Link(String),
}

/// The lines of `jj log -T CHANGE` with its graph: the change is after the record mark,
/// and what is before it is the graph's.
fn parse_log(text: &str) -> Vec<Line> {
    text.lines()
        .map(|line| match line.split_once(RECORD) {
            Some((graph, rest)) => match parse_change(rest) {
                Some(change) => Line::Node(graph.to_owned(), change),
                None => Line::Link(line.to_owned()),
            },
            None => Line::Link(line.trim_end().to_owned()),
        })
        .collect()
}

/// A row for Scheme of a line of the log: its kind ("node" or "link"), its text, the
/// faces of it, and for a node its change id, its commit's id and "1" for the working copy.
fn log_row(line: &Line, width: usize) -> Vec<String> {
    match line {
        Line::Node(graph, change) => {
            // jj pads the graph of a merge wider than the rest; the ids stand in one column.
            let graph = graph.trim_end();
            let graph = format!("{graph:<0$}", width.max(graph.chars().count() + 1));
            let mut drawn = Drawn::default();
            let face = if change.working {
                "success"
            } else if change.conflict {
                "error"
            } else {
                "muted"
            };
            drawn.put(&graph, face);
            let rest = draw_change("", "", change);
            let at = drawn.text.len();
            drawn.text.push_str(&rest.text);
            drawn.faces.extend(
                rest.faces
                    .into_iter()
                    .map(|(range, face)| (range.start + at..range.end + at, face)),
            );
            vec![
                "node".to_owned(),
                drawn.text.clone(),
                drawn.spec(),
                change.id.clone(),
                change.commit.clone(),
                if change.working { "1" } else { "0" }.to_owned(),
            ]
        }
        Line::Link(text) => vec![
            "link".to_owned(),
            text.clone(),
            format!("0 {} muted", text.len()),
            String::new(),
            String::new(),
            "0".to_owned(),
        ],
    }
}

/// Reads the log of a revset, `limit` changes of it at most: whether there are more
/// beyond them, then the lines. When there are more, the graph's lines after the last
/// change are left out, as they lead on to changes not read.
fn log(root: &Path, revset: &str, limit: usize) -> Result<Vec<Vec<String>>, String> {
    if revset.trim().is_empty() || revset.contains('\0') {
        return Err("A revset is not empty".to_owned());
    }
    let limit = limit.clamp(1, MOST_LOG);
    let revisions = format!("--revisions={revset}");
    let count = format!("--limit={limit}");
    let template = format!("--template={CHANGE}");
    let (said, _) = repository::jj_query(root, &["log", &revisions, &count, &template])?;
    let mut lines = parse_log(&String::from_utf8_lossy(&said));
    let nodes = lines
        .iter()
        .filter(|line| matches!(line, Line::Node(..)))
        .count();
    let more = nodes >= limit;
    // What follows the last change leads on to changes not shown ("│" and "~").
    while matches!(lines.last(), Some(Line::Link(_))) {
        lines.pop();
    }
    // The ids stand in one column: the graph of each change is as wide as the widest.
    let width = lines
        .iter()
        .filter_map(|line| match line {
            Line::Node(graph, _) => Some(graph.trim_end().chars().count() + 1),
            Line::Link(_) => None,
        })
        .max()
        .unwrap_or(0);
    let mut rows = vec![vec![
        "more".to_owned(),
        if more { "1" } else { "0" }.to_owned(),
    ]];
    rows.extend(lines.iter().map(|line| log_row(line, width)));
    Ok(rows)
}

/// The changes of a revset without the graph.
fn changes(root: &Path, revset: &str) -> Result<Vec<Change>, String> {
    if revset.trim().is_empty() || revset.contains('\0') {
        return Err("A revset is not empty".to_owned());
    }
    let revisions = format!("--revisions={revset}");
    let template = format!("--template={CHANGE}");
    let (said, _) = repository::jj_query(root, &["log", "--no-graph", &revisions, &template])?;
    Ok(String::from_utf8_lossy(&said)
        .lines()
        .filter_map(|line| parse_change(line.strip_prefix(RECORD)?))
        .collect())
}

/// What a file's status is called, as the status buffer says it.
fn state_word(status: &str) -> &'static str {
    match status {
        "added" => "added",
        "removed" => "deleted",
        "renamed" => "renamed",
        "copied" => "copied",
        _ => "modified",
    }
}

/// The path a `diff --git a/x b/x` line names: the same on both sides, or the new one.
fn header_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("diff --git a/")?;
    let half = rest.len().checked_sub(3)? / 2;
    if rest.len() % 2 == 1
        && rest.get(half..half + 3) == Some(" b/")
        && rest[..half] == rest[half + 3..]
    {
        return Some(rest[..half].to_owned());
    }
    rest.rsplit_once(" b/").map(|(_, new)| new.to_owned())
}

/// Each file of a git-format diff with the path it has now (the old one for a file that is
/// gone, from the header, as a binary file has no other line to say it), and the lines added
/// and removed in it, "-" for a binary file.
fn read_diff(text: &str) -> Vec<(String, FileDiff, String, String)> {
    let headers = text.lines().filter(|line| line.starts_with("diff --git "));
    let files = parse_diff(text);
    let plain = |name: &str, side: char| {
        name.strip_prefix(side)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(name)
            .to_owned()
    };
    headers
        .zip(files)
        .map(|(header, file)| {
            let path = header_path(header).unwrap_or_else(|| match (&file.new, &file.old) {
                (Some(new), _) => plain(new, 'b'),
                (None, Some(old)) => plain(old, 'a'),
                _ => String::new(),
            });
            let count = |kind: char| {
                if file.binary {
                    return "-".to_owned();
                }
                file.hunks
                    .iter()
                    .flat_map(|hunk| &hunk.lines)
                    .filter(|line| line.kind == kind)
                    .count()
                    .to_string()
            };
            let (added, removed) = (count('+'), count('-'));
            (path, file, added, removed)
        })
        .collect()
}

/// The conflicts of a change as a template of `jj file list` says them: a path and the
/// number of sides each has, for each file in conflict.
fn parse_conflicts(text: &str) -> Vec<(String, usize)> {
    text.split(RECORD)
        .filter_map(|record| {
            let (path, sides) = record.trim_start_matches('\n').split_once(FIELD)?;
            Some((path.to_owned(), sides.trim().parse().ok()?))
        })
        .collect()
}

/// How a conflict is said: "2-sided".
fn sides_word(sides: usize) -> String {
    format!("{sides}-sided")
}

/// Whether the repository has a `.git` beside its `.jj`.
fn colocated(root: &Path) -> bool {
    root.join(".git").exists()
}

/// The status of a repository as rows for the status buffer: "working" and "parent" are
/// the working-copy change and its parents, each as text, faces, change id, commit, how
/// many characters of the id are enough and its bookmarks;
/// "file" a file the working copy changes (path, how, lines added, removed); "conflict" a
/// file in conflict (path and sides); "colocated" says whether Git is beside it. Read
/// without snapshotting, so it is the working copy as last snapshotted.
fn status(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let found = changes(root, "@ | @-")?;
    let working = found
        .iter()
        .find(|change| change.working)
        .ok_or("The working copy is not known")?;
    let mut shown = |kind: &str, lead: &str, change: &Change| {
        let drawn = draw_change(lead, "muted", change);
        rows.push(vec![
            kind.to_owned(),
            drawn.text.clone(),
            drawn.spec(),
            change.id.clone(),
            change.commit.clone(),
            change.unique.to_string(),
            change.bookmarks.join(" "),
        ]);
    };
    shown("working", "Working:  ", working);
    for parent in found.iter().filter(|change| !change.working) {
        shown("parent", "Parent:   ", parent);
    }
    rows.push(vec![
        "colocated".to_owned(),
        if colocated(root) { "1" } else { "0" }.to_owned(),
    ]);
    let (listed, _) = repository::jj_query(
        root,
        &[
            "diff",
            "--revision=@",
            "--template=self.path() ++ \"\\x1f\" ++ self.status() ++ \"\\x1f\" ++ self.source().path() ++ \"\\x1e\"",
        ],
    )?;
    // The counts come from the same change as a diff: past what is read they are left out.
    let counted = repository::jj_query(root, &["diff", "--revision=@", "--git"])
        .map(|(said, _)| read_diff(&String::from_utf8_lossy(&said)))
        .unwrap_or_default();
    for record in String::from_utf8_lossy(&listed)
        .split(RECORD)
        .filter(|record| !record.trim().is_empty())
        .take(MOST_FILES)
    {
        let mut fields = record.trim_start_matches('\n').splitn(3, FIELD);
        let (Some(path), Some(how), Some(from)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (added, removed) = counted
            .iter()
            .find(|(name, ..)| name == path)
            .map(|(_, _, added, removed)| (added.clone(), removed.clone()))
            .unwrap_or_default();
        rows.push(vec![
            "file".to_owned(),
            path.to_owned(),
            state_word(how).to_owned(),
            added,
            removed,
            if from == path {
                String::new()
            } else {
                from.to_owned()
            },
        ]);
    }
    if working.conflict {
        let (said, _) = repository::jj_query(
            root,
            &[
                "file",
                "list",
                "--revision=@",
                "--template=if(conflict, path ++ \"\\x1f\" ++ conflict_side_count ++ \"\\x1e\", \"\")",
            ],
        )?;
        for (path, sides) in parse_conflicts(&String::from_utf8_lossy(&said)) {
            rows.push(vec!["conflict".to_owned(), path, sides_word(sides)]);
        }
    }
    Ok(rows)
}

/// The hunks of a file's diff in a change, as rows of `vc-git-file-hunks`.
fn file_hunks(root: &Path, revision: &str, path: &str) -> Result<Vec<Vec<String>>, String> {
    crate::vcs::inside(path)?;
    let revision = format!("--revision={}", plain_revision(revision)?);
    let (said, _) =
        repository::jj_query(root, &["diff", &revision, "--git", "--", &fileset(path)])?;
    let text = String::from_utf8(said).map_err(|_| format!("{path} is not UTF-8 text"))?;
    Ok(parse_diff(&text)
        .into_iter()
        .flat_map(|file| file.hunks)
        .map(|hunk| hunk_row(&hunk))
        .collect())
}

/// A revision that cannot be taken for an option or hold a line break.
fn plain_revision(revision: &str) -> Result<&str, String> {
    if revision.trim().is_empty() || revision.starts_with('-') || revision.contains(['\0', '\n']) {
        return Err(format!("{revision:?} is not a revision"));
    }
    Ok(revision)
}

/// A line and its faces, added to the lines of a view.
fn add(out: &mut Vec<String>, drawn: Drawn) {
    let spec = drawn.spec();
    out.push(drawn.text);
    out.push(spec);
}

/// A change drawn to read: its header, its description and each file with the lines of
/// its hunks, as lines of text each followed by its faces.
fn show(root: &Path, revision: &str) -> Result<Vec<String>, String> {
    let revision = plain_revision(revision)?;
    let found = changes(root, revision)?;
    let [change] = found.as_slice() else {
        return Err(format!("{revision} is not one change"));
    };
    let option = format!("--revisions={revision}");
    let (about, _) = repository::jj_query(
        root,
        &[
            "log",
            "--no-graph",
            &option,
            "--template=author.name() ++ \" <\" ++ author.email() ++ \">  \" ++ author.timestamp() ++ \"\\x1e\" ++ description",
        ],
    )?;
    let about = String::from_utf8_lossy(&about).into_owned();
    let (author, description) = about.split_once(RECORD).unwrap_or((&about, ""));
    let mut out: Vec<String> = Vec::new();
    add(&mut out, draw_change("Change:   ", "muted", change));
    let mut by = Drawn::default();
    by.put("Author:   ", "muted");
    by.put(author.trim(), "");
    add(&mut out, by);
    add(&mut out, Drawn::default());
    for line in description.trim_end().lines() {
        let mut drawn = Drawn::default();
        drawn.put(&format!("    {line}"), "");
        add(&mut out, drawn);
    }
    if description.trim().is_empty() {
        let mut drawn = Drawn::default();
        drawn.put("    (no description set)", "warning");
        add(&mut out, drawn);
    }
    let (said, _) =
        repository::jj_query(root, &["diff", &format!("--revision={revision}"), "--git"])?;
    let diff = read_diff(&String::from_utf8_lossy(&said));
    for (path, file, added, removed) in diff.iter().take(MOST_FILES) {
        add(&mut out, Drawn::default());
        let how = match (&file.old, &file.new) {
            (None, Some(_)) => "added",
            (Some(_), None) => "deleted",
            _ => "modified",
        };
        let mut head = Drawn::default();
        head.put(&format!("▾ {how:<9}  {path}"), "diff-heading");
        if added != "-" {
            head.put(&format!("  +{added} −{removed}"), "muted");
        }
        add(&mut out, head);
        if file.binary {
            let mut note = Drawn::default();
            note.put("    (binary file)", "muted");
            add(&mut out, note);
        }
        for hunk in &file.hunks {
            let mut header = Drawn::default();
            header.put(&format!("  {}", hunk.header), "diff-heading");
            add(&mut out, header);
            let lines: Vec<String> = hunk
                .lines
                .iter()
                .map(|line| format!("{}{}", line.kind, line.text))
                .collect();
            let mut drawn = hunk_draw(path, &lines).into_iter();
            while let (Some(text), Some(spec)) = (drawn.next(), drawn.next()) {
                out.push(text);
                out.push(spec);
            }
        }
    }
    Ok(out)
}

/// The operations, newest first: id, how long ago, what was done, by whom and "1" for the
/// one the repository is at.
fn operations(root: &Path, limit: usize) -> Result<Vec<Vec<String>>, String> {
    let count = format!("--limit={}", limit.clamp(1, MOST_LOG));
    let (said, _) = repository::jj_query(
        root,
        &[
            "operation",
            "log",
            "--no-graph",
            &count,
            "--template=id.short(12) ++ \"\\x1f\" ++ time.start().ago() ++ \"\\x1f\" ++ description.first_line() ++ \"\\x1f\" ++ user ++ \"\\x1f\" ++ if(current_operation, \"1\", \"0\") ++ \"\\x1e\"",
        ],
    )?;
    Ok(parse_operations(&String::from_utf8_lossy(&said)))
}

fn parse_operations(text: &str) -> Vec<Vec<String>> {
    text.split(RECORD)
        .filter_map(|record| {
            let fields: Vec<String> = record
                .trim_start_matches('\n')
                .split(FIELD)
                .map(str::to_owned)
                .collect();
            (fields.len() == 5).then_some(fields)
        })
        .map(|mut fields| {
            fields[2] = shorten_ids(&fields[2]);
            fields
        })
        .collect()
}

/// A description with each commit id of 40 hex digits or more cut to 12, the length an id
/// has everywhere else on screen: the operation log reads a line, not a hash.
fn shorten_ids(text: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.len() >= 40 {
            out.push_str(&run[..12]);
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in text.chars() {
        if c.is_ascii_hexdigit() {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// The bookmarks, local and of remotes, as name, remote ("" for a local one), "1" if it
/// follows its remote one, and where it is (the start of a commit id, "" if it is in
/// conflict or gone). The remote Git keeps for itself is left out.
fn bookmarks(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let (said, _) = repository::jj_query(
        root,
        &[
            "bookmark",
            "list",
            "--all-remotes",
            "--template=name ++ \"\\x1f\" ++ remote ++ \"\\x1f\" ++ if(tracked, \"1\", \"0\") ++ \"\\x1f\" ++ if(present, \"1\", \"0\") ++ \"\\x1f\" ++ if(normal_target, normal_target.commit_id().short(8), \"\") ++ \"\\x1e\"",
        ],
    )?;
    Ok(parse_bookmarks(&String::from_utf8_lossy(&said)))
}

fn parse_bookmarks(text: &str) -> Vec<Vec<String>> {
    text.split(RECORD)
        .filter_map(|record| {
            let fields: Vec<&str> = record.trim_start_matches('\n').split(FIELD).collect();
            let [name, remote, tracked, present, target] = fields.as_slice() else {
                return None;
            };
            // Gone locally and not on a remote either, or only Git's own copy.
            if *remote == "git" || (*present == "0" && remote.is_empty()) {
                return None;
            }
            Some(vec![
                (*name).to_owned(),
                (*remote).to_owned(),
                (*tracked).to_owned(),
                (*target).to_owned(),
            ])
        })
        .collect()
}

/// The workspaces: name, the start of the change it is at, of its commit and its
/// description's first line.
fn workspaces(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let (said, _) = repository::jj_query(
        root,
        &[
            "workspace",
            "list",
            "--template=name ++ \"\\x1f\" ++ target.change_id().short(8) ++ \"\\x1f\" ++ target.commit_id().short(8) ++ \"\\x1f\" ++ target.description().first_line() ++ \"\\x1e\"",
        ],
    )?;
    Ok(String::from_utf8_lossy(&said)
        .split(RECORD)
        .filter_map(|record| {
            let fields: Vec<String> = record
                .trim_start_matches('\n')
                .split(FIELD)
                .map(str::to_owned)
                .collect();
            (fields.len() == 4).then_some(fields)
        })
        .collect())
}

/// The remotes: name and address, as `jj git remote list` prints them, without a user or
/// a password in the address.
fn remotes(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let (said, _) = repository::jj_query(root, &["git", "remote", "list"])?;
    Ok(String::from_utf8_lossy(&said)
        .lines()
        .filter_map(|line| {
            let (name, address) = line.split_once(' ')?;
            Some(vec![
                name.to_owned(),
                crate::vcremote::strip_userinfo(address.trim()),
            ])
        })
        .collect())
}

/// The whole description of a change, for the message to be written.
fn description(root: &Path, revision: &str) -> Result<String, String> {
    let option = format!("--revisions={}", plain_revision(revision)?);
    let (said, _) = repository::jj_query(
        root,
        &["log", "--no-graph", &option, "--template=description"],
    )?;
    Ok(String::from_utf8_lossy(&said).trim_end().to_owned())
}

/// What a push would do, from `jj git push --dry-run`.
#[derive(Debug, PartialEq, Eq)]
struct Move {
    /// "add", "forward", "backward", "sideways" or "delete".
    kind: &'static str,
    name: String,
    from: String,
    to: String,
}

/// The remote a dry run says, the bookmark moves it lists and the warnings it gave.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    remote: String,
    moves: Vec<Move>,
    notes: Vec<String>,
}

/// Reads what `jj git push --dry-run` says: "Changes to push to origin:", then a line
/// `bookmark: name [add to ID]`, `[move forward from A to B]` (or backward, or sideways)
/// or `[delete from ID]` for each, and warnings of what it will not push.
fn parse_plan(text: &str) -> Plan {
    let mut plan = Plan::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(remote) = trimmed
            .strip_prefix("Changes to push to ")
            .and_then(|rest| rest.strip_suffix(':'))
        {
            plan.remote = remote.to_owned();
        } else if let Some(rest) = trimmed
            .strip_prefix("bookmark: ")
            .or_else(|| trimmed.strip_prefix("tag: "))
        {
            let Some((name, what)) = rest.rsplit_once(" [") else {
                continue;
            };
            let what = what.trim_end_matches(']');
            let words: Vec<&str> = what.split(' ').collect();
            let found = match words.as_slice() {
                ["add", "to", to] => Some(("add", "", *to)),
                ["delete", "from", from] => Some(("delete", *from, "")),
                ["move", how, "from", from, "to", to] => {
                    let kind = match *how {
                        "forward" => "forward",
                        "backward" => "backward",
                        _ => "sideways",
                    };
                    Some((kind, *from, *to))
                }
                _ => None,
            };
            if let Some((kind, from, to)) = found {
                plan.moves.push(Move {
                    kind,
                    name: name.to_owned(),
                    from: from.to_owned(),
                    to: to.to_owned(),
                });
            }
        } else if trimmed.starts_with("Warning:")
            || trimmed.starts_with("Error:")
            || trimmed.starts_with("Hint:")
        {
            plan.notes.push(trimmed.to_owned());
        }
    }
    plan
}

/// A name of a bookmark or a workspace as a word: not empty, not an option, with no
/// control character.
fn plain_name(name: &str) -> Result<&str, String> {
    if name.trim().is_empty()
        || name.starts_with('-')
        || name.starts_with('@')
        || name.chars().any(char::is_control)
    {
        return Err(format!("{name:?} is not a name"));
    }
    Ok(name)
}

/// What a push would move, asked for the bookmark `bookmark` ("" for what Jujutsu would
/// push, "--all" for every bookmark), to `remote` (one of the repository's, "" for its
/// own default): rows of "remote", the name; "move", how it moves (add, forward,
/// backward, sideways or delete), the bookmark, where from and where to; "note", a line
/// Jujutsu said; and "rewrite" when a move replaces commits the remote has (backward,
/// sideways or delete), which is asked about harder.
fn push_plan(root: &Path, remote: &str, bookmark: &str) -> Result<Vec<Vec<String>>, String> {
    refuse_programs(root)?;
    let mut arguments = vec!["git".to_owned(), "push".to_owned(), "--dry-run".to_owned()];
    arguments.extend(remote_arguments(root, remote)?);
    match bookmark {
        "" => {}
        "--all" => arguments.push("--all".to_owned()),
        name => arguments.push(format!("--bookmark={}", plain_name(name)?)),
    }
    // As the push will run: with the user's configuration, after the snapshot that every
    // writing command takes, so that the question is about what will be pushed.
    let mut question = repository::jj(root, false);
    question.args(&arguments);
    let (said, said_on_errors) = repository::run_full(
        question,
        1 << 20,
        std::time::Duration::from_secs(60),
        &crate::tasks::wanted,
    )?;
    let text = format!("{}\n{said_on_errors}", String::from_utf8_lossy(&said));
    let plan = parse_plan(&text);
    let mut rows = vec![vec!["remote".to_owned(), plan.remote.clone()]];
    for one in &plan.moves {
        rows.push(vec![
            "move".to_owned(),
            one.kind.to_owned(),
            one.name.clone(),
            one.from.clone(),
            one.to.clone(),
        ]);
    }
    for note in &plan.notes {
        rows.push(vec![
            "note".to_owned(),
            crate::vcremote::strip_userinfo(note),
        ]);
    }
    if plan
        .moves
        .iter()
        .any(|one| matches!(one.kind, "backward" | "sideways" | "delete"))
    {
        rows.push(vec!["rewrite".to_owned()]);
    }
    Ok(rows)
}

/// `--remote name` for a remote of the repository's own, or nothing for its default.
fn remote_arguments(root: &Path, remote: &str) -> Result<Vec<String>, String> {
    if remote.is_empty() {
        return Ok(Vec::new());
    }
    if remotes(root)?.iter().any(|one| one[0] == remote) {
        Ok(vec![format!("--remote={remote}")])
    } else {
        Err(format!("{remote} is not a remote of this repository"))
    }
}

/// Why a command that reaches a remote must not run, if the repository's own settings
/// name a program Jujutsu or Git would run to reach it: those of the Git repository that
/// backs it, read from its file (never by running Git), and a Git program or a signing
/// program of the repository's Jujutsu configuration. The user's own settings are theirs.
fn refuse_programs(root: &Path) -> Result<(), String> {
    let backing = if root.join(".git").is_dir() {
        root.join(".git/config")
    } else {
        root.join(".jj/repo/store/git/config")
    };
    if let Ok(text) = std::fs::read_to_string(&backing) {
        // What an include brings in is not read here, so it is not trusted.
        let included = text
            .lines()
            .any(|line| line.trim().to_lowercase().starts_with("[include"));
        if let Some(why) = program_in_git_config(&text).or(included.then(|| "include".to_owned())) {
            return Err(format!(
                "This repository's own settings name a program Git would run to reach a remote ({why}): do it in a terminal, or keep that setting in your own Git config"
            ));
        }
    }
    // The repository's own Jujutsu configuration, which is kept beside the user's.
    if let Ok((path, _)) = repository::jj_query(root, &["config", "path", "--repo"])
        && let Ok(text) = std::fs::read_to_string(String::from_utf8_lossy(&path).trim())
        && let Some(why) = ["executable-path", "program", "ssh-command"]
            .into_iter()
            .find(|word| text.contains(word))
    {
        return Err(format!(
            "This repository's Jujutsu settings name a program ({why}) that would be run to reach a remote: do it in a terminal, or keep that setting in your own configuration"
        ));
    }
    Ok(())
}

/// A setting of a Git config file (`[section "sub"]`, then `key = value`) that names a
/// program for a remote, as `vcremote` says: its name as `section.sub.key`.
fn program_in_git_config(text: &str) -> Option<String> {
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(head) = line
            .strip_prefix('[')
            .and_then(|rest| rest.split(']').next())
        {
            section = match head.split_once(' ') {
                Some((name, sub)) => format!("{name}.{}", sub.trim().trim_matches('"')),
                None => head.to_owned(),
            };
        } else if let Some((key, value)) = line.split_once('=') {
            let name = format!("{section}.{}", key.trim());
            if let Some(found) = crate::vcremote::names_remote_program(&name) {
                return Some(found);
            }
            // A URL that runs a program.
            if section.to_lowercase().starts_with("url.")
                && key.trim().to_lowercase().ends_with("insteadof")
                && value.trim().starts_with("ext::")
            {
                return Some(name);
            }
        }
    }
    None
}

/// The arguments of the verbs that change a repository, built after checking each name
/// and revision. The message of a change is one argument, `--message=text`, so that no
/// shell and no option can take it.
fn arguments(root: &Path, verb: &str, args: &[String]) -> Result<(Vec<String>, String), String> {
    let at = |index: usize| args.get(index).map_or("", String::as_str);
    let revision = |index: usize| plain_revision(at(index)).map(str::to_owned);
    let mut out: Vec<String> = Vec::new();
    #[allow(clippy::needless_late_init)]
    let shown: String;
    match verb {
        "describe" => {
            // The revision is an argument, not an option, in Jujutsu's describe.
            out.extend(["describe".to_owned(), format!("--message={}", at(1))]);
            out.extend(["--".to_owned(), revision(0)?]);
            shown = format!("jj describe {}", at(0));
        }
        "new" => {
            out.push("new".to_owned());
            if !at(0).is_empty() {
                out.push(revision(0)?);
            }
            if !at(1).is_empty() {
                out.push(format!("--message={}", at(1)));
            }
            shown = format!("jj new {}", at(0)).trim_end().to_owned();
        }
        "squash" => {
            // From a change into another (the parent if none is named), with the files
            // that were chosen, or all of them; the message of what takes it is kept.
            out.extend(["squash".to_owned(), format!("--from={}", revision(0)?)]);
            let into = if at(1).is_empty() {
                format!("{}-", at(0))
            } else {
                at(1).to_owned()
            };
            out.push(format!("--into={}", plain_revision(&into)?));
            // The message of the change that takes it is kept, when both have one: Jujutsu
            // would otherwise ask for a new one in an editor.
            let described = |revision: &str| {
                description(root, revision).is_ok_and(|text| !text.trim().is_empty())
            };
            if described(at(0)) && described(&into) {
                out.push("--use-destination-message".to_owned());
            }
            let paths = args.get(2..).unwrap_or_default();
            if !paths.is_empty() {
                out.push("--".to_owned());
                for path in paths {
                    out.push(fileset(crate::vcs::inside(path)?));
                }
            }
            shown = format!("jj squash {} into {into}", at(0));
        }
        "split" => {
            // The files named go into a change of their own, below what is left.
            if args.len() < 3 {
                return Err("Choose the files to split off".to_owned());
            }
            out.extend(["split".to_owned(), format!("--revision={}", revision(0)?)]);
            out.push(format!("--message={}", at(1)));
            out.push("--".to_owned());
            for path in &args[2..] {
                out.push(fileset(crate::vcs::inside(path)?));
            }
            shown = format!("jj split {} ({} files)", at(0), args.len() - 2);
        }
        "resolve" => {
            // One conflicted file, in Vyne's merge editor: (path base left right). The tool
            // is given here, on the command line, and nowhere in anyone's configuration.
            let path = crate::vcs::inside(at(0))?;
            out.extend(["resolve".to_owned(), "--tool=vyne".to_owned()]);
            out.extend(tool_settings(&[
                "mergetool",
                "$base",
                "$left",
                "$right",
                "$output",
            ])?);
            out.extend(["--".to_owned(), fileset(path)]);
            shown = format!("jj resolve {path}");
        }
        "split-edit" | "squash-edit" => {
            // The lines, hunks, items and files of a change, chosen in Vyne's diff editor:
            // the first change of a split has no message (the second keeps the description),
            // and a squash keeps the message of what takes it.
            let rev = revision(0)?;
            if verb == "split-edit" {
                out.extend([
                    "split".to_owned(),
                    "--interactive".to_owned(),
                    "--tool=vyne".to_owned(),
                ]);
                out.extend([format!("--revision={rev}"), "--message=".to_owned()]);
            } else {
                out.extend([
                    "squash".to_owned(),
                    "--interactive".to_owned(),
                    "--tool=vyne".to_owned(),
                ]);
                out.extend([
                    format!("--from={rev}"),
                    format!("--into={}", plain_revision(&format!("{rev}-"))?),
                ]);
                out.push("--use-destination-message".to_owned());
            }
            out.extend(
                tool_settings(&["diffedit", "$left", "$right"])?
                    .into_iter()
                    .map(|setting| setting.replace("merge-args", "edit-args")),
            );
            shown = format!("jj {} -i {rev}", verb.trim_end_matches("-edit"));
        }
        "edit" => {
            out.extend(["edit".to_owned(), revision(0)?]);
            shown = format!("jj edit {}", at(0));
        }
        "abandon" => {
            out.extend(["abandon".to_owned(), revision(0)?]);
            shown = format!("jj abandon {}", at(0));
        }
        "bookmark-create" => {
            let name = plain_name(at(0))?;
            out.extend(["bookmark".to_owned(), "create".to_owned()]);
            out.extend([
                format!("--revision={}", revision(1)?),
                "--".to_owned(),
                name.to_owned(),
            ]);
            shown = format!("jj bookmark create {name} {}", at(1));
        }
        "bookmark-move" => {
            // Moved where the user chose, backwards too: the move is undone by `u`.
            let name = plain_name(at(0))?;
            out.extend([
                "bookmark".to_owned(),
                "move".to_owned(),
                "--allow-backwards".to_owned(),
            ]);
            out.extend([
                format!("--to={}", revision(1)?),
                "--".to_owned(),
                name.to_owned(),
            ]);
            shown = format!("jj bookmark move {name} --to {}", at(1));
        }
        "bookmark-delete" | "bookmark-track" | "bookmark-untrack" => {
            let name = plain_name(at(0))?;
            let word = verb.trim_start_matches("bookmark-");
            out.extend([
                "bookmark".to_owned(),
                word.to_owned(),
                "--".to_owned(),
                name.to_owned(),
            ]);
            shown = format!("jj bookmark {word} {name}");
        }
        "workspace-add" => {
            let path = at(0);
            if path.is_empty() || path.starts_with('-') || path.contains(['\0', '\n']) {
                return Err(format!("{path:?} is not a place for a workspace"));
            }
            let place = Path::new(path);
            let place = if place.is_absolute() {
                place.to_path_buf()
            } else {
                root.join(place)
            };
            if place
                .components()
                .any(|part| part.as_os_str() == ".jj" || part.as_os_str() == ".git")
            {
                return Err("A workspace does not go inside .jj or .git".to_owned());
            }
            out.extend(["workspace".to_owned(), "add".to_owned()]);
            if !at(1).is_empty() {
                out.push(format!("--name={}", plain_name(at(1))?));
            }
            out.extend(["--".to_owned(), place.to_string_lossy().into_owned()]);
            shown = format!("jj workspace add {}", place.display());
        }
        "rebase" => {
            // (source-mode revision destination-mode destination): the change alone (r), with
            // its descendants (s) or its whole branch (b), onto (d), after (A) or before (B).
            let source = match at(0) {
                "r" => "--revisions",
                "s" => "--source",
                "b" => "--branch",
                other => return Err(format!("{other:?} is not a way to choose what moves")),
            };
            let place = match at(2) {
                "d" => "--destination",
                "A" => "--insert-after",
                "B" => "--insert-before",
                other => return Err(format!("{other:?} is not a place to rebase to")),
            };
            out.extend([
                "rebase".to_owned(),
                format!("{source}={}", plain_revision(at(1))?),
                format!("{place}={}", plain_revision(at(3))?),
            ]);
            shown = format!("jj rebase {source} {} {place} {}", at(1), at(3));
        }
        "workspace-forget" => {
            out.extend([
                "workspace".to_owned(),
                "forget".to_owned(),
                "--".to_owned(),
                plain_name(at(0))?.to_owned(),
            ]);
            shown = format!("jj workspace forget {}", at(0));
        }
        "git-fetch" => {
            refuse_programs(root)?;
            out.extend(["git".to_owned(), "fetch".to_owned()]);
            let remote = remote_arguments(root, at(0))?;
            if remote.is_empty() {
                out.push("--all-remotes".to_owned());
            }
            out.extend(remote);
            shown = format!("jj git fetch {}", at(0)).trim_end().to_owned();
        }
        "git-push" => {
            // Only the bookmarks the question named, by name: what was shown is what moves.
            refuse_programs(root)?;
            out.extend(["git".to_owned(), "push".to_owned()]);
            out.extend(remote_arguments(root, at(0))?);
            let names = args.get(1..).unwrap_or_default();
            if names.is_empty() {
                return Err("Choose the bookmarks to push".to_owned());
            }
            for name in names {
                out.push(format!("--bookmark={}", plain_name(name)?));
            }
            shown = format!("jj git push {}", args.join(" "))
                .trim_end()
                .to_owned();
        }
        "undo" => {
            out.push("undo".to_owned());
            shown = "jj undo".to_owned();
        }
        "op-restore" => {
            let id = at(0);
            if id.len() < 4 || id.len() > 128 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("{id:?} is not an operation"));
            }
            out.extend(["operation".to_owned(), "restore".to_owned(), id.to_owned()]);
            shown = format!("jj operation restore {id}");
        }
        _ => return Err(format!("{verb} is not something to run")),
    }
    Ok((out, shown))
}

/// A change as a split names it: the first eight characters of its id, how many of them
/// tell it from every other, and the first line of its description.
fn change_line(root: &Path, revision: &str) -> Result<Vec<String>, String> {
    let change = changes(root, plain_revision(revision)?)?
        .into_iter()
        .next()
        .ok_or_else(|| format!("{revision} is not a change"))?;
    Ok(vec![
        change.id.chars().take(8).collect(),
        change.unique.min(8).to_string(),
        change.description,
    ])
}

/// A TOML string.
fn toml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The program that is Vyne's command line: the running `vyne`, or the one beside the
/// running program if that is another of Vyne's (the window's).
pub(crate) fn vyne_program() -> Result<String, String> {
    let me = std::env::current_exe()
        .map_err(|error| format!("cannot find the running vyne: {error}"))?;
    let program = match me.parent().map(|directory| directory.join("vyne")) {
        Some(beside) if me.file_name().is_some_and(|name| name != "vyne") && beside.is_file() => {
            beside
        }
        _ => me,
    };
    program
        .into_os_string()
        .into_string()
        .map_err(|_| "the path of vyne is not text".to_owned())
}

/// The settings that make `vyne` Jujutsu's tool of that name for one run: its program and
/// the arguments it is given (`merge-args` here, which a diff editor's caller renames).
fn tool_settings(arguments: &[&str]) -> Result<Vec<String>, String> {
    let list: Vec<String> = arguments.iter().map(|word| toml_string(word)).collect();
    Ok(vec![
        format!(
            "--config=merge-tools.vyne.program={}",
            toml_string(&vyne_program()?)
        ),
        format!("--config=merge-tools.vyne.merge-args=[{}]", list.join(", ")),
    ])
}

/// What the run of a verb tells `vyne mergetool` and `vyne diffedit`, which Jujutsu starts:
/// where the editor is (the socket of this server) and what the run is for, as `name=value`
/// for `env`. Nothing is put in anyone's configuration.
fn tool_environment(root: &Path, verb: &str, args: &[String]) -> Vec<String> {
    let at = |index: usize| args.get(index).map_or("", String::as_str);
    let one = |text: &str| text.replace(['\n', '\r'], " ");
    let mut sets = Vec::new();
    if matches!(verb, "git-fetch" | "git-push") {
        // After the settings of the run, which turn the askpass off: the later one holds.
        sets.extend(crate::vcaskpass::environment());
    }
    if matches!(verb, "resolve" | "split-edit" | "squash-edit") {
        if let Some(socket) = SOCKET.get() {
            sets.push(format!("VYNE_SOCKET={}", socket.display()));
        }
        sets.push(format!("VYNE_JJ_ROOT={}", root.display()));
    }
    match verb {
        "resolve" => {
            sets.push(format!("VYNE_JJ_PATH={}", one(at(0))));
            sets.push(format!(
                "VYNE_JJ_LABELS={}\n{}\n{}",
                one(at(1)),
                one(at(2)),
                one(at(3))
            ));
        }
        "split-edit" | "squash-edit" => {
            sets.push(format!("VYNE_JJ_VERB={}", verb.trim_end_matches("-edit")));
            sets.push(format!("VYNE_JJ_REV={}", one(at(0))));
        }
        _ => {}
    }
    sets
}

/// The socket of the server this script runs in, if it was started on one.
static SOCKET: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The socket of the server, if it has been noted.
pub(crate) fn noted_socket() -> Option<std::path::PathBuf> {
    SOCKET.get().cloned()
}

/// Notes the socket of the server, for the runs of Jujutsu that start `vyne` again.
pub fn note_socket(path: &Path) {
    let _ = SOCKET.set(path.to_path_buf());
}

/// The names of the base and of the two sides of a conflicted file, as Jujutsu writes
/// them in the markers of the file (the change's short id and its first line of
/// description), or "base", "left" and "right" for any it does not name.
fn conflict_labels(root: &Path, path: &str) -> Result<Vec<String>, String> {
    let (said, _) = repository::jj_query(
        root,
        &[
            "file",
            "show",
            "--revision=@",
            "--",
            &fileset(crate::vcs::inside(path)?),
        ],
    )?;
    Ok(labels_in(&String::from_utf8_lossy(&said)))
}

/// A label of a marker line, without the commit's own id: `qpvuntsm "text"` for
/// `qpvuntsm 7ba1e0cd "text"`.
fn short_label(label: &str) -> String {
    let label = label.trim();
    let mut words = label.splitn(3, ' ');
    match (words.next(), words.next(), words.next()) {
        (Some(change), Some(commit), Some(rest))
            if commit.len() >= 8 && commit.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            format!("{change} {rest}")
        }
        (Some(change), Some(commit), None)
            if commit.len() >= 8 && commit.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            change.to_owned()
        }
        _ => label.to_owned(),
    }
}

/// The three labels in the first conflict of a file's text with Jujutsu's markers, in the
/// order base, left (first side), right, as `labels` says.
fn labels_in(text: &str) -> Vec<String> {
    let (mut base, mut sides): (Option<String>, Vec<String>) = (None, Vec::new());
    let mut in_conflict = false;
    for line in text.lines() {
        if line.starts_with("<<<<<<<") {
            in_conflict = true;
        } else if in_conflict && line.starts_with(">>>>>>>") {
            break;
        } else if in_conflict {
            if let Some(from) = line.strip_prefix("%%%%%%% diff from:") {
                base = Some(short_label(from));
            } else if line.starts_with('\\')
                && let Some((_, to)) = line.split_once("to:")
            {
                sides.push(short_label(to));
            } else if let Some(side) = line.strip_prefix("+++++++") {
                sides.push(short_label(side));
            } else if let Some(from) = line.strip_prefix("------- ") {
                base = Some(short_label(from));
            }
        }
    }
    let mut sides = sides.into_iter();
    vec![
        base.unwrap_or_else(|| "base".to_owned()),
        sides.next().unwrap_or_else(|| "left".to_owned()),
        sides.next().unwrap_or_else(|| "right".to_owned()),
    ]
}

/// The line that starts a verb: what people read, then the program and arguments that
/// `start-process!` takes, with the environment set by `env`, as `vc-git-command` gives.
fn command(root: &Path, verb: &str, args: &[String]) -> Result<Vec<String>, String> {
    let (rest, shown) = arguments(root, verb, args)?;
    let mut jj = repository::jj(root, false);
    // The command's own arguments follow those that make it safe.
    let mut line = vec![shown, "/usr/bin/env".to_owned()];
    let mut sets = Vec::new();
    for (name, value) in jj.get_envs() {
        match value {
            Some(value) => sets.push(format!(
                "{}={}",
                name.to_string_lossy(),
                value.to_string_lossy()
            )),
            None => line.extend(["-u".to_owned(), name.to_string_lossy().into_owned()]),
        }
    }
    line.extend(sets);
    line.extend(tool_environment(root, verb, args));
    line.push("jj".to_owned());
    if verb == "git-push" {
        jj.arg("--ignore-working-copy");
    }
    jj.args(&rest);
    line.extend(
        jj.get_args()
            .map(|argument| argument.to_string_lossy().into_owned()),
    );
    Ok(line)
}

/// What a verb came to, as `vc-git-summary` says it: its state ("ok" or "failed"), a line
/// saying what it did or why it did not, a hint for the process buffer and its output.
fn summarize(output: &str, code: i64) -> Vec<String> {
    let clean = crate::vcremote::strip_userinfo(output);
    let lines: Vec<&str> = clean
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("Finished")
                && !line.starts_with("Exited with code")
        })
        .collect();
    let said = |prefix: &str| {
        lines
            .iter()
            .find_map(|line| line.strip_prefix(prefix))
            .map(|rest| rest.trim().to_owned())
    };
    let ok = code == 0;
    let summary = if ok {
        lines
            .iter()
            .find(|line| !line.starts_with("Hint:") && !line.starts_with("Warning:"))
            .map_or_else(|| "Done".to_owned(), |line| (*line).to_owned())
    } else {
        said("Error:")
            .or_else(|| lines.last().map(|line| (*line).to_owned()))
            .unwrap_or_else(|| "Failed".to_owned())
    };
    let lower = clean.to_lowercase();
    let hint = if !ok
        && [
            "permission denied",
            "could not read username",
            "authentication failed",
            "terminal prompts disabled",
        ]
        .iter()
        .any(|word| lower.contains(word))
    {
        "credentials"
    } else {
        ""
    };
    vec![
        if ok { "ok" } else { "failed" }.to_owned(),
        summary,
        hint.to_owned(),
        clean,
    ]
}

/// Takes a snapshot of the working copy: the one read that does not ignore it, which
/// records an operation if the files changed.
fn snapshot(root: &Path) -> Result<String, String> {
    let mut run = repository::jj(root, false);
    run.args(["util", "snapshot"]);
    let (_, said) = repository::run_full(
        run,
        1 << 20,
        std::time::Duration::from_secs(60),
        &crate::tasks::wanted,
    )?;
    let said = said.trim();
    Ok(if said.is_empty() {
        "Snapshot taken".to_owned()
    } else {
        said.to_owned()
    })
}

/// Writes a message into the repository's own `.jj` directory, as Git's is written in
/// its own, and returns the path.
fn write_message(root: &Path, text: &str) -> Result<String, String> {
    let path = root.join(".jj/COMMIT_EDITMSG");
    std::fs::write(&path, text).map_err(|error| format!("cannot write the message: {error}"))?;
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "the path is not text".to_owned())
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-jj-status", |root: String| status(absolute(&root)?));
    engine.register_fn(
        "vc-jj-file-hunks",
        |root: String, revision: String, path: String| {
            file_hunks(absolute(&root)?, &revision, &path)
        },
    );
    engine.register_fn("vc-jj-log", |root: String, revset: String, limit: usize| {
        log(absolute(&root)?, &revset, limit)
    });
    engine.register_fn("vc-jj-show", |root: String, revision: String| {
        show(absolute(&root)?, &revision)
    });
    engine.register_fn("vc-jj-operations", |root: String, limit: usize| {
        operations(absolute(&root)?, limit)
    });
    engine.register_fn("vc-jj-bookmarks", |root: String| {
        bookmarks(absolute(&root)?)
    });
    engine.register_fn("vc-jj-workspaces", |root: String| {
        workspaces(absolute(&root)?)
    });
    engine.register_fn("vc-jj-remotes", |root: String| remotes(absolute(&root)?));
    engine.register_fn("vc-jj-description", |root: String, revision: String| {
        description(absolute(&root)?, &revision)
    });
    engine.register_fn(
        "vc-jj-push-plan",
        |root: String, remote: String, bookmark: String| {
            push_plan(absolute(&root)?, &remote, &bookmark)
        },
    );
    engine.register_fn(
        "vc-jj-command",
        |root: String, verb: String, args: Vec<String>| command(absolute(&root)?, &verb, &args),
    );
    engine.register_fn("vc-jj-summary", |output: String, code: i64| {
        summarize(&output, code)
    });
    engine.register_fn("vc-jj-change-line", |root: String, revision: String| {
        change_line(absolute(&root)?, &revision)
    });
    engine.register_fn("vc-jj-conflict-labels", |root: String, path: String| {
        conflict_labels(absolute(&root)?, &path)
    });
    engine.register_fn("vc-jj-take-snapshot", |root: String| {
        snapshot(absolute(&root)?)
    });
    engine.register_fn("vc-jj-write-message", |root: String, text: String| {
        write_message(absolute(&root)?, &text)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of the change template, as jj 0.44 prints it.
    fn line(id: &str, unique: usize, commit: &str, marks: &str, flags: &str, text: &str) -> String {
        let flags: Vec<&str> = flags.split(',').collect();
        format!(
            "{RECORD}{id}{FIELD}{unique}{FIELD}{}{FIELD}{commit}{FIELD}{marks}{FIELD}{}{FIELD}{}{FIELD}{}{FIELD}{}{FIELD}{text}",
            &commit[..8],
            flags[0],
            flags[1],
            flags[2],
            flags[3],
        )
    }

    const WORKING: &str = "skpptqwmmsmyxxmsvuuzrlkkwvuslqqr";
    const SIDE: &str = "qtwsllvpykyrmpooykqoooqnnszysvwk";
    const MAIN: &str = "nlrttnowrwwuoolvtwzvxyuqlupxllwq";

    /// What `jj log -r 'mine() | trunk()'` prints with the template, graph and all.
    fn sample() -> String {
        let commit = "f8bfaeb4aa00bb11cc22dd33ee44ff5566778899";
        [
            format!("@  {}", line(WORKING, 1, commit, "", "0,1,1,0", "")),
            format!(
                "×    {}",
                line(
                    "vqtwpmkkozykpqkollokozzrzstvskmr",
                    1,
                    "97fc0e7f0585aa00bb11cc22dd33ee44ff556677",
                    "",
                    "1,1,0,0",
                    "docs: the M9 plan, agreed"
                )
            ),
            "├─╮".to_owned(),
            format!(
                "│ ○  {}",
                line(
                    SIDE,
                    1,
                    "ce7e8338aa00bb11cc22dd33ee44ff5566778899",
                    "",
                    "0,0,0,0",
                    "wip: merge editor toolbar"
                )
            ),
            format!(
                "○ │  {}",
                line(
                    "kptllnwruyqotxssolrupkkxvsoypytm",
                    1,
                    "31101e59aa00bb11cc22dd33ee44ff5566778899",
                    "m9-git-jj\x1dmain@origin",
                    "0,0,0,0",
                    "feat: the vc status buffer"
                )
            ),
            "├─╯".to_owned(),
            format!(
                "◆  {}",
                line(
                    MAIN,
                    1,
                    "c9a705d4aa00bb11cc22dd33ee44ff5566778899",
                    "main",
                    "0,0,0,0",
                    "feat: scripts/install.sh"
                )
            ),
            "│".to_owned(),
            "~".to_owned(),
        ]
        .join("\n")
            + "\n"
    }

    #[test]
    fn a_change_is_read_from_its_line() {
        let text = sample();
        let first = text.lines().next().unwrap().split_once(RECORD).unwrap().1;
        let change = parse_change(first).unwrap();
        assert_eq!(change.id, WORKING);
        assert_eq!((change.unique, change.short.as_str()), (1, "f8bfaeb4"));
        assert!(change.working && change.empty && !change.conflict && !change.divergent);
        assert_eq!(change.description, "");
        assert!(parse_change("too\x1ffew").is_none());
    }

    #[test]
    fn the_log_keeps_its_graph_and_its_joins() {
        let lines = parse_log(&sample());
        assert_eq!(lines.len(), 9);
        let Line::Node(graph, change) = &lines[4] else {
            panic!("{:?}", lines[4]);
        };
        assert_eq!(graph, "○ │  ");
        assert_eq!(change.bookmarks, ["m9-git-jj", "main@origin"]);
        assert_eq!(lines[2], Line::Link("├─╮".to_owned()));
        assert_eq!(lines[8], Line::Link("~".to_owned()));
        let Line::Node(_, conflicted) = &lines[1] else {
            panic!()
        };
        assert!(conflicted.conflict && conflicted.empty);
    }

    #[test]
    fn a_row_of_the_log_has_the_faces_of_its_parts() {
        let lines = parse_log(&sample());
        let row = log_row(&lines[0], 3);
        assert_eq!(row[0], "node");
        assert_eq!(row[1], "@  skpptqwm f8bfaeb4  (no description set)");
        assert_eq!(row[5], "1");
        // The graph, then the one character that tells the change apart, then the rest.
        assert_eq!(
            row[2],
            "0 3 success 3 4 keyword 4 11 subtle 12 20 muted 22 42 warning"
        );
        let row = log_row(&lines[4], 5);
        assert_eq!(
            row[1],
            "○ │  kptllnwr 31101e59  m9-git-jj main@origin feat: the vc status buffer"
        );
        assert!(row[2].contains("success"));
        let link = log_row(&lines[2], 0);
        assert_eq!(
            (link[0].as_str(), link[1].as_str(), link[2].as_str()),
            ("link", "├─╮", "0 9 muted")
        );
        let conflicted = log_row(&lines[1], 0);
        assert!(
            conflicted[1].contains("conflict  (empty) docs: the M9 plan, agreed"),
            "{}",
            conflicted[1]
        );
        assert!(conflicted[2].contains("error"));
    }

    #[test]
    fn the_unique_prefix_cannot_be_longer_than_the_id_shown() {
        let change = Change {
            id: "abc".to_owned(),
            unique: 30,
            short: "12345678".to_owned(),
            ..Change::default()
        };
        assert_eq!(
            draw_change("", "", &change).text,
            "abc 12345678  (no description set)"
        );
    }

    #[test]
    fn conflicts_are_read_with_their_sides() {
        let said = format!("c.txt{FIELD}2{RECORD}dir/a b.txt{FIELD}3{RECORD}");
        assert_eq!(
            parse_conflicts(&said),
            [("c.txt".to_owned(), 2), ("dir/a b.txt".to_owned(), 3)]
        );
        assert_eq!(sides_word(2), "2-sided");
        assert!(parse_conflicts("").is_empty());
    }

    #[test]
    fn counts_come_from_the_git_form_of_the_diff() {
        // As `jj diff --git` prints it in 0.44.
        let text = "diff --git a/docs/vc.md b/docs/vc.md\nindex 7c88e8a591..832edb818b 100644\n--- a/docs/vc.md\n+++ b/docs/vc.md\n@@ -1,1 +1,2 @@\n # notes\n+JJ is read\n\
                    diff --git a/src/jj.rs b/src/jj.rs\nnew file mode 100644\nindex 0000000000..ea0749e9cd\n--- /dev/null\n+++ b/src/jj.rs\n@@ -0,0 +1,1 @@\n+pub fn jj() {}\n\
                    diff --git a/src/vcs.rs b/src/vcs.rs\nindex 13465cfa23..58fa002b53 100644\n--- a/src/vcs.rs\n+++ b/src/vcs.rs\n@@ -1,4 +1,5 @@\n fn kind() {\n-    git\n+    jj\n }\n keep\n+more\n\
                    diff --git a/gone b/gone\ndeleted file mode 100644\n--- a/gone\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-x\n\
                    diff --git a/pic b/pic\nBinary files a/pic and b/pic differ\n";
        let found = read_diff(text);
        let found: Vec<(&str, &str, &str)> = found
            .iter()
            .map(|(path, _, added, removed)| (path.as_str(), added.as_str(), removed.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("docs/vc.md", "1", "0"),
                ("src/jj.rs", "1", "0"),
                ("src/vcs.rs", "2", "1"),
                ("gone", "0", "1"),
                ("pic", "-", "-")
            ]
        );
    }

    #[test]
    fn operations_and_bookmarks_are_read_from_their_templates() {
        let said = format!(
            "743efbf58b90{FIELD}30 seconds ago{FIELD}snapshot working copy{FIELD}me@host{FIELD}1{RECORD}\naba36bc30d1b{FIELD}2 days ago{FIELD}new empty commit{FIELD}me@host{FIELD}0{RECORD}\n"
        );
        let found = parse_operations(&said);
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0],
            [
                "743efbf58b90",
                "30 seconds ago",
                "snapshot working copy",
                "me@host",
                "1"
            ]
        );
        assert_eq!(found[1][4], "0");
        assert_eq!(
            shorten_ids(
                "create bookmark main pointing to commit 6c96a4308c4bd10c53a861af2c856e303bbb2999"
            ),
            "create bookmark main pointing to commit 6c96a4308c4b"
        );
        assert_eq!(
            shorten_ids("snapshot working copy 3fa2"),
            "snapshot working copy 3fa2"
        );
        // The remote that Git keeps for itself, and a bookmark that is gone, are left out.
        let said = format!(
            "m9-git-jj{FIELD}{FIELD}0{FIELD}0{FIELD}{RECORD}\nm9-git-jj{FIELD}origin{FIELD}1{FIELD}1{FIELD}31101e59{RECORD}\nmain{FIELD}{FIELD}0{FIELD}1{FIELD}c9a705d4{RECORD}\nmain{FIELD}git{FIELD}1{FIELD}1{FIELD}c9a705d4{RECORD}\n"
        );
        assert_eq!(
            parse_bookmarks(&said),
            [
                ["m9-git-jj", "origin", "1", "31101e59"],
                ["main", "", "0", "c9a705d4"]
            ]
        );
    }

    #[test]
    fn a_push_is_read_as_what_it_moves() {
        let said = "Warning: Won't push bookmark newbm: commit 97fc0e7f0585 has conflicts\n  vqtwpmkk 97fc0e7f newbm | (conflict) (empty) docs\n\
                    Changes to push to origin:\n  bookmark: m9-git-jj [add to 31101e59b172]\n  bookmark: a b [move forward from 111111111111 to 222222222222]\n  bookmark: c [move sideways from 33 to 44]\n  bookmark: d [move backward from 55 to 66]\nDry-run requested, not pushing.\n";
        let plan = parse_plan(said);
        assert_eq!(plan.remote, "origin");
        let moves: Vec<(&str, &str, &str, &str)> = plan
            .moves
            .iter()
            .map(|one| {
                (
                    one.kind,
                    one.name.as_str(),
                    one.from.as_str(),
                    one.to.as_str(),
                )
            })
            .collect();
        assert_eq!(
            moves,
            [
                ("add", "m9-git-jj", "", "31101e59b172"),
                ("forward", "a b", "111111111111", "222222222222"),
                ("sideways", "c", "33", "44"),
                ("backward", "d", "55", "66"),
            ]
        );
        assert_eq!(plan.notes.len(), 1);
        assert!(plan.notes[0].starts_with("Warning: Won't push bookmark newbm"));
        assert_eq!(parse_plan("Nothing changed.\n"), Plan::default());
        // Jujutsu's word for a bookmark taken off a remote.
        let gone = parse_plan(&format!(
            "Changes to push to origin:\n  bookmark: e [{} from 77]\n",
            "delete"
        ));
        assert_eq!(gone.moves[0].kind, "delete");
        assert_eq!(gone.moves[0].from, "77");
    }

    #[test]
    fn settings_that_run_a_program_for_a_remote_are_found_in_a_git_config() {
        let config = "[core]\n\trepositoryformatversion = 0\n[remote \"origin\"]\n\turl = /x\n\treceivepack = /bin/evil\n";
        assert_eq!(
            program_in_git_config(config).as_deref(),
            Some("remote.origin.receivepack")
        );
        assert_eq!(
            program_in_git_config("[core]\n\tsshCommand = ssh -o x\n").as_deref(),
            Some("core.sshCommand")
        );
        assert!(
            program_in_git_config("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = /x\n")
                .is_none()
        );
        assert!(program_in_git_config("[url \"b:\"]\n\tinsteadOf = ext::sh -c x\n").is_some());
    }

    #[test]
    fn verbs_are_built_from_checked_names_and_never_take_a_message_for_an_option() {
        let root = Path::new("/nonexistent/repo");
        let make = |verb: &str, args: &[&str]| {
            let args: Vec<String> = args.iter().map(|one| (*one).to_owned()).collect();
            arguments(root, verb, &args)
        };
        let (rest, shown) = make("describe", &["xkqlzmnv", "--evil\nline"]).unwrap();
        assert_eq!(
            rest,
            ["describe", "--message=--evil\nline", "--", "xkqlzmnv"]
        );
        assert_eq!(shown, "jj describe xkqlzmnv");
        assert!(make("describe", &["-x", "m"]).is_err());
        assert!(make("edit", &["a\nb"]).is_err());
        assert_eq!(make("new", &["", ""]).unwrap().0, ["new"]);
        let squash = make("squash", &["xk", "", "src/a b.rs"]).unwrap().0;
        assert_eq!(
            squash,
            [
                "squash",
                "--from=xk",
                "--into=xk-",
                "--",
                "root-file:\"src/a b.rs\""
            ]
        );
        assert!(make("squash", &["xk", "", "../x"]).is_err());
        assert!(make("split", &["xk", "msg"]).is_err());
        assert_eq!(
            make("split", &["xk", "msg", "a.rs"]).unwrap().0,
            [
                "split",
                "--revision=xk",
                "--message=msg",
                "--",
                "root-file:\"a.rs\""
            ]
        );
        assert_eq!(
            make("bookmark-move", &["b", "xk"]).unwrap().0,
            [
                "bookmark",
                "move",
                "--allow-backwards",
                "--to=xk",
                "--",
                "b"
            ]
        );
        assert!(make("bookmark-create", &["-b", "xk"]).is_err());
        assert!(make("op-restore", &["zz"]).is_err());
        assert_eq!(
            make("op-restore", &["8e4ec12faeab"]).unwrap().0[2],
            "8e4ec12faeab"
        );
        assert!(make("workspace-add", &["../x/.jj/y"]).is_err());
        assert_eq!(
            make("rebase", &["s", "xk", "A", "yz"]).unwrap().0,
            ["rebase", "--source=xk", "--insert-after=yz"]
        );
        assert!(make("rebase", &["x", "xk", "d", "yz"]).is_err());
        assert!(make("rebase", &["r", "-xk", "d", "yz"]).is_err());
        assert!(make("rebase", &["r", "xk", "d", "y\nz"]).is_err());
        assert!(make("not-a-verb", &[]).is_err());
    }

    #[test]
    fn a_verb_is_summarized_by_what_jj_said() {
        let ok = summarize(
            "Working copy  (@) now at: xk 3f2a (empty) new\nParent commit (@-)      : tl a41c m\n",
            0,
        );
        assert_eq!(ok[0], "ok");
        assert!(ok[1].starts_with("Working copy  (@) now at"));
        let bad = summarize("Error: Revision `zz` doesn't exist\nHint: x\n", 1);
        assert_eq!(bad[..3], ["failed", "Revision `zz` doesn't exist", ""]);
        let key = summarize(
            "Error: Git process failed: Permission denied (publickey)\n",
            1,
        );
        assert_eq!(key[2], "credentials");
        assert_eq!(summarize("", 0)[1], "Done");
    }

    #[test]
    fn a_file_is_named_to_a_fileset_exactly() {
        assert_eq!(fileset("a/b.rs"), "root-file:\"a/b.rs\"");
        assert_eq!(fileset("q\"u\\x"), "root-file:\"q\\\"u\\\\x\"");
    }

    #[test]
    fn the_tool_of_resolve_and_the_diff_editor_is_given_on_the_command_line() {
        let root = Path::new("/work/repo");
        let said = |verb: &str, args: &[&str]| {
            let args: Vec<String> = args.iter().map(|word| (*word).to_owned()).collect();
            arguments(root, verb, &args).unwrap().0
        };
        let resolve = said("resolve", &["src/a.rs", "base", "left", "right"]);
        assert_eq!(resolve[0], "resolve");
        assert!(resolve.contains(&"--tool=vyne".to_owned()));
        assert!(
            resolve
                .iter()
                .any(|word| word.starts_with("--config=merge-tools.vyne.program=\"/"))
        );
        assert!(resolve.contains(
            &"--config=merge-tools.vyne.merge-args=[\"mergetool\", \"$base\", \"$left\", \"$right\", \"$output\"]".to_owned()
        ));
        assert_eq!(resolve[resolve.len() - 2], "--");
        let split = said("split-edit", &["@"]);
        assert_eq!(&split[..3], ["split", "--interactive", "--tool=vyne"]);
        assert!(split.contains(&"--message=".to_owned()));
        assert!(split.contains(
            &"--config=merge-tools.vyne.edit-args=[\"diffedit\", \"$left\", \"$right\"]".to_owned()
        ));
        let squash = said("squash-edit", &["@"]);
        assert_eq!(&squash[..3], ["squash", "--interactive", "--tool=vyne"]);
        assert!(squash.contains(&"--into=@-".to_owned()));
        // A path or a revision that is not one is refused, and nothing is put in a configuration.
        assert!(arguments(root, "resolve", &["../x".to_owned()]).is_err());
        assert!(arguments(root, "split-edit", &["--evil".to_owned()]).is_err());
        let env = tool_environment(
            root,
            "resolve",
            &[
                "a\nb".to_owned(),
                "x".to_owned(),
                "y".to_owned(),
                "z".to_owned(),
            ],
        );
        assert!(env.contains(&"VYNE_JJ_PATH=a b".to_owned()), "{env:?}");
        assert!(env.contains(&"VYNE_JJ_LABELS=x\ny\nz".to_owned()));
        assert!(tool_environment(root, "undo", &[]).is_empty());
    }

    #[test]
    fn the_sides_of_a_conflict_are_named_as_jujutsu_names_them() {
        let diff = "a\n<<<<<<< conflict 1 of 1\n%%%%%%% diff from: plpkktxw 229c11d6 \"base\"\n\\\\\\\\\\\\\\        to: wkptsyol 9db169d5 \"left one\"\n-b\n+L\n+++++++ uwwnxoox 9d3ca22d \"right\"\nR\n>>>>>>> conflict 1 of 1 ends\nc\n";
        assert_eq!(
            labels_in(diff),
            [
                "plpkktxw \"base\"",
                "wkptsyol \"left one\"",
                "uwwnxoox \"right\""
            ]
        );
        let snapshot = "<<<<<<< conflict 1 of 1\n+++++++ aaaaaaaa 11111111 \"ours\"\nA\n------- bbbbbbbb 22222222 \"base\"\nB\n+++++++ cccccccc 33333333\nC\n>>>>>>> end\n";
        assert_eq!(
            labels_in(snapshot),
            ["bbbbbbbb \"base\"", "aaaaaaaa \"ours\"", "cccccccc"]
        );
        assert_eq!(labels_in("no markers\n"), ["base", "left", "right"]);
    }
}
