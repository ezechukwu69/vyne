//! The merge editor's model (M9, G9): the conflicts of a file as Git's stages hold them
//! (1 the common ancestor, 2 ours, 3 theirs), a result that has each conflict between
//! markers, the choice of one side, both or neither for a conflict or the whole file,
//! the check for markers left, and writing the result and staging it. The conflicts are
//! built from the three blobs, not read from the markers Git left in the file. What the
//! result holds is whatever the user's buffer holds: every helper takes its text, so
//! hand edits are kept and a choice can be undone as any edit is. See `docs/site/vc.md`.

use std::io::Write;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::diff::line_changes;

use crate::repository;
use crate::vclog::names_programs;
use crate::vcs::{full, text_of};

/// The most a blob may be to be merged here.
const BLOB_LIMIT: usize = 4 << 20;
/// The most the three-way difference of words looks at, as tokens times tokens.
const WORD_LIMIT: usize = 2_000_000;
/// What a conflict has in the list `open` returns after its header.
/// The strings of the model for each conflict: the line each side starts on (3), the
/// base, ours and theirs (3), then for ours, the base and theirs the lines before the
/// conflict and the lines after it (6), as context for the panes.
const STRIDE: usize = 12;
/// The lines of context on each side of a conflict.
const CONTEXT: usize = 3;
const HEADER: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Conflict {
    base: String,
    ours: String,
    theirs: String,
    /// The line each side's text starts on, from one: base, ours, theirs.
    at: [usize; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Same(String),
    Conflict(Conflict),
}

fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The three-way merge of the lines of two texts that both come from a third: what
/// only one changed is taken, what both changed alike is taken, and what both changed
/// otherwise, or where one's change touches the other's, is a conflict. Lines both
/// sides begin or end a conflict with are left out of it, as Git does.
fn merge3(base: &str, ours: &str, theirs: &str) -> Vec<Piece> {
    let (b, o, t) = (lines_of(base), lines_of(ours), lines_of(theirs));
    let sides = [&o, &t];
    let mut all: Vec<(usize, vyne_core::Change)> = Vec::new();
    all.extend(line_changes(base, ours).into_iter().map(|change| (0, change)));
    all.extend(line_changes(base, theirs).into_iter().map(|change| (1, change)));
    all.sort_by_key(|(side, change)| (change.old.start, change.old.end, *side));
    let mut pieces = Vec::new();
    let mut cursor = 0;
    // How far each side's lines have moved from the base's, by what came before.
    let mut delta = [0isize; 2];
    let mut i = 0;
    while i < all.len() {
        let lo = all[i].1.old.start;
        let mut hi = all[i].1.old.end;
        let mut j = i + 1;
        while j < all.len() && all[j].1.old.start <= hi {
            hi = hi.max(all[j].1.old.end);
            j += 1;
        }
        let group = &all[i..j];
        if lo > cursor {
            pieces.push(Piece::Same(b[cursor..lo].concat()));
        }
        let before = delta;
        let text = |side: usize| -> String {
            let mut out = String::new();
            let mut pos = lo;
            for (_, change) in group.iter().filter(|(s, _)| *s == side) {
                out.push_str(&b[pos..change.old.start].concat());
                out.push_str(&sides[side][change.new.clone()].concat());
                pos = change.old.end;
            }
            out.push_str(&b[pos..hi].concat());
            out
        };
        let (our_text, their_text) = (text(0), text(1));
        for (side, change) in group {
            delta[*side] += change.new.len().cast_signed() - change.old.len().cast_signed();
        }
        let has = |side: usize| group.iter().any(|(s, _)| *s == side);
        match (has(0), has(1)) {
            (true, false) => pieces.push(Piece::Same(our_text)),
            (false, true) => pieces.push(Piece::Same(their_text)),
            _ if our_text == their_text => pieces.push(Piece::Same(our_text)),
            _ => conflict(&mut pieces, &b[lo..hi], &our_text, &their_text, [lo, lo.saturating_add_signed(before[0]), lo.saturating_add_signed(before[1])]),
        }
        cursor = hi;
        i = j;
    }
    if cursor < b.len() {
        pieces.push(Piece::Same(b[cursor..].concat()));
    }
    pieces
}

/// The model's strings for a conflict of three texts: see `STRIDE`.
fn rows_of(c: &Conflict, blobs: [&str; 3]) -> Vec<String> {
    let mut out: Vec<String> = c.at.iter().map(usize::to_string).collect();
    out.extend([c.base.clone(), c.ours.clone(), c.theirs.clone()]);
    // Each side's blob in the order ours, base, theirs, with where its part of the conflict starts and what it holds.
    for (blob, start, part) in [(blobs[1], c.at[1], &c.ours), (blobs[0], c.at[0], &c.base), (blobs[2], c.at[2], &c.theirs)] {
        let lines = lines_of(blob);
        let from = start.saturating_sub(1).min(lines.len());
        let to = (from + lines_of(part).len()).min(lines.len());
        out.push(lines[from.saturating_sub(CONTEXT)..from].concat());
        out.push(lines[to..(to + CONTEXT).min(lines.len())].concat());
    }
    out
}

/// Adds a conflict, with the lines both sides begin and end with taken out of it.
fn conflict(pieces: &mut Vec<Piece>, base: &[&str], ours: &str, theirs: &str, at: [usize; 3]) {
    let (ol, tl) = (lines_of(ours), lines_of(theirs));
    let most = ol.len().min(tl.len());
    let head = ol.iter().zip(&tl).take_while(|(a, b)| a == b).count();
    let tail = ol.iter().rev().zip(tl.iter().rev()).take(most - head).take_while(|(a, b)| a == b).count();
    let (head_text, tail_text) = (ol[..head].concat(), ol[ol.len() - tail..].concat());
    // The base is cut the same only where it has those lines too.
    let cut_head = if base.len() >= head && base[..head] == ol[..head] { head } else { 0 };
    let cut_tail = if base.len() >= cut_head + tail && base[base.len() - tail..] == ol[ol.len() - tail..] { tail } else { 0 };
    if head > 0 {
        pieces.push(Piece::Same(head_text));
    }
    pieces.push(Piece::Conflict(Conflict {
        base: base[cut_head..base.len() - cut_tail].concat(),
        ours: ol[head..ol.len() - tail].concat(),
        theirs: tl[head..tl.len() - tail].concat(),
        at: [at[0] + cut_head + 1, at[1] + head + 1, at[2] + head + 1],
    }));
    if tail > 0 {
        pieces.push(Piece::Same(tail_text));
    }
}

/// `\r\n` if most of the lines of the three texts end so.
fn eol_of(texts: &[&str]) -> &'static str {
    let (mut crlf, mut all) = (0, 0);
    for text in texts {
        crlf += text.matches("\r\n").count();
        all += text.matches('\n').count();
    }
    if crlf * 2 > all { "\r\n" } else { "\n" }
}

