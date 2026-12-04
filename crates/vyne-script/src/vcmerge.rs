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
    all.extend(
        line_changes(base, ours)
            .into_iter()
            .map(|change| (0, change)),
    );
    all.extend(
        line_changes(base, theirs)
            .into_iter()
            .map(|change| (1, change)),
    );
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
            _ => conflict(
                &mut pieces,
                &b[lo..hi],
                &our_text,
                &their_text,
                [
                    lo,
                    lo.saturating_add_signed(before[0]),
                    lo.saturating_add_signed(before[1]),
                ],
            ),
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
    for (blob, start, part) in [
        (blobs[1], c.at[1], &c.ours),
        (blobs[0], c.at[0], &c.base),
        (blobs[2], c.at[2], &c.theirs),
    ] {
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
    let tail = ol
        .iter()
        .rev()
        .zip(tl.iter().rev())
        .take(most - head)
        .take_while(|(a, b)| a == b)
        .count();
    let (head_text, tail_text) = (ol[..head].concat(), ol[ol.len() - tail..].concat());
    // The base is cut the same only where it has those lines too.
    let cut_head = if base.len() >= head && base[..head] == ol[..head] {
        head
    } else {
        0
    };
    let cut_tail =
        if base.len() >= cut_head + tail && base[base.len() - tail..] == ol[ol.len() - tail..] {
            tail
        } else {
            0
        };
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
    if text.is_empty() || text.ends_with('\n') {
        text.to_owned()
    } else {
        format!("{text}{eol}")
    }
}

fn write_result(pieces: &[Piece], eol: &str) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Same(text) => out.push_str(text),
            Piece::Conflict(c) => {
                out.push_str(&format!("<<<<<<< ours{eol}{}", ended(&c.ours, eol)));
                out.push_str(&format!("||||||| base{eol}{}", ended(&c.base, eol)));
                out.push_str(&format!(
                    "======={eol}{}>>>>>>> theirs{eol}",
                    ended(&c.theirs, eol)
                ));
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
        line == seven
            || (c != '='
                && line
                    .strip_prefix(&seven)
                    .is_some_and(|rest| rest.starts_with(' ')))
    })
}

/// The lines (counted from one) that are markers, whether or not they make a whole block.
fn markers_in(text: &str) -> Vec<usize> {
    lines_of(text)
        .iter()
        .enumerate()
        .filter(|(_, line)| marker_of(line).is_some())
        .map(|(n, _)| n + 1)
        .collect()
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
            (Some('<'), _) => {
                open = Some((at, n, 0, [String::new(), String::new(), String::new()]))
            }
            (Some('|'), Some((_, _, part, _))) if *part == 0 => *part = 1,
            (Some('='), Some((_, _, part, _))) if *part < 2 => *part = 2,
            (Some('>'), Some((_, _, part, _))) if *part == 2 => {
                if let Some((start, first, _, [ours, base, theirs])) = open.take() {
                    found.push(Block {
                        span: start..end,
                        line: first,
                        ours,
                        base,
                        theirs,
                    });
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
        _ => {
            return Err(format!(
                "{how:?} is not a choice: ours, theirs, both or neither"
            ));
        }
    })
}

/// The choice for the block at `which` (counted from zero) or, for -1, every block: the
/// span of the text to replace (bytes), what to put there, and the whole text made.
fn choose(result: &str, which: i64, how: &str) -> Result<Vec<String>, String> {
    let found = blocks(result);
    let none = || "No conflict is left in the result".to_owned();
    if which < 0 {
        let (first, last) = (
            found.first().ok_or_else(none)?,
            found.last().ok_or_else(none)?,
        );
        let mut text = String::new();
        let mut at = first.span.start;
        for block in &found {
            text.push_str(&result[at..block.span.start]);
            text.push_str(&chosen(block, how)?);
            at = block.span.end;
        }
        let whole = format!(
            "{}{text}{}",
            &result[..first.span.start],
            &result[last.span.end..]
        );
        return Ok(vec![
            first.span.start.to_string(),
            last.span.end.to_string(),
            text,
            whole,
        ]);
    }
    let block = usize::try_from(which)
        .ok()
        .and_then(|n| found.get(n))
        .ok_or_else(none)?;
    let put = chosen(block, how)?;
    let whole = format!(
        "{}{put}{}",
        &result[..block.span.start],
        &result[block.span.end..]
    );
    Ok(vec![
        block.span.start.to_string(),
        block.span.end.to_string(),
        put,
        whole,
    ])
}

/// Where the conflicts of the model stand in a result: for each block, the number of the
/// conflict it is (from zero), its first line and its last. A block is the conflict whose
/// ours and theirs it holds, the next one after the last found; one that was edited is
/// the next conflict in order.
fn standing(model: &[String], result: &str) -> Vec<Vec<String>> {
    let count = model
        .get(2)
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    let side = |n: usize, part: usize| {
        model
            .get(HEADER + n * STRIDE + 3 + part)
            .map(String::as_str)
            .unwrap_or("")
    };
    let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
    let mut next = 0;
    let mut out = Vec::new();
    for block in blocks(result) {
        let found = (next..count)
            .find(|&n| same(side(n, 1), &block.ours) && same(side(n, 2), &block.theirs));
        let n = found.unwrap_or(next).min(count.saturating_sub(1));
        next = (n + 1).min(count);
        let lines = result[block.span.clone()].lines().count();
        out.push(vec![
            n.to_string(),
            block.line.to_string(),
            (block.line + lines.saturating_sub(1)).to_string(),
            block.span.start.to_string(),
        ]);
    }
    out
}

/// The runs of lines in a result that a choice put there: each as its first line (from
/// zero), the line after its last and "ours" or "theirs". The result is read against the
/// text the model started with, whose lines between conflicts must still be there; a
/// conflict with markers, or one that was chosen and then edited, is left untagged.
/// `hows` is what each conflict was given, or an empty string if not known.
fn taken(model: &[String], result: &str, hows: &[String]) -> Vec<Vec<String>> {
    let count = model
        .get(2)
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    let side = |n: usize, part: usize| {
        model
            .get(HEADER + n * STRIDE + 3 + part)
            .map(String::as_str)
            .unwrap_or("")
    };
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
            _ if !both.is_empty() && rest.starts_with(&both) => {
                vec![(ours, "ours"), (theirs, "theirs")]
            }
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
                out.push(vec![
                    first.to_string(),
                    (first + lines).to_string(),
                    label.to_owned(),
                ]);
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
    for entry in String::from_utf8_lossy(&said)
        .split('\0')
        .filter(|entry| !entry.is_empty())
    {
        let (meta, path) = entry
            .split_once('\t')
            .ok_or("Git's list of unmerged files is not as expected")?;
        let parts: Vec<&str> = meta.split(' ').collect();
        let [mode, hash, stage] = parts[..] else {
            return Err("Git's list of unmerged files is not as expected".to_owned());
        };
        let stage: usize = stage
            .parse()
            .map_err(|_| "Git's list of unmerged files is not as expected")?;
        if !(1..=3).contains(&stage)
            || hash.is_empty()
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Git's list of unmerged files is not as expected".to_owned());
        }
        if files.last().is_none_or(|last| last.path != path) {
            files.push(Unmerged {
                path: path.to_owned(),
                stages: [None, None, None],
            });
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
        return Some(format!(
            "{} is not a text conflict ({kind}): the conflicts buffer (C in the status buffer) settles it",
            file.path
        ));
    }
    for (mode, _) in file.stages.iter().flatten() {
        if mode == "120000" || mode == "160000" {
            return Some(format!(
                "{} is not a text conflict (a link or a submodule): the conflicts buffer (C in the status buffer) settles it",
                file.path
            ));
        }
    }
    None
}

