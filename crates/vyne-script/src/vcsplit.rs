//! J3 (M9): Vyne as Jujutsu's diff editor, for `jj split -i` and `jj squash -i`. The two
//! directory trees `vyne diffedit LEFT RIGHT` is given are read into files, hunks, lines
//! and the Tree-sitter items the lines change; what the user chose (changed lines, by
//! number) is written into RIGHT, whole or not at all for each file, by a small patch
//! engine. Scheme draws the buffer and keeps the choice; every rule is here. See
//! `docs/site/vc.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::Change;
use vyne_core::diff::line_changes;

use crate::vcmerge::{answer, answer_checked};

/// The most a file may be to be chosen by lines.
const BLOB_LIMIT: usize = 4 << 20;
/// The most entries of a tree, and the most files and changed lines that are shown.
const MOST_ENTRIES: usize = 20_000;
const MOST_FILES: usize = 400;
const MOST_LINES_A_FILE: usize = 5_000;
const MOST_LINES: usize = 30_000;
/// The most items of a file that are told apart: a file with more is chosen by lines.
const MOST_ITEMS: usize = 2_000;
/// Jujutsu's note to the person editing the right side, which is no file of the change.
const INSTRUCTIONS: &str = "JJ-INSTRUCTIONS";

// The trees

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    File,
    Link,
}

/// What a tree holds at a path: a file with its bytes (none if over the limit), or a
/// link with the text of its target, which is never followed.
#[derive(Clone, Debug)]
struct Entry {
    form: Form,
    mode: u32,
    size: u64,
    bytes: Option<Vec<u8>>,
    path: PathBuf,
}

/// Whether a link's target stays within the tree from the directory `at` (the number of
/// directories of the tree it is in), judged by its words alone: nothing is followed.
fn stays(target: &Path, at: usize, top: &[&Path]) -> bool {
    if target.is_absolute() {
        return top.iter().any(|top| target.starts_with(top));
    }
    let mut depth = at;
    for part in target.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}

/// Everything in a tree by its path from the top, in order, without following a link.
/// A link that points out of the tree, or anything but a file, link or directory, is
/// an error: so is a tree of more than `MOST_ENTRIES` entries.
fn list(top: &Path) -> Result<BTreeMap<String, Entry>, String> {
    if !top.is_absolute() {
        return Err(format!("{} is not a full path", top.display()));
    }
    match std::fs::symlink_metadata(top) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(format!("{} is not a directory", top.display())),
        Err(error) => return Err(format!("cannot read {}: {error}", top.display())),
    }
    let canonical = std::fs::canonicalize(top).map_err(|error| error.to_string())?;
    let mut found = BTreeMap::new();
    let mut stack = vec![(top.to_path_buf(), String::new(), 0usize)];
    while let Some((directory, prefix, depth)) = stack.pop() {
        let read = std::fs::read_dir(&directory)
            .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
        for item in read {
            let item = item.map_err(|error| error.to_string())?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| "a name that is not text".to_owned())?;
            if prefix.is_empty() && name == INSTRUCTIONS {
                continue;
            }
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let path = item.path();
            let meta = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
            let kind = meta.file_type();
            if found.len() >= MOST_ENTRIES {
                return Err(format!(
                    "more than {MOST_ENTRIES} files: too many to choose from"
                ));
            }
            if kind.is_dir() {
                stack.push((path, relative, depth + 1));
            } else if kind.is_symlink() {
                let target = std::fs::read_link(&path).map_err(|error| error.to_string())?;
                if !stays(&target, depth, &[top, &canonical]) {
                    return Err(format!(
                        "{relative} is a link that points out of the tree: not followed"
                    ));
                }
                let bytes = target.as_os_str().as_bytes().to_vec();
                let size = bytes.len() as u64;
                found.insert(
                    relative,
                    Entry {
                        form: Form::Link,
                        mode: 0,
                        size,
                        bytes: Some(bytes),
                        path,
                    },
                );
            } else if kind.is_file() {
                let size = meta.len();
                let bytes = if size <= BLOB_LIMIT as u64 {
                    Some(
                        std::fs::read(&path)
                            .map_err(|error| format!("cannot read {relative}: {error}"))?,
                    )
                } else {
                    None
                };
                found.insert(
                    relative,
                    Entry {
                        form: Form::File,
                        mode: meta.permissions().mode() & 0o7777,
                        size,
                        bytes,
                        path,
                    },
                );
            } else {
                return Err(format!("{relative} is not a file, a link or a directory"));
            }
        }
    }
    Ok(found)
}

/// Whether a tree is one `vyne diffedit` may be given: an absolute directory, not a
/// link, with no link in it that points out of it and nothing but files, links and
/// directories.
pub fn check_tree(top: &str) -> Result<(), String> {
    if top.contains('\0') {
        return Err("the path has a NUL in it".to_owned());
    }
    list(Path::new(top)).map(|_| ())
}

