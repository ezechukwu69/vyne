//! Notes for Scheme: the index of a folder of Markdown notes (`vyne_core::notes`), kept
//! in memory and in the state directory, and the notes made in the folder. What the
//! commands ask and show is `notes.scm`'s. See `docs/decisions/0034-markdown-notes.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::notes::{self, Index, scan_links};

struct Cached {
    root: PathBuf,
    index: Arc<Index>,
    at: Instant,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%notes-folder", folder);
    engine.register_fn("%notes-refresh!", refresh);
    engine.register_fn("%notes-rebuild!", rebuild);
    engine.register_fn("%notes-candidates", candidates);
    engine.register_fn("%notes-pick", pick);
    engine.register_fn("%notes-find", find);
    engine.register_fn("%notes-make!", make);
    engine.register_fn("%notes-relative", relative);
    engine.register_fn("%notes-link-at", link_at);
    engine.register_fn("%notes-backlinks", backlinks);
    engine.register_fn("%notes-heading-line", heading_line);
    engine.register_fn("%notes-link-name", link_name);
    engine.register_fn("%notes-title", title);
    engine.register_fn("%notes-bytes", |text: String| text.len() as i64);
    engine.register_fn("%notes-join", join);
}

fn lock() -> std::sync::MutexGuard<'static, Option<Cached>> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder a setting names: `~/notes` for none, and `~/` for the home directory.
fn folder(setting: String) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let named = setting.trim();
    let named = match named {
        "" => "~/notes",
        other => other,
    };
    let whole = match named.strip_prefix("~/") {
        Some(rest) if !home.is_empty() => format!("{}/{rest}", home.trim_end_matches('/')),
        _ => named.to_owned(),
    };
    match whole.starts_with('/') {
        true => whole.trim_end_matches('/').to_owned(),
        false => String::new(),
    }
}

/// The index of a folder, read from its file or built the first time it is asked for in
/// this run.
fn index_of(root: &Path) -> Arc<Index> {
    let mut cache = lock();
    if let Some(held) = cache.as_ref().filter(|held| held.root == root) {
        return held.index.clone();
    }
    let file = notes::index_file(root);
    let (index, _) = Index::refresh(root, file.as_deref());
    let index = Arc::new(index);
    notes::set_current(Some(index.clone()));
    *cache = Some(Cached {
        root: root.to_owned(),
        index: index.clone(),
        at: Instant::now(),
    });
    index
}

/// Walks the folder again unless that was done within `age` seconds, and returns how
/// many notes there are.
fn refresh(root: String, age: i64) -> i64 {
    let root = PathBuf::from(root);
    let known = index_of(&root);
    let mut cache = lock();
    let Some(held) = cache.as_mut().filter(|held| held.root == root) else {
        return known.len() as i64;
    };
    let wait = Duration::from_secs(age.max(0) as u64);
    if held.at.elapsed() >= wait {
        let mut fresh = (*held.index).clone();
        if fresh.reconcile(&root).any() {
            if let Some(file) = notes::index_file(&root) {
                let _ = fresh.save(&file);
            }
            held.index = Arc::new(fresh);
            notes::set_current(Some(held.index.clone()));
        }
        held.at = Instant::now();
    }
    held.index.len() as i64
}

/// Throws the index away, in memory and in the state directory, and builds it again.
fn rebuild(root: String) -> i64 {
    let root = PathBuf::from(root);
    if let Some(file) = notes::index_file(&root) {
        let _ = fs::remove_file(file);
    }
    *lock() = None;
    notes::set_current(None);
    index_of(&root).len() as i64
}

/// What a prompt lists: each note by its title and each alias, with its path as the note.
/// A name two have is told apart by the path.
fn labels(index: &Index) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for note in index.notes() {
        all.push((note.title.clone(), note.path.clone()));
        all.extend(
            note.aliases
                .iter()
                .map(|alias| (alias.clone(), note.path.clone())),
        );
    }
    let lower = |text: &str| text.to_lowercase();
    let counts = all
        .iter()
        .fold(std::collections::HashMap::new(), |mut found, (label, _)| {
            *found.entry(lower(label)).or_insert(0usize) += 1;
            found
        });
    for (label, path) in &mut all {
        if counts[&lower(label)] > 1 {
            *label = format!("{label} ({path})");
        }
    }
    all.sort_by_key(|(label, _)| lower(label));
    all
}