fn blob(root: &Path, hash: &str) -> Result<String, String> {
    let mut command = repository::git(root);
    command.args(["cat-file", "blob", hash]);
    let bytes = repository::run(command, BLOB_LIMIT, Duration::from_secs(20)).map_err(|error| {
        format!("cannot read a version of the file ({error}): it may be too big to merge here")
    })?;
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
    let plain = path
        .components()
        .all(|part| matches!(part, Component::Normal(name) if !name.eq_ignore_ascii_case(".git")));
    if relative.is_empty() || relative.contains('\0') || path.is_absolute() || !plain {
        return Err(bad());
    }
    let target = top.join(path);
    let parent = std::fs::canonicalize(target.parent().ok_or_else(bad)?).map_err(|_| bad())?;
    if !parent.starts_with(top) {
        return Err(bad());
    }
    match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => Err(format!(
            "{relative} is a link or not a file: resolve it with Git"
        )),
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
                if error == "binary" { format!("{path} is not a text conflict (binary): the conflicts buffer (C in the status buffer) settles it") } else { error }
            }),
            None => Ok(String::new()),
        }
    };
    let (base, ours, theirs) = (read(0)?, read(1)?, read(2)?);
    // The file as Git left it is kept if its conflicts are these.
    let top = top_of(root)?;
    let worked = checked_path(&top, path)
        .ok()
        .and_then(|target| std::fs::read_to_string(target).ok());
    Ok(build(path, [&base, &ours, &theirs], worked))
}

/// The model of three texts: see `open`. `worked` is the file as Git left it, which is
/// the result to start from if its conflicts are the ones found here.
fn build(path: &str, [base, ours, theirs]: [&str; 3], worked: Option<String>) -> Vec<String> {
    let pieces = merge3(base, ours, theirs);
    let eol = eol_of(&[base, ours, theirs]);
    let conflicts: Vec<&Conflict> = pieces
        .iter()
        .filter_map(|piece| {
            if let Piece::Conflict(c) = piece {
                Some(c)
            } else {
                None
            }
        })
        .collect();
    let mut result = write_result(&pieces, eol);
    let mut note = String::new();
    if let Some(worked) = worked {
        let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
        let found = blocks(&worked);
        if found.len() == conflicts.len()
            && !found.is_empty()
            && found
                .iter()
                .zip(&conflicts)
                .all(|(block, c)| same(&block.ours, &c.ours) && same(&block.theirs, &c.theirs))
        {
            result = worked;
            note = "the file as Git left it".to_owned();
        }
    }
    let mut out = vec![
        path.to_owned(),
        eol.to_owned(),
        conflicts.len().to_string(),
        result,
        note,
    ];
    for c in conflicts {
        out.extend(rows_of(c, [base, ours, theirs]));
    }
    out
}

/// The unmerged files, each as its path, "text" or why it is not a text conflict.
fn files(root: &Path) -> Result<Vec<Vec<String>>, String> {
    Ok(unmerged(root)?
        .iter()
        .map(|file| {
            vec![
                file.path.clone(),
                why_not_text(file).unwrap_or_else(|| "text".to_owned()),
            ]
        })
        .collect())
}

/// The branch a commit is the tip of, if Git says so, else what it was given as.
fn branch_named(root: &Path, onto: &str) -> String {
    let named = repository::query(
        root,
        &[
            "name-rev",
            "--name-only",
            "--no-undefined",
            "--refs=refs/heads/*",
            "--refs=refs/remotes/*",
            "--",
            onto,
        ],
    )
    .map(text_of)
    .unwrap_or_default();
    let named = named.trim().trim_start_matches("remotes/");
    if named.is_empty() || named.contains(['~', '^', ' ']) {
        onto.to_owned()
    } else {
        named.to_owned()
    }
}

/// What to call each side: ours, the common ancestor and theirs.
fn labels(root: &Path) -> Result<Vec<String>, String> {
    let operation = crate::vcremote::operation(root)?;
    let hash = |name: &str| {
        repository::query(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )
        .map(text_of)
        .ok()
        .filter(|hash| !hash.is_empty())
    };
    let short = |hash: &str| hash.chars().take(7).collect::<String>();
    let theirs = [
        "REBASE_HEAD",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
    ]
    .into_iter()
    .find_map(hash);
    let ours = match operation[0].as_str() {
        "rebase" if !operation[4].is_empty() => {
            format!("HEAD · {}", branch_named(root, &operation[4]))
        }
        "merge" if !operation[3].is_empty() => format!("HEAD · {}", operation[3]),
        _ => "HEAD".to_owned(),
    };
    let Some(theirs_hash) = theirs else {
        return Ok(vec![
            ours,
            "common ancestor".to_owned(),
            "theirs".to_owned(),
        ]);
    };
    let base = repository::query(root, &["merge-base", "HEAD", &theirs_hash])
        .map(text_of)
        .unwrap_or_default();
    let what = if operation[0] == "rebase" && !operation[3].is_empty() {
        operation[3].clone()
    } else {
        repository::query(root, &["log", "-1", "--format=%s", &theirs_hash])
            .map(text_of)
            .unwrap_or_default()
    };
    let theirs_label = if what.is_empty() {
        short(&theirs_hash)
    } else {
        format!("{} · {what}", short(&theirs_hash))
    };
    let base_label = if base.is_empty() {
        "common ancestor".to_owned()
    } else {
        format!("common ancestor {}", short(&base))
    };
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
    repository::query(root, &["add", "--", path])
        .map_err(|error| format!("The result is written but {path} is not staged: {error}"))?;
    Ok(format!("Staged {path}"))
}

