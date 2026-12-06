//! Notes for Scheme: the index of a folder of Markdown notes (`vyne_core::notes`), kept
//! in memory and in the state directory, and the notes made in the folder. What the
//! commands ask and show is `notes.scm`'s. See `docs/decisions/0034-markdown-notes.md`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use notify::event::EventKind;
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::notes::{self, Found, Index, scan_links};

struct Cached {
    index: Arc<Index>,
    at: Instant,
}

/// The index of each folder asked for in this run, by its path: two folders, such as the
/// notes and a folder of agenda-files, or two editors of one process, keep their own.
static CACHE: Mutex<Option<HashMap<PathBuf, Cached>>> = Mutex::new(None);

/// How long changes of files are waited for to stop, and the longest that goes on for.
const QUIET: Duration = Duration::from_millis(150);
const LONGEST: Duration = Duration::from_secs(1);

/// The following of the notes folder, which ends as it is dropped.
struct Watching {
    _watcher: RecommendedWatcher,
}

/// The folders followed, by path.
static WATCH: Mutex<Option<HashMap<PathBuf, Watching>>> = Mutex::new(None);
/// shortcut: folders no longer asked for stay followed until there are this many; then
/// all are dropped and the ones still wanted follow again at their next tick.
const FOLLOWED_AT_MOST: usize = 8;
/// The folders whose index a change of files brought up to date, until it is taken.
static CHANGED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn changed() -> std::sync::MutexGuard<'static, Option<HashSet<PathBuf>>> {
    CHANGED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn watching() -> std::sync::MutexGuard<'static, Option<HashMap<PathBuf, Watching>>> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    engine.register_fn("%notes-watch!", watch);
    engine.register_fn("%notes-take-changed!", |root: String| {
        changed()
            .get_or_insert_with(HashSet::new)
            .remove(Path::new(&root))
    });
    engine.register_fn("%notes-bytes", |text: String| text.len() as i64);
    engine.register_fn("%notes-join", join);
}

fn lock() -> std::sync::MutexGuard<'static, Option<HashMap<PathBuf, Cached>>> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder a setting names: `~/notes` for none, and `~/` for the home directory.
pub(crate) fn folder(setting: String) -> String {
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
pub(crate) fn index_of(root: &Path) -> Arc<Index> {
    let mut cache = lock();
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some(held) = cache.get(root) {
        return held.index.clone();
    }
    let file = notes::index_file(root);
    let (index, _) = Index::refresh(root, file.as_deref());
    let index = Arc::new(index);
    notes::set_current(Some(index.clone()));
    cache.insert(
        root.to_owned(),
        Cached {
            index: index.clone(),
            at: Instant::now(),
        },
    );
    index
}

/// Whether a change of a path concerns a note: not one in a folder whose name begins with
/// a dot, within the folder.
fn concerns(path: &Path, roots: &[&Path]) -> bool {
    let within = roots.iter().find_map(|root| path.strip_prefix(root).ok());
    let within = within.unwrap_or(path);
    !within
        .components()
        .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
}

/// The directories under one, itself first, without those whose names begin with a dot.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn directories(top: &Path) -> Vec<PathBuf> {
    let mut found = vec![top.to_owned()];
    let mut at = 0;
    while let Some(one) = found.get(at).cloned() {
        at += 1;
        for entry in fs::read_dir(one).into_iter().flatten().flatten() {
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if !hidden && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                found.push(entry.path());
            }
        }
    }
    found
}