fn same_file(a: &Entry, b: &Entry) -> bool {
    if a.form != b.form || a.mode != b.mode || a.size != b.size {
        return false;
    }
    if let (Some(x), Some(y)) = (&a.bytes, &b.bytes) {
        return x == y;
    }
    // Over the limit: read in pieces, each filled before it is compared.
    use std::io::Read;
    let (Ok(x), Ok(y)) = (std::fs::File::open(&a.path), std::fs::File::open(&b.path)) else {
        return false;
    };
    let (mut x, mut y) = (std::io::BufReader::new(x), std::io::BufReader::new(y));
    let fill = |from: &mut dyn Read, into: &mut [u8]| -> usize {
        let mut got = 0;
        while got < into.len() {
            match from.read(&mut into[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        got
    };
    let (mut p, mut q) = ([0u8; 65536], [0u8; 65536]);
    loop {
        let (n, m) = (fill(&mut x, &mut p), fill(&mut y, &mut q));
        if n != m || p[..n] != q[..m] {
            return false;
        }
        if n == 0 {
            return true;
        }
    }
}

// The model

/// A changed line: its sign, text without its line break, the hunk and the item it is
/// in, and its number on each side.
struct Line {
    sign: char,
    text: String,
    hunk: usize,
    item: usize,
    left: Option<usize>,
    right: Option<usize>,
}

/// A part of a file that Tree-sitter names, such as a function or a section.
struct Item {
    label: String,
    short: String,
    kind: String,
    parent: Option<usize>,
    newness: &'static str,
    direct: usize,
    first: usize,
}

struct File {
    path: String,
    state: &'static str,
    language: String,
    note: String,
    left: Option<Entry>,
    right: Option<Entry>,
    /// Texts and line changes, for a file chosen by lines.
    texts: Option<(String, String, Vec<Change>)>,
    lines: Vec<Line>,
    items: Vec<Item>,
    hunks: Vec<String>,
}

impl File {
    fn whole(&self) -> bool {
        self.texts.is_none()
    }
}

fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn language_label(name: &str) -> String {
    match name {
        "rust" => "Rust",
        "markdown" => "Markdown",
        "python" => "Python",
        "javascript" => "JavaScript",
        "typescript" => "TypeScript",
        "tsx" => "TSX",
        "go" => "Go",
        "c" => "C",
        "cpp" => "C++",
        "css" => "CSS",
        "json" => "JSON",
        "bash" => "Bash",
        "yaml" => "YAML",
        "scheme" => "Scheme",
        other => return other.to_owned(),
    }
    .to_owned()
}

/// A named part of a text: its words, what it is, and the lines it covers.
struct Sym {
    key: (String, String),
    label: String,
    short: String,
    kind: String,
    lines: Range<usize>,
    parent: Option<usize>,
}

/// The items of a text, outermost first, with each one's enclosing item: Tree-sitter's
/// symbols of the file's own grammar. None if the language has no symbols.
fn symbols_of(
    language: &'static vyne_syntax::Language,
    text: &str,
    markdown: bool,
) -> Option<Vec<Sym>> {
    let bytes = text.as_bytes();
    let tree =
        vyne_syntax::Tree::parse(language, |at| &bytes[at.min(bytes.len())..], None, || false)?;
    let mut found = tree
        .symbols(None, |range| text.get(range).unwrap_or("").to_owned())
        .ok()?;
    found.sort_by_key(|symbol| (symbol.range.start, std::cmp::Reverse(symbol.range.end)));
    let mut starts: Vec<usize> = vec![0];
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        at += line.len();
        starts.push(at);
    }
    let line_of = |byte: usize| {
        starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    };
    let mut out: Vec<Sym> = Vec::new();
    let mut open: Vec<(usize, usize)> = Vec::new();
    for symbol in found {
        while open
            .last()
            .is_some_and(|&(_, end)| end <= symbol.range.start)
        {
            open.pop();
        }
        let first = text
            .get(symbol.range.clone())
            .and_then(|body| body.lines().find(|line| !line.trim().is_empty()))
            .unwrap_or("")
            .trim();
        let first = first.trim_end_matches('{').trim_end();
        let shown: String = first.chars().take(70).collect();
        let last = symbol.range.end.saturating_sub(1).max(symbol.range.start);
        let name = symbol.name.clone();
        out.push(Sym {
            key: (symbol.kind.clone(), name.clone()),
            label: if markdown {
                format!("section {shown}")
            } else {
                shown.clone()
            },
            short: if markdown {
                shown
            } else {
                name.split_whitespace().last().unwrap_or("").to_owned()
            },
            kind: symbol.kind,
            lines: line_of(symbol.range.start)..line_of(last) + 1,
            parent: open.last().map(|&(index, _)| index),
        });
        open.push((out.len() - 1, symbol.range.end));
    }
    Some(out)
}

/// The innermost item whose lines hold `line`.
fn innermost(syms: &[Sym], line: usize) -> Option<usize> {
    syms.iter()
        .enumerate()
        .filter(|(_, sym)| sym.lines.contains(&line))
        .min_by_key(|(_, sym)| sym.lines.len())
        .map(|(index, _)| index)
}

/// Gives each changed line the item it changes: a line added belongs to the innermost
/// item of the new text that holds it, a line taken away to the innermost of the old
/// text, and an item of the old text that the new one has again (the same words, the
/// same place among those that have them) is the same item. Lines in no item belong
/// to one for the rest of the file. Items with nothing changed in them are dropped by
/// the caller.
fn group(
    language: &'static vyne_syntax::Language,
    left: &str,
    right: &str,
    markdown: bool,
    lines: &mut [Line],
) -> Option<Vec<Item>> {
    let new = symbols_of(language, right, markdown)?;
    let old = symbols_of(language, left, markdown)?;
    if new.len() + old.len() > MOST_ITEMS {
        return None;
    }
    // The old items that the new text has again.
    let mut seen: HashMap<&(String, String), Vec<usize>> = HashMap::new();
    for (index, sym) in new.iter().enumerate() {
        seen.entry(&sym.key).or_default().push(index);
    }
    let mut count: HashMap<&(String, String), usize> = HashMap::new();
    let mut of_old: Vec<usize> = Vec::new();
    let mut extra = new.len();
    for sym in &old {
        let nth = count.entry(&sym.key).or_default();
        let again = seen.get(&sym.key).and_then(|all| all.get(*nth)).copied();
        *nth += 1;
        of_old.push(again.unwrap_or_else(|| {
            extra += 1;
            extra - 1
        }));
    }
    let top = extra;
    let make = |sym: &Sym, parent: Option<usize>, newness| Item {
        label: sym.label.clone(),
        short: sym.short.clone(),
        kind: sym.kind.clone(),
        parent,
        newness,
        direct: 0,
        first: usize::MAX,
    };
    let matched: HashSet<usize> = of_old
        .iter()
        .copied()
        .filter(|&index| index < new.len())
        .collect();
    let mut items: Vec<Item> = new
        .iter()
        .enumerate()
        .map(|(index, sym)| {
            make(
                sym,
                sym.parent,
                if matched.contains(&index) { "" } else { "new" },
            )
        })
        .collect();
    for (index, sym) in old.iter().enumerate() {
        if of_old[index] >= new.len() {
            items.push(make(sym, sym.parent.map(|parent| of_old[parent]), "gone"));
        }
    }
    items.push(Item {
        label: "outside any item".to_owned(),
        short: "outside any item".to_owned(),
        kind: "top".to_owned(),
        parent: None,
        newness: "",
        direct: 0,
        first: usize::MAX,
    });
    for line in lines.iter_mut() {
        line.item = match (line.sign, line.right, line.left) {
            ('+', Some(at), _) => innermost(&new, at).unwrap_or(top),
            (_, _, Some(at)) => innermost(&old, at).map_or(top, |sym| of_old[sym]),
            _ => top,
        };
    }
    // A blank line between items goes with the item that is changed beside it in its hunk
    // (the one after it, else the one before), not with the rest of the file.
    for index in 0..lines.len() {
        if lines[index].item != top || !lines[index].text.trim().is_empty() {
            continue;
        }
        let hunk = lines[index].hunk;
        let beside = (index + 1..lines.len())
            .take_while(|&at| lines[at].hunk == hunk)
            .chain((0..index).rev().take_while(|&at| lines[at].hunk == hunk))
            .map(|at| lines[at].item)
            .find(|&item| item != top);
        if let Some(item) = beside {
            lines[index].item = item;
        }
    }
    for (index, line) in lines.iter().enumerate() {
        let item = &mut items[line.item];
        item.direct += 1;
        item.first = item.first.min(index);
    }
    // What is changed inside an item is also under its enclosing items.
    let mut reach: Vec<usize> = items.iter().map(|item| item.first).collect();
    for index in 0..items.len() {
        let first = items[index].first;
        let mut up = items[index].parent;
        while let Some(parent) = up {
            reach[parent] = reach[parent].min(first);
            up = items[parent].parent;
        }
    }
    for (item, first) in items.iter_mut().zip(reach) {
        item.first = first;
    }
    Some(items)
}

/// Reads two trees into the changed files: each with its lines by number and, where it
/// has a grammar, the items they change.
fn read_model(left: &Path, right: &Path) -> Result<Vec<File>, String> {
    let (old, new) = (list(left)?, list(right)?);
    let mut paths: Vec<&String> = old.keys().chain(new.keys()).collect();
    paths.sort();
    paths.dedup();
    let mut files = Vec::new();
    let mut total = 0usize;
    for path in paths {
        let (l, r) = (old.get(path), new.get(path));
        if let (Some(a), Some(b)) = (l, r)
            && same_file(a, b)
        {
            continue;
        }
        if files.len() >= MOST_FILES {
            return Err(format!(
                "more than {MOST_FILES} files changed: too many to choose from here"
            ));
        }
        let mut file = File {
            path: path.clone(),
            state: match (l, r) {
                (None, _) => "added",
                (_, None) => "deleted",
                _ => "modified",
            },
            language: String::new(),
            note: String::new(),
            left: l.cloned(),
            right: r.cloned(),
            texts: None,
            lines: Vec::new(),
            items: Vec::new(),
            hunks: Vec::new(),
        };
        let whole = |file: &mut File, state: &'static str, note: &str, sign: char, text: String| {
            file.state = state;
            file.note = note.to_owned();
            file.lines = vec![Line {
                sign,
                text,
                hunk: 0,
                item: 0,
                left: None,
                right: None,
            }];
            file.hunks = vec![String::new()];
        };
        let forms = (l.map(|e| e.form), r.map(|e| e.form));
        let text_of = |entry: Option<&Entry>| -> Result<String, &'static str> {
            let Some(entry) = entry else {
                return Ok(String::new());
            };
            let Some(bytes) = entry.bytes.as_ref() else {
                return Err("too-big");
            };
            if bytes.contains(&0) {
                return Err("binary");
            }
            String::from_utf8(bytes.clone()).map_err(|_| "binary")
        };
        if forms.0 == Some(Form::Link) || forms.1 == Some(Form::Link) {
            let what = match (l, r) {
                (Some(a), Some(b)) if a.form == Form::Link && b.form == Form::Link => {
                    "link changes"
                }
                (_, None) => "link removed",
                (None, _) => "link added",
                _ => "file and link swap",
            };
            whole(
                &mut file,
                "link",
                "link: chosen whole",
                '~',
                what.to_owned(),
            );
        } else {
            match (text_of(l), text_of(r)) {
                (Ok(a), Ok(b)) => {
                    let changes = line_changes(&a, &b);
                    let n: usize = changes.iter().map(|c| c.old.len() + c.new.len()).sum();
                    if n == 0 {
                        // An empty file added or removed, or only the mode changed.
                        let (state, text) = match (l, r) {
                            (None, _) => ("added", "empty file added"),
                            (_, None) => ("deleted", "empty file removed"),
                            _ => ("mode", "mode changes"),
                        };
                        let mode = |e: Option<&Entry>| e.map_or(0, |e| e.mode);
                        let text = if state == "mode" {
                            format!("mode {:o} to {:o}", mode(l), mode(r))
                        } else {
                            text.to_owned()
                        };
                        whole(
                            &mut file,
                            state,
                            &format!("{state}: chosen whole"),
                            '~',
                            text,
                        );
                    } else if n > MOST_LINES_A_FILE || total + n > MOST_LINES {
                        whole(
                            &mut file,
                            "large",
                            "too many changed lines: chosen whole",
                            '~',
                            format!("{n} changed lines"),
                        );
                    } else {
                        total += n;
                        let (ol, nl) = (lines_of(&a), lines_of(&b));
                        let mut hunk = 0usize;
                        let mut last_end: Option<usize> = None;
                        let mut spans: Vec<(Range<usize>, Range<usize>)> = Vec::new();
                        for change in &changes {
                            if last_end.is_some_and(|end| change.old.start.saturating_sub(end) > 6)
                            {
                                hunk += 1;
                            }
                            if spans.len() <= hunk {
                                spans.push((change.old.clone(), change.new.clone()));
                            } else if let Some(span) = spans.get_mut(hunk) {
                                span.0.end = change.old.end;
                                span.1.end = change.new.end;
                            }
                            last_end = Some(change.old.end);
                            let trim = |line: &str| line.trim_end_matches(['\n', '\r']).to_owned();
                            for at in change.old.clone() {
                                file.lines.push(Line {
                                    sign: '-',
                                    text: trim(ol[at]),
                                    hunk,
                                    item: 0,
                                    left: Some(at),
                                    right: None,
                                });
                            }
                            for at in change.new.clone() {
                                file.lines.push(Line {
                                    sign: '+',
                                    text: trim(nl[at]),
                                    hunk,
                                    item: 0,
                                    left: None,
                                    right: Some(at),
                                });
                            }
                        }
                        file.hunks = spans
                            .iter()
                            .map(|(o, n)| {
                                format!(
                                    "@@ -{},{} +{},{} @@",
                                    o.start + 1,
                                    o.len(),
                                    n.start + 1,
                                    n.len()
                                )
                            })
                            .collect();
                        let grammar = crate::vcs::grammar_of(path);
                        file.note = match (file.state, grammar) {
                            ("added", _) => "new file: chosen by lines, or whole with f".to_owned(),
                            ("deleted", _) => {
                                "deleted file: chosen by lines, or whole with f".to_owned()
                            }
                            (_, Some(_)) => String::new(),
                            (_, None) => "no grammar: chosen by lines".to_owned(),
                        };
                        if let Some(grammar) = grammar {
                            file.language = language_label(grammar.name());
                            let markdown = grammar.name() == "markdown";
                            let mut lines = std::mem::take(&mut file.lines);
                            if let Some(items) = group(grammar, &a, &b, markdown, &mut lines) {
                                file.items = items;
                            } else {
                                file.note = "no items found: chosen by lines".to_owned();
                            }
                            file.lines = lines;
                        }
                        file.texts = Some((a, b, changes));
                    }
                }
                (Err(why), _) | (_, Err(why)) => {
                    let (state, note, text) = if why == "too-big" {
                        ("too-big", "over 4 MiB: chosen whole", "file over 4 MiB")
                    } else {
                        ("binary", "binary: chosen whole", "binary file changes")
                    };
                    whole(&mut file, state, note, '~', text.to_owned());
                }
            }
        }
        files.push(file);
    }
    Ok(files)
}