/// A temporary file in the file's directory, made whole and then renamed over it.
fn write_atomically(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let directory = target.parent().ok_or("the file has no directory")?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let temporary = directory.join(format!(".vyne-merge-{}-{nanos}", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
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

// G10: the conflicts that are not text, and the merge editor for Git's merge tool

/// The strings of a row of `conflict_rows`: the path, the kind ("text", "deleted by them",
/// "deleted by us", "deleted by both", "added by us", "added by them", "renamed",
/// "binary", "link" or "submodule"), "text" if the merge editor opens it and else
/// "other", what ours and theirs are (a line each, as they are shown), the commit (its
/// short hash and subject) that changed or deleted it on each side, the lines each
/// changed from the common ancestor, the path it was renamed from and the side that did
/// it ("ours" or "theirs"), the sides that have the file ("both", "ours", "theirs" or
/// "none") and "1" if it is binary.
const ROW: usize = 13;
/// The most files a list is made of.
const MOST_FILES: usize = 400;
/// The most of an image that is read to find its size.
const IMAGE_LIMIT: usize = 8 << 20;

/// The bytes of a blob, whatever they are.
fn raw_blob(root: &Path, hash: &str) -> Result<Vec<u8>, String> {
    let mut command = repository::git(root);
    command.args(["cat-file", "blob", hash]);
    repository::run(command, IMAGE_LIMIT, Duration::from_secs(20))
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|&b| b == 0)
}

/// Whether Git's attributes make a path binary (the `binary` macro unsets `diff` and `merge`).
fn binary_by_attributes(root: &Path, path: &str) -> bool {
    let Ok(said) = repository::query(root, &["check-attr", "-z", "diff", "merge", "--", path])
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&said).into_owned();
    let parts: Vec<&str> = text.split('\0').collect();
    parts
        .chunks(3)
        .any(|part| part.len() == 3 && part[2] == "unset")
}

/// The width and height of an image that starts with these bytes: PNG, GIF, BMP and JPEG.
fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u32::from(b[0]) << 8 | u32::from(b[1]))
    };
    let le16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u32::from(b[1]) << 8 | u32::from(b[0]))
    };
    let be32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let le32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
        return Some((be32(16)?, be32(20)?)).filter(|(w, h)| *w > 0 && *h > 0);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some((le16(6)?, le16(8)?));
    }
    if bytes.starts_with(b"BM") {
        let height = le32(22)?.cast_signed().unsigned_abs();
        return Some((le32(18)?, height)).filter(|(w, h)| *w > 0 && *h > 0);
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut at = 2;
        while at + 4 <= bytes.len() {
            if bytes[at] != 0xff {
                return None;
            }
            let marker = bytes[at + 1];
            if marker == 0xff {
                at += 1;
                continue;
            }
            if (0xd0..=0xd9).contains(&marker) || marker == 0x01 {
                at += 2;
                continue;
            }
            let length = be16(at + 2)? as usize;
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                return Some((be16(at + 7)?, be16(at + 5)?));
            }
            at += 2 + length.max(2);
        }
    }
    None
}

/// "812 B", "182 KB", "3.4 MB".
fn size_text(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1 << 20 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / f64::from(1 << 20))
    }
}

fn lines_word(n: usize) -> String {
    if n == 1 {
        "1 line".to_owned()
    } else {
        format!("{n} lines")
    }
}

/// The lines of `from` that `to` changed or removed, or added if more.
fn changed_lines(from: &str, to: &str) -> usize {
    line_changes(from, to)
        .iter()
        .map(|change| change.old.len().max(change.new.len()))
        .sum()
}

/// The commit (short hash and subject) at the end of a range that touched some paths,
/// that deleted them if `deleted`, or nothing.
fn commit_in(root: &Path, range: &str, paths: &[&str], deleted: bool) -> String {
    let mut arguments = vec!["log", "-1", "--no-show-signature", "--format=%h %s"];
    if deleted {
        arguments.push("--diff-filter=D");
    }
    arguments.extend([range, "--"]);
    arguments.extend(paths);
    repository::query(root, &arguments)
        .map(text_of)
        .unwrap_or_default()
}

/// The commit being applied (the one Git calls theirs) and the common ancestor of it and HEAD.
fn heads(root: &Path) -> (Option<String>, Option<String>) {
    let hash = |name: &str| {
        repository::query(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )
        .map(text_of)
        .ok()
        .filter(|hash| !hash.is_empty())
    };
    let theirs = [
        "REBASE_HEAD",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
    ]
    .into_iter()
    .find_map(hash);
    let base = theirs
        .as_ref()
        .and_then(|theirs| {
            repository::query(root, &["merge-base", "HEAD", theirs])
                .map(text_of)
                .ok()
        })
        .filter(|base| !base.is_empty());
    (base, theirs)
}

/// The renames Git finds between two commits, as the old and the new path.
fn renames(root: &Path, from: &str, to: &str) -> Vec<(String, String)> {
    let Ok(said) = repository::query(
        root,
        &[
            "diff",
            "-M",
            "--name-status",
            "-z",
            "--no-ext-diff",
            "--no-color",
            from,
            to,
            "--",
        ],
    ) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&said).into_owned();
    let mut parts = text.split('\0').filter(|part| !part.is_empty());
    let mut found = Vec::new();
    while let Some(status) = parts.next() {
        // Renames and copies name two paths, the others one.
        if status.starts_with(['R', 'C']) {
            if let (Some(old), Some(new)) = (parts.next(), parts.next())
                && status.starts_with('R')
            {
                found.push((old.to_owned(), new.to_owned()));
            }
        } else {
            parts.next();
        }
    }
    found
}

