//! Notes: a folder of Markdown files linked by `[[wiki links]]`, and the index of them kept
//! in Vyne's state, never in the folder. See `docs/decisions/0034-markdown-notes.md`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

/// Bumped when what the index holds changes, so that an older file is built again.
const FORMAT: u32 = 2;
/// The most a note may be to be read, and how deep folders are walked.
const NOTE_BYTES: u64 = 8 << 20;
const DEPTH: usize = 32;
/// The most of a line kept to show a link by.
const CONTEXT: usize = 160;

/// A link to a note, as it is written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The note named, as written: empty for one in the note itself (`[[#Heading]]`).
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
    /// From 0.
    pub line: usize,
    /// The line it is in, trimmed.
    pub context: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// From 0.
    pub line: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Within the folder, with `/` between folders.
    pub path: String,
    /// When it was last changed, in nanoseconds since 1970, and its size.
    pub modified: u64,
    pub size: u64,
    pub title: String,
    pub aliases: Vec<String>,
    pub headings: Vec<Heading>,
    pub links: Vec<Link>,
    /// The headings with a keyword, a date or tags (`agenda.rs`); Org files hold only these.
    #[serde(default)]
    pub agenda: Vec<crate::agenda::Entry>,
}

/// Whether a path is an Org file, which is indexed for its headings and holds no links.
pub fn is_org(path: &str) -> bool {
    path.to_lowercase().ends_with(".org")
}

/// A note that links to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlink {
    pub path: String,
    pub title: String,
    pub line: usize,
    pub context: String,
}

/// What a change of the folder did to the index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reconciled {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