/// The model as rows of strings, a kind first:
/// `file index path state language whole note`, then for it
/// `hunk file hunk header`, `item file item parent label kind newness direct short`
/// and `line file line item hunk sign text left right`. An item is listed if a line is
/// changed in it or inside it; ids are those of the file.
fn rows(files: &[File]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let fid = index.to_string();
        out.push(vec![
            "file".to_owned(),
            fid.clone(),
            file.path.clone(),
            file.state.to_owned(),
            file.language.clone(),
            if file.whole() { "1" } else { "0" }.to_owned(),
            file.note.clone(),
        ]);
        for (hunk, header) in file.hunks.iter().enumerate() {
            out.push(vec![
                "hunk".to_owned(),
                fid.clone(),
                hunk.to_string(),
                header.clone(),
            ]);
        }
        let mut shown: Vec<usize> = (0..file.items.len())
            .filter(|&at| file.items[at].first != usize::MAX)
            .collect();
        shown.sort_by_key(|&at| (file.items[at].first, at));
        for at in shown {
            let item = &file.items[at];
            out.push(vec![
                "item".to_owned(),
                fid.clone(),
                at.to_string(),
                item.parent
                    .map_or("-1".to_owned(), |parent| parent.to_string()),
                item.label.clone(),
                item.kind.clone(),
                item.newness.to_owned(),
                item.direct.to_string(),
                item.short.clone(),
            ]);
        }
        for (at, line) in file.lines.iter().enumerate() {
            out.push(vec![
                "line".to_owned(),
                fid.clone(),
                at.to_string(),
                line.item.to_string(),
                line.hunk.to_string(),
                line.sign.to_string(),
                line.text.clone(),
                line.left.map_or(String::new(), |n| (n + 1).to_string()),
                line.right.map_or(String::new(), |n| (n + 1).to_string()),
            ]);
        }
    }
    out
}