/// The unmerged files as rows: see `ROW`. What is slow to ask is asked for the files that
/// are not text only.
fn conflict_rows(root: &Path) -> Result<Vec<Vec<String>>, String> {
    let files = unmerged(root)?;
    let (base, theirs) = heads(root);
    let (ours_renames, their_renames) = match (&base, &theirs) {
        (Some(base), Some(theirs)) if !files.is_empty() => {
            (renames(root, base, "HEAD"), renames(root, base, theirs))
        }
        _ => (Vec::new(), Vec::new()),
    };
    let mut rows = Vec::new();
    for file in files.iter().take(MOST_FILES) {
        let has: [bool; 3] = std::array::from_fn(|n| file.stages[n].is_some());
        let blob_hash = |n: usize| file.stages[n].as_ref().map(|(_, hash)| hash.as_str());
        let data: [Option<Vec<u8>>; 3] =
            std::array::from_fn(|n| blob_hash(n).and_then(|hash| raw_blob(root, hash).ok()));
        let modes = || file.stages.iter().flatten().map(|(mode, _)| mode.as_str());
        let binary = data.iter().flatten().any(|bytes| is_binary(bytes))
            || binary_by_attributes(root, &file.path);
        let from = ours_renames
            .iter()
            .find(|(_, new)| *new == file.path)
            .map(|(old, _)| (old.clone(), "ours"))
            .or_else(|| {
                their_renames
                    .iter()
                    .find(|(_, new)| *new == file.path)
                    .map(|(old, _)| (old.clone(), "theirs"))
            });
        let by_stages = match (has[0], has[1], has[2]) {
            (true, true, false) => "deleted by them",
            (true, false, true) => "deleted by us",
            (true, false, false) => "deleted by both",
            (false, true, false) => "added by us",
            (false, false, true) => "added by them",
            (false, false, false) => "unmerged",
            _ if binary => "binary",
            _ => "text",
        };
        let kind = if modes().any(|mode| mode == "160000") {
            "submodule"
        } else if modes().any(|mode| mode == "120000") {
            "link"
        } else if from.as_ref().is_some_and(|(_, side)| match by_stages {
            "text" | "added by us" | "added by them" => true,
            // One side renamed it while the other deleted it.
            "deleted by us" => *side == "theirs",
            "deleted by them" => *side == "ours",
            _ => false,
        }) {
            "renamed"
        } else {
            by_stages
        };
        let opens = matches!(kind, "text" | "renamed") && has[1] && has[2] && !binary;
        let describe = |n: usize| -> String {
            match (&data[n], blob_hash(n)) {
                (Some(bytes), Some(_)) if binary => match image_size(bytes) {
                    Some((w, h)) => format!("{w}×{h} · {}", size_text(bytes.len())),
                    None => size_text(bytes.len()),
                },
                (Some(bytes), Some(hash)) => {
                    let lines = bytes.iter().filter(|&&b| b == b'\n').count()
                        + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"));
                    let how = match blob_hash(0) {
                        None => "added",
                        Some(base) if base != hash => "changed",
                        Some(_) => "unchanged",
                    };
                    format!("{how}, {}", lines_word(lines))
                }
                (None, Some(hash)) => repository::query(root, &["cat-file", "-s", hash])
                    .map(text_of)
                    .ok()
                    .and_then(|size| size.parse::<usize>().ok())
                    .map_or_else(|| "too big to read".to_owned(), size_text),
                (_, None) if has[0] => "deleted".to_owned(),
                (_, None) => "absent".to_owned(),
            }
        };
        let text_of_side = |n: usize| {
            data[n]
                .as_deref()
                .filter(|_| !binary)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
        };
        let changed = |n: usize| match (text_of_side(0), text_of_side(n)) {
            (Some(base), Some(side)) if has[0] && has[n] => changed_lines(base, side).to_string(),
            _ => String::new(),
        };
        let paths: Vec<&str> = std::iter::once(file.path.as_str())
            .chain(from.iter().map(|(old, _)| old.as_str()))
            .collect();
        let commit = |n: usize| match (&base, &theirs) {
            (Some(base), tip) if kind != "text" => {
                let range = if n == 1 {
                    format!("{base}..HEAD")
                } else {
                    tip.as_ref()
                        .map_or_else(String::new, |tip| format!("{base}..{tip}"))
                };
                if range.is_empty() {
                    String::new()
                } else {
                    commit_in(root, &range, &paths, has[0] && !has[n])
                }
            }
            _ => String::new(),
        };
        let survives = match (has[1], has[2]) {
            (true, true) => "both",
            (true, false) => "ours",
            (false, true) => "theirs",
            _ => "none",
        };
        rows.push(vec![
            file.path.clone(),
            kind.to_owned(),
            if opens { "text" } else { "other" }.to_owned(),
            describe(1),
            describe(2),
            commit(1),
            commit(2),
            changed(1),
            changed(2),
            from.as_ref()
                .map(|(old, _)| old.clone())
                .unwrap_or_default(),
            from.as_ref()
                .map(|(_, side)| (*side).to_owned())
                .unwrap_or_default(),
            survives.to_owned(),
            if binary { "1" } else { "" }.to_owned(),
        ]);
    }
    debug_assert!(rows.iter().all(|row| row.len() == ROW));
    Ok(rows)
}

/// Settles an unmerged path by taking a side's version ("ours" or "theirs"), keeping the
/// side that has the file and opening it for edits ("edit": ours if it has it), or
/// deleting it ("delete"): the file is written (`git checkout --ours` or `--theirs`) and
/// staged, or removed from the index and the work tree. A side that has no file is a
/// deletion. Nothing is forced. Refused as the merge editor's write is: for a path Git does
/// not list as unmerged, one outside the work tree or that is a link there, a submodule,
/// and in a repository whose settings name a filter or a merge driver. Returns what was
/// done and, for "edit", the path of the file to open.
fn act(root: &Path, path: &str, how: &str) -> Result<Vec<String>, String> {
    let file = unmerged(root)?
        .into_iter()
        .find(|file| file.path == path)
        .ok_or_else(|| format!("{path} has no conflict left"))?;
    if file
        .stages
        .iter()
        .flatten()
        .any(|(mode, _)| mode == "160000")
    {
        return Err(format!("{path} is a submodule: resolve it with Git"));
    }
    let has = |n: usize| file.stages[n].is_some();
    let side = match how {
        "ours" => Some(1),
        "theirs" => Some(2),
        "edit" if has(1) => Some(1),
        "edit" if has(2) => Some(2),
        "edit" => return Err(format!("Neither side has {path}: there is nothing to edit")),
        "delete" => None,
        _ => {
            return Err(format!(
                "{how:?} is not what to do with a conflict: ours, theirs, edit or delete"
            ));
        }
    };
    if names_programs(root)? {
        return Err("This repository's settings name a filter or a merge driver, which Git would run: do it in a terminal".to_owned());
    }
    let target = checked_path(&top_of(root)?, path)?;
    match side.filter(|&n| has(n)) {
        Some(n) => {
            repository::query(
                root,
                &[
                    "checkout",
                    if n == 1 { "--ours" } else { "--theirs" },
                    "--",
                    path,
                ],
            )?;
            repository::query(root, &["add", "--", path])?;
            let opened = if how == "edit" {
                target.display().to_string()
            } else {
                String::new()
            };
            Ok(vec![
                format!(
                    "Kept {} for {path}: staged",
                    if n == 1 { "ours" } else { "theirs" }
                ),
                opened,
            ])
        }
        None => {
            // `git rm --cached` takes every stage out of the index and refuses nothing, so the
            // file is removed here, once it is known to be a plain file inside the work tree.
            repository::query(root, &["rm", "--cached", "-q", "--", path])?;
            match std::fs::remove_file(&target) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "{path} is out of the index but cannot be removed: {error}"
                    ));
                }
            }
            Ok(vec![format!("Deleted {path}"), String::new()])
        }
    }
}

/// What one side changed from the common ancestor, as a diff: its heading, then the hunks.
fn side_diff(root: &Path, path: &str, which: &str) -> Result<String, String> {
    let file = unmerged(root)?
        .into_iter()
        .find(|file| file.path == path)
        .ok_or_else(|| format!("{path} has no conflict left"))?;
    let n = if which == "theirs" { 2 } else { 1 };
    let (Some((_, base)), Some((_, side))) = (&file.stages[0], &file.stages[n]) else {
        return Err(format!(
            "{path} has no {which} version to compare with the common ancestor"
        ));
    };
    let said = repository::query(
        root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            base,
            side,
        ],
    )?;
    let text = String::from_utf8_lossy(&said).into_owned();
    let heading = format!("{path}: what {which} changed from the common ancestor\n\n");
    if text.contains("Binary files") || text.contains("GIT binary patch") {
        return Ok(format!(
            "{heading}(a binary file: there are no lines to show)\n"
        ));
    }
    let hunks = text.find("\n@@").map_or("", |at| &text[at + 1..]);
    Ok(format!(
        "{heading}{}",
        if hunks.is_empty() {
            "(no text changes)\n"
        } else {
            hunks
        }
    ))
}

// `vyne mergetool`: the merge editor on the files Git's merge tool is given