/// A side as the lines between two markers: it ends with a line break.
fn ended(text: &str, eol: &str) -> String {
    if text.is_empty() || text.ends_with('\n') { text.to_owned() } else { format!("{text}{eol}") }
}

fn write_result(pieces: &[Piece], eol: &str) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Same(text) => out.push_str(text),
            Piece::Conflict(c) => {
                out.push_str(&format!("<<<<<<< ours{eol}{}", ended(&c.ours, eol)));
                out.push_str(&format!("||||||| base{eol}{}", ended(&c.base, eol)));
                out.push_str(&format!("======={eol}{}>>>>>>> theirs{eol}", ended(&c.theirs, eol)));
            }
        }
    }
    out
}

/// Which marker a line is, if it is one: `<<<<<<<`, `|||||||` and `>>>>>>>` alone or
/// with a label after a space, and `=======` alone.
fn marker_of(line: &str) -> Option<char> {
    let line = line.trim_end_matches(['\r', '\n']);
    ['<', '|', '=', '>'].into_iter().find(|&c| {
        let seven = c.to_string().repeat(7);
        line == seven || (c != '=' && line.strip_prefix(&seven).is_some_and(|rest| rest.starts_with(' ')))
    })
}

/// The lines (counted from one) that are markers, whether or not they make a whole block.
fn markers_in(text: &str) -> Vec<usize> {
    lines_of(text).iter().enumerate().filter(|(_, line)| marker_of(line).is_some()).map(|(n, _)| n + 1).collect()
}

#[derive(Debug, PartialEq, Eq)]
struct Block {
    /// Bytes from the start of the opening marker's line to the end of the closing one's.
    span: Range<usize>,
    /// The line of the opening marker, from zero.
    line: usize,
    ours: String,
    base: String,
    theirs: String,
}

/// The whole blocks in a text, in order. An opening marker that a later one comes
/// before the block is closed is dropped, and so is a block that is never closed.
fn blocks(text: &str) -> Vec<Block> {
    let mut found = Vec::new();
    // The open block: its start, its line, and which part is being read (0 ours, 1 base, 2 theirs).
    let mut open: Option<(usize, usize, usize, [String; 3])> = None;
    let mut at = 0;
    for (n, line) in lines_of(text).into_iter().enumerate() {
        let end = at + line.len();
        match (marker_of(line), open.as_mut()) {
            (Some('<'), _) => open = Some((at, n, 0, [String::new(), String::new(), String::new()])),
            (Some('|'), Some((_, _, part, _))) if *part == 0 => *part = 1,
            (Some('='), Some((_, _, part, _))) if *part < 2 => *part = 2,
            (Some('>'), Some((_, _, part, _))) if *part == 2 => {
                if let Some((start, first, _, [ours, base, theirs])) = open.take() {
                    found.push(Block { span: start..end, line: first, ours, base, theirs });
                }
            }
            (_, Some((_, _, part, texts))) => texts[*part].push_str(line),
            _ => {}
        }
        at = end;
    }
    found
}

/// What putting a block's sides in its place makes of it.
fn chosen(block: &Block, how: &str) -> Result<String, String> {
    Ok(match how {
        "ours" => block.ours.clone(),
        "theirs" => block.theirs.clone(),
        "both" => format!("{}{}", block.ours, block.theirs),
        "neither" => String::new(),
        _ => return Err(format!("{how:?} is not a choice: ours, theirs, both or neither")),
    })
}

/// The choice for the block at `which` (counted from zero) or, for -1, every block: the
/// span of the text to replace (bytes), what to put there, and the whole text made.
fn choose(result: &str, which: i64, how: &str) -> Result<Vec<String>, String> {
    let found = blocks(result);
    let none = || "No conflict is left in the result".to_owned();
    if which < 0 {
        let (first, last) = (found.first().ok_or_else(none)?, found.last().ok_or_else(none)?);
        let mut text = String::new();
        let mut at = first.span.start;
        for block in &found {
            text.push_str(&result[at..block.span.start]);
            text.push_str(&chosen(block, how)?);
            at = block.span.end;
        }
        let whole = format!("{}{text}{}", &result[..first.span.start], &result[last.span.end..]);
        return Ok(vec![first.span.start.to_string(), last.span.end.to_string(), text, whole]);
    }
    let block = usize::try_from(which).ok().and_then(|n| found.get(n)).ok_or_else(none)?;
    let put = chosen(block, how)?;
    let whole = format!("{}{put}{}", &result[..block.span.start], &result[block.span.end..]);
    Ok(vec![block.span.start.to_string(), block.span.end.to_string(), put, whole])
}

