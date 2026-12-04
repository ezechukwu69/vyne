//! The Git log with its commit graph, and the four things done from a commit (M9, G6).
//! `git log` is run with a fixed format, read a page at a time, and the graph is laid out
//! here: one line of box characters for each commit, so that any client draws it. The
//! parsing and the layout are functions of text, tested alone. See `docs/site/vc.md`.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vcs::{full, inside, resolve, revision};

/// The faces lanes are drawn in, one after the other.
const LANE_FACES: [&str; 6] = ["success", "info", "keyword", "warning", "type", "number"];

/// The width in characters of the refs and the subject together, and of the author.
const SUBJECT_WIDTH: usize = 72;
const AUTHOR_WIDTH: usize = 16;

/// How long a change to the repository may take before it is stopped: long, as a
/// checkout of a large tree is, and never stopped by the task that asked going away.
const ACT_PATIENCE: Duration = Duration::from_secs(300);

#[derive(Debug, PartialEq, Eq)]
struct Commit {
    hash: String,
    parents: Vec<String>,
    author: String,
    time: i64,
    /// Each ref as a letter and its name: `H` the branch HEAD is on, `D` a detached
    /// HEAD, `l` a branch, `r` a remote branch and `t` a tag.
    refs: Vec<(char, String)>,
    subject: String,
}

/// The refs `%D` lists with `--decorate=full`, as `parse_log` keeps them.
fn parse_refs(text: &str) -> Vec<(char, String)> {
    let mut refs = Vec::new();
    for word in text.split(", ").filter(|word| !word.is_empty()) {
        let (head, word) = match word.strip_prefix("HEAD -> ") {
            Some(rest) => (true, rest),
            None => (false, word),
        };
        if word == "HEAD" {
            refs.push(('D', "HEAD".to_owned()));
        } else if let Some(name) = word.strip_prefix("tag: refs/tags/") {
            refs.push(('t', name.to_owned()));
        } else if let Some(name) = word.strip_prefix("refs/heads/") {
            refs.push((if head { 'H' } else { 'l' }, name.to_owned()));
        } else if let Some(name) = word.strip_prefix("refs/remotes/")
            && !name.ends_with("/HEAD")
        {
            refs.push(('r', name.to_owned()));
        }
        // Other refs (the stash, pull requests, notes) are not shown.
    }
    // The branch HEAD is on comes first.
    refs.sort_by_key(|(kind, _)| !matches!(kind, 'H' | 'D'));
    refs
}