/// The requests of `vyne mergetool` that the editor has not taken yet: base, local,
/// remote, merged and the file the answer is written in.
static ASKED: std::sync::Mutex<Vec<Vec<String>>> = std::sync::Mutex::new(Vec::new());

/// Asks the editor in this process to open the merge editor on files (the next
/// `vc-mergetool-open`). `context` is empty for Git's merge tool; for Jujutsu's it is the
/// repository's root, the path in it and the names of the base, left and right sides,
/// which follow the five paths in the request.
pub fn request_mergetool(paths: [String; 5], context: Vec<String>) {
    if let Ok(mut held) = ASKED.lock() {
        let mut ticket = paths.to_vec();
        ticket.extend(context);
        held.push(ticket);
    }
}

/// The file each merge tool's answer goes to, and the file it writes its result to.
static TOOLS: std::sync::Mutex<Vec<(PathBuf, PathBuf)>> = std::sync::Mutex::new(Vec::new());

/// The directory of an answer must be one only this user can enter, and the file in it
/// `done`: so that a request cannot have a file of someone else's written.
pub(crate) fn answer_checked(done: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let bad = || "the place for the answer is not one only you can enter".to_owned();
    if !done.is_absolute() || done.file_name().is_none_or(|name| name != "done") {
        return Err(bad());
    }
    let meta = done
        .parent()
        .and_then(|directory| std::fs::symlink_metadata(directory).ok())
        .ok_or_else(bad)?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::getuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err(bad());
    }
    Ok(())
}

/// Writes the answer, once: "resolved", "left" or "error: why".
pub(crate) fn answer(done: &Path, text: &str) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    answer_checked(done)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(done)
        .map_err(|error| format!("cannot answer: {error}"))?;
    file.write_all(format!("{text}\n").as_bytes())
        .map_err(|error| format!("cannot answer: {error}"))
}

/// A file the tool reads: one that is there, plain and not a link. `optional` allows
/// that it is not there, as Git's base is not for a file added on both sides.
fn tool_input(path: &str, what: &str, optional: bool) -> Result<Option<String>, String> {
    let given = Path::new(path);
    if !given.is_absolute() || path.contains('\0') {
        return Err(format!("{what} is not an absolute path"));
    }
    match std::fs::symlink_metadata(given) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(format!("{what} is a link: not merged here"))
        }
        Ok(meta) if meta.is_file() && meta.len() <= BLOB_LIMIT as u64 => {
            let bytes =
                std::fs::read(given).map_err(|error| format!("cannot read {what}: {error}"))?;
            if is_binary(&bytes) {
                return Err(format!(
                    "{what} is binary: choose a side in the tool's own prompt, or use the conflicts buffer of a merge"
                ));
            }
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| format!("{what} is not text: choose a side in the tool's own prompt"))
        }
        Ok(meta) if meta.is_file() => Err(format!("{what} is over 4 MiB: too big to merge here")),
        Ok(_) => Err(format!("{what} is not a plain file")),
        Err(_) if optional => Ok(None),
        Err(_) => Err(format!("{what} does not exist")),
    }
}

/// Reads what the merge editor opens on for Git's merge tool: the versions in the three
/// files, not the stages, and MERGED as Git left it. The files must be plain and not
/// links, and MERGED must lie in a work tree, outside `.git`. Returns the work tree and
/// then what `open` returns, whose path is MERGED's within the tree. A failure is also
/// written as the answer, so that the waiting `vyne mergetool` ends with it.
fn tool_open(
    base: &str,
    local: &str,
    remote: &str,
    merged: &str,
    done: &str,
    jj: Option<(&str, &str)>,
) -> Result<Vec<String>, String> {
    let done = Path::new(done);
    answer_checked(done)?;
    let read = || -> Result<Vec<String>, String> {
        let (base, ours, theirs) = (
            tool_input(base, "BASE", true)?,
            tool_input(local, "LOCAL", false)?,
            tool_input(remote, "REMOTE", false)?,
        );
        let worked = tool_input(merged, "MERGED", false)?;
        let merged = std::fs::canonicalize(merged)
            .map_err(|error| format!("cannot find MERGED: {error}"))?;
        let (top, relative, worked) = match jj {
            // Jujutsu's output file is in a directory of its own, and empty: the work tree
            // is the repository it names, and the file in it the path it names.
            Some((root, path)) => {
                use std::os::unix::fs::MetadataExt;
                let top = std::fs::canonicalize(root)
                    .ok()
                    .filter(|top| top.join(".jj").is_dir())
                    .ok_or("this is not a Jujutsu repository")?;
                let own = merged.parent().is_some_and(|directory| {
                    directory
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with("jj-resolve-"))
                        && std::fs::symlink_metadata(directory).is_ok_and(|meta| {
                            meta.is_dir() && meta.uid() == rustix::process::getuid().as_raw()
                        })
                });
                if !own {
                    return Err(
                        "MERGED is not a file that Jujutsu made for a merge tool".to_owned()
                    );
                }
                if path.is_empty() || path.starts_with(".jj/") {
                    return Err("the conflict's path is not one in the repository".to_owned());
                }
                (top, path.to_owned(), None)
            }
            None => {
                let directory = merged.parent().ok_or("MERGED has no directory")?;
                let top = std::fs::canonicalize(text_of(repository::query(
                    directory,
                    &["rev-parse", "--show-toplevel"],
                )?))
                .map_err(|error| format!("MERGED is not in a work tree: {error}"))?;
                let relative = merged
                    .strip_prefix(&top)
                    .map_err(|_| "MERGED is not inside the work tree".to_owned())?
                    .to_str()
                    .ok_or("the path is not text")?
                    .to_owned();
                (top, relative, worked)
            }
        };
        checked_path(&top, &relative)?;
        let (base, ours, theirs) = (
            base.unwrap_or_default(),
            ours.unwrap_or_default(),
            theirs.unwrap_or_default(),
        );
        let mut out = vec![top.display().to_string()];
        out.extend(build(&relative, [&base, &ours, &theirs], worked));
        TOOLS
            .lock()
            .map_err(|_| "the merge tools are locked".to_owned())?
            .push((done.to_path_buf(), merged));
        Ok(out)
    };
    read().inspect_err(|why| {
        let _ = answer(done, &format!("error: {why}"));
    })
}

/// Writes the result into MERGED, whole or not at all (no `git add`: Git's merge tool
/// does it), and answers "resolved".
fn tool_resolve(done: &str, text: &str) -> Result<String, String> {
    let done = Path::new(done);
    let merged = {
        let mut held = TOOLS
            .lock()
            .map_err(|_| "the merge tools are locked".to_owned())?;
        let at = held
            .iter()
            .position(|(file, _)| file == done)
            .ok_or("This merge tool is not waiting any more")?;
        held.remove(at).1
    };
    write_atomically(&merged, text.as_bytes())?;
    answer(done, "resolved")?;
    Ok(format!("Wrote {}", merged.display()))
}

/// Leaves MERGED as it is and answers "left".
fn tool_leave(done: &str) -> Result<String, String> {
    let done = Path::new(done);
    if let Ok(mut held) = TOOLS.lock() {
        held.retain(|(file, _)| file != done);
    }
    answer(done, "left")?;
    Ok("Left".to_owned())
}

