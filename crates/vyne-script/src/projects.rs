//! Projects: finding a path's root, listing a project's files, and keeping the roots
//! known and the settings files trusted. Nothing here runs a program or evaluates
//! anything a project holds. See `docs/features/projects.md`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use steel::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{LANGUAGE_SERVERS_SETTING, Matching, match_texts, state_directory};

use crate::directories::Pattern;
use crate::repository;

/// The directories of version control.
const CONTROL: [&str; 4] = [".git", ".hg", ".jj", ".svn"];

/// The file that makes its directory a root.
const CHOSEN: &str = ".vyne-project";

/// The most files of one project that are listed.
///
/// shortcut: a fixed limit, which Scheme is told of when it is reached; make it a
/// setting if people meet it.
const FILES: usize = 200_000;

/// A project's settings, in its root.
const SETTINGS: &str = ".vyne-settings";

/// The longest settings file that is read.
const SMALL: u64 = 1 << 16;

/// How many listings of projects are kept for prompts to look in.
const KEPT: usize = 4;

/// The root of the project a path is in: the nearest directory, from the path up,
/// that version control or a `.vyne-project` file is in, or if none is, the nearest
/// with one of the markers.
fn root(path: &Path, markers: &[String]) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    // Not through a link: that something is there is all that is asked.
    let holds = |directory: &Path, name: &str| fs::symlink_metadata(directory.join(name)).is_ok();
    let found = path.ancestors().find(|directory| {
        holds(directory, CHOSEN) || CONTROL.iter().any(|name| holds(directory, name))
    });
    let marked = || {
        path.ancestors()
            .find(|directory| markers.iter().any(|name| holds(directory, name)))
    };
    // Without the / a path may end in, so that a root is always written the same.
    found
        .or_else(marked)
        .map(|found| found.components().collect())
}

/// What there is in a project: paths from its root, in order. A directory's ends in
/// `/`.
#[derive(Default)]
struct Listing {
    files: Vec<String>,
    directories: Vec<String>,
    /// Whether there were more files than are listed.
    more: bool,
    /// What Git says has changed, by path.
    changed: BTreeMap<String, &'static str>,
}

/// The longest Git is waited for before a project's files are offered unmarked.
const STATUSES: Duration = Duration::from_secs(1);

/// What Git says of a path: itself, or a directory above it that is all untracked.
fn state_of(changed: &BTreeMap<String, &'static str>, path: &str) -> &'static str {
    if let Some(state) = changed.get(path) {
        return state;
    }
    let mut above = path.match_indices('/').map(|(at, _)| &path[..=at]);
    let untracked = above.any(|directory| changed.get(directory) == Some(&"untracked"));
    if untracked { "untracked" } else { "" }
}

/// The patterns of a file of them, none if it is not a small file of text.
fn patterns(file: &Path) -> Vec<Pattern> {
    // A link is not followed, as git does not, and a pipe would never end.
    let about = fs::symlink_metadata(file);
    if !about.is_ok_and(|about| about.is_file() && about.len() <= 1 << 20) {
        return Vec::new();
    }
    let text = fs::read_to_string(file).unwrap_or_default();
    text.lines().filter_map(Pattern::read).collect()
}

/// Lists a project, leaving out what its `.gitignore` files and `.git/info/exclude`
/// do, and the directories of version control. Links to directories are not
/// followed.
///
/// shortcut: git's global excludes are not read, a file git tracks is left out if a
/// pattern names it, and names that are not UTF-8 or hold a line break are skipped.
fn walk(top: &Path, most: usize) -> io::Result<Listing> {
    // Each directory with the patterns that hold in it, those that count most last,
    // each set with how many parts of a path come before what it is about.
    type Rules = Vec<(usize, Arc<Vec<Pattern>>)>;
    let mut listing = Listing::default();
    let excluded = Arc::new(patterns(&top.join(".git/info/exclude")));
    let mut waiting: Vec<(PathBuf, String, Rules)> =
        vec![(top.to_owned(), String::new(), vec![(0, excluded)])];
    'directories: while let Some((directory, below, mut rules)) = waiting.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            // The root must be there; what cannot be read within it is passed by.
            Err(error) if below.is_empty() => return Err(error),
            Err(_) => continue,
        };
        let own = patterns(&directory.join(".gitignore"));
        if !own.is_empty() {
            rules.push((below.matches('/').count(), Arc::new(own)));
        }
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.contains(['\n', '\r']) || CONTROL.contains(&name.as_str()) {
                continue;
            }
            let is_directory = kind.is_dir();
            let linked = || fs::metadata(entry.path()).is_ok_and(|about| about.is_file());
            if !(is_directory || kind.is_file() || kind.is_symlink() && linked()) {
                continue;
            }
            let path = format!("{below}{name}");
            let parts: Vec<&str> = path.split('/').collect();
            let mut left_out = false;
            for (from, patterns) in &rules {
                for pattern in patterns.iter() {
                    if pattern.matches(&parts[*from..], is_directory) {
                        left_out = !pattern.keep;
                    }
                }
            }
            if left_out {
                continue;
            }
            if is_directory {
                let path = format!("{path}/");
                listing.directories.push(path.clone());
                waiting.push((entry.path(), path, rules.clone()));
            } else if listing.files.len() == most {
                listing.more = true;
                break 'directories;
            } else {
                listing.files.push(path);
            }
        }
    }
    listing.files.sort_unstable();
    listing.directories.sort_unstable();
    Ok(listing)
}