/// Where the conflicts of the model stand in a result: for each block, the number of the
/// conflict it is (from zero), its first line and its last. A block is the conflict whose
/// ours and theirs it holds, the next one after the last found; one that was edited is
/// the next conflict in order.
fn standing(model: &[String], result: &str) -> Vec<Vec<String>> {
    let count = model.get(2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let side = |n: usize, part: usize| model.get(HEADER + n * STRIDE + 3 + part).map(String::as_str).unwrap_or("");
    let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
    let mut next = 0;
    let mut out = Vec::new();
    for block in blocks(result) {
        let found = (next..count).find(|&n| same(side(n, 1), &block.ours) && same(side(n, 2), &block.theirs));
        let n = found.unwrap_or(next).min(count.saturating_sub(1));
        next = (n + 1).min(count);
        let lines = result[block.span.clone()].lines().count();
        out.push(vec![n.to_string(), block.line.to_string(), (block.line + lines.saturating_sub(1)).to_string(), block.span.start.to_string()]);
    }
    out
}

/// The runs of lines in a result that a choice put there: each as its first line (from
/// zero), the line after its last and "ours" or "theirs". The result is read against the
/// text the model started with, whose lines between conflicts must still be there; a
/// conflict with markers, or one that was chosen and then edited, is left untagged.
/// `hows` is what each conflict was given, or an empty string if not known.
fn taken(model: &[String], result: &str, hows: &[String]) -> Vec<Vec<String>> {
    let count = model.get(2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let side = |n: usize, part: usize| model.get(HEADER + n * STRIDE + 3 + part).map(String::as_str).unwrap_or("");
    let start = model.get(3).map(String::as_str).unwrap_or("");
    let marked = blocks(start);
    if marked.len() != count {
        return Vec::new();
    }
    let here = blocks(result);
    let mut out = Vec::new();
    let (mut pos, mut before) = (0, 0);
    for (n, block) in marked.iter().enumerate() {
        let between = &start[before..block.span.start];
        before = block.span.end;
        match result[pos..].find(between) {
            Some(found) => pos += found + between.len(),
            None => break,
        }
        if let Some(open) = here.iter().find(|open| open.span.start == pos) {
            pos = open.span.end;
            continue;
        }
        let (ours, theirs) = (side(n, 1), side(n, 2));
        let rest = &result[pos..];
        let both = format!("{ours}{theirs}");
        let parts: Vec<(&str, &str)> = match hows.get(n).map(String::as_str).unwrap_or("") {
            "ours" => vec![(ours, "ours")],
            "theirs" => vec![(theirs, "theirs")],
            "both" => vec![(ours, "ours"), (theirs, "theirs")],
            "neither" => Vec::new(),
            _ if !both.is_empty() && rest.starts_with(&both) => vec![(ours, "ours"), (theirs, "theirs")],
            _ if !ours.is_empty() && rest.starts_with(ours) => vec![(ours, "ours")],
            _ if !theirs.is_empty() && rest.starts_with(theirs) => vec![(theirs, "theirs")],
            _ => Vec::new(),
        };
        for (text, label) in parts {
            // Chosen and then edited: it is not there as it was.
            if !result[pos..].starts_with(text) {
                break;
            }
            let first = result[..pos].matches('\n').count();
            let lines = lines_of(text).len();
            if lines > 0 {
                out.push(vec![first.to_string(), (first + lines).to_string(), label.to_owned()]);
            }
            pos += text.len();
        }
    }
    out
}

// What is read of the repository

struct Unmerged {
    path: String,
    /// For each stage 1 to 3: the mode and the blob.
    stages: [Option<(String, String)>; 3],
}

fn top_of(root: &Path) -> Result<PathBuf, String> {
    let said = text_of(repository::query(root, &["rev-parse", "--show-toplevel"])?);
    std::fs::canonicalize(&said).map_err(|error| format!("cannot find the work tree: {error}"))
}

/// The files with stages, from `git ls-files -u -z`.
fn unmerged(root: &Path) -> Result<Vec<Unmerged>, String> {
    let said = repository::query(root, &["ls-files", "-u", "-z", "--full-name"])?;
    let mut files: Vec<Unmerged> = Vec::new();
    for entry in String::from_utf8_lossy(&said).split('\0').filter(|entry| !entry.is_empty()) {
        let (meta, path) = entry.split_once('\t').ok_or("Git's list of unmerged files is not as expected")?;
        let parts: Vec<&str> = meta.split(' ').collect();
        let [mode, hash, stage] = parts[..] else { return Err("Git's list of unmerged files is not as expected".to_owned()) };
        let stage: usize = stage.parse().map_err(|_| "Git's list of unmerged files is not as expected")?;
        if !(1..=3).contains(&stage) || hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Git's list of unmerged files is not as expected".to_owned());
        }
        if files.last().is_none_or(|last| last.path != path) {
            files.push(Unmerged { path: path.to_owned(), stages: [None, None, None] });
        }
        if let Some(last) = files.last_mut() {
            last.stages[stage - 1] = Some((mode.to_owned(), hash.to_owned()));
        }
    }
    Ok(files)
}

/// Why a file's conflict is not one of text, or `None` if it is.
fn why_not_text(file: &Unmerged) -> Option<String> {
    let has = |n: usize| file.stages[n].is_some();
    let kind = match (has(0), has(1), has(2)) {
        (true, true, true) | (false, true, true) => None,
        (true, true, false) => Some("deleted by them"),
        (true, false, true) => Some("deleted by us"),
        (true, false, false) => Some("deleted by both"),
        (false, true, false) => Some("added by us"),
        (false, false, true) => Some("added by them"),
        (false, false, false) => Some("unmerged"),
    };
    if let Some(kind) = kind {
        return Some(format!("{} is not a text conflict ({kind}, or renamed): resolve it with Git", file.path));
    }
    for (mode, _) in file.stages.iter().flatten() {
        if mode == "120000" || mode == "160000" {
            return Some(format!("{} is not a text conflict (a link or a submodule): resolve it with Git", file.path));
        }
    }
    None
}

fn blob(root: &Path, hash: &str) -> Result<String, String> {
    let mut command = repository::git(root);
    command.args(["cat-file", "blob", hash]);
    let bytes = repository::run(command, BLOB_LIMIT, Duration::from_secs(20))
        .map_err(|error| format!("cannot read a version of the file ({error}): it may be too big to merge here"))?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Err("binary".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "binary".to_owned())
}

/// A relative path as Git lists it, joined to the work tree and checked to be inside it:
/// plain components only, none of them `.git`, its directory resolving inside the tree,
/// and no link in place of the file.
fn checked_path(top: &Path, relative: &str) -> Result<PathBuf, String> {
    let bad = || format!("{relative:?} is not a file of this work tree");
    let path = Path::new(relative);
    let plain = path.components().all(|part| matches!(part, Component::Normal(name) if !name.eq_ignore_ascii_case(".git")));
    if relative.is_empty() || relative.contains('\0') || path.is_absolute() || !plain {
        return Err(bad());
    }
    let target = top.join(path);
    let parent = std::fs::canonicalize(target.parent().ok_or_else(bad)?).map_err(|_| bad())?;
    if !parent.starts_with(top) {
        return Err(bad());
    }
    match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => Err(format!("{relative} is a link or not a file: resolve it with Git")),
        _ => Ok(target),
    }
}