// The patch engine

/// The text of the left side with the changed lines that are chosen made. The changed
/// lines are numbered in order: for each change, the lines taken away, then those
/// added. A line taken away that is not chosen stays; one added that is not chosen is
/// left out. A last line without its break that something follows gets one.
fn patch(left: &str, right: &str, changes: &[Change], chosen: &HashSet<usize>) -> String {
    let (old, new) = (lines_of(left), lines_of(right));
    let mut out: Vec<&str> = Vec::new();
    let (mut at, mut number) = (0, 0);
    for change in changes {
        out.extend(&old[at..change.old.start]);
        for line in change.old.clone() {
            if !chosen.contains(&number) {
                out.push(old[line]);
            }
            number += 1;
        }
        for line in change.new.clone() {
            if chosen.contains(&number) {
                out.push(new[line]);
            }
            number += 1;
        }
        at = change.old.end;
    }
    out.extend(&old[at..]);
    let crlf = left.contains("\r\n") || right.contains("\r\n");
    let eol = if crlf { "\r\n" } else { "\n" };
    let mut text = String::new();
    for (index, line) in out.iter().enumerate() {
        text.push_str(line);
        if index + 1 < out.len() && !line.ends_with('\n') {
            text.push_str(eol);
        }
    }
    text
}

/// What a file is to be in the result.
enum Outcome {
    Remove,
    File { bytes: Vec<u8>, mode: u32 },
    Link(Vec<u8>),
}