/// A project's listing, made when first looked in.
type Cell = Arc<OnceLock<Result<Listing, String>>>;

/// The listings kept for the prompts that look in them, by number.
static LISTINGS: Mutex<(u64, BTreeMap<u64, Cell>)> = Mutex::new((0, BTreeMap::new()));

/// A number for a listing there is yet to be.
fn new_listing() -> u64 {
    let mut kept = LISTINGS.lock().unwrap_or_else(PoisonError::into_inner);
    kept.0 += 1;
    let number = kept.0;
    kept.1.insert(number, Cell::default());
    while kept.1.len() > KEPT {
        kept.1.pop_first();
    }
    number
}

/// The listing of a number: the one kept, or a new one if it is no longer, so that a
/// prompt whose listing others have pushed out lists afresh.
fn cell(number: isize) -> Cell {
    let kept = LISTINGS.lock().unwrap_or_else(PoisonError::into_inner);
    let found = u64::try_from(number).ok().and_then(|n| kept.1.get(&n));
    found.cloned().unwrap_or_default()
}

/// Up to `limit` of a listing's files, or directories, that match an input, the best
/// first, and how many match.
fn matches(
    listing: &Listing,
    directories: bool,
    input: &str,
    style: &str,
    limit: usize,
) -> (Vec<String>, usize) {
    let paths = match directories {
        true => &listing.directories,
        false => &listing.files,
    };
    // A style of a script's own cannot be asked here.
    let style = Matching::named(style).unwrap_or_default();
    let found = match_texts(style, input, paths.iter().map(String::as_str));
    let first = found.iter().take(limit).map(|&at| paths[at].clone());
    (first.collect(), found.len())
}

/// What a project's settings file holds, if it is a small file of text with no NUL
/// in it. `None` if it is not there.
fn small(file: &Path) -> Result<Option<String>, String> {
    let said = |error: io::Error| format!("cannot read {}: {error}", file.display());
    let about = match fs::symlink_metadata(file) {
        Ok(about) => about,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(said(error)),
    };
    // A link might lead anywhere, and a pipe would never end.
    if !about.is_file() || about.len() > SMALL {
        let file = file.display();
        return Err(format!("{file} is not a file of up to {SMALL} bytes"));
    }
    let mut text = String::new();
    let opened = fs::File::open(file).map_err(said)?;
    opened.take(SMALL).read_to_string(&mut text).map_err(said)?;
    match text.contains('\0') {
        true => Err(format!("{} holds a NUL character", file.display())),
        false => Ok(Some(text)),
    }
}

/// A value as a settings file writes it: `true` or `false`, a whole number, a string
/// in quotes, or else the words themselves as a string.
fn value(written: &str) -> Result<SteelVal, String> {
    let text = |text: String| SteelVal::StringV(text.into());
    if let Some(quoted) = written.strip_prefix('"') {
        let mut found = String::new();
        let mut rest = quoted.chars();
        loop {
            match rest.next() {
                Some('"') if rest.as_str().is_empty() => return Ok(text(found)),
                Some('"') | None => return Err(format!("{written} is not one string")),
                Some('\\') => match rest.next() {
                    Some('t') => found.push('\t'),
                    Some('n') => found.push('\n'),
                    Some(other @ ('"' | '\\')) => found.push(other),
                    _ => return Err(format!("{written} has an escape that is not known")),
                },
                Some(other) => found.push(other),
            }
        }
    }
    Ok(match written {
        "true" | "#t" => SteelVal::BoolV(true),
        "false" | "#f" => SteelVal::BoolV(false),
        _ => match written.parse::<isize>() {
            Ok(number) => SteelVal::IntV(number),
            Err(_) => text(written.to_owned()),
        },
    })
}