/// Reads `log --format=%H%x00%P%x00%an%x00%at%x00%D%x00%s%x00`: six NUL-ended fields to
/// a commit, with a line break Git puts between commits left on the next hash.
fn parse_log(bytes: &[u8]) -> Vec<Commit> {
    let text = String::from_utf8_lossy(bytes);
    let fields: Vec<&str> = text.split('\0').collect();
    fields
        .as_chunks::<6>()
        .0
        .iter()
        .map(|f| Commit {
            hash: f[0].trim_start_matches('\n').to_owned(),
            parents: f[1].split_whitespace().map(str::to_owned).collect(),
            author: f[2].to_owned(),
            time: f[3].parse().unwrap_or(0),
            refs: parse_refs(f[4]),
            subject: f[5].to_owned(),
        })
        .filter(|commit| !commit.hash.is_empty())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Lane {
    /// The commit this lane is waiting for.
    hash: String,
    color: usize,
}

/// One cell of the graph: a glyph, then the character between it and the next cell.
#[derive(Clone, Copy)]
struct Cell {
    glyph: char,
    color: usize,
    fill: char,
    fill_color: usize,
}

const BLANK: Cell = Cell {
    glyph: ' ',
    color: 0,
    fill: ' ',
    fill_color: 0,
};

/// A commit's graph: its text, and the byte ranges that are drawn in each lane's colour.
#[derive(Debug, PartialEq, Eq)]
struct Graph {
    text: String,
    faces: Vec<(usize, usize, usize)>,
}

fn new_color(next: &mut usize) -> usize {
    *next += 1;
    (*next - 1) % LANE_FACES.len()
}

/// Draws a commit's row and moves the lanes on to what is below it. A lane is the commit
/// it is waiting for; a commit takes the first lane waiting for it (a new one if none
/// is), the others waiting for it end here, its first parent carries on in its lane and
/// each other parent is joined to the lane it has or given a new one. A link is drawn
/// along the row, as `●─╮` for a merge and `●─╯` for lanes that meet.
fn layout(commit: &Commit, lanes: &mut Vec<Option<Lane>>, next_color: &mut usize) -> Graph {
    let above = lanes.clone();
    let mut waiting: Vec<usize> = (0..lanes.len())
        .filter(|&i| {
            lanes[i]
                .as_ref()
                .is_some_and(|lane| lane.hash == commit.hash)
        })
        .collect();
    if waiting.is_empty() {
        let lane = Lane {
            hash: commit.hash.clone(),
            color: new_color(next_color),
        };
        match lanes.iter().position(Option::is_none) {
            Some(free) => lanes[free] = Some(lane),
            None => lanes.push(Some(lane)),
        }
        waiting.push(
            lanes
                .iter()
                .position(|lane| lane.as_ref().is_some_and(|l| l.hash == commit.hash))
                .unwrap_or(0),
        );
    }
    let col = waiting[0];
    let node_color = lanes[col].as_ref().map_or(0, |lane| lane.color);
    // Links: where a lane ends, begins or is joined on this row, its glyph and colour.
    let mut links: Vec<(usize, char, usize)> = Vec::new();
    for &i in &waiting[1..] {
        let color = lanes[i].as_ref().map_or(0, |lane| lane.color);
        links.push((i, if i > col { '╯' } else { '╰' }, color));
        lanes[i] = None;
    }
    lanes[col] = commit.parents.first().map(|parent| Lane {
        hash: parent.clone(),
        color: node_color,
    });
    for parent in commit.parents.iter().skip(1) {
        if commit.parents.first() == Some(parent) {
            continue;
        }
        let joined = lanes
            .iter()
            .position(|lane| lane.as_ref().is_some_and(|l| &l.hash == parent));
        if let Some(at) = joined {
            let color = lanes[at].as_ref().map_or(0, |lane| lane.color);
            links.push((at, if at > col { '┤' } else { '├' }, color));
            continue;
        }
        // A lane free below and above, so that no cell has two meanings.
        let free = (0..lanes.len())
            .find(|&i| lanes[i].is_none() && above.get(i).is_none_or(Option::is_none));
        let lane = Lane {
            hash: parent.clone(),
            color: new_color(next_color),
        };
        let color = lane.color;
        let at = match free {
            Some(at) => {
                lanes[at] = Some(lane);
                at
            }
            None => {
                lanes.push(Some(lane));
                lanes.len() - 1
            }
        };
        links.push((at, if at > col { '╮' } else { '╭' }, color));
    }
    let width = lanes.len().max(above.len());
    let mut cells = vec![BLANK; width];
    for (i, lane) in above.iter().enumerate() {
        if let Some(lane) = lane {
            cells[i].glyph = '│';
            cells[i].color = lane.color;
        }
    }
    cells[col].glyph = if commit.parents.len() > 1 {
        '○'
    } else {
        '●'
    };
    cells[col].color = node_color;
    // The farthest link is drawn first, so that the nearer one's colour is on top.
    links.sort_by_key(|&(at, _, _)| std::cmp::Reverse(at.abs_diff(col)));
    for &(at, glyph, color) in &links {
        let (from, to) = (col.min(at), col.max(at));
        for (i, cell) in cells.iter_mut().enumerate().take(to).skip(from) {
            cell.fill = '─';
            cell.fill_color = color;
            if i > from {
                // A lane the link passes over is crossed by it.
                if cell.glyph == '│' {
                    cell.glyph = '┼';
                } else {
                    cell.glyph = '─';
                    cell.color = color;
                }
            }
        }
        cells[at].glyph = glyph;
        cells[at].color = color;
    }
    while lanes.last().is_some_and(Option::is_none) {
        lanes.pop();
    }
    let mut text = String::new();
    let mut faces: Vec<(usize, usize, usize)> = Vec::new();
    for cell in &cells {
        for (character, color) in [(cell.glyph, cell.color), (cell.fill, cell.fill_color)] {
            let start = text.len();
            text.push(character);
            if character != ' ' {
                match faces.last_mut() {
                    Some(last) if last.1 == start && last.2 == color => last.1 = text.len(),
                    _ => faces.push((start, text.len(), color)),
                }
            }
        }
    }
    let kept = text.trim_end().len();
    text.truncate(kept);
    faces.retain(|face| face.0 < kept);
    Graph { text, faces }
}

/// The lanes as text, to be given back for the next page: the number of the next colour,
/// then each lane as its hash and colour, or empty.
fn lanes_text(lanes: &[Option<Lane>], next_color: usize) -> Vec<String> {
    let mut out = vec![next_color.to_string()];
    out.extend(lanes.iter().map(|lane| match lane {
        Some(lane) => format!("{} {}", lane.hash, lane.color),
        None => String::new(),
    }));
    out
}

fn lanes_from(text: &[String]) -> (Vec<Option<Lane>>, usize) {
    let next = text.first().and_then(|n| n.parse().ok()).unwrap_or(0);
    let lanes = text
        .iter()
        .skip(1)
        .map(|lane| {
            let (hash, color) = lane.split_once(' ')?;
            Some(Lane {
                hash: hash.to_owned(),
                color: color.parse().ok()?,
            })
        })
        .collect();
    (lanes, next)
}

pub(crate) fn ago(seconds: i64) -> String {
    let seconds = seconds.max(0);
    match seconds {
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        86_400..604_800 => format!("{}d", seconds / 86_400),
        604_800..2_592_000 => format!("{}w", seconds / 604_800),
        2_592_000..31_536_000 => format!("{}mo", seconds / 2_592_000),
        _ => format!("{}y", seconds / 31_536_000),
    }
}

/// The refs, which are one string of letter and name pairs for a row to carry.
fn refs_text(refs: &[(char, String)]) -> String {
    refs.iter()
        .map(|(kind, name)| format!("{kind}{name}"))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

/// The fields of a row, in the order `row_*` read them.
const FIELDS: usize = 10;

fn rows_of(
    commits: &[Commit],
    lanes: &mut Vec<Option<Lane>>,
    next_color: &mut usize,
) -> Vec<Vec<String>> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    commits
        .iter()
        .map(|commit| {
            let graph = layout(commit, lanes, next_color);
            let faces: Vec<String> = graph
                .faces
                .iter()
                .map(|(from, to, color)| format!("{from} {to} {}", LANE_FACES[*color]))
                .collect();
            vec![
                commit.hash.clone(),
                commit.hash.chars().take(7).collect(),
                graph.text,
                faces.join(" "),
                refs_text(&commit.refs),
                commit.subject.clone(),
                commit.author.clone(),
                ago(now - commit.time),
                commit.time.to_string(),
                commit.parents.join(" "),
            ]
        })
        .collect()
}

/// A switch the log is given: only these, or a filter attached with `=`, or the pickaxe
/// `-S<text>` or `-G<regexp>` (the commits whose changes add or remove that), which Git
/// cannot take for an option of its own.
fn switch_ok(switch: &str) -> Result<(), String> {
    let filter = ["--author=", "--grep=", "-S", "-G"]
        .iter()
        .find_map(|name| switch.strip_prefix(name));
    match (switch, filter) {
        ("--first-parent" | "--no-merges" | "--follow" | "--no-graph" | "--no-decorate", _) => {
            Ok(())
        }
        _ if switch.starts_with("--max-count=") => switch["--max-count=".len()..]
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=1_000_000).contains(n))
            .map(|_| ())
            .ok_or_else(|| format!("{switch} needs a number from 1 to 1000000")),
        (_, Some(value)) if !value.is_empty() && !value.contains(['\0', '\n']) => Ok(()),
        (_, Some(_)) => Err(format!("{switch} needs text")),
        _ => Err(format!("{switch} is not a log switch")),
    }
}