impl Reconciled {
    pub fn any(self) -> bool {
        self.added + self.changed + self.removed > 0
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    format: u32,
    /// The folder, whole.
    root: String,
    notes: BTreeMap<String, Note>,
    #[serde(skip)]
    names: Names,
}

/// The ways a name finds notes, each by lowercase, nearest the root first.
#[derive(Debug, Default)]
struct Names {
    stems: HashMap<String, Vec<String>>,
    paths: HashMap<String, Vec<String>>,
    aliases: HashMap<String, Vec<String>>,
}

impl Clone for Index {
    fn clone(&self) -> Self {
        let mut copy = Self {
            format: self.format,
            root: self.root.clone(),
            notes: self.notes.clone(),
            names: Names::default(),
        };
        copy.index_names();
        copy
    }
}

impl Index {
    pub fn new(root: &Path) -> Self {
        Self {
            format: FORMAT,
            root: root.to_string_lossy().into_owned(),
            notes: BTreeMap::new(),
            names: Names::default(),
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.notes.values()
    }

    pub fn note(&self, path: &str) -> Option<&Note> {
        self.notes.get(path)
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// The files with headings for the agenda, each by its path within the folder.
    pub fn agenda_entries(&self) -> Vec<(String, Vec<crate::agenda::Entry>)> {
        let kept = self.notes.values().filter(|note| !note.agenda.is_empty());
        kept.map(|note| (note.path.clone(), note.agenda.clone()))
            .collect()
    }

    /// The path of the note a name stands for, within the folder: as Obsidian does, by
    /// file name without `.md`, or by a path of the folder (`folder/Note`), then by alias,
    /// without regard to case. Of several, the one nearest the root, then the first by
    /// path.
    pub fn resolve(&self, name: &str) -> Option<&str> {
        let name = name.trim();
        let name = name.strip_suffix(".md").unwrap_or(name).to_lowercase();
        if name.is_empty() {
            return None;
        }
        let by = match name.contains('/') {
            true => &self.names.paths,
            false => &self.names.stems,
        };
        let found = by.get(&name).or_else(|| self.names.aliases.get(&name));
        found.and_then(|paths| paths.first()).map(String::as_str)
    }

    /// The path of the note a link in a note names.
    pub fn target_of<'a>(&'a self, from: &'a str, link: &Link) -> Option<&'a str> {
        match link.target.is_empty() {
            true => self.notes.get(from).map(|note| note.path.as_str()),
            false => self.resolve(&link.target),
        }
    }

    /// The notes that link to a note, by where they are.
    pub fn backlinks(&self, path: &str) -> Vec<Backlink> {
        let mut found = Vec::new();
        for note in self.notes.values().filter(|note| note.path != path) {
            for link in &note.links {
                if self.target_of(&note.path, link) == Some(path) {
                    found.push(Backlink {
                        path: note.path.clone(),
                        title: note.title.clone(),
                        line: link.line,
                        context: link.context.clone(),
                    });
                }
            }
        }
        found
    }

    /// The line of the heading of a name in a note, from 0.
    pub fn heading_line(&self, path: &str, heading: &str) -> Option<usize> {
        let wanted = heading.trim().to_lowercase();
        let note = self.notes.get(path)?;
        let found = note
            .headings
            .iter()
            .find(|one| one.text.to_lowercase() == wanted);
        found.map(|one| one.line)
    }

    fn index_names(&mut self) {
        let mut names = Names::default();
        for note in self.notes.values().filter(|note| !is_org(&note.path)) {
            let bare = note.path.strip_suffix(".md").unwrap_or(&note.path);
            let stem = bare.rsplit('/').next().unwrap_or(bare);
            let keep = |map: &mut HashMap<String, Vec<String>>, name: String| {
                map.entry(name).or_default().push(note.path.clone());
            };
            keep(&mut names.stems, stem.to_lowercase());
            // `a/b` finds `x/a/b` too, as Obsidian's shortest path does.
            let lower = bare.to_lowercase();
            let mut tail = lower.as_str();
            loop {
                keep(&mut names.paths, tail.to_owned());
                match tail.split_once('/') {
                    Some((_, rest)) => tail = rest,
                    None => break,
                }
            }
            for alias in &note.aliases {
                keep(&mut names.aliases, alias.trim().to_lowercase());
            }
        }
        let depth = |path: &String| (path.matches('/').count(), path.clone());
        for map in [&mut names.stems, &mut names.paths, &mut names.aliases] {
            for paths in map.values_mut() {
                paths.sort_by_key(depth);
                paths.dedup();
            }
        }
        self.names = names;
    }

    /// Brings the index up to date with the folder: walks it, reads again only the notes
    /// whose time or size differs, and drops those that are gone.
    pub fn reconcile(&mut self, root: &Path) -> Reconciled {
        let mut seen: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        walk(root, "", 0, &mut seen);
        let mut done = Reconciled::default();
        let before: Vec<String> = self.notes.keys().cloned().collect();
        for path in before {
            if !seen.contains_key(&path) {
                self.notes.remove(&path);
                done.removed += 1;
            }
        }
        for (path, (modified, size)) in seen {
            let same = self
                .notes
                .get(&path)
                .is_some_and(|note| note.modified == modified && note.size == size);
            if same || size > NOTE_BYTES {
                continue;
            }
            let Ok(bytes) = fs::read(root.join(&path)) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let mut note = parse(&path, &text);
            (note.modified, note.size) = (modified, size);
            match self.notes.insert(path, note) {
                Some(_) => done.changed += 1,
                None => done.added += 1,
            }
        }
        if done.any() || self.names.stems.is_empty() {
            self.index_names();
        }
        done
    }

    /// Reads an index from a file: none if it is missing, unreadable, of another format
    /// or of another folder, which is the cue to build it again.
    pub fn load(file: &Path, root: &Path) -> Option<Self> {
        let bytes = fs::read(file).ok()?;
        let mut index: Self = serde_json::from_slice(&bytes).ok()?;
        if index.format != FORMAT || index.root != root.to_string_lossy() {
            return None;
        }
        index.index_names();
        Some(index)
    }

    /// Writes it whole, by a new temporary file that replaces the old.
    pub fn save(&self, file: &Path) -> Result<(), String> {
        let directory = file.parent().ok_or("no directory")?;
        fs::create_dir_all(directory)
            .map_err(|error| format!("cannot make {}: {error}", directory.display()))?;
        let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        fs::write(&temporary, bytes)
            .and_then(|()| fs::rename(&temporary, file))
            .map_err(|error| {
                let _ = fs::remove_file(&temporary);
                format!("cannot keep the notes index: {error}")
            })
    }

    /// The index of a folder as kept in a file, brought up to date and kept again if it
    /// changed; built from nothing if the file is missing or unreadable.
    pub fn refresh(root: &Path, file: Option<&Path>) -> (Self, Reconciled) {
        let kept = file.and_then(|file| Self::load(file, root));
        let fresh = kept.is_none();
        let mut index = kept.unwrap_or_else(|| Self::new(root));
        let done = index.reconcile(root);
        if let Some(file) = file.filter(|_| done.any() || fresh) {
            // An index that cannot be kept is built again next time.
            let _ = index.save(file);
        }
        (index, done)
    }
}

/// Where the index of a folder is kept: by a hash of the folder's whole path.
pub fn index_file(root: &Path) -> Option<PathBuf> {
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    let name = format!("{:016x}.json", hasher.finish());
    Some(crate::state_directory()?.join("notes").join(name))
}

/// The files of a folder, each by its path within and its time and size.
fn walk(root: &Path, within: &str, depth: usize, found: &mut BTreeMap<String, (u64, u64)>) {
    if depth > DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(root.join(within)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = match within.is_empty() {
            true => name.clone(),
            false => format!("{within}/{name}"),
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(root, &path, depth + 1, found);
        } else if kind.is_file() || kind.is_symlink() {
            let lower = name.to_lowercase();
            let note = name.len() > 3 && (lower.ends_with(".md") || lower.ends_with(".org"));
            // A link to a folder or to nothing is not a note.
            let Ok(data) = fs::metadata(entry.path()).map(|data| (data.is_file(), data)) else {
                continue;
            };
            if note && data.0 {
                let since = data
                    .1
                    .modified()
                    .ok()
                    .and_then(|at| at.duration_since(UNIX_EPOCH).ok());
                let modified = since.map_or(0, |since| since.as_nanos() as u64);
                found.insert(path, (modified, data.1.len()));
            }
        }
    }
}

/// What a note says of itself, found by reading its text.
pub fn parse(path: &str, text: &str) -> Note {
    let mut note = Note {
        path: path.to_owned(),
        ..Note::default()
    };
    if is_org(path) {
        let stem = path.rsplit('/').next().unwrap_or(path);
        note.title = stem.strip_suffix(".org").unwrap_or(stem).to_owned();
        note.agenda = crate::agenda::scan(text, true, false);
        return note;
    }
    note.agenda = crate::agenda::scan(text, false, false);
    let mut lines = text.lines().enumerate();
    // Front matter: `---` on the first line to the next `---` or `...`.
    if text.starts_with("---") && text.lines().next().is_some_and(|l| l.trim_end() == "---") {
        lines.next();
        let mut key = String::new();
        for (_, line) in lines.by_ref() {
            if matches!(line.trim_end(), "---" | "...") {
                break;
            }
            let item = line.trim_start().strip_prefix("- ");
            match (item, line.starts_with([' ', '\t', '-'])) {
                (Some(item), true) if key == "aliases" || key == "alias" => {
                    note.aliases.push(unquote(item));
                }
                _ if !line.starts_with([' ', '\t']) => {
                    let (name, value) = line.split_once(':').unwrap_or((line, ""));
                    key = name.trim().to_lowercase();
                    if key == "aliases" || key == "alias" {
                        note.aliases.extend(list_of(value));
                    }
                }
                _ => {}
            }
        }
    }
    let mut fence: Option<(char, usize)> = None;
    for (number, line) in lines {
        let trimmed = line.trim_start();
        let marks = |mark: char| trimmed.chars().take_while(|&c| c == mark).count();
        let opens = ['`', '~'].into_iter().find(|&mark| marks(mark) >= 3);
        match (fence, opens) {
            (None, Some(mark)) => {
                fence = Some((mark, marks(mark)));
                continue;
            }
            (Some((mark, count)), Some(found))
                if found == mark
                    && marks(mark) >= count
                    && trimmed.trim_matches(mark).is_empty() =>
            {
                fence = None;
                continue;
            }
            (Some(_), _) => continue,
            _ => {}
        }
        if let Some(heading) = heading_of(line) {
            note.headings.push(Heading {
                line: number,
                ..heading
            });
        }
        for found in scan_links(line) {
            let context: String = line.trim().chars().take(CONTEXT).collect();
            note.links.push(Link {
                target: found.target,
                heading: found.heading,
                alias: found.alias,
                line: number,
                context,
            });
        }
    }
    let stem = path.rsplit('/').next().unwrap_or(path);
    let stem = stem.strip_suffix(".md").unwrap_or(stem);
    note.title = note
        .headings
        .iter()
        .find(|heading| heading.level == 1)
        .map_or_else(|| stem.to_owned(), |heading| heading.text.clone());
    note
}

fn heading_of(line: &str) -> Option<Heading> {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    let rest = line.get(hashes..)?;
    if !(1..=6).contains(&hashes) || !(rest.starts_with(' ') || rest.starts_with('\t')) {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim_end().to_owned();
    (!text.is_empty()).then_some(Heading {
        level: hashes as u8,
        text,
        line: 0,
    })
}

fn unquote(text: &str) -> String {
    let text = text.trim();
    let quoted = |mark: char| text.len() > 1 && text.starts_with(mark) && text.ends_with(mark);
    match quoted('"') || quoted('\'') {
        true => text[1..text.len() - 1].to_owned(),
        false => text.to_owned(),
    }
}

/// `a`, `[a, "b"]` or nothing, of a front matter key's value on its own line.
fn list_of(value: &str) -> Vec<String> {
    let value = value.trim();
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'));
    let parts: Vec<&str> = match inner {
        Some(inner) => inner.split(',').collect(),
        None => vec![value],
    };
    let parts = parts.into_iter().map(unquote);
    parts.filter(|part| !part.is_empty()).collect()
}

/// A `[[link]]` in a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Of the whole link, brackets included, in bytes of the line.
    pub range: Range<usize>,
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
}

impl Found {
    /// What a link is drawn as: its alias, else the note, then its heading after `›`.
    pub fn drawn(&self) -> String {
        match (&self.alias, &self.heading) {
            (Some(alias), _) => alias.clone(),
            (None, Some(heading)) if self.target.is_empty() => heading.clone(),
            (None, Some(heading)) => format!("{} › {heading}", self.target),
            (None, None) => self.target.clone(),
        }
    }
}

/// The `[[links]]` of a line outside code spans: `[[Note]]`, `[[Note|alias]]` and
/// `[[Note#Heading]]`, also with `\|` as a table needs it, and with an `!` before.
pub fn scan_links(line: &str) -> Vec<Found> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => {
                let run = bytes[at..].iter().take_while(|&&byte| byte == b'`').count();
                let close = "`".repeat(run);
                at = match line[at + run..].find(&close) {
                    Some(end) => at + run + end + run,
                    None => at + run,
                };
            }
            b'[' if bytes.get(at + 1) == Some(&b'[') => {
                let inner = &line[at + 2..];
                let end = inner.find("]]");
                let nested = end.is_some_and(|end| inner[..end].contains("[["));
                match end.filter(|_| !nested) {
                    Some(end) if !inner[..end].trim().is_empty() => {
                        found.extend(link_of(&inner[..end], at..at + 2 + end + 2));
                        at += 2 + end + 2;
                    }
                    _ => at += 2,
                }
            }
            _ => at += 1,
        }
    }
    found
}