/// The settings of a settings file: each line a name and a value, but for blank ones
/// and those that begin with `#`. A server runs a project's own code, so such a file
/// may keep language servers away and not bring them: any other value given for
/// that setting is passed over.
fn settings(text: &str) -> Result<Vec<(String, SteelVal)>, String> {
    let lines = text.lines().enumerate();
    let said = lines.map(|(number, line)| (number + 1, line.trim()));
    said.filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(number, line)| {
            let (name, written) = line
                .split_once(char::is_whitespace)
                .ok_or_else(|| format!("line {number} names a setting and no value"))?;
            let value = value(written.trim_start());
            let value = value.map_err(|error| format!("line {number}: {error}"))?;
            Ok((name.to_owned(), value))
        })
        .filter(|said| {
            let brings = |(name, value): &(String, SteelVal)| {
                name == LANGUAGE_SERVERS_SETTING && !matches!(value, SteelVal::BoolV(false))
            };
            !said.as_ref().is_ok_and(brings)
        })
        .collect()
}

/// Makes a file of the state directory hold a text, whole or not at all, for the user
/// alone to read.
fn write(file: &Path, text: &str) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let directory = file
        .parent()
        .ok_or_else(|| io::Error::other("the file is in no directory"))?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let beside = directory.join(format!(".{name}.{}", std::process::id()));
    let _ = fs::remove_file(&beside);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut made = options.open(&beside)?;
    made.write_all(text.as_bytes())?;
    made.sync_all()?;
    fs::rename(&beside, file)
}

/// What one of the files kept in a directory holds; nothing if it is not there.
fn kept(directory: &str, name: &str) -> Result<String, String> {
    let file = Path::new(directory).join(name);
    if !Path::new(directory).is_absolute() {
        return Ok(String::new());
    }
    match fs::read_to_string(&file) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot read {}: {error}", file.display())),
    }
}

fn keep_in(directory: &str, name: &str, text: &str) -> Result<(), String> {
    if !Path::new(directory).is_absolute() {
        let unset = "there is no directory to keep projects in: set project-state-directory";
        return Err(unset.to_owned());
    }
    let file = Path::new(directory).join(name);
    write(&file, text).map_err(|error| format!("cannot write {}: {error}", file.display()))
}

/// The file a list of bookmarks is kept in. Its name can name no other file.
fn bookmarks_file(list: &str) -> Result<String, String> {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
    match list {
        "bookmarks" => Ok(list.to_owned()),
        _ if !list.is_empty() && list.chars().all(plain) => Ok(format!("bookmarks-{list}")),
        _ => Err("a list of bookmarks is named by letters, digits and -".to_owned()),
    }
}

/// The settings files trusted, each by its project's root: what it held then.
fn trusted(directory: &str) -> Result<BTreeMap<String, String>, String> {
    let text = kept(directory, "trusted-projects")?;
    let mut parts = text.split('\0');
    let mut found = BTreeMap::new();
    while let (Some(root), Some(held)) = (parts.next(), parts.next()) {
        found.insert(root.to_owned(), held.to_owned());
    }
    Ok(found)
}

/// Trusts what a project's settings file holds, or with nothing trusts it no longer.
fn trust(directory: &str, root: String, held: Option<String>) -> Result<(), String> {
    if root.contains('\0') || held.as_ref().is_some_and(|held| held.contains('\0')) {
        return Err("neither a root nor settings may hold a NUL character".to_owned());
    }
    let mut all = trusted(directory)?;
    match held {
        Some(held) => all.insert(root, held),
        None => all.remove(&root),
    };
    let text: String = all
        .iter()
        .map(|(root, held)| format!("{root}\0{held}\0"))
        .collect();
    keep_in(directory, "trusted-projects", &text)
}

fn string(text: String) -> SteelVal {
    SteelVal::StringV(text.into())
}