fn entry_outcome(entry: Option<&Entry>) -> Outcome {
    match entry {
        None => Outcome::Remove,
        Some(entry) if entry.form == Form::Link => {
            Outcome::Link(entry.bytes.clone().unwrap_or_default())
        }
        Some(entry) => Outcome::File {
            bytes: entry.bytes.clone().unwrap_or_default(),
            mode: entry.mode,
        },
    }
}

/// The result for a file given the numbers of the changed lines chosen. A file chosen
/// whole is its right side if line 0 is chosen, else its left; chosen by lines it is the
/// patch, which is gone if nothing of an added file is chosen or everything of a deleted
/// one, and has the right mode if everything is chosen, else the left's.
fn outcome(file: &File, chosen: &HashSet<usize>) -> Outcome {
    let Some((left, right, changes)) = &file.texts else {
        return entry_outcome(if chosen.contains(&0) {
            file.right.as_ref()
        } else {
            file.left.as_ref()
        });
    };
    let all = (0..file.lines.len()).all(|n| chosen.contains(&n));
    let none = !(0..file.lines.len()).any(|n| chosen.contains(&n));
    match (&file.left, &file.right) {
        (None, Some(_)) if none => Outcome::Remove,
        (Some(_), None) if all => Outcome::Remove,
        (left_entry, right_entry) => {
            let mode = match (left_entry, right_entry) {
                (Some(l), Some(r)) => {
                    if all {
                        r.mode
                    } else {
                        l.mode
                    }
                }
                (Some(e), None) | (None, Some(e)) => e.mode,
                (None, None) => 0o644,
            };
            Outcome::File {
                bytes: patch(left, right, changes, chosen).into_bytes(),
                mode,
            }
        }
    }
}

// Writing

/// A path of a tree that is only names going down, and where nothing it goes through
/// is a link.
fn inside(top: &Path, path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.contains('\0')
        || relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(format!("{path} is not a path in the tree"));
    }
    let mut here = top.to_path_buf();
    let parts: Vec<_> = relative.components().collect();
    for part in &parts[..parts.len() - 1] {
        here.push(part);
        match std::fs::symlink_metadata(&here) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{path} goes through a link or a file: not written")),
            Err(_) => {}
        }
    }
    here.push(parts[parts.len() - 1]);
    Ok(here)
}

static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Makes a file or link `at` what `outcome` says, whole or not at all: a temporary file
/// beside it, renamed over it. Directories that are missing are made, and ones that
/// are left empty by a removal are removed.
fn put(top: &Path, path: &str, outcome: &Outcome) -> Result<(), String> {
    let target = inside(top, path)?;
    let parent = target.parent().ok_or("no directory")?;
    if let Outcome::Remove = outcome {
        match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_dir() => return Err(format!("{path} is a directory")),
            Ok(_) => std::fs::remove_file(&target)
                .map_err(|error| format!("cannot remove {path}: {error}"))?,
            Err(_) => {}
        }
        let mut up = parent.to_path_buf();
        while up != top && up.starts_with(top) && std::fs::remove_dir(&up).is_ok() {
            if !up.pop() {
                break;
            }
        }
        return Ok(());
    }
    // Missing directories one at a time, so that none is a link.
    let below = parent
        .strip_prefix(top)
        .map_err(|_| "outside the tree".to_owned())?;
    let mut here = top.to_path_buf();
    for part in below.components() {
        here.push(part);
        match std::fs::symlink_metadata(&here) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{path} goes through a link or a file: not written")),
            Err(_) => std::fs::create_dir(&here)
                .map_err(|error| format!("cannot make a directory for {path}: {error}"))?,
        }
    }
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporary = parent.join(format!(".vyne-split-{}-{n}", std::process::id()));
    match outcome {
        Outcome::Link(to) => {
            std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(to), &temporary)
                .map_err(|error| format!("cannot write {path}: {error}"))?;
        }
        Outcome::File { bytes, mode } => {
            let write = || -> std::io::Result<()> {
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(*mode & 0o777)
                    .open(&temporary)?;
                file.write_all(bytes)?;
                file.sync_all()
            };
            if let Err(error) = write() {
                let _ = std::fs::remove_file(&temporary);
                return Err(format!("cannot write {path}: {error}"));
            }
            let _ = std::fs::set_permissions(
                &temporary,
                std::fs::Permissions::from_mode(*mode & 0o777),
            );
        }
        Outcome::Remove => {}
    }
    std::fs::rename(&temporary, &target).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("cannot write {path}: {error}")
    })
}