/// A range: `A..B` or `A...B`, each side a commit or empty (meaning HEAD).
fn check_range(root: &Path, range: &str) -> Result<(), String> {
    let (left, right) = range
        .split_once("...")
        .or_else(|| range.split_once(".."))
        .ok_or_else(|| format!("{range:?} is not a range: write A..B"))?;
    for side in [left, right] {
        if !side.is_empty() {
            resolve(root, side)?;
        }
    }
    Ok(())
}

/// The switches and the paths of a log's options, each checked; `--follow` needs one path.
fn split_options(options: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    let (switches, paths) = match options.iter().position(|option| option == "--") {
        Some(at) => (&options[..at], &options[at + 1..]),
        None => (options, &[][..]),
    };
    for switch in switches {
        switch_ok(switch)?;
    }
    for path in paths {
        inside(path)?;
    }
    if switches.iter().any(|s| s == "--follow") && paths.len() != 1 {
        return Err("--follow follows one file: name one".to_owned());
    }
    Ok((switches.to_vec(), paths.to_vec()))
}

fn max_count(switches: &[String]) -> Option<usize> {
    switches
        .iter()
        .find_map(|s| s.strip_prefix("--max-count=")?.parse().ok())
}

/// The switches Git is given: those it knows, and the filters' own options.
fn git_switches(switches: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if switches
        .iter()
        .any(|s| s.starts_with("--author=") || s.starts_with("--grep="))
    {
        out.extend([
            "--fixed-strings".to_owned(),
            "--regexp-ignore-case".to_owned(),
        ]);
    }
    out.extend(
        switches
            .iter()
            .filter(|s| {
                !matches!(s.as_str(), "--no-graph" | "--no-decorate")
                    && !s.starts_with("--max-count=")
            })
            .cloned(),
    );
    out
}