/// What the merge editor opens a file with, as a list of strings: the path, the line
/// ending ("\n" or "\r\n"), the number of conflicts, the result the editor starts with,
/// a note ("" for none), then for each conflict six: the line each of base, ours and
/// theirs starts on, then the three texts.
fn open(root: &Path, path: &str) -> Result<Vec<String>, String> {
    let file = unmerged(root)?
        .into_iter()
        .find(|file| file.path == path)
        .ok_or_else(|| format!("{path} has no conflict left"))?;
    if let Some(why) = why_not_text(&file) {
        return Err(why);
    }
    let read = |n: usize| -> Result<String, String> {
        match &file.stages[n] {
            Some((_, hash)) => blob(root, hash).map_err(|error| {
                if error == "binary" { format!("{path} is not a text conflict (binary): resolve it with Git") } else { error }
            }),
            None => Ok(String::new()),
        }
    };
    let (base, ours, theirs) = (read(0)?, read(1)?, read(2)?);
    let pieces = merge3(&base, &ours, &theirs);
    let eol = eol_of(&[&base, &ours, &theirs]);
    let conflicts: Vec<&Conflict> = pieces.iter().filter_map(|piece| if let Piece::Conflict(c) = piece { Some(c) } else { None }).collect();
    let mut result = write_result(&pieces, eol);
    let mut note = String::new();
    // The file as Git left it is kept if its conflicts are these.
    let top = top_of(root)?;
    if let Ok(target) = checked_path(&top, path)
        && let Ok(worked) = std::fs::read_to_string(&target)
    {
        let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
        let found = blocks(&worked);
        if found.len() == conflicts.len()
            && !found.is_empty()
            && found.iter().zip(&conflicts).all(|(block, c)| same(&block.ours, &c.ours) && same(&block.theirs, &c.theirs))
        {
            result = worked;
            note = "the file as Git left it".to_owned();
        }
    }
    let mut out = vec![path.to_owned(), eol.to_owned(), conflicts.len().to_string(), result, note];
    for c in conflicts {
        out.extend(rows_of(c, [&base, &ours, &theirs]));
    }
    Ok(out)
}

/// The unmerged files, each as its path, "text" or why it is not a text conflict.
fn files(root: &Path) -> Result<Vec<Vec<String>>, String> {
    Ok(unmerged(root)?
        .iter()
        .map(|file| vec![file.path.clone(), why_not_text(file).unwrap_or_else(|| "text".to_owned())])
        .collect())
}

/// The branch a commit is the tip of, if Git says so, else what it was given as.
fn branch_named(root: &Path, onto: &str) -> String {
    let named = repository::query(root, &["name-rev", "--name-only", "--no-undefined", "--refs=refs/heads/*", "--refs=refs/remotes/*", "--", onto])
        .map(text_of)
        .unwrap_or_default();
    let named = named.trim().trim_start_matches("remotes/");
    if named.is_empty() || named.contains(['~', '^', ' ']) { onto.to_owned() } else { named.to_owned() }
}