/// Makes the right tree what the lines chosen say, from the left tree and the right
/// as they are: each changed file is whole or not at all, and a file that is not in
/// the model is left alone. `chosen` is, for each file with something chosen, its path,
/// how many numbers follow and the numbers of its changed lines. Returns how many files
/// were written or removed.
fn apply(left: &Path, right: &Path, chosen: &[String]) -> Result<usize, String> {
    let files = read_model(left, right)?;
    let mut by_path: HashMap<&str, HashSet<usize>> = HashMap::new();
    let mut at = 0;
    while at < chosen.len() {
        let count: usize = chosen
            .get(at + 1)
            .and_then(|count| count.parse().ok())
            .ok_or("the choice is not well formed")?;
        let numbers = chosen
            .get(at + 2..at + 2 + count)
            .ok_or("the choice is not well formed")?;
        let set = by_path.entry(chosen[at].as_str()).or_default();
        for number in numbers {
            set.insert(
                number
                    .parse()
                    .map_err(|_| "the choice is not well formed")?,
            );
        }
        at += 2 + count;
    }
    for path in by_path.keys() {
        if !files.iter().any(|file| file.path == *path) {
            return Err(format!("{path} is not one of the files changed"));
        }
    }
    let empty = HashSet::new();
    let planned: Vec<(&File, Outcome)> = files
        .iter()
        .map(|file| {
            (
                file,
                outcome(file, by_path.get(file.path.as_str()).unwrap_or(&empty)),
            )
        })
        .collect();
    let mut written = 0;
    for (file, outcome) in &planned {
        put(right, &file.path, outcome)?;
        written += 1;
    }
    Ok(written)
}

// What `vyne diffedit` asks, and what is waiting

/// The requests that the editor has not taken yet: left, right, the file the answer is
/// written in, then the context `vyne diffedit` was given.
static ASKED: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());

/// The trees an answer may write, by answer file.
static EDITS: Mutex<Vec<(PathBuf, PathBuf, PathBuf)>> = Mutex::new(Vec::new());

/// Asks the editor in this process to open the diff editor on two trees.
pub fn request_diffedit(left: String, right: String, done: String, context: Vec<String>) {
    let mut ticket = vec![left, right, done];
    ticket.extend(context);
    if let Ok(mut held) = ASKED.lock() {
        held.push(ticket);
    }
}

/// Reads the trees for a request: both must be directories that are checked, and the
/// answer's place one that only this user can enter. A failure is also written as the
/// answer, so that the waiting `vyne diffedit` ends with it.
fn open(left: &str, right: &str, done: &str) -> Result<Vec<Vec<String>>, String> {
    let done_path = Path::new(done);
    answer_checked(done_path)?;
    let read = || -> Result<Vec<Vec<String>>, String> {
        let (l, r) = (PathBuf::from(left), PathBuf::from(right));
        let files = read_model(&l, &r)?;
        if files.is_empty() {
            return Err("nothing is changed between the two sides".to_owned());
        }
        EDITS
            .lock()
            .map_err(|_| "the diff editors are locked".to_owned())?
            .push((done_path.to_path_buf(), l, r));
        Ok(rows(&files))
    };
    read().inspect_err(|why| {
        let _ = answer(done_path, &format!("error: {why}"));
    })
}

/// Writes what was chosen into the right tree and answers "applied".
fn finish(done: &str, chosen: &[String]) -> Result<String, String> {
    let done = Path::new(done);
    let (left, right) = {
        let held = EDITS
            .lock()
            .map_err(|_| "the diff editors are locked".to_owned())?;
        let (_, left, right) = held
            .iter()
            .find(|(file, _, _)| file == done)
            .ok_or("This diff editor is not waiting any more")?;
        (left.clone(), right.clone())
    };
    let written = apply(&left, &right, chosen)?;
    if let Ok(mut held) = EDITS.lock() {
        held.retain(|(file, _, _)| file != done);
    }
    answer(done, "applied")?;
    Ok(format!(
        "Wrote {written} file{}",
        if written == 1 { "" } else { "s" }
    ))
}