/// What a kind of log reads: the flags before `--end-of-options`, then the revisions.
fn selection(root: &Path, kind: &str, target: &str) -> Result<(Vec<String>, Vec<String>), String> {
    match kind {
        "current" => Ok((vec![], vec!["HEAD".to_owned()])),
        // The stash's commits are not history.
        "all" => Ok((
            vec!["--exclude=refs/stash".to_owned(), "--all".to_owned()],
            vec![],
        )),
        "branches" => Ok((vec!["--branches".to_owned()], vec![])),
        "rev" => {
            let named = revision(target)?;
            resolve(root, named)?;
            Ok((vec![], vec![named.to_owned()]))
        }
        "range" => {
            revision(target)?;
            check_range(root, target)?;
            Ok((vec![], vec![target.to_owned()]))
        }
        _ => Err(format!("{kind} is not a kind of log")),
    }
}

/// How many commits the log holds in all (capped by `--max-count`), or "" if Git cannot
/// say: `--follow` is a `git log` option that `rev-list` does not have.
fn git_log_total(
    root: &Path,
    kind: &str,
    target: &str,
    options: &[String],
) -> Result<String, String> {
    let (switches, paths) = split_options(options)?;
    // Neither `--follow` nor a pickaxe (`-S`, `-G`) is a thing `rev-list` counts.
    if switches
        .iter()
        .any(|s| s == "--follow" || s.starts_with("-S") || s.starts_with("-G"))
    {
        return Ok(String::new());
    }
    if kind == "current"
        && repository::query(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).is_err()
    {
        return Ok("0".to_owned());
    }
    let mut arguments: Vec<String> = ["rev-list", "--count"].map(str::to_owned).into();
    arguments.extend(git_switches(&switches));
    let (flags, revisions) = selection(root, kind, target)?;
    arguments.extend(flags);
    arguments.push("--end-of-options".to_owned());
    arguments.extend(revisions);
    if !paths.is_empty() {
        arguments.push("--".to_owned());
        arguments.extend(paths);
    }
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let said = repository::query(root, &arguments)?;
    let total: usize = String::from_utf8_lossy(&said)
        .trim()
        .parse()
        .map_err(|_| "Git gave no count".to_owned())?;
    Ok(max_count(&switches)
        .map_or(total, |max| total.min(max))
        .to_string())
}