/// The notes whose title or alias holds every word of what is typed, each with its path as
/// the note, and last the name typed as a note to make if no note has it.
fn candidates(root: String, typed: String) -> Vec<Vec<String>> {
    let index = index_of(Path::new(&root));
    let all = labels(&index);
    let typed = typed.trim();
    let words: Vec<String> = typed
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut found: Vec<Vec<String>> = all
        .iter()
        .filter(|(label, _)| {
            let label = label.to_lowercase();
            words.iter().all(|word| label.contains(word))
        })
        .map(|(label, path)| vec![label.clone(), path.clone()])
        .collect();
    let named = all
        .iter()
        .any(|(label, _)| label.to_lowercase() == typed.to_lowercase());
    if !typed.is_empty() && !named && safe_name(typed).is_some() {
        found.push(vec![typed.to_owned(), "a new note".to_owned()]);
    }
    found
}

/// The path within the folder of the note a prompt's answer is, or none.
fn pick(root: String, answer: String) -> String {
    let index = index_of(Path::new(&root));
    let found = labels(&index)
        .into_iter()
        .find(|(label, _)| *label == answer);
    found.map(|(_, path)| path).unwrap_or_default()
}

/// The whole path of the note a name stands for, or none. A name not found is looked
/// for again after the folder is walked, which another program or a pull may have changed.
fn find(root: String, name: String) -> String {
    let path = Path::new(&root);
    let found = |index: &Index| index.resolve(&name).map(|within| path.join(within));
    let index = index_of(path);
    match found(&index) {
        Some(whole) => whole.to_string_lossy().into_owned(),
        None => {
            refresh(root.clone(), 0);
            let index = index_of(path);
            found(&index).map_or_else(String::new, |whole| whole.to_string_lossy().into_owned())
        }
    }
}

/// A name a note may have within the folder, without `.md`, or none.
fn safe_name(name: &str) -> Option<String> {
    let name = name.trim();
    let name = name.strip_suffix(".md").unwrap_or(name).trim_matches('/');
    let bad = |part: &str| part.is_empty() || part.starts_with('.') || part.contains(['\\', '\0']);
    let fit = !name.is_empty() && !name.chars().any(char::is_control);
    (fit && !name.split('/').any(bad)).then(|| name.to_owned())
}

/// Makes the note of a name if there is none, `# Name` as its first line, and returns
/// its whole path, or says why not.
fn make(root: String, name: String) -> Result<String, String> {
    let name = safe_name(&name).ok_or("that is not a name a note can have")?;
    let whole = Path::new(&root).join(format!("{name}.md"));
    if !whole.exists() {
        let title = name.rsplit('/').next().unwrap_or(&name);
        let parent = whole.parent().ok_or("no folder")?;
        fs::create_dir_all(parent).map_err(|error| format!("cannot make the folder: {error}"))?;
        fs::write(&whole, format!("# {title}\n\n"))
            .map_err(|error| format!("cannot make the note: {error}"))?;
        refresh(root, 0);
    }
    Ok(whole.to_string_lossy().into_owned())
}

/// A whole path as the folder holds it, or none if it is not in it. A folder reached by
/// a link, as `/tmp` is on macOS, is the same folder by its real path.
fn relative(root: String, path: String) -> String {
    let within = Path::new(&path)
        .strip_prefix(&root)
        .ok()
        .map(Path::to_owned);
    let within = within.or_else(|| {
        let (root, path) = (fs::canonicalize(&root).ok()?, fs::canonicalize(&path).ok()?);
        path.strip_prefix(root).ok().map(Path::to_owned)
    });
    let within = within.filter(|within| within.extension().is_some_and(|ext| ext == "md"));
    within.map_or_else(String::new, |within| within.to_string_lossy().into_owned())
}