/// Answers "cancelled": the tool exits with 1 and Jujutsu goes no further.
fn cancel(done: &str) -> Result<String, String> {
    let done = Path::new(done);
    if let Ok(mut held) = EDITS.lock() {
        held.retain(|(file, _, _)| file != done);
    }
    answer(done, "cancelled")?;
    Ok("Cancelled".to_owned())
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-diffedit-asked", || -> Vec<Vec<String>> {
        ASKED
            .lock()
            .map(|mut held| std::mem::take(&mut *held))
            .unwrap_or_default()
    });
    engine.register_fn(
        "vc-diffedit-open",
        |left: String, right: String, done: String| open(&left, &right, &done),
    );
    engine.register_fn("vc-diffedit-apply", |done: String, chosen: Vec<String>| {
        finish(&done, &chosen)
    });
    engine.register_fn("vc-diffedit-cancel", |done: String| cancel(&done));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(numbers: &[usize]) -> HashSet<usize> {
        numbers.iter().copied().collect()
    }

    fn patched(left: &str, right: &str, numbers: &[usize]) -> String {
        patch(left, right, &line_changes(left, right), &chosen(numbers))
    }

    #[test]
    fn a_hunk_is_taken_in_part_by_its_lines() {
        let (left, right) = ("a\nb\nc\nd\n", "a\nB\nB2\nc\nD\n");
        // Changed lines: 0 is -b, 1 is +B, 2 is +B2, 3 is -d, 4 is +D.
        assert_eq!(patched(left, right, &[]), left);
        assert_eq!(patched(left, right, &[0, 1, 2, 3, 4]), right);
        assert_eq!(patched(left, right, &[1]), "a\nb\nB\nc\nd\n");
        assert_eq!(patched(left, right, &[0]), "a\nc\nd\n");
        assert_eq!(patched(left, right, &[1, 2]), "a\nb\nB\nB2\nc\nd\n");
        assert_eq!(patched(left, right, &[3, 4]), "a\nb\nc\nD\n");
        assert_eq!(patched(left, right, &[0, 1]), "a\nB\nc\nd\n");
    }

    #[test]
    fn lines_added_at_the_start_and_the_end_of_a_file() {
        assert_eq!(patched("b\n", "a\nb\nc\n", &[0]), "a\nb\n");
        assert_eq!(patched("b\n", "a\nb\nc\n", &[1]), "b\nc\n");
        assert_eq!(patched("b\n", "a\nb\nc\n", &[]), "b\n");
        assert_eq!(patched("", "a\nb\n", &[1]), "b\n");
        assert_eq!(patched("a\nb\n", "", &[0]), "b\n");
        assert_eq!(patched("a\nb\n", "", &[0, 1]), "");
    }

    #[test]
    fn a_last_line_without_a_break_is_kept_apart_from_the_lines_after_it() {
        // Only the line added: the old last line gets its break so that the two do not join.
        assert_eq!(patched("a\nb", "a\nb\nc\n", &[2]), "a\nb\nc\n");
        // Both: the line is changed for the same line with a break, and one is added.
        assert_eq!(patched("a\nb", "a\nb\nc\n", &[0, 1, 2]), "a\nb\nc\n");
        // Only the removal of the end of the file's last line.
        assert_eq!(patched("a\nb\n", "a\nb", &[1]), "a\nb\nb");
        assert_eq!(patched("a\nb\n", "a\nb", &[0, 1]), "a\nb");
        assert_eq!(patched("a\nb\n", "a\nb", &[]), "a\nb\n");
        assert_eq!(patched("x", "y", &[1]), "x\ny");
    }

    #[test]
    fn crlf_lines_keep_their_breaks() {
        let (left, right) = ("a\r\nb\r\nc\r\n", "a\r\nB\r\nc\r\nd");
        assert_eq!(patched(left, right, &[]), left);
        assert_eq!(patched(left, right, &[0, 1]), "a\r\nB\r\nc\r\n");
        assert_eq!(patched(left, right, &[2]), "a\r\nb\r\nc\r\nd");
        // A line that has no break is given the file's own.
        assert_eq!(
            patched("a\r\nb", "a\r\nb\r\nc\r\n", &[2]),
            "a\r\nb\r\nc\r\n"
        );
    }

    const OLD_RUST: &str = "use std::path::Path;\n\nfn kind(root: &Path) -> Kind {\n    Kind::Git\n}\n\nfn template(name: &str) -> String {\n    let a = 1;\n    let b = 2;\n    name.to_owned()\n}\n";
    const NEW_RUST: &str = "use std::path::Path;\n\nfn kind(root: &Path) -> Kind {\n    let jj = root.join(\".jj\").is_dir();\n    if jj { Kind::Jj } else { Kind::Git }\n}\n\nfn status(root: &Path) -> Status {\n    run(root)\n}\n\nfn template(name: &str) -> String {\n    let a = 1;\n    eprintln!(\"{name}\");\n    let b = 2;\n    name.to_owned()\n}\n";

    fn grouped(path: &str, old: &str, new: &str) -> Vec<(String, Vec<String>)> {
        let grammar = crate::vcs::grammar_of(path).expect("a grammar");
        let mut lines: Vec<Line> = Vec::new();
        let changes = line_changes(old, new);
        let (ol, nl) = (lines_of(old), lines_of(new));
        for change in &changes {
            for at in change.old.clone() {
                lines.push(Line {
                    sign: '-',
                    text: ol[at].trim_end().to_owned(),
                    hunk: 0,
                    item: 0,
                    left: Some(at),
                    right: None,
                });
            }
            for at in change.new.clone() {
                lines.push(Line {
                    sign: '+',
                    text: nl[at].trim_end().to_owned(),
                    hunk: 0,
                    item: 0,
                    left: None,
                    right: Some(at),
                });
            }
        }
        let items =
            group(grammar, old, new, grammar.name() == "markdown", &mut lines).expect("items");
        let mut found: Vec<(String, Vec<String>)> = Vec::new();
        for (at, item) in items.iter().enumerate() {
            if item.direct == 0 {
                continue;
            }
            let own: Vec<String> = lines
                .iter()
                .filter(|line| line.item == at)
                .map(|line| format!("{}{}", line.sign, line.text.trim()))
                .collect();
            found.push((format!("{} [{}]", item.label, item.newness), own));
        }
        found
    }

    #[test]
    fn lines_are_grouped_by_the_rust_item_they_change() {
        let found = grouped("a.rs", OLD_RUST, NEW_RUST);
        let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "fn kind(root: &Path) -> Kind []",
                "fn status(root: &Path) -> Status [new]",
                "fn template(name: &str) -> String []",
            ]
        );
        // The line taken away from `kind` and those added are one item; the new function is another
        // (a closing brace that a line diff cannot tell from the old one may go to either).
        assert!(found[0].1.len() >= 3, "{found:?}");
        assert!(found[0].1.iter().any(|line| line.starts_with("-Kind::Git")));
        assert!(found[1].1.len() >= 3, "{found:?}");
        assert!(found[1].1.iter().any(|line| line.starts_with("+run(root)")));
        assert_eq!(found[2].1, vec!["+eprintln!(\"{name}\");".to_owned()]);
    }

    #[test]
    fn lines_are_grouped_by_the_markdown_section_they_change() {
        let old = "# Notes\n\nIntro.\n\n## Usage\n\nRun it.\n";
        let new = "# Notes\n\nIntro, longer.\n\n## Usage\n\nRun it.\n\n## Jujutsu\n\nJJ is read.\nIt splits.\n";
        let found = grouped("a.md", old, new);
        let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        assert!(
            names.iter().any(|name| name.starts_with("section # Notes")),
            "{names:?}"
        );
        let jj = found
            .iter()
            .find(|(name, _)| name.contains("## Jujutsu"))
            .expect("the new section");
        assert!(jj.0.ends_with("[new]"), "{jj:?}");
        assert!(jj.1.iter().any(|line| line == "+JJ is read."), "{jj:?}");
        // The introduction belongs to the title's section, not to the one added.
        let notes = found
            .iter()
            .find(|(name, _)| name.contains("# Notes"))
            .unwrap();
        assert!(
            notes.1.iter().any(|line| line == "+Intro, longer."),
            "{notes:?}"
        );
    }

    fn scratch(name: &str) -> PathBuf {
        let base = if Path::new("/private/tmp").is_dir() {
            PathBuf::from("/private/tmp")
        } else {
            std::env::temp_dir()
        };
        let directory = base.join(format!("vsplit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn a_choice_is_written_into_the_right_tree_by_line() {
        let place = scratch("apply");
        let (left, right) = (place.join("left"), place.join("right"));
        std::fs::create_dir_all(left.join("src")).unwrap();
        std::fs::create_dir_all(right.join("src")).unwrap();
        std::fs::write(left.join("src/a.rs"), "a\nb\nc\n").unwrap();
        std::fs::write(right.join("src/a.rs"), "a\nB\nc\nd\n").unwrap();
        std::fs::write(right.join("new.txt"), "n1\nn2\n").unwrap();
        std::fs::write(left.join("gone.txt"), "g\n").unwrap();
        std::fs::write(left.join("same.txt"), "s\n").unwrap();
        std::fs::write(right.join("same.txt"), "s\n").unwrap();
        std::fs::write(right.join(INSTRUCTIONS), "leave me").unwrap();
        std::fs::write(left.join("bin"), [0u8, 1]).unwrap();
        std::fs::write(right.join("bin"), [0u8, 2]).unwrap();
        let files = read_model(&left, &right).unwrap();
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["bin", "gone.txt", "new.txt", "src/a.rs"]);
        assert_eq!(files[0].state, "binary");
        assert_eq!(files[1].state, "deleted");
        assert_eq!(files[2].state, "added");
        // a.rs: -b +B +d; choose only +d, take only the first line of new.txt, nothing else.
        let choice: Vec<String> = ["src/a.rs", "1", "2", "new.txt", "1", "0"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(apply(&left, &right, &choice).unwrap(), 4);
        assert_eq!(
            std::fs::read_to_string(right.join("src/a.rs")).unwrap(),
            "a\nb\nc\nd\n"
        );
        assert_eq!(
            std::fs::read_to_string(right.join("new.txt")).unwrap(),
            "n1\n"
        );
        assert_eq!(
            std::fs::read_to_string(right.join("gone.txt")).unwrap(),
            "g\n"
        );
        assert_eq!(std::fs::read(right.join("bin")).unwrap(), [0u8, 1]);
        assert_eq!(
            std::fs::read_to_string(right.join(INSTRUCTIONS)).unwrap(),
            "leave me"
        );
        // Nothing chosen of an added file removes it.
        std::fs::write(right.join("new.txt"), "n1\nn2\n").unwrap();
        let none: Vec<String> = Vec::new();
        apply(&left, &right, &none).unwrap();
        assert!(!right.join("new.txt").exists());
        let _ = std::fs::remove_dir_all(&place);
    }

    #[test]
    fn nothing_is_written_through_a_link_or_outside_the_tree() {
        let place = scratch("safe");
        let (left, right, outside) = (
            place.join("left"),
            place.join("right"),
            place.join("outside"),
        );
        for directory in [&left, &right, &outside] {
            std::fs::create_dir_all(directory).unwrap();
        }
        std::os::unix::fs::symlink(&outside, right.join("dir")).unwrap();
        // A link out of the tree is refused whole, to read and to check.
        assert!(
            check_tree(right.to_str().unwrap())
                .unwrap_err()
                .contains("points out")
        );
        std::fs::remove_file(right.join("dir")).unwrap();
        std::os::unix::fs::symlink("../outside", right.join("up")).unwrap();
        assert!(check_tree(right.to_str().unwrap()).is_err());
        std::fs::remove_file(right.join("up")).unwrap();
        std::os::unix::fs::symlink("inside.txt", right.join("fine")).unwrap();
        assert!(check_tree(right.to_str().unwrap()).is_ok());
        assert!(check_tree("relative/dir").is_err());
        // Paths of the model never leave the tree, and a link in the way is not walked through.
        assert!(inside(&right, "../x").is_err());
        assert!(inside(&right, "/etc/passwd").is_err());
        assert!(inside(&right, "./a").is_err());
        std::fs::remove_file(right.join("fine")).unwrap();
        std::os::unix::fs::symlink(&outside, right.join("d")).unwrap();
        assert!(inside(&right, "d/file").unwrap_err().contains("link"));
        assert!(
            put(
                &right,
                "d/file",
                &Outcome::File {
                    bytes: b"x".to_vec(),
                    mode: 0o644
                }
            )
            .is_err()
        );
        assert!(!outside.join("file").exists());
        std::fs::remove_file(right.join("d")).unwrap();
        // A link of the tree itself is written as a link, not followed.
        put(&right, "l", &Outcome::Link(b"target".to_vec())).unwrap();
        assert_eq!(
            std::fs::read_link(right.join("l")).unwrap(),
            PathBuf::from("target")
        );
        put(
            &right,
            "deep/er/f",
            &Outcome::File {
                bytes: b"x".to_vec(),
                mode: 0o755,
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::metadata(right.join("deep/er/f"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        put(&right, "deep/er/f", &Outcome::Remove).unwrap();
        assert!(!right.join("deep").exists(), "empty directories go too");
        let _ = std::fs::remove_dir_all(&place);
    }
}