/// One page of the log: `count` commits after `skip`, of the current branch ("current"),
/// every branch ("all"), the local branches ("branches"), the branch or ref named by
/// `target` ("rev") or the range `target` ("range"). `options` are switches, then, after
/// `--`, the paths the log is limited to. Returns the lanes, to be given for the next
/// page, and a row for each commit.
fn git_log(
    root: &Path,
    kind: &str,
    target: &str,
    options: &[String],
    skip: usize,
    count: usize,
    lanes: &[String],
) -> Result<Vec<Vec<String>>, String> {
    let (switches, paths) = split_options(options)?;
    // How many commits in all, and how many of them this page may hold.
    let max = max_count(&switches);
    if max.is_some_and(|max| skip >= max) {
        return Ok(vec![lanes.to_vec()]);
    }
    let count = count
        .clamp(1, 1000)
        .min(max.map_or(usize::MAX, |max| max - skip));
    let mut arguments: Vec<String> = [
        "log",
        "--no-color",
        "--no-show-signature",
        "--decorate=full",
        // The order a graph needs: no commit before its children, so no stray lane.
        "--topo-order",
    ]
    .map(str::to_owned)
    .into();
    arguments.push("--format=%H%x00%P%x00%an%x00%at%x00%D%x00%s%x00".to_owned());
    arguments.push(format!("--skip={skip}"));
    arguments.push(format!("-{count}"));
    arguments.extend(git_switches(&switches));
    // A repository with no commit has no log, which is not a failure.
    if kind == "current"
        && repository::query(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).is_err()
    {
        return Ok(vec![lanes_text(&[], 0)]);
    }
    let (flags, revisions) = selection(root, kind, target)?;
    arguments.extend(flags);
    arguments.push("--end-of-options".to_owned());
    arguments.extend(revisions);
    if !paths.is_empty() {
        arguments.push("--".to_owned());
        arguments.extend(paths.iter().cloned());
    }
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let said = repository::query(root, &arguments)?;
    let commits = parse_log(&said);
    let (mut lanes, mut next) = lanes_from(lanes);
    let mut rows = rows_of(&commits, &mut lanes, &mut next);
    for row in &mut rows {
        if switches.iter().any(|s| s == "--no-graph") {
            row[2].clear();
            row[3].clear();
        }
        if switches.iter().any(|s| s == "--no-decorate") {
            row[4].clear();
        }
    }
    let mut out = vec![lanes_text(&lanes, next)];
    out.extend(rows);
    Ok(out)
}

fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(width.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }
}

fn pad(text: &str, width: usize) -> String {
    let have = text.chars().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(have)))
}