fn count(number: usize) -> SteelVal {
    SteelVal::IntV(isize::try_from(number).unwrap_or(isize::MAX))
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%marked-root", |path: String, markers: Vec<String>| {
        let found = root(Path::new(&path), &markers);
        match found.and_then(|root| root.into_os_string().into_string().ok()) {
            Some(root) => string(root),
            None => SteelVal::BoolV(false),
        }
    });
    engine.register_fn("%new-listing!", || {
        isize::try_from(new_listing()).unwrap_or(isize::MAX)
    });
    engine.register_fn(
        "%project-matches",
        |number: isize,
         root: String,
         directories: bool,
         input: String,
         style: String,
         limit: isize,
         git: bool| {
            // The lock is not held while the project is listed.
            let cell = cell(number);
            let listing = cell.get_or_init(|| {
                let mut listed = walk(Path::new(&root), FILES);
                if let (true, Ok(listed)) = (git, &mut listed) {
                    listed.changed = repository::changed_files(Path::new(&root), STATUSES);
                }
                listed.map_err(|error| format!("cannot list {root}: {error}"))
            });
            let listing = listing.as_ref().map_err(String::clone)?;
            let limit = usize::try_from(limit).unwrap_or(0);
            let (found, all) = matches(listing, directories, &input, &style, limit);
            let states = found.iter().map(|path| state_of(&listing.changed, path));
            let states: Vec<SteelVal> = states.map(|state| string(state.to_owned())).collect();
            let found: Vec<SteelVal> = found.into_iter().map(string).collect();
            Ok::<_, String>(vec![
                SteelVal::ListV(found.into()),
                count(all),
                SteelVal::BoolV(listing.more),
                SteelVal::ListV(states.into()),
            ])
        },
    );
    engine.register_fn("%default-state-directory", || {
        let directory = state_directory().and_then(|path| path.into_os_string().into_string().ok());
        directory.unwrap_or_default()
    });
    engine.register_fn("%kept-projects", |directory: String| {
        let text = kept(&directory, "projects")?;
        Ok::<_, String>(text.lines().map(str::to_owned).collect::<Vec<_>>())
    });
    engine.register_fn(
        "%keep-projects!",
        |directory: String, roots: Vec<String>| {
            let roots = roots.iter().filter(|root| !root.contains('\n'));
            let text: String = roots.map(|root| format!("{root}\n")).collect();
            keep_in(&directory, "projects", &text)
        },
    );
    engine.register_fn("%kept-bookmarks", |directory: String, list: String| {
        let text = kept(&directory, &bookmarks_file(&list)?)?;
        let parts: Vec<&str> = text.split_terminator('\0').collect();
        let (kept, _) = parts.as_chunks::<4>();
        let kept = kept.iter().map(|one| one.map(str::to_owned).to_vec());
        Ok::<_, String>(kept.collect::<Vec<Vec<String>>>())
    });
    engine.register_fn(
        "%keep-bookmarks!",
        |directory: String, list: String, bookmarks: Vec<Vec<String>>| {
            // A part with the byte that parts them would shift all after it.
            let whole = bookmarks
                .iter()
                .filter(|one| one.len() == 4 && !one.iter().any(|part| part.contains('\0')));
            let parts = whole.flatten();
            let text: String = parts.map(|part| format!("{part}\0")).collect();
            keep_in(&directory, &bookmarks_file(&list)?, &text)
        },
    );
    engine.register_fn("%file-there?", |path: String| Path::new(&path).exists());
    engine.register_fn("%project-settings-text", |root: String| {
        Ok::<_, String>(match small(&Path::new(&root).join(SETTINGS))? {
            Some(text) => string(text),
            None => SteelVal::BoolV(false),
        })
    });
    engine.register_fn("%read-settings", |text: String| {
        let found = settings(&text)?.into_iter().map(|(name, value)| {
            let pair = vec![string(name), value];
            SteelVal::ListV(pair.into())
        });
        Ok::<_, String>(found.collect::<Vec<_>>())
    });
    engine.register_fn(
        "%settings-trusted?",
        |directory: String, root: String, held: String| {
            Ok::<_, String>(trusted(&directory)?.get(&root) == Some(&held))
        },
    );
    engine.register_fn(
        "%trust-settings!",
        |directory: String, root: String, held: String| trust(&directory, root, Some(held)),
    );
    engine.register_fn("%distrust-settings!", |directory: String, root: String| {
        trust(&directory, root, None)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own, removed when done with.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(test: &str, files: &[(&str, &str)]) -> Self {
            let id = std::process::id();
            let top = std::env::temp_dir().join(format!("vyne-projects-{id}-{test}"));
            let _ = fs::remove_dir_all(&top);
            fs::create_dir_all(&top).unwrap();
            for (path, held) in files {
                let path = top.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, held).unwrap();
            }
            Self(top)
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_nearest_version_control_or_override_is_the_root_before_any_marker() {
        let t = Temporary::new(
            "root",
            &[
                ("a/.git/config", ""),
                ("a/member/Cargo.toml", ""),
                ("a/member/src/lib.rs", ""),
                ("a/nested/.git", "gitdir: elsewhere"),
                ("a/chosen/.vyne-project", ""),
                ("b/Cargo.toml", ""),
                ("b/inner/Cargo.toml", ""),
            ],
        );
        let markers = ["Cargo.toml".to_owned()];
        let of = |path: &str| {
            let found = root(&t.0.join(path), &markers)?;
            Some(found.strip_prefix(&t.0).ok()?.to_str()?.to_owned())
        };
        let some = |root: &str| Some(root.to_owned());
        assert_eq!(of("a/member/src/lib.rs"), some("a"));
        assert_eq!(of("a/nested/x"), some("a/nested"));
        assert_eq!(of("a/chosen/deep/x"), some("a/chosen"));
        assert_eq!(of("b/inner/x"), some("b/inner"));
        assert_eq!(of("b/x"), some("b"));
        assert_eq!(root(Path::new("relative"), &markers), None);
        let top = format!("{}/", t.0.join("b").display());
        let found = root(Path::new(&top), &markers).unwrap();
        assert!(!found.to_str().unwrap().ends_with('/'));
    }

    #[test]
    fn a_listing_leaves_out_what_the_pattern_files_do() {
        let t = Temporary::new(
            "walk",
            &[
                (".git/config", ""),
                (".git/info/exclude", "private\n"),
                (".gitignore", "*.o\ntarget/\n"),
                ("private", ""),
                ("main.rs", ""),
                ("main.o", ""),
                ("target/built", ""),
                ("src/.gitignore", "!kept.o\n/local\n"),
                ("src/kept.o", ""),
                ("src/local", ""),
                ("src/deep/local", ""),
            ],
        );
        // A link to a directory is not gone into.
        std::os::unix::fs::symlink(&t.0, t.0.join("src/loop")).unwrap();
        let found = walk(&t.0, 100).unwrap();
        assert_eq!(
            found.files,
            [
                ".gitignore",
                "main.rs",
                "src/.gitignore",
                "src/deep/local",
                "src/kept.o"
            ]
        );
        assert_eq!(found.directories, ["src/", "src/deep/"]);
        assert!(!found.more);
        let first = matches(&found, false, "local", "words", 10);
        assert_eq!(first, (vec!["src/deep/local".to_owned()], 1));
        let cut = walk(&t.0, 2).unwrap();
        assert_eq!((cut.files.len(), cut.more), (2, true));
    }

    #[test]
    fn settings_are_read_as_data_and_trusted_by_what_they_hold() {
        let found = settings("# a\nindent-unit \"\\t\"\n\n line-numbers off\nx 3\ny #t\n");
        let found = found.unwrap();
        assert_eq!(found.len(), 4);
        assert!(matches!(&found[0].1, SteelVal::StringV(s) if s.as_str() == "\t"));
        assert!(matches!(&found[1].1, SteelVal::StringV(s) if s.as_str() == "off"));
        assert!(matches!(found[2].1, SteelVal::IntV(3)));
        assert!(matches!(found[3].1, SteelVal::BoolV(true)));
        assert!(settings("alone").is_err());
        let servers = settings("language-servers true\nlanguage-servers false").unwrap();
        assert!(matches!(servers[..], [(_, SteelVal::BoolV(false))]));
        assert!(value("\"a\" b\"").is_err());

        let t = Temporary::new("trust", &[]);
        let directory = t.0.to_str().unwrap();
        let held = || trusted(directory).unwrap().get("/p").cloned();
        assert_eq!(held(), None);
        trust(directory, "/p".to_owned(), Some("x 1\n".to_owned())).unwrap();
        trust(directory, "/q".to_owned(), Some(String::new())).unwrap();
        assert_eq!(held().as_deref(), Some("x 1\n"));
        trust(directory, "/p".to_owned(), None).unwrap();
        assert_eq!(held(), None);
        assert!(trust("", "/p".to_owned(), None).is_err());
    }
}