fn link_of(inner: &str, range: Range<usize>) -> Option<Found> {
    let inner = inner.replace("\\|", "|");
    let (name, alias) = match inner.split_once('|') {
        Some((name, alias)) => (name, Some(alias.trim().to_owned())),
        None => (inner.as_str(), None),
    };
    let (target, heading) = match name.split_once('#') {
        Some((target, heading)) => (target, Some(heading.trim().to_owned())),
        None => (name, None),
    };
    let target = target.trim();
    let alias = alias.filter(|alias| !alias.is_empty());
    let heading = heading.filter(|heading| !heading.is_empty());
    (!target.is_empty() || heading.is_some()).then(|| Found {
        range,
        target: target.to_owned(),
        heading,
        alias,
    })
}

/// The index drawing and following read: the one the notes commands last brought up to
/// date, if any.
static CURRENT: RwLock<Option<Arc<Index>>> = RwLock::new(None);

pub fn current() -> Option<Arc<Index>> {
    CURRENT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

pub fn set_current(index: Option<Arc<Index>>) {
    *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = index;
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A folder of its own in the system's temporary one, removed when dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let own = format!(
                "vyne-notes-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(own);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn put(&self, path: &str, text: &str) {
            let file = self.0.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn links(line: &str) -> Vec<(String, Option<String>, Option<String>)> {
        let all = scan_links(line);
        all.into_iter()
            .map(|one| (one.target, one.heading, one.alias))
            .collect()
    }

    #[test]
    fn links_name_a_note_a_heading_and_an_alias() {
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(links("a [[Note]] b"), vec![("Note".into(), None, None)]);
        assert_eq!(
            links("[[Note|shown]] [[Note#Part]] [[Note#Part|x]]"),
            vec![
                ("Note".into(), None, some("shown")),
                ("Note".into(), some("Part"), None),
                ("Note".into(), some("Part"), some("x")),
            ]
        );
        assert_eq!(links("[[#Here]]"), vec![("".into(), some("Here"), None)]);
        // As a table writes the bar, and an embed.
        assert_eq!(links("![[A\\|b]]"), vec![("A".into(), None, some("b"))]);
    }

    #[test]
    fn links_in_code_spans_and_unclosed_or_empty_ones_are_not_links() {
        assert!(links("`[[Note]]` and ``[[Note]]``").is_empty());
        assert!(links("[[unclosed and [[]] and [[ ]]").is_empty());
        assert_eq!(links("`a` [[B]]").len(), 1);
        let found = scan_links("x [[A|b]]");
        assert_eq!(found[0].range, 2..9);
        assert_eq!(found[0].drawn(), "b");
        assert_eq!(scan_links("[[A#B]]")[0].drawn(), "A › B");
    }

    #[test]
    fn a_note_says_its_title_aliases_headings_and_links_outside_code() {
        let text = "---\ntitle: x\naliases: [Alpha, \"Beta\"]\n---\n# Real title\n\nSee [[Other]].\n\n```\n[[Hidden]]\n# not a heading\n```\n\n## Part two\n[[Other#Part|there]]\n";
        let note = parse("dir/Name.md", text);
        assert_eq!(note.title, "Real title");
        assert_eq!(note.aliases, ["Alpha", "Beta"]);
        let heads: Vec<_> = note
            .headings
            .iter()
            .map(|h| (h.level, &h.text[..], h.line))
            .collect();
        assert_eq!(heads, [(1, "Real title", 4), (2, "Part two", 13)]);
        let targets: Vec<_> = note.links.iter().map(|l| (&l.target[..], l.line)).collect();
        assert_eq!(targets, [("Other", 6), ("Other", 14)]);
        assert_eq!(note.links[0].context, "See [[Other]].");
        // Without a heading the name is the title; a list of aliases and one value.
        assert_eq!(parse("a/Plain.md", "text").title, "Plain");
        let listed = parse("n.md", "---\naliases:\n  - One\n  - 'Two'\ntags: x\n---\n");
        assert_eq!(listed.aliases, ["One", "Two"]);
        assert_eq!(parse("n.md", "---\nalias: Solo\n---\n").aliases, ["Solo"]);
    }

    fn built(files: &[(&str, &str)]) -> (Folder, Index) {
        let folder = Folder::new();
        for (path, text) in files {
            folder.put(path, text);
        }
        let mut index = Index::new(&folder.0);
        index.reconcile(&folder.0);
        (folder, index)
    }

    #[test]
    fn a_name_finds_a_note_by_file_name_path_then_alias_nearest_the_root_first() {
        let (_folder, index) = built(&[
            ("Ideas.md", "# Big ideas\n"),
            ("deep/er/Ideas.md", ""),
            ("projects/Plan.md", "---\naliases: [Roadmap]\n---\n"),
            ("other/Roadmap.md", ""),
            (".hidden/Secret.md", ""),
            ("readme.txt", ""),
        ]);
        assert_eq!(index.len(), 4);
        assert_eq!(index.resolve("ideas"), Some("Ideas.md"));
        assert_eq!(index.resolve(" IDEAS.md "), Some("Ideas.md"));
        assert_eq!(index.resolve("er/Ideas"), Some("deep/er/Ideas.md"));
        assert_eq!(index.resolve("projects/plan"), Some("projects/Plan.md"));
        // A file's name before an alias.
        assert_eq!(index.resolve("Roadmap"), Some("other/Roadmap.md"));
        assert_eq!(index.resolve("Secret"), None);
        assert_eq!(index.resolve("nothing"), None);
        assert_eq!(index.resolve("Big ideas"), None);
    }

    #[test]
    fn backlinks_are_the_links_to_a_note_with_their_lines() {
        let (_folder, index) = built(&[
            ("A.md", "# A\nsee [[B]] and [[b#x]]\n"),
            ("sub/C.md", "[[Alias]] [[A]]\n"),
            ("B.md", "---\naliases: [Alias]\n---\nnothing\n[[B]]\n"),
        ]);
        let to_b = index.backlinks("B.md");
        let seen: Vec<_> = to_b.iter().map(|b| (&b.path[..], b.line)).collect();
        assert_eq!(seen, [("A.md", 1), ("A.md", 1), ("sub/C.md", 0)]);
        assert_eq!(to_b[0].title, "A");
        assert_eq!(index.backlinks("A.md").len(), 1);
        assert_eq!(index.heading_line("A.md", "a"), Some(0));
    }

    #[test]
    fn reconciling_reads_again_only_what_changed() {
        let (folder, mut index) = built(&[("A.md", "# A\n[[B]]\n"), ("B.md", "# B\n")]);
        assert!(!index.reconcile(&folder.0).any());
        folder.put("A.md", "# A renamed\n[[B]] [[C]]\n");
        folder.put("C.md", "# C\n");
        fs::remove_file(folder.0.join("B.md")).unwrap();
        let done = index.reconcile(&folder.0);
        assert_eq!(
            done,
            Reconciled {
                added: 1,
                changed: 1,
                removed: 1
            }
        );
        assert_eq!(index.note("A.md").unwrap().title, "A renamed");
        assert_eq!(index.note("A.md").unwrap().links.len(), 2);
        assert_eq!(index.resolve("B"), None);
        assert_eq!(index.resolve("C"), Some("C.md"));
    }

    #[test]
    fn an_index_is_kept_and_built_again_from_nothing_on_another_machine() {
        let state = Folder::new();
        let file = state.0.join("notes").join("x.json");
        let folder = Folder::new();
        folder.put("A.md", "# A\n[[B]]\n");
        folder.put("B.md", "# B\n");
        let (first, done) = Index::refresh(&folder.0, Some(&file));
        assert_eq!(done.added, 2);
        assert!(file.exists());
        // Kept: nothing is read again.
        let (kept, done) = Index::refresh(&folder.0, Some(&file));
        assert!(!done.any());
        assert_eq!(kept.backlinks("B.md"), first.backlinks("B.md"));
        // A machine with the same folder and no index, or a spoiled one.
        fs::remove_file(&file).unwrap();
        let (fresh, done) = Index::refresh(&folder.0, Some(&file));
        assert_eq!(done.added, 2);
        assert_eq!(fresh.resolve("b"), Some("B.md"));
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(Index::refresh(&folder.0, Some(&file)).1.added, 2);
        // The index of another folder is not this one's.
        let other = Folder::new();
        assert!(Index::load(&file, &other.0).is_none());
        assert!(index_file(&folder.0).is_none() || index_file(&folder.0) != index_file(&other.0));
    }

    #[test]
    fn the_index_keeps_the_headings_of_notes_and_org_files_for_the_agenda() {
        let (_folder, index) = built(&[
            (
                "A.md",
                "# A\n## TODO Task :x:\nDEADLINE: <2026-12-04 Fri>\nplain\n",
            ),
            ("plan.org", "* NEXT Release\nSCHEDULED: <2026-12-03 Thu>\n"),
            ("B.md", "# B\n"),
        ]);
        let found: Vec<_> = index
            .agenda_entries()
            .into_iter()
            .map(|(path, e)| (path, e.len()))
            .collect();
        assert_eq!(found, [("A.md".to_owned(), 1), ("plan.org".to_owned(), 1)]);
        // An Org file is no note to link to.
        assert_eq!(index.resolve("plan"), None);
        assert_eq!(index.note("plan.org").unwrap().links.len(), 0);
    }
}