/// What is linked at a column of a line: `wiki`, the note and the heading, or `file`, a
/// path as written and the heading, for `[text](file.md)`; or nothing.
fn link_at(line: String, column: i64) -> Vec<String> {
    let at = (column.max(0) as usize).min(line.len());
    let at = (0..=at)
        .rev()
        .find(|&at| line.is_char_boundary(at))
        .unwrap_or(0);
    let found = scan_links(&line)
        .into_iter()
        .find(|one| one.range.start <= at && at <= one.range.end);
    if let Some(one) = found {
        return vec!["wiki".into(), one.target, one.heading.unwrap_or_default()];
    }
    let mut from = 0;
    while let Some(close) = line[from..].find("](").map(|found| from + found) {
        let start = line[..close].rfind('[');
        let end = line[close..].find(')').map(|found| close + found);
        from = close + 2;
        let (Some(start), Some(end)) = (start, end) else {
            continue;
        };
        if at < start || at > end + 1 {
            continue;
        }
        let dest = line[close + 2..end].trim();
        let dest = dest
            .strip_prefix('<')
            .and_then(|rest| rest.split_once('>'))
            .map_or_else(
                || dest.split(' ').next().unwrap_or(dest),
                |(inside, _)| inside,
            );
        let (path, heading) = dest.split_once('#').unwrap_or((dest, ""));
        let away = path.contains("://") || path.starts_with("mailto:");
        if path.is_empty() || away {
            return Vec::new();
        }
        let path = path.replace("%20", " ");
        return vec!["file".into(), path, heading.replace("%20", " ")];
    }
    Vec::new()
}

/// The notes that link to a note, each as its path, title, line from 1 and the line.
fn backlinks(root: String, path: String) -> Vec<Vec<String>> {
    let index = index_of(Path::new(&root));
    let found = index.backlinks(&path).into_iter();
    found
        .map(|one| vec![one.path, one.title, (one.line + 1).to_string(), one.context])
        .collect()
}

/// The line, from 0, of the heading of a name in a note; -1 for none.
fn heading_line(root: String, path: String, heading: String) -> i64 {
    let index = index_of(Path::new(&root));
    index
        .heading_line(&path, &heading)
        .map_or(-1, |line| line as i64)
}

/// What a link to a note is written with: its file's name, or its path if another has
/// the name.
fn link_name(root: String, path: String) -> String {
    let index = index_of(Path::new(&root));
    let bare = path.strip_suffix(".md").unwrap_or(&path);
    let stem = bare.rsplit('/').next().unwrap_or(bare);
    match index.resolve(stem) == Some(path.as_str()) {
        true => stem.to_owned(),
        false => bare.to_owned(),
    }
}

/// The whole path of a file a link names, from the folder the note is in, with `.` and
/// `..` worked out; none if there is no such file.
fn join(directory: String, link: String) -> String {
    let mut parts: Vec<String> = match link.starts_with('/') {
        true => Vec::new(),
        false => directory.split('/').map(str::to_owned).collect(),
    };
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_owned()),
        }
    }
    let whole = format!("/{}", parts.join("/").trim_start_matches('/'));
    match Path::new(&whole).is_file() {
        true => whole,
        false => String::new(),
    }
}

fn title(root: String, path: String) -> String {
    let index = index_of(Path::new(&root));
    index
        .note(&path)
        .map(|note| note.title.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_found_at_a_column_in_either_syntax() {
        let line = "see [[Note#Part|x]] and [t](other/a%20b.md#H) and [w](http://x.y)";
        assert_eq!(link_at(line.into(), 6), ["wiki", "Note", "Part"]);
        assert_eq!(link_at(line.into(), 30), ["file", "other/a b.md", "H"]);
        assert!(link_at(line.into(), 2).is_empty());
        assert!(link_at(line.into(), 60).is_empty());
    }

    #[test]
    fn names_that_climb_out_of_the_folder_are_refused() {
        assert_eq!(safe_name(" a/b.md ").as_deref(), Some("a/b"));
        for bad in ["", "../x", "a/../b", ".hidden", "a//b", "a\\b"] {
            assert_eq!(safe_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_folder_setting_names_a_whole_path() {
        assert_eq!(folder("/notes/".into()), "/notes");
        assert_eq!(folder("relative".into()), "");
        assert!(folder(String::new()).ends_with("/notes"));
    }
}