/// What to call each side: ours, the common ancestor and theirs.
fn labels(root: &Path) -> Result<Vec<String>, String> {
    let operation = crate::vcremote::operation(root)?;
    let hash = |name: &str| {
        repository::query(root, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")])
            .map(text_of)
            .ok()
            .filter(|hash| !hash.is_empty())
    };
    let short = |hash: &str| hash.chars().take(7).collect::<String>();
    let theirs = ["REBASE_HEAD", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"].into_iter().find_map(hash);
    let ours = match operation[0].as_str() {
        "rebase" if !operation[4].is_empty() => format!("HEAD · {}", branch_named(root, &operation[4])),
        "merge" if !operation[3].is_empty() => format!("HEAD · {}", operation[3]),
        _ => "HEAD".to_owned(),
    };
    let Some(theirs_hash) = theirs else {
        return Ok(vec![ours, "common ancestor".to_owned(), "theirs".to_owned()]);
    };
    let base = repository::query(root, &["merge-base", "HEAD", &theirs_hash]).map(text_of).unwrap_or_default();
    let what = if operation[0] == "rebase" && !operation[3].is_empty() {
        operation[3].clone()
    } else {
        repository::query(root, &["log", "-1", "--format=%s", &theirs_hash]).map(text_of).unwrap_or_default()
    };
    let theirs_label = if what.is_empty() { short(&theirs_hash) } else { format!("{} · {what}", short(&theirs_hash)) };
    let base_label = if base.is_empty() { "common ancestor".to_owned() } else { format!("common ancestor {}", short(&base)) };
    Ok(vec![ours, base_label, theirs_label])
}

/// Writes the result in place of the file, whole or not at all, keeping its mode, then
/// stages it. Refused if the file has no conflict left, if its path is not inside the
/// work tree, or if the repository's own settings name a filter or a merge driver (which
/// staging would run).
fn resolve(root: &Path, path: &str, text: &str) -> Result<String, String> {
    if !unmerged(root)?.iter().any(|file| file.path == path) {
        return Err(format!("{path} has no conflict left"));
    }
    if names_programs(root)? {
        return Err("This repository's settings name a filter or a merge driver, which Git would run: stage the file in a terminal".to_owned());
    }
    let target = checked_path(&top_of(root)?, path)?;
    write_atomically(&target, text.as_bytes())?;
    repository::query(root, &["add", "--", path]).map_err(|error| format!("The result is written but {path} is not staged: {error}"))?;
    Ok(format!("Staged {path}"))
}

/// A temporary file in the file's directory, made whole and then renamed over it.
fn write_atomically(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let directory = target.parent().ok_or("the file has no directory")?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let temporary = directory.join(format!(".vyne-merge-{}-{nanos}", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        if let Ok(meta) = std::fs::metadata(target) {
            file.set_permissions(meta.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temporary, target)
    })();
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("cannot write {}: {error}", target.display())
    })
}

// The panes

/// A text's tokens as byte ranges: runs of word characters, runs of space, and each
/// other character alone.
fn tokens(text: &str) -> Vec<Range<usize>> {
    let class = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for (at, c) in text.char_indices() {
        let kind = class(c);
        match (found.last_mut(), last) {
            (Some(range), Some(before)) if before == kind && kind != 2 => range.end = at + c.len_utf8(),
            _ => found.push(at..at + c.len_utf8()),
        }
        last = Some(kind);
    }
    found
}

/// The words of `a` that `b` lacks and of `b` that `a` lacks, as byte ranges: those
/// outside a longest common run of tokens. Space alone is not a word.
fn words_apart(a: &str, b: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (ta, tb) = (tokens(a), tokens(b));
    let (sa, sb): (Vec<&str>, Vec<&str>) = (ta.iter().map(|r| &a[r.clone()]).collect(), tb.iter().map(|r| &b[r.clone()]).collect());
    let head = sa.iter().zip(&sb).take_while(|(x, y)| x == y).count();
    let tail = sa[head..].iter().rev().zip(sb[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&sa[head..sa.len() - tail], &sb[head..sb.len() - tail]);
    let (mut gone, mut come) = (vec![true; ma.len()], vec![true; mb.len()]);
    if ma.len() * mb.len() <= WORD_LIMIT {
        let width = mb.len() + 1;
        let mut table = vec![0u32; (ma.len() + 1) * width];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                table[i * width + j] = if ma[i] == mb[j] { table[(i + 1) * width + j + 1] + 1 } else { table[(i + 1) * width + j].max(table[i * width + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() && j < mb.len() {
            if ma[i] == mb[j] {
                (gone[i], come[j]) = (false, false);
                (i, j) = (i + 1, j + 1);
            } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let ranges = |tokens: &[Range<usize>], text: &str, flags: &[bool]| -> Vec<Range<usize>> {
        let middle = &tokens[head..tokens.len() - tail];
        middle.iter().zip(flags).filter(|(r, on)| **on && !text[(*r).clone()].trim().is_empty()).map(|(r, _)| r.clone()).collect()
    };
    (ranges(&ta, a, &gone), ranges(&tb, b, &come))
}

/// The ranges of a text, which has line breaks, as ranges within each of its lines.
fn by_line(text: &str, ranges: &[Range<usize>]) -> Vec<Vec<Range<usize>>> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in lines_of(text) {
        let end = at + line.len();
        out.push(ranges.iter().filter(|r| r.start >= at && r.start < end).map(|r| r.start - at..r.end.min(end) - at).collect());
        at = end;
    }
    out
}

/// One cell of a pane: its number, its text cut or padded to `width` characters, and
/// the byte ranges of the line (counted in the cell) the words that differ are in.
fn cell(number: Option<usize>, text: &str, words: &[Range<usize>], width: usize) -> (String, Vec<Range<usize>>) {
    let prefix = number.map_or_else(|| "     ".to_owned(), |n| format!("{n:>4} "));
    let text = text.trim_end_matches(['\r', '\n']);
    let room = width.saturating_sub(5);
    let mut out = prefix.clone();
    // Where each byte of the text lands, tabs being four spaces.
    let mut map = vec![0usize; text.len() + 1];
    let mut shown = 0;
    for (at, c) in text.char_indices() {
        if shown >= room {
            for slot in &mut map[at..] {
                *slot = out.len();
            }
            break;
        }
        for slot in &mut map[at..at + c.len_utf8()] {
            *slot = out.len();
        }
        if c == '\t' {
            let spaces = 4.min(room - shown);
            out.push_str(&" ".repeat(spaces));
            shown += spaces;
        } else {
            out.push(c);
            shown += 1;
        }
        map[at + c.len_utf8()] = out.len();
    }
    let end = out.len();
    out.push_str(&" ".repeat(width.saturating_sub(5 + shown)));
    let marked = words.iter().filter(|r| r.start < text.len() && map[r.start] < end).map(|r| map[r.start]..map[r.end.min(text.len())].max(map[r.start]).min(end)).collect();
    (out, marked)
}

/// The panes of conflict `index` of the model, `width` characters wide: a heading line,
/// then the names of the sides, then their lines side by side (at most `rows`, then a
/// note of the rest), with the words that differ from the base in the faces of words of
/// a diff. A list: the text, then each line number (from zero) and its faces in turn.
/// A pane's row: its number, its text, the ranges of its words that differ and whether it is the conflict's.
type Cell<'a> = (Option<usize>, &'a str, Vec<Range<usize>>, bool);

fn panes(model: &[String], index: usize, width: usize, heading: &str, names: [&str; 3], rows: usize) -> Result<Vec<String>, String> {
    let count = model.get(2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    if index >= count || model.len() < HEADER + count * STRIDE {
        return Err(format!("There is no conflict {}", index + 1));
    }
    let at = HEADER + index * STRIDE;
    let numbers: Vec<usize> = model[at..at + 3].iter().map(|n| n.parse().unwrap_or(1)).collect();
    let (base, ours, theirs) = (&model[at + 3], &model[at + 4], &model[at + 5]);
    let (our_words, base_from_ours) = words_apart(ours, base);
    let (their_words, base_from_theirs) = words_apart(theirs, base);
    let mut base_words = base_from_ours;
    base_words.extend(base_from_theirs);
    let sides = [("merge-ours", "diff-added-word"), ("merge-base", "diff-removed-word"), ("merge-theirs", "diff-added-word")];
    let cw = (width.saturating_sub(2) / 3).max(24);
    // For each pane: the lines before, the conflict's and the lines after, each with its
    // number, its words that differ and whether it is the conflict's; blank rows at the
    // top bring the conflicts level.
    let context = |part: usize, at: usize| model.get(at + 6 + part).map(String::as_str).unwrap_or("");
    let cells: Vec<Vec<Cell>> = [(0, ours, &our_words, numbers[1]), (1, base, &base_words, numbers[0]), (2, theirs, &their_words, numbers[2])]
        .iter()
        .map(|(n, text, words, first)| {
            let (before, after) = (lines_of(context(n * 2, at)), lines_of(context(n * 2 + 1, at)));
            let mut rows = Vec::new();
            for (k, line) in before.iter().enumerate() {
                rows.push((first.checked_sub(before.len() - k), *line, Vec::new(), false));
            }
            for (k, (line, marked)) in lines_of(text).into_iter().zip(by_line(text, words)).enumerate() {
                rows.push((Some(first + k), line, marked, true));
            }
            let used = lines_of(text).len();
            for (k, line) in after.iter().enumerate() {
                rows.push((Some(first + used + k), *line, Vec::new(), false));
            }
            rows
        })
        .collect();
    let lead = |n: usize| cells[n].iter().take_while(|row| !row.3).count();
    let top = (0..3).map(lead).max().unwrap_or(0);
    let columns: Vec<Vec<Cell>> = (0..3)
        .map(|n| {
            let mut rows: Vec<_> = (0..top - lead(n)).map(|_| (None, "", Vec::new(), false)).collect();
            rows.extend(cells[n].iter().cloned());
            rows
        })
        .collect();
    let most = columns.iter().map(Vec::len).max().unwrap_or(0);
    let shown = most.min(rows);
    let mut text = vec![heading.to_owned()];
    let mut faced: Vec<String> = Vec::new();
    if !heading.is_empty() {
        faced.extend(["0".to_owned(), format!("0 {} bold", heading.len())]);
    }
    // The names of the sides, each over its colour.
    let mut line = String::new();
    let mut specs = Vec::new();
    for (n, name) in names.iter().enumerate() {
        let (mut one, _) = cell(None, name, &[], cw);
        one.replace_range(..5, "     ");
        let from = line.len();
        line.push_str(&one);
        specs.push(format!("{from} {} {}", line.len(), sides[n].0));
        specs.push(format!("{from} {} bold", line.len()));
        if n < 2 {
            line.push(' ');
        }
    }
    text.push(line);
    faced.extend([1.to_string(), specs.join(" ")]);
    for row in 0..shown {
        let mut line = String::new();
        let mut specs = Vec::new();
        let last = row + 1 == shown && most > shown;
        for (n, rows_of_side) in columns.iter().enumerate() {
            let from = line.len();
            if last {
                let (one, _) = cell(None, &format!("⋯ {} more lines", most - shown + 1), &[], cw);
                line.push_str(&one);
                specs.push(format!("{from} {} {}", line.len(), sides[n].0));
                specs.push(format!("{from} {} muted", line.len()));
            } else if let Some((number, source, words, inside)) = rows_of_side.get(row) {
                let (one, marked) = cell(*number, source, words, cw);
                line.push_str(&one);
                // The conflict's own lines are in the side's face, the context is plain.
                if *inside {
                    specs.push(format!("{from} {} {}", line.len(), sides[n].0));
                }
                specs.push(format!("{from} {} muted", from + 5));
                for range in marked.iter().filter(|r| r.end > r.start) {
                    specs.push(format!("{} {} {}", from + range.start, from + range.end, sides[n].1));
                }
            } else {
                let (one, _) = cell(None, "", &[], cw);
                line.push_str(&one);
            }
            if n < 2 {
                line.push(' ');
            }
        }
        text.push(line);
        faced.extend([(row + 2).to_string(), specs.join(" ")]);
    }
    let mut out = vec![text.join("\n")];
    out.extend(faced);
    Ok(out)
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-merge-files", |root: String| files(full(&root)?));
    engine.register_fn("vc-merge-open", |root: String, path: String| open(full(&root)?, &path));
    engine.register_fn("vc-merge-labels", |root: String| labels(full(&root)?));
    engine.register_fn("vc-merge-resolve", |root: String, path: String, text: String| resolve(full(&root)?, &path, &text));
    engine.register_fn("vc-merge-choose", |result: String, which: i64, how: String| choose(&result, which, &how));
    engine.register_fn("vc-merge-standing", |model: Vec<String>, result: String| standing(&model, &result));
    engine.register_fn("vc-merge-taken", |model: Vec<String>, result: String, hows: Vec<String>| taken(&model, &result, &hows));
    engine.register_fn("vc-merge-markers", |result: String| markers_in(&result).iter().map(usize::to_string).collect::<Vec<_>>());
    engine.register_fn(
        "vc-merge-panes",
        |model: Vec<String>, index: i64, width: i64, heading: String, ours: String, base: String, theirs: String, rows: i64| {
            let to = |n: i64| usize::try_from(n).unwrap_or(0);
            panes(&model, to(index), to(width), &heading, [&ours, &base, &theirs], to(rows).max(1))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conflicts(pieces: &[Piece]) -> Vec<&Conflict> {
        pieces.iter().filter_map(|piece| if let Piece::Conflict(c) = piece { Some(c) } else { None }).collect()
    }

    #[test]
    fn what_one_side_changed_is_taken_and_what_both_changed_is_a_conflict() {
        let pieces = merge3("a\nb\nc\nd\ne\n", "a\nB\nc\nd\ne\n", "a\nb\nc\nD\nE\n");
        assert!(conflicts(&pieces).is_empty());
        assert_eq!(write_result(&pieces, "\n"), "a\nB\nc\nD\nE\n");
        let pieces = merge3("a\nb\nc\n", "a\nx\nc\n", "a\ny\nc\n");
        let found = conflicts(&pieces);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].base.as_str(), found[0].ours.as_str(), found[0].theirs.as_str()), ("b\n", "x\n", "y\n"));
        assert_eq!(found[0].at, [2, 2, 2]);
        assert_eq!(write_result(&pieces, "\n"), "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\nc\n");
        // The same change on both sides is no conflict.
        assert!(conflicts(&merge3("a\nb\n", "a\nz\n", "a\nz\n")).is_empty());
    }

    #[test]
    fn lines_both_sides_share_are_kept_out_of_a_conflict() {
        let pieces = merge3("a\nb\nc\n", "a\nx\nq\nc\n", "a\ny\nq\nc\n");
        let found = conflicts(&pieces);
        assert_eq!((found[0].ours.as_str(), found[0].theirs.as_str()), ("x\n", "y\n"));
        assert_eq!(write_result(&pieces, "\n").lines().last(), Some("c"));
        assert!(write_result(&pieces, "\n").contains(">>>>>>> theirs\nq\nc\n"));
    }

    #[test]
    fn a_conflict_can_start_and_end_the_file() {
        let pieces = merge3("a\nb\n", "x\nb\n", "y\nb\n");
        assert!(write_result(&pieces, "\n").starts_with("<<<<<<< ours\nx\n"));
        let pieces = merge3("a\nb\n", "a\nx\n", "a\ny\n");
        assert!(write_result(&pieces, "\n").ends_with("=======\ny\n>>>>>>> theirs\n"));
        // Both added a file: the base is empty.
        let pieces = merge3("", "one\n", "two\n");
        assert_eq!(conflicts(&pieces).len(), 1);
        assert_eq!(conflicts(&pieces)[0].base, "");
        // The last line has no line break: the markers still stand on lines of their own.
        let pieces = merge3("a\nb", "a\nx", "a\ny");
        assert_eq!(write_result(&pieces, "\n"), "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\n");
    }

    #[test]
    fn a_choice_replaces_the_block_and_nothing_else() {
        let text = "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n";
        let apply = |which, how: &str| {
            let said = choose(text, which, how).unwrap();
            let (from, to): (usize, usize) = (said[0].parse().unwrap(), said[1].parse().unwrap());
            format!("{}{}{}", &text[..from], said[2], &text[to..])
        };
        assert_eq!(apply(0, "ours"), "a\nx\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n");
        assert_eq!(apply(0, "theirs"), "a\ny\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n");
        assert_eq!(apply(0, "both"), "a\nx\ny\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n");
        assert_eq!(apply(1, "neither"), "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\nc\n");
        assert_eq!(apply(-1, "both"), "a\nx\ny\nc\n1\n2\n");
        assert_eq!(apply(-1, "neither"), "a\nc\n");
        assert!(choose(text, 2, "ours").is_err());
        assert!(choose(text, 0, "base").is_err());
        assert!(choose("no markers\n", -1, "ours").is_err());
    }

    #[test]
    fn a_choice_is_undone_by_putting_the_block_back() {
        let text = "a\n<<<<<<< ours\nx\n=======\ny\n>>>>>>> theirs\nb\n";
        let said = choose(text, 0, "ours").unwrap();
        let (from, to): (usize, usize) = (said[0].parse().unwrap(), said[1].parse().unwrap());
        let after = format!("{}{}{}", &text[..from], said[2], &text[to..]);
        // What a text editor's undo does: the new span is given back what it replaced.
        let back = format!("{}{}{}", &after[..from], &text[from..to], &after[from + said[2].len()..]);
        assert_eq!(back, text);
    }

    #[test]
    fn markers_left_are_found() {
        assert!(markers_in("a\nb\n").is_empty());
        assert_eq!(markers_in("a\n<<<<<<< ours\nx\n=======\ny\n>>>>>>> theirs\n"), [2, 4, 6]);
        // A line of equals signs that is part of a heading, or a longer run, is not one.
        assert!(markers_in("Title\n=====\n<<<<<<<<\n==== ===\n").is_empty());
        assert_eq!(markers_in("<<<<<<<\r\n=======\r\n>>>>>>>\r\n"), [1, 2, 3]);
        // A block that is not whole still counts as markers left, but is no block.
        assert_eq!(markers_in("<<<<<<< ours\nx\n"), [1]);
        assert!(blocks("<<<<<<< ours\nx\n").is_empty());
    }

    #[test]
    fn line_endings_of_a_crlf_file_are_kept() {
        let (base, ours, theirs) = ("a\r\nb\r\nc\r\n", "a\r\nx\r\nc\r\n", "a\r\ny\r\nc\r\n");
        assert_eq!(eol_of(&[base, ours, theirs]), "\r\n");
        let result = write_result(&merge3(base, ours, theirs), "\r\n");
        assert_eq!(result, "a\r\n<<<<<<< ours\r\nx\r\n||||||| base\r\nb\r\n=======\r\ny\r\n>>>>>>> theirs\r\nc\r\n");
        let found = blocks(&result);
        assert_eq!((found[0].ours.as_str(), found[0].theirs.as_str()), ("x\r\n", "y\r\n"));
        let said = choose(&result, -1, "both").unwrap();
        assert_eq!(said[2], "x\r\ny\r\n");
        assert_eq!(eol_of(&["a\nb\n", "a\n"]), "\n");
    }

    #[test]
    fn blocks_are_the_conflicts_of_the_model_after_hand_edits() {
        let pieces = merge3("a\nb\nc\nd\ne\n", "a\nx\nc\nd\nq\n", "a\ny\nc\nd\nr\n");
        let mut model = vec!["f".to_owned(), "\n".to_owned(), "2".to_owned(), String::new(), String::new()];
        for c in conflicts(&pieces) {
            model.extend(rows_of(c, ["a\nb\nc\nd\ne\n", "a\nx\nc\nd\nq\n", "a\ny\nc\nd\nr\n"]));
        }
        let result = write_result(&pieces, "\n");
        let all = standing(&model, &result);
        assert_eq!(all.iter().map(|row| row[0].as_str()).collect::<Vec<_>>(), ["0", "1"]);
        // The first is chosen: the one left is still the second conflict.
        let said = choose(&result, 0, "ours").unwrap();
        let after = format!("{}{}{}", &result[..said[0].parse::<usize>().unwrap()], said[2], &result[said[1].parse::<usize>().unwrap()..]);
        let left = standing(&model, &after);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0][0], "1");
        assert_eq!(left[0][1], "4");
    }

    fn model_of(base: &str, ours: &str, theirs: &str) -> (Vec<String>, String) {
        let pieces = merge3(base, ours, theirs);
        let result = write_result(&pieces, "\n");
        let found = conflicts(&pieces);
        let mut model = vec!["f".to_owned(), "\n".to_owned(), found.len().to_string(), result.clone(), String::new()];
        for c in found {
            model.extend(rows_of(c, [base, ours, theirs]));
        }
        (model, result)
    }

    #[test]
    fn panes_show_lines_of_context_in_plain_and_the_conflict_in_the_faces() {
        let (model, _) = model_of("1\n2\n3\n4\nb\n6\n7\n8\n9\n", "1\n2\n3\n4\no\n6\n7\n8\n9\n", "1\n2\n3\n4\nt\n6\n7\n8\n9\n");
        let said = panes(&model, 0, 90, "h", ["Ours", "Base", "Theirs"], 20).unwrap();
        let lines: Vec<&str> = said[0].lines().collect();
        // A heading, the names, three lines before, the conflict, three after.
        assert_eq!(lines.len(), 2 + 3 + 1 + 3, "{lines:?}");
        assert!(lines[2].contains("2") && lines[4].contains("4") && lines[5].contains("o") && lines[5].contains("b") && lines[5].contains("t"));
        assert!(lines[8].contains("8"));
        let faces = |row: usize| said[1..].chunks(2).find(|pair| pair[0] == row.to_string()).unwrap()[1].clone();
        assert!(faces(5).contains("merge-ours") && !faces(4).contains("merge-ours"));
    }

    #[test]
    fn a_choice_is_tagged_with_the_side_it_took_and_markers_and_edits_are_not() {
        let (model, result) = model_of("a\nb\nc\nd\ne\n", "a\nx\nc\nd\nq\n", "a\ny\nc\nd\nr\n");
        let first = choose(&result, 0, "both").unwrap();
        let after = format!("{}{}{}", &result[..first[0].parse::<usize>().unwrap()], first[2], &result[first[1].parse::<usize>().unwrap()..]);
        let rows = taken(&model, &after, &["both".to_owned(), String::new()]);
        assert_eq!(rows, vec![vec!["1", "2", "ours"], vec!["2", "3", "theirs"]]);
        // Neither is tagged until it is chosen, and a hand edit of a chosen block drops its tag.
        assert!(taken(&model, &result, &[]).is_empty());
        let edited = after.replace("x\n", "xx\n");
        assert_eq!(taken(&model, &edited, &["both".to_owned(), String::new()]).len(), 0);
    }

    #[test]
    fn words_that_differ_are_found() {
        let (ours, base) = words_apart("self.write_atomic(&path)?;", "self.write(&path)?;");
        assert_eq!(ours.iter().map(|r| &"self.write_atomic(&path)?;"[r.clone()]).collect::<Vec<_>>(), ["write_atomic"]);
        assert_eq!(base.iter().map(|r| &"self.write(&path)?;"[r.clone()]).collect::<Vec<_>>(), ["write"]);
        let (a, b) = words_apart("same", "same");
        assert!(a.is_empty() && b.is_empty());
    }

    #[test]
    fn panes_lay_the_three_sides_out() {
        let pieces = merge3("let a = 1;\n", "let a = 2;\n", "let b = 1;\n");
        let c = conflicts(&pieces)[0].clone();
        let mut model = vec!["f".to_owned(), "\n".to_owned(), "1".to_owned(), String::new(), String::new()];
        model.extend(rows_of(&c, ["let a = 1;\n", "let a = 2;\n", "let b = 1;\n"]));
        let said = panes(&model, 0, 90, "conflict 1 of 1", ["Ours", "Base", "Theirs"], 5).unwrap();
        let lines: Vec<&str> = said[0].lines().collect();
        assert_eq!(lines[0], "conflict 1 of 1");
        assert!(lines[1].contains("Ours") && lines[1].contains("Theirs"));
        assert!(lines[2].contains("let a = 2;") && lines[2].contains("let a = 1;") && lines[2].contains("let b = 1;"));
        assert!(said[1..].chunks(2).any(|pair| pair[1].contains("diff-added-word")));
        assert!(panes(&model, 3, 90, "", ["", "", ""], 5).is_err());
    }

    #[test]
    fn only_a_path_inside_the_work_tree_is_written() {
        let top = std::env::temp_dir().canonicalize().unwrap();
        for bad in ["", "/etc/passwd", "../x", "a/../../x", ".git/config", "dir/.GIT/hooks/x", "a\0b"] {
            assert!(checked_path(&top, bad).is_err(), "{bad:?}");
        }
    }
}