/// Follows the folder, so that notes changed by other programs are brought into the index
/// at once; ends the following of any other folder. It is the same folder if it is.
/// Returns whether the folder is followed.
fn watch(root: String) -> bool {
    let root = PathBuf::from(root);
    let mut held = watching();
    let followed = held.get_or_insert_with(HashMap::new);
    if followed.contains_key(&root) {
        return true;
    }
    if followed.len() >= FOLLOWED_AT_MOST {
        followed.clear();
    }
    let Ok(real) = root.canonicalize() else {
        return false;
    };
    let (send, events) = mpsc::channel();
    let Ok(mut watcher) = notify::recommended_watcher(move |event| {
        let _ = send.send(event);
    }) else {
        return false;
    };
    let followed = if cfg!(target_os = "macos") {
        watcher.watch(&real, RecursiveMode::Recursive).is_ok()
    } else {
        let found = directories(&real);
        let each = found
            .iter()
            .map(|one| watcher.watch(one, RecursiveMode::NonRecursive));
        each.collect::<Vec<_>>().first().is_some_and(Result::is_ok)
    };
    if !followed {
        return false;
    }
    let own = root.clone();
    let spawned = std::thread::Builder::new()
        .name("vyne-notes-watch".to_owned())
        .spawn(move || {
            let roots = [real.as_path(), own.as_path()];
            let relevant = |event: &notify::Result<notify::Event>| {
                let Ok(event) = event else { return true };
                let touched = event.paths.iter().any(|path| concerns(path, &roots));
                touched && !matches!(event.kind, EventKind::Access(_))
            };
            // It ends as the watcher, which holds the sender, is dropped.
            while let Ok(first) = events.recv() {
                let mut any = relevant(&first);
                let began = Instant::now();
                loop {
                    match events.recv_timeout(QUIET) {
                        Ok(more) => any |= relevant(&more),
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                    if began.elapsed() > LONGEST {
                        break;
                    }
                }
                let still = watching()
                    .as_ref()
                    .is_some_and(|all| all.contains_key(&own));
                if any && still {
                    refresh(own.to_string_lossy().into_owned(), 0);
                    changed()
                        .get_or_insert_with(HashSet::new)
                        .insert(own.clone());
                }
            }
        });
    if spawned.is_err() {
        return false;
    }
    held.get_or_insert_with(HashMap::new)
        .insert(root, Watching { _watcher: watcher });
    true
}

/// Walks the folder again unless that was done within `age` seconds, and returns how
/// many notes there are.
pub(crate) fn refresh(root: String, age: i64) -> i64 {
    let root = PathBuf::from(root);
    let known = index_of(&root);
    let mut cache = lock();
    let Some(held) = cache.as_mut().and_then(|all| all.get_mut(&root)) else {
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
    if let Some(all) = lock().as_mut() {
        all.remove(&root);
    }
    notes::set_current(None);
    index_of(&root).len() as i64
}

/// What a prompt lists: each note by its title and each alias, with its path as the note.
/// A name two have is told apart by the path.
fn labels(index: &Index) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for note in index.notes().filter(|note| !notes::is_org(&note.path)) {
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

/// The line a link is in, as words of at most `width` characters about the link: what is
/// before it, the words it shows and what is after, other links drawn as the words they
/// show, and `…` where the line is cut.
fn excerpt(index: &Index, path: &str, context: &str, width: usize) -> [String; 3] {
    let mut parts: Vec<(String, bool)> = Vec::new();
    let mut at = 0;
    let found = scan_links(context);
    // The first that is to the note; failing that, the first.
    let own = |found: &Found| found.target.is_empty() || index.resolve(&found.target) == Some(path);
    let chosen = found.iter().position(own).unwrap_or(0);
    for (number, found) in found.into_iter().enumerate() {
        parts.push((context[at..found.range.start].to_owned(), false));
        parts.push((found.drawn(), number == chosen));
        at = found.range.end;
    }
    parts.push((context[at..].to_owned(), false));
    let mut shown = [String::new(), String::new(), String::new()];
    let mut side = 0;
    for (text, mine) in parts {
        if mine {
            side = 1;
        }
        shown[side].push_str(&text);
        if mine {
            side = 2;
        }
    }
    let [before, link, after] = shown;
    let link = link.chars().take(width).collect::<String>();
    let room = width.saturating_sub(link.chars().count());
    let (before_count, after_count) = (before.chars().count(), after.chars().count());
    let right = after_count.min(room - room.min(before_count).min(room / 2));
    let left = before_count.min(room - right);
    let skip = before_count - left;
    let mut before: String = before.chars().skip(skip).collect();
    if skip > 0 {
        before = format!("…{}", before.chars().skip(1).collect::<String>());
    }
    let mut after: String = after.chars().take(right).collect();
    if right < after_count && !after.is_empty() {
        after.pop();
        after.push('…');
    }
    [before, link, after]
}

/// The notes that link to a note, each as its path, the title, the line counted from one,
/// and the words about the link: what is before, what it shows and what is after.
fn backlinks(root: String, path: String, width: i64) -> Vec<Vec<String>> {
    let index = index_of(Path::new(&root));
    let found = index.backlinks(&path).into_iter();
    found
        .map(|one| {
            let [before, link, after] = excerpt(&index, &path, &one.context, width.max(8) as usize);
            vec![
                one.path,
                one.title,
                (one.line + 1).to_string(),
                before,
                link,
                after,
            ]
        })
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
    fn a_note_written_by_another_program_is_read_into_the_index() {
        let root = std::env::temp_dir().join(format!("vyne-notes-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let name = root.to_string_lossy().into_owned();
        assert_eq!(refresh(name.clone(), 0), 0);
        assert!(watch(name.clone()));
        let seen = || changed().as_ref().is_some_and(|all| all.contains(&root));
        fs::write(root.join("New.md"), "# New\n").unwrap();
        let began = Instant::now();
        while !seen() && began.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(seen(), "no change was seen");
        assert_eq!(refresh(name, 60), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_link_is_found_at_a_column_in_either_syntax() {
        let line = "see [[Note#Part|x]] and [t](other/a%20b.md#H) and [w](http://x.y)";
        assert_eq!(link_at(line.into(), 6), ["wiki", "Note", "Part"]);
        assert_eq!(link_at(line.into(), 30), ["file", "other/a b.md", "H"]);
        assert!(link_at(line.into(), 2).is_empty());
        assert!(link_at(line.into(), 60).is_empty());
    }

    #[test]
    fn a_line_is_cut_about_its_link_and_other_links_are_drawn_as_their_words() {
        let index = Index::new(Path::new("/x"));
        let line = "The start of it all. It leads to [[Beta]] and then on to [[Gamma|the end]] of the story.";
        let [before, link, after] = excerpt(&index, "Beta.md", line, 30);
        assert_eq!(link, "Beta");
        assert!(
            before.starts_with('…') && after.ends_with('…'),
            "{before:?} {after:?}"
        );
        assert!(before.chars().count() + 4 + after.chars().count() <= 30);
        assert!(after.contains("the end") || after.starts_with(" and then"));
        let [before, link, after] = excerpt(&index, "Beta.md", "see [[Beta#H|x]]", 30);
        assert_eq!(
            (before.as_str(), link.as_str(), after.as_str()),
            ("see ", "x", "")
        );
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