// The panes

/// A text's tokens as byte ranges: runs of word characters, runs of space, and each
/// other character alone.
fn tokens(text: &str) -> Vec<Range<usize>> {
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for (at, c) in text.char_indices() {
        let kind = class(c);
        match (found.last_mut(), last) {
            (Some(range), Some(before)) if before == kind && kind != 2 => {
                range.end = at + c.len_utf8()
            }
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
    let (sa, sb): (Vec<&str>, Vec<&str>) = (
        ta.iter().map(|r| &a[r.clone()]).collect(),
        tb.iter().map(|r| &b[r.clone()]).collect(),
    );
    let head = sa.iter().zip(&sb).take_while(|(x, y)| x == y).count();
    let tail = sa[head..]
        .iter()
        .rev()
        .zip(sb[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&sa[head..sa.len() - tail], &sb[head..sb.len() - tail]);
    let (mut gone, mut come) = (vec![true; ma.len()], vec![true; mb.len()]);
    if ma.len() * mb.len() <= WORD_LIMIT {
        let width = mb.len() + 1;
        let mut table = vec![0u32; (ma.len() + 1) * width];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                table[i * width + j] = if ma[i] == mb[j] {
                    table[(i + 1) * width + j + 1] + 1
                } else {
                    table[(i + 1) * width + j].max(table[i * width + j + 1])
                };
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
        middle
            .iter()
            .zip(flags)
            .filter(|(r, on)| **on && !text[(*r).clone()].trim().is_empty())
            .map(|(r, _)| r.clone())
            .collect()
    };
    (ranges(&ta, a, &gone), ranges(&tb, b, &come))
}

/// The ranges of a text, which has line breaks, as ranges within each of its lines.
fn by_line(text: &str, ranges: &[Range<usize>]) -> Vec<Vec<Range<usize>>> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in lines_of(text) {
        let end = at + line.len();
        out.push(
            ranges
                .iter()
                .filter(|r| r.start >= at && r.start < end)
                .map(|r| r.start - at..r.end.min(end) - at)
                .collect(),
        );
        at = end;
    }
    out
}

/// One cell of a pane: its number, its text cut or padded to `width` characters, and
/// the byte ranges of the line (counted in the cell) the words that differ are in.
fn cell(
    number: Option<usize>,
    text: &str,
    words: &[Range<usize>],
    width: usize,
) -> (String, Vec<Range<usize>>) {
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
    let marked = words
        .iter()
        .filter(|r| r.start < text.len() && map[r.start] < end)
        .map(|r| map[r.start]..map[r.end.min(text.len())].max(map[r.start]).min(end))
        .collect();
    (out, marked)
}

/// The panes of conflict `index` of the model, `width` characters wide: a heading line,
/// then the names of the sides, then their lines side by side (at most `rows`, then a
/// note of the rest), with the words that differ from the base in the faces of words of
/// a diff. A list: the text, then each line number (from zero) and its faces in turn.
/// A pane's row: its number, its text, the ranges of its words that differ and whether it is the conflict's.
type Cell<'a> = (Option<usize>, &'a str, Vec<Range<usize>>, bool);

fn panes(
    model: &[String],
    index: usize,
    width: usize,
    heading: &str,
    names: [&str; 3],
    rows: usize,
) -> Result<Vec<String>, String> {
    let count = model
        .get(2)
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    if index >= count || model.len() < HEADER + count * STRIDE {
        return Err(format!("There is no conflict {}", index + 1));
    }
    let at = HEADER + index * STRIDE;
    let numbers: Vec<usize> = model[at..at + 3]
        .iter()
        .map(|n| n.parse().unwrap_or(1))
        .collect();
    let (base, ours, theirs) = (&model[at + 3], &model[at + 4], &model[at + 5]);
    let (our_words, base_from_ours) = words_apart(ours, base);
    let (their_words, base_from_theirs) = words_apart(theirs, base);
    let mut base_words = base_from_ours;
    base_words.extend(base_from_theirs);
    let sides = [
        ("merge-ours", "diff-added-word"),
        ("merge-base", "diff-removed-word"),
        ("merge-theirs", "diff-added-word"),
    ];
    let cw = (width.saturating_sub(2) / 3).max(24);
    // For each pane: the lines before, the conflict's and the lines after, each with its
    // number, its words that differ and whether it is the conflict's; blank rows at the
    // top bring the conflicts level.
    let context =
        |part: usize, at: usize| model.get(at + 6 + part).map(String::as_str).unwrap_or("");
    let cells: Vec<Vec<Cell>> = [
        (0, ours, &our_words, numbers[1]),
        (1, base, &base_words, numbers[0]),
        (2, theirs, &their_words, numbers[2]),
    ]
    .iter()
    .map(|(n, text, words, first)| {
        let (before, after) = (
            lines_of(context(n * 2, at)),
            lines_of(context(n * 2 + 1, at)),
        );
        let mut rows = Vec::new();
        for (k, line) in before.iter().enumerate() {
            rows.push((
                first.checked_sub(before.len() - k),
                *line,
                Vec::new(),
                false,
            ));
        }
        for (k, (line, marked)) in lines_of(text)
            .into_iter()
            .zip(by_line(text, words))
            .enumerate()
        {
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
            let mut rows: Vec<_> = (0..top - lead(n))
                .map(|_| (None, "", Vec::new(), false))
                .collect();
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
                    specs.push(format!(
                        "{} {} {}",
                        from + range.start,
                        from + range.end,
                        sides[n].1
                    ));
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
    engine.register_fn("vc-merge-open", |root: String, path: String| {
        open(full(&root)?, &path)
    });
    engine.register_fn("vc-merge-labels", |root: String| labels(full(&root)?));
    engine.register_fn("vc-merge-conflicts", |root: String| {
        conflict_rows(full(&root)?)
    });
    engine.register_fn("vc-merge-act", |root: String, path: String, how: String| {
        act(full(&root)?, &path, &how)
    });
    engine.register_fn(
        "vc-merge-side-diff",
        |root: String, path: String, side: String| side_diff(full(&root)?, &path, &side),
    );
    engine.register_fn("vc-mergetool-asked", || -> Vec<Vec<String>> {
        ASKED
            .lock()
            .map(|mut held| std::mem::take(&mut *held))
            .unwrap_or_default()
    });
    engine.register_fn(
        "vc-mergetool-open",
        |base: String, local: String, remote: String, merged: String, done: String| {
            tool_open(&base, &local, &remote, &merged, &done, None)
        },
    );
    engine.register_fn(
        "vc-jj-mergetool-open",
        |base: String,
         local: String,
         remote: String,
         merged: String,
         done: String,
         root: String,
         path: String| {
            tool_open(&base, &local, &remote, &merged, &done, Some((&root, &path)))
        },
    );
    engine.register_fn("vc-mergetool-resolve", |done: String, text: String| {
        tool_resolve(&done, &text)
    });
    engine.register_fn("vc-mergetool-leave", |done: String| tool_leave(&done));
    engine.register_fn(
        "vc-merge-resolve",
        |root: String, path: String, text: String| resolve(full(&root)?, &path, &text),
    );
    engine.register_fn(
        "vc-merge-choose",
        |result: String, which: i64, how: String| choose(&result, which, &how),
    );
    engine.register_fn("vc-merge-standing", |model: Vec<String>, result: String| {
        standing(&model, &result)
    });
    engine.register_fn(
        "vc-merge-taken",
        |model: Vec<String>, result: String, hows: Vec<String>| taken(&model, &result, &hows),
    );
    engine.register_fn("vc-merge-markers", |result: String| {
        markers_in(&result)
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
    });
    engine.register_fn(
        "vc-merge-panes",
        |model: Vec<String>,
         index: i64,
         width: i64,
         heading: String,
         ours: String,
         base: String,
         theirs: String,
         rows: i64| {
            let to = |n: i64| usize::try_from(n).unwrap_or(0);
            panes(
                &model,
                to(index),
                to(width),
                &heading,
                [&ours, &base, &theirs],
                to(rows).max(1),
            )
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_an_image_is_read_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 1, 0, 0, 0, 0, 200]);
        assert_eq!(image_size(&png), Some((256, 200)));
        assert_eq!(image_size(b"GIF89a\x0a\0\x14\0"), Some((10, 20)));
        assert_eq!(image_size(b"not an image"), None);
        assert_eq!(
            image_size(b"\x89PNG\r\n\x1a\n"),
            None,
            "a cut header is no size"
        );
        let jpeg = [0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 30, 0, 40, 1, 0, 0];
        assert_eq!(image_size(&jpeg), Some((40, 30)));
    }

    #[test]
    fn sizes_and_lines_are_said_in_words() {
        assert_eq!(
            (
                size_text(812).as_str(),
                size_text(182 * 1024).as_str(),
                size_text(3 << 20).as_str()
            ),
            ("812 B", "182 KB", "3.0 MB")
        );
        assert_eq!(
            (lines_word(1).as_str(), lines_word(2).as_str()),
            ("1 line", "2 lines")
        );
        assert!(is_binary(b"a\0b") && !is_binary(b"abc"));
    }

    #[test]
    fn the_answer_of_a_merge_tool_goes_only_where_this_user_alone_can_enter() {
        use std::os::unix::fs::PermissionsExt;
        let directory = std::env::temp_dir().join(format!("vyne-answer-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let done = directory.join("done");
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            answer(&done, "resolved").is_err(),
            "a place others can enter is refused"
        );
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            answer(&directory.join("other"), "resolved").is_err(),
            "only a file named done"
        );
        assert!(
            answer(Path::new("done"), "resolved").is_err(),
            "only an absolute path"
        );
        answer(&done, "resolved").unwrap();
        assert_eq!(std::fs::read_to_string(&done).unwrap(), "resolved\n");
        assert!(answer(&done, "left").is_err(), "an answer is given once");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn the_files_of_a_merge_tool_must_be_plain_files_and_not_links() {
        let directory = std::env::temp_dir().join(format!("vyne-tool-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("f");
        std::fs::write(&file, "text\n").unwrap();
        let link = directory.join("l");
        let _ = std::os::unix::fs::symlink(&file, &link);
        let (f, l) = (file.to_str().unwrap(), link.to_str().unwrap());
        assert_eq!(
            tool_input(f, "LOCAL", false).unwrap().as_deref(),
            Some("text\n")
        );
        assert!(
            tool_input(l, "LOCAL", false)
                .unwrap_err()
                .contains("is a link")
        );
        assert!(
            tool_input("relative", "LOCAL", false)
                .unwrap_err()
                .contains("absolute")
        );
        assert!(
            tool_input(directory.to_str().unwrap(), "LOCAL", false)
                .unwrap_err()
                .contains("not a plain file")
        );
        assert_eq!(
            tool_input(directory.join("none").to_str().unwrap(), "BASE", true).unwrap(),
            None
        );
        assert!(
            tool_input(directory.join("none").to_str().unwrap(), "LOCAL", false)
                .unwrap_err()
                .contains("does not exist")
        );
        std::fs::write(&file, b"a\0b").unwrap();
        assert!(
            tool_input(f, "LOCAL", false)
                .unwrap_err()
                .contains("binary")
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    fn conflicts(pieces: &[Piece]) -> Vec<&Conflict> {
        pieces
            .iter()
            .filter_map(|piece| {
                if let Piece::Conflict(c) = piece {
                    Some(c)
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn what_one_side_changed_is_taken_and_what_both_changed_is_a_conflict() {
        let pieces = merge3("a\nb\nc\nd\ne\n", "a\nB\nc\nd\ne\n", "a\nb\nc\nD\nE\n");
        assert!(conflicts(&pieces).is_empty());
        assert_eq!(write_result(&pieces, "\n"), "a\nB\nc\nD\nE\n");
        let pieces = merge3("a\nb\nc\n", "a\nx\nc\n", "a\ny\nc\n");
        let found = conflicts(&pieces);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (
                found[0].base.as_str(),
                found[0].ours.as_str(),
                found[0].theirs.as_str()
            ),
            ("b\n", "x\n", "y\n")
        );
        assert_eq!(found[0].at, [2, 2, 2]);
        assert_eq!(
            write_result(&pieces, "\n"),
            "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\nc\n"
        );
        // The same change on both sides is no conflict.
        assert!(conflicts(&merge3("a\nb\n", "a\nz\n", "a\nz\n")).is_empty());
    }

    #[test]
    fn lines_both_sides_share_are_kept_out_of_a_conflict() {
        let pieces = merge3("a\nb\nc\n", "a\nx\nq\nc\n", "a\ny\nq\nc\n");
        let found = conflicts(&pieces);
        assert_eq!(
            (found[0].ours.as_str(), found[0].theirs.as_str()),
            ("x\n", "y\n")
        );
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
        assert_eq!(
            write_result(&pieces, "\n"),
            "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\n"
        );
    }

    #[test]
    fn a_choice_replaces_the_block_and_nothing_else() {
        let text = "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n";
        let apply = |which, how: &str| {
            let said = choose(text, which, how).unwrap();
            let (from, to): (usize, usize) = (said[0].parse().unwrap(), said[1].parse().unwrap());
            format!("{}{}{}", &text[..from], said[2], &text[to..])
        };
        assert_eq!(
            apply(0, "ours"),
            "a\nx\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n"
        );
        assert_eq!(
            apply(0, "theirs"),
            "a\ny\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n"
        );
        assert_eq!(
            apply(0, "both"),
            "a\nx\ny\nc\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n"
        );
        assert_eq!(
            apply(1, "neither"),
            "a\n<<<<<<< ours\nx\n||||||| base\nb\n=======\ny\n>>>>>>> theirs\nc\n"
        );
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
        let back = format!(
            "{}{}{}",
            &after[..from],
            &text[from..to],
            &after[from + said[2].len()..]
        );
        assert_eq!(back, text);
    }

    #[test]
    fn markers_left_are_found() {
        assert!(markers_in("a\nb\n").is_empty());
        assert_eq!(
            markers_in("a\n<<<<<<< ours\nx\n=======\ny\n>>>>>>> theirs\n"),
            [2, 4, 6]
        );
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
        assert_eq!(
            result,
            "a\r\n<<<<<<< ours\r\nx\r\n||||||| base\r\nb\r\n=======\r\ny\r\n>>>>>>> theirs\r\nc\r\n"
        );
        let found = blocks(&result);
        assert_eq!(
            (found[0].ours.as_str(), found[0].theirs.as_str()),
            ("x\r\n", "y\r\n")
        );
        let said = choose(&result, -1, "both").unwrap();
        assert_eq!(said[2], "x\r\ny\r\n");
        assert_eq!(eol_of(&["a\nb\n", "a\n"]), "\n");
    }

    #[test]
    fn blocks_are_the_conflicts_of_the_model_after_hand_edits() {
        let pieces = merge3("a\nb\nc\nd\ne\n", "a\nx\nc\nd\nq\n", "a\ny\nc\nd\nr\n");
        let mut model = vec![
            "f".to_owned(),
            "\n".to_owned(),
            "2".to_owned(),
            String::new(),
            String::new(),
        ];
        for c in conflicts(&pieces) {
            model.extend(rows_of(
                c,
                ["a\nb\nc\nd\ne\n", "a\nx\nc\nd\nq\n", "a\ny\nc\nd\nr\n"],
            ));
        }
        let result = write_result(&pieces, "\n");
        let all = standing(&model, &result);
        assert_eq!(
            all.iter().map(|row| row[0].as_str()).collect::<Vec<_>>(),
            ["0", "1"]
        );
        // The first is chosen: the one left is still the second conflict.
        let said = choose(&result, 0, "ours").unwrap();
        let after = format!(
            "{}{}{}",
            &result[..said[0].parse::<usize>().unwrap()],
            said[2],
            &result[said[1].parse::<usize>().unwrap()..]
        );
        let left = standing(&model, &after);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0][0], "1");
        assert_eq!(left[0][1], "4");
    }

    fn model_of(base: &str, ours: &str, theirs: &str) -> (Vec<String>, String) {
        let pieces = merge3(base, ours, theirs);
        let result = write_result(&pieces, "\n");
        let found = conflicts(&pieces);
        let mut model = vec![
            "f".to_owned(),
            "\n".to_owned(),
            found.len().to_string(),
            result.clone(),
            String::new(),
        ];
        for c in found {
            model.extend(rows_of(c, [base, ours, theirs]));
        }
        (model, result)
    }

    #[test]
    fn panes_show_lines_of_context_in_plain_and_the_conflict_in_the_faces() {
        let (model, _) = model_of(
            "1\n2\n3\n4\nb\n6\n7\n8\n9\n",
            "1\n2\n3\n4\no\n6\n7\n8\n9\n",
            "1\n2\n3\n4\nt\n6\n7\n8\n9\n",
        );
        let said = panes(&model, 0, 90, "h", ["Ours", "Base", "Theirs"], 20).unwrap();
        let lines: Vec<&str> = said[0].lines().collect();
        // A heading, the names, three lines before, the conflict, three after.
        assert_eq!(lines.len(), 2 + 3 + 1 + 3, "{lines:?}");
        assert!(
            lines[2].contains("2")
                && lines[4].contains("4")
                && lines[5].contains("o")
                && lines[5].contains("b")
                && lines[5].contains("t")
        );
        assert!(lines[8].contains("8"));
        let faces = |row: usize| {
            said[1..]
                .chunks(2)
                .find(|pair| pair[0] == row.to_string())
                .unwrap()[1]
                .clone()
        };
        assert!(faces(5).contains("merge-ours") && !faces(4).contains("merge-ours"));
    }

    #[test]
    fn a_choice_is_tagged_with_the_side_it_took_and_markers_and_edits_are_not() {
        let (model, result) = model_of("a\nb\nc\nd\ne\n", "a\nx\nc\nd\nq\n", "a\ny\nc\nd\nr\n");
        let first = choose(&result, 0, "both").unwrap();
        let after = format!(
            "{}{}{}",
            &result[..first[0].parse::<usize>().unwrap()],
            first[2],
            &result[first[1].parse::<usize>().unwrap()..]
        );
        let rows = taken(&model, &after, &["both".to_owned(), String::new()]);
        assert_eq!(rows, vec![vec!["1", "2", "ours"], vec!["2", "3", "theirs"]]);
        // Neither is tagged until it is chosen, and a hand edit of a chosen block drops its tag.
        assert!(taken(&model, &result, &[]).is_empty());
        let edited = after.replace("x\n", "xx\n");
        assert_eq!(
            taken(&model, &edited, &["both".to_owned(), String::new()]).len(),
            0
        );
    }

    #[test]
    fn words_that_differ_are_found() {
        let (ours, base) = words_apart("self.write_atomic(&path)?;", "self.write(&path)?;");
        assert_eq!(
            ours.iter()
                .map(|r| &"self.write_atomic(&path)?;"[r.clone()])
                .collect::<Vec<_>>(),
            ["write_atomic"]
        );
        assert_eq!(
            base.iter()
                .map(|r| &"self.write(&path)?;"[r.clone()])
                .collect::<Vec<_>>(),
            ["write"]
        );
        let (a, b) = words_apart("same", "same");
        assert!(a.is_empty() && b.is_empty());
    }

    #[test]
    fn panes_lay_the_three_sides_out() {
        let pieces = merge3("let a = 1;\n", "let a = 2;\n", "let b = 1;\n");
        let c = conflicts(&pieces)[0].clone();
        let mut model = vec![
            "f".to_owned(),
            "\n".to_owned(),
            "1".to_owned(),
            String::new(),
            String::new(),
        ];
        model.extend(rows_of(
            &c,
            ["let a = 1;\n", "let a = 2;\n", "let b = 1;\n"],
        ));
        let said = panes(
            &model,
            0,
            90,
            "conflict 1 of 1",
            ["Ours", "Base", "Theirs"],
            5,
        )
        .unwrap();
        let lines: Vec<&str> = said[0].lines().collect();
        assert_eq!(lines[0], "conflict 1 of 1");
        assert!(lines[1].contains("Ours") && lines[1].contains("Theirs"));
        assert!(
            lines[2].contains("let a = 2;")
                && lines[2].contains("let a = 1;")
                && lines[2].contains("let b = 1;")
        );
        assert!(
            said[1..]
                .chunks(2)
                .any(|pair| pair[1].contains("diff-added-word"))
        );
        assert!(panes(&model, 3, 90, "", ["", "", ""], 5).is_err());
    }

    #[test]
    fn only_a_path_inside_the_work_tree_is_written() {
        let top = std::env::temp_dir().canonicalize().unwrap();
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            ".git/config",
            "dir/.GIT/hooks/x",
            "a\0b",
        ] {
            assert!(checked_path(&top, bad).is_err(), "{bad:?}");
        }
    }
}