/// The lines of rows (as `git_log` gives them): a graph, the short hash, the refs and the
/// subject, the author and the age, with each part's faces as the status buffer takes
/// them; `first` is the number of the buffer's line the first row is drawn on. Returns the
/// text, and a line number and its faces in turn.
fn log_lines(rows: &[Vec<String>], first: usize) -> Result<(String, Vec<String>), String> {
    if rows.iter().any(|row| row.len() != FIELDS) {
        return Err(format!("a row of the log has {FIELDS} fields"));
    }
    let graph_width = rows
        .iter()
        .map(|row| row[2].chars().count())
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    let mut specs = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let mut line = pad(&row[2], graph_width);
        let mut faces: Vec<String> = Vec::new();
        faces.push(row[3].clone());
        let mut put = |line: &mut String, text: &str, face: &str| {
            let start = line.len();
            line.push_str(text);
            if !face.is_empty() && line.len() > start {
                faces.push(format!("{start} {} {face}", line.len()));
            }
        };
        put(&mut line, "  ", "");
        put(&mut line, &row[1], "number");
        put(&mut line, "  ", "");
        let mut shown = 0;
        for word in row[4].split('\u{1f}').filter(|word| !word.is_empty()) {
            let mut chars = word.chars();
            let kind = chars.next().unwrap_or('l');
            let name = chars.as_str();
            let face = match kind {
                'H' | 'D' => "success",
                'r' => "info",
                't' => "warning",
                _ => "keyword",
            };
            let token = format!("[{name}]");
            let length = token.chars().count() + 1;
            if shown + length > SUBJECT_WIDTH / 3 && shown > 0 {
                put(&mut line, "…", "muted");
                shown += 1;
                break;
            }
            put(&mut line, &token, face);
            put(&mut line, " ", "");
            shown += length;
        }
        put(
            &mut line,
            &pad(
                &cut(&row[5], SUBJECT_WIDTH.saturating_sub(shown)),
                SUBJECT_WIDTH.saturating_sub(shown),
            ),
            "",
        );
        put(&mut line, "  ", "");
        put(
            &mut line,
            &pad(&cut(&row[6], AUTHOR_WIDTH), AUTHOR_WIDTH),
            "muted",
        );
        put(&mut line, " ", "");
        put(&mut line, &format!("{:>4}", row[7]), "subtle");
        lines.push(line);
        specs.push((first + n).to_string());
        specs.push(
            faces
                .into_iter()
                .filter(|f| !f.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    Ok((lines.join("\n"), specs))
}

/// Whether the repository's own settings name a program that checking files out or
/// merging would run: a filter or a merge driver. Those are for the user to run.
pub(crate) fn names_programs(root: &Path) -> Result<bool, String> {
    let said = repository::query(root, &["config", "--null", "--show-scope", "--list"])?;
    let said = String::from_utf8_lossy(&said).into_owned();
    let mut parts = said.split('\0');
    while let (Some(scope), Some(setting)) = (parts.next(), parts.next()) {
        let name = setting.split('\n').next().unwrap_or(setting);
        let program = name.starts_with("merge.") && name.ends_with(".driver")
            || name.starts_with("filter.")
                && ["smudge", "clean", "process"]
                    .iter()
                    .any(|part| name.ends_with(&format!(".{part}")));
        if matches!(scope, "local" | "worktree") && program {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The full hashes of a commit's parents, first parent first.
fn parent_hashes(root: &Path, hash: &str) -> Result<Vec<String>, String> {
    let said = repository::query(
        root,
        &["rev-list", "--parents", "-n", "1", "--end-of-options", hash],
    )?;
    let said = String::from_utf8_lossy(&said);
    Ok(said.split_whitespace().skip(1).map(str::to_owned).collect())
}

/// The parents of a commit, first parent first, each as its short hash and its subject:
/// what a merge's mainline is chosen from.
fn parents(root: &Path, rev: &str) -> Result<Vec<String>, String> {
    let hash = resolve(root, rev)?;
    parent_hashes(root, &hash)?
        .iter()
        .map(|parent| {
            let said = repository::query(
                root,
                &[
                    "log",
                    "-1",
                    "--no-show-signature",
                    "--format=%h %s",
                    "--end-of-options",
                    parent,
                ],
            )?;
            Ok(String::from_utf8_lossy(&said).trim().to_owned())
        })
        .collect()
}

/// The `-m` of a cherry-pick or a revert of a commit with `count` parents: a merge needs
/// `mainline`, the number from 1 of the parent that stays the mainline, and a commit that
/// is not a merge takes none.
fn mainline_for(
    action: &str,
    short: &str,
    count: usize,
    mainline: &str,
) -> Result<Option<String>, String> {
    match (count > 1, mainline) {
        (false, "") => Ok(None),
        (false, _) => Err(format!(
            "{short} is not a merge, so it has no mainline to {action} by"
        )),
        (true, "") => Err(format!(
            "{short} is a merge: say which of its {count} parents is the mainline, from 1 to {count}"
        )),
        (true, number) => number
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=count).contains(n))
            .map(|n| Some(n.to_string()))
            .ok_or_else(|| {
                format!("The mainline of {short} is a number from 1 to {count}, not {number:?}")
            }),
    }
}

/// Checks out a commit (detached), cherry-picks it, reverts it or resets the branch to
/// it ("soft", "mixed" or "hard"). The commit is named by anything that is one, and
/// is resolved to its full hash first, so that Git is never given a name that is an
/// option. For a cherry-pick or a revert `mode` is the mainline of a merge, a number from
/// 1 to its parents (Git is given `-m`), and "" for a commit that is not one. Git is the
/// hardened one of `repository::git`, told not to sign and not to start an editor; Git's
/// reason is the error. Returns the commit's short hash.
fn act(root: &Path, action: &str, rev: &str, mode: &str) -> Result<String, String> {
    let hash = resolve(root, rev)?;
    let short: String = hash.chars().take(7).collect();
    let mut arguments: Vec<&str> = vec!["-c", "commit.gpgsign=false"];
    let mainline = if matches!(action, "cherry-pick" | "revert") {
        mainline_for(action, &short, parent_hashes(root, &hash)?.len(), mode)?
    } else {
        None
    };
    let changes_files = match action {
        "checkout" => {
            arguments.extend(["checkout", "--detach", &hash, "--"]);
            true
        }
        "cherry-pick" | "revert" => {
            arguments.extend([action, "--no-edit"]);
            if let Some(number) = &mainline {
                arguments.extend(["-m", number]);
            }
            arguments.push(&hash);
            true
        }
        "reset" => {
            let flag = match mode {
                "soft" => "--soft",
                "mixed" => "--mixed",
                "hard" => "--hard",
                _ => return Err(format!("{mode} is not soft, mixed or hard")),
            };
            arguments.extend(["reset", flag, &hash, "--"]);
            mode == "hard"
        }
        _ => {
            return Err(format!(
                "{action} is not checkout, cherry-pick, revert or reset"
            ));
        }
    };
    if changes_files && names_programs(root)? {
        return Err(
            "This repository's settings name a filter or a merge driver, which Git would run: do it in a terminal"
                .to_owned(),
        );
    }
    let mut command = repository::git(root);
    command.args(&arguments);
    command.env("GIT_EDITOR", "true");
    repository::run(command, 1 << 20, ACT_PATIENCE)?;
    Ok(short)
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn(
        "vc-git-log",
        |root: String,
         kind: String,
         target: String,
         options: Vec<String>,
         skip: usize,
         count: usize,
         lanes: Vec<String>| {
            git_log(full(&root)?, &kind, &target, &options, skip, count, &lanes)
        },
    );
    engine.register_fn(
        "vc-git-log-total",
        |root: String, kind: String, target: String, options: Vec<String>| {
            git_log_total(full(&root)?, &kind, &target, &options)
        },
    );
    engine.register_fn("vc-log-lines", |rows: Vec<Vec<String>>, first: usize| {
        let (text, specs) = log_lines(&rows, first)?;
        Ok::<_, String>(vec![vec![text], specs])
    });
    engine.register_fn("vc-git-commit-parents", |root: String, rev: String| {
        parents(full(&root)?, &rev)
    });
    engine.register_fn(
        "vc-git-act",
        |root: String, action: String, rev: String, mode: String| {
            act(full(&root)?, &action, &rev, &mode)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(hash: &str, parents: &[&str]) -> Commit {
        Commit {
            hash: hash.to_owned(),
            parents: parents.iter().map(|&p| p.to_owned()).collect(),
            author: "a".to_owned(),
            time: 0,
            refs: Vec::new(),
            subject: hash.to_owned(),
        }
    }

    fn draw(history: &[Commit]) -> Vec<String> {
        let (mut lanes, mut next) = (Vec::new(), 0);
        history
            .iter()
            .map(|commit| layout(commit, &mut lanes, &mut next).text)
            .collect()
    }

    #[test]
    fn a_linear_history_is_one_lane() {
        let history = [commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])];
        assert_eq!(draw(&history), ["●", "●", "●"]);
    }

    #[test]
    fn a_branch_and_its_merge() {
        let history = [
            commit("m", &["a", "b"]),
            commit("a", &["r"]),
            commit("b", &["r"]),
            commit("r", &[]),
        ];
        assert_eq!(draw(&history), ["○─╮", "● │", "│ ●", "●─╯"]);
    }

    #[test]
    fn an_octopus_merge_has_a_lane_for_each_parent() {
        let history = [
            commit("m", &["a", "b", "c"]),
            commit("a", &["r"]),
            commit("b", &["r"]),
            commit("c", &["r"]),
            commit("r", &[]),
        ];
        assert_eq!(
            draw(&history),
            ["○─╮─╮", "● │ │", "│ ● │", "│ │ ●", "●─╯─╯"]
        );
    }

    #[test]
    fn several_roots_leave_their_lanes_free() {
        let history = [
            commit("x", &["x0"]),
            commit("y", &["y0"]),
            commit("x0", &[]),
            commit("y0", &[]),
        ];
        assert_eq!(draw(&history), ["●", "│ ●", "● │", "  ●"]);
    }

    #[test]
    fn a_parent_that_has_a_lane_is_joined_not_given_another() {
        // x waits for b in lane 0; m's second parent is b.
        let history = [
            commit("x", &["b"]),
            commit("m", &["a", "b"]),
            commit("a", &["b"]),
            commit("b", &[]),
        ];
        assert_eq!(draw(&history), ["●", "├─○", "│ ●", "●─╯"]);
    }

    #[test]
    fn a_link_crosses_a_lane_it_passes() {
        let history = [
            commit("t", &["m"]),
            commit("u", &["z"]),
            commit("m", &["a", "b"]),
        ];
        assert_eq!(draw(&history), ["●", "│ ●", "○─┼─╮"]);
    }

    #[test]
    fn faces_follow_the_lanes_and_lanes_are_kept_between_pages() {
        let first = [commit("m", &["a", "b"])];
        let (mut lanes, mut next) = (Vec::new(), 0);
        let rows = rows_of(&first, &mut lanes, &mut next);
        // The node and the link are in the first lane's colour up to the second's.
        assert_eq!(rows[0][3], "0 3 success 3 9 info");
        let kept = lanes_text(&lanes, next);
        assert_eq!(kept, ["2", "a 0", "b 1"]);
        let (mut lanes, mut next) = lanes_from(&kept);
        let rows = rows_of(
            &[commit("a", &["r"]), commit("b", &["r"])],
            &mut lanes,
            &mut next,
        );
        assert_eq!((rows[0][2].as_str(), rows[1][2].as_str()), ("● │", "│ ●"));
    }

    #[test]
    fn the_log_is_read_from_its_fixed_format() {
        let said = "h1\0p1 p2\0Ann Lee\0\x31700000000\0HEAD -> refs/heads/main, refs/remotes/origin/main, \
                    refs/remotes/origin/HEAD, tag: refs/tags/v1, refs/stash\0fix: a, b\0\n\
                    h2\0\0Bo\0\x31600000000\0\0root\0\n";
        let commits = parse_log(said.as_bytes());
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].hash, "h1");
        assert_eq!(commits[0].parents, ["p1", "p2"]);
        assert_eq!(commits[0].author, "Ann Lee");
        assert_eq!(commits[0].subject, "fix: a, b");
        assert_eq!(
            commits[0].refs,
            [
                ('H', "main".to_owned()),
                ('r', "origin/main".to_owned()),
                ('t', "v1".to_owned())
            ]
        );
        assert_eq!(commits[1].hash, "h2");
        assert!(commits[1].parents.is_empty());
        assert!(parse_log(b"").is_empty());
    }

    #[test]
    fn switches_and_ranges_that_are_options_are_refused() {
        assert!(switch_ok("--first-parent").is_ok());
        assert!(switch_ok("--author=Ann").is_ok());
        assert!(switch_ok("--grep=").is_err());
        assert!(switch_ok("-Sneedle").is_ok() && switch_ok("-Gne+dle").is_ok());
        assert!(switch_ok("-S").is_err() && switch_ok("-G").is_err());
        assert!(switch_ok("-Sa\nb").is_err());
        assert!(switch_ok("-O/tmp/x").is_err() && switch_ok("--pickaxe-all").is_err());
        assert!(switch_ok("--output=/tmp/x").is_err());
        assert!(switch_ok("--exec=sh").is_err());
        assert!(revision("--output=x").is_err());
    }

    #[test]
    fn ages_are_short() {
        assert_eq!(ago(5), "now");
        assert_eq!(ago(300), "5m");
        assert_eq!(ago(7200), "2h");
        assert_eq!(ago(3 * 86_400), "3d");
        assert_eq!(ago(14 * 86_400), "2w");
        assert_eq!(ago(100 * 86_400), "3mo");
        assert_eq!(ago(800 * 86_400), "2y");
    }
}
