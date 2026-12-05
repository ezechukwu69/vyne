//! Projects: finding a path's root, listing a project's files, and keeping the roots
//! known and the settings files trusted. Nothing here runs a program or evaluates
//! anything a project holds. See `docs/features/projects.md`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use steel::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::project::project_root_among;
use vyne_core::{LANGUAGE_SERVERS_SETTING, Listing, Matching, match_texts, state_directory};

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

/// Lists a project: see [`vyne_core::walk`].
fn walk(top: &Path, most: usize) -> io::Result<Listing> {
    vyne_core::walk(top, most, || false)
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

/// The root a directory given by hand is kept as: a whole path to a directory that is
/// there, with no `/` at its end and no `.` or `..` in it.
fn added_root(path: &str) -> Result<String, String> {
    let given = Path::new(path);
    let up = given
        .components()
        .any(|part| part == std::path::Component::ParentDir);
    if !given.is_absolute() || up {
        return Err(format!("{path} is not a whole path without .."));
    }
    // Written as project_root writes a root, links and all, so the two compare.
    let root: std::path::PathBuf = given.components().collect();
    if !root.is_dir() {
        return Err(format!("{path} is not a directory"));
    }
    match root.into_os_string().into_string() {
        Ok(root) if !root.contains('\n') => Ok(root),
        _ => Err(format!("{path} cannot be kept as a project")),
    }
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

/// The first part of a file of bookmarks whose every bookmark has the text about it.
/// A file without has four parts to a bookmark, not five.
const AROUND: &str = "\u{1}2";

/// A bookmark's name, path, line, column and the text that was about the line.
type Bookmark = [String; 5];

fn read_bookmarks(directory: &str, list: &str) -> Result<Vec<Bookmark>, String> {
    let text = kept(directory, &bookmarks_file(list)?)?;
    let parts: Vec<&str> = text.split_terminator('\0').collect();
    let blank = String::new;
    Ok(match parts.split_first() {
        Some((&AROUND, rest)) => {
            let (kept, _) = rest.as_chunks::<5>();
            kept.iter().map(|one| one.map(str::to_owned)).collect()
        }
        _ => {
            let (kept, _) = parts.as_chunks::<4>();
            let kept = kept.iter().map(|one| {
                let [name, path, line, column] = one.map(str::to_owned);
                [name, path, line, column, blank()]
            });
            kept.collect()
        }
    })
}

/// Keeps what `change` makes of a list of bookmarks, with no other server reading or
/// writing the directory's bookmarks meanwhile. Nothing is written where it says no.
fn change_bookmarks(
    directory: &str,
    list: &str,
    change: impl FnOnce(&mut Vec<Bookmark>) -> bool,
) -> Result<bool, String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let file = bookmarks_file(list)?;
    if !Path::new(directory).is_absolute() {
        // Says why nothing can be kept.
        return keep_in(directory, &file, "").map(|()| false);
    }
    let failed = |error: io::Error| format!("cannot keep bookmarks in {directory}: {error}");
    let mut made = fs::DirBuilder::new();
    made.recursive(true).mode(0o700);
    made.create(directory).map_err(failed)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false).mode(0o600);
    let lock = options.open(Path::new(directory).join(".bookmarks.lock"));
    let lock = lock.map_err(failed)?;
    // Let go of as the file closes.
    lock.lock().map_err(failed)?;
    let mut bookmarks = read_bookmarks(directory, list)?;
    if !change(&mut bookmarks) {
        return Ok(false);
    }
    let parts = bookmarks.iter().flatten();
    let parts = std::iter::once(AROUND).chain(parts.map(String::as_str));
    let text: String = parts.map(|part| format!("{part}\0")).collect();
    keep_in(directory, &file, &text)?;
    Ok(true)
}

/// Where a file now is, if it or a directory it is in was renamed. Each change is the
/// path that was and the path that is, either empty; all happen at once, and the
/// longest path that holds the file counts.
fn renamed(path: &str, changes: &[Vec<String>]) -> Option<String> {
    let moves = changes.iter().filter_map(|change| match &change[..] {
        [was, is] if !was.is_empty() && !is.is_empty() => {
            let (was, is) = (was.trim_end_matches('/'), is.trim_end_matches('/'));
            let rest = path.strip_prefix(was)?;
            let held = rest.is_empty() || rest.starts_with('/');
            held.then(|| (was.len(), format!("{is}{rest}")))
        }
        _ => None,
    });
    let found = moves.max_by_key(|(held, _)| *held);
    found.map(|(_, now)| now).filter(|now| !now.contains('\0'))
}

/// Has the bookmarks of every list kept in a directory follow files renamed.
fn follow_bookmarks(directory: &str, changes: &[Vec<String>]) -> Result<(), String> {
    let moved = |change: &Vec<String>| change.iter().all(|path| !path.is_empty());
    if !Path::new(directory).is_absolute() || !changes.iter().any(moved) {
        return Ok(());
    }
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot read {directory}: {error}")),
    };
    for entry in entries.flatten() {
        let Ok(file) = entry.file_name().into_string() else {
            continue;
        };
        let list = match file.strip_prefix("bookmarks-") {
            Some(list) => list,
            None => &file,
        };
        if bookmarks_file(list).as_ref() != Ok(&file) {
            continue;
        }
        change_bookmarks(directory, list, |kept| {
            let mut changed = false;
            for one in kept {
                if let Some(now) = renamed(&one[1], changes) {
                    one[1] = now;
                    changed = true;
                }
            }
            changed
        })?;
    }
    Ok(())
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

/// The roots whose tools may be run.
const TOOLS: &str = "trusted-tools";

fn tools_trusted(directory: &str, root: &str) -> Result<bool, String> {
    Ok(kept(directory, TOOLS)?.split('\0').any(|one| one == root))
}

fn trust_tools(directory: &str, root: &str, trusted: bool) -> Result<(), String> {
    if root.is_empty() || root.contains('\0') {
        return Err("not the root of a project".to_owned());
    }
    let text = kept(directory, TOOLS)?;
    let mut all: Vec<&str> = text
        .split_terminator('\0')
        .filter(|&one| one != root)
        .collect();
    if trusted {
        all.push(root);
    }
    let text: String = all.iter().map(|root| format!("{root}\0")).collect();
    keep_in(directory, TOOLS, &text)
}

/// The directory of the files that keep what features keep for projects.
const DATA: &str = "project-data";

/// The file that keeps one project's data. Named by a hash of the root, which the file
/// holds as well, so a project whose root hashes alike is read as having nothing.
///
/// shortcut: two roots of the same 64-bit hash would take turns overwriting, which is
/// not expected; make the name collision-proof if it is ever seen.
fn data_file(root: &str) -> String {
    let hash = root.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{DATA}/{hash:016x}")
}

/// What is kept for a project: names and their texts.
fn read_data(directory: &str, root: &str) -> Result<BTreeMap<String, String>, String> {
    let text = kept(directory, &data_file(root))?;
    let mut parts = text.split('\0');
    let mut found = BTreeMap::new();
    if parts.next() != Some(root) {
        return Ok(found);
    }
    while let (Some(key), Some(held)) = (parts.next(), parts.next()) {
        found.insert(key.to_owned(), held.to_owned());
    }
    Ok(found)
}

/// Keeps what `change` makes of a project's data, where it says it changed anything.
/// A project with nothing kept has no file.
fn change_data(
    directory: &str,
    root: &str,
    change: impl FnOnce(&mut BTreeMap<String, String>) -> bool,
) -> Result<(), String> {
    if root.is_empty() || root.contains('\0') {
        return Err("a project's root is a path with no NUL character".to_owned());
    }
    let mut all = read_data(directory, root)?;
    if !change(&mut all) {
        return Ok(());
    }
    let file = data_file(root);
    if all.is_empty() {
        let gone = fs::remove_file(Path::new(directory).join(&file));
        return match gone {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(format!("cannot remove {file}: {error}"))
            }
            _ => Ok(()),
        };
    }
    let rest: String = all
        .iter()
        .map(|(key, held)| format!("{key}\0{held}\0"))
        .collect();
    keep_in(directory, &file, &format!("{root}\0{rest}"))
}

fn string(text: String) -> SteelVal {
    SteelVal::StringV(text.into())
}

fn count(number: usize) -> SteelVal {
    SteelVal::IntV(isize::try_from(number).unwrap_or(isize::MAX))
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn(
        "%marked-root",
        |path: String, markers: Vec<String>, added: Vec<String>| {
            let found = project_root_among(Path::new(&path), &markers, &added);
            match found.and_then(|root| root.into_os_string().into_string().ok()) {
                Some(root) => string(root),
                None => SteelVal::BoolV(false),
            }
        },
    );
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
         limit: isize| {
            // The lock is not held while the project is listed.
            let cell = cell(number);
            let listing = cell.get_or_init(|| {
                let listed = walk(Path::new(&root), FILES);
                listed.map_err(|error| format!("cannot list {root}: {error}"))
            });
            let listing = listing.as_ref().map_err(String::clone)?;
            let limit = usize::try_from(limit).unwrap_or(0);
            let (found, all) = matches(listing, directories, &input, &style, limit);
            let found: Vec<SteelVal> = found.into_iter().map(string).collect();
            Ok::<_, String>(vec![
                SteelVal::ListV(found.into()),
                count(all),
                SteelVal::BoolV(listing.more),
            ])
        },
    );
    engine.register_fn(
        "%project-grep",
        |root: String, text: String, options: Vec<String>, limit: isize| {
            let query = crate::context::project_query(text, options)?;
            let limit = usize::try_from(limit).unwrap_or(0);
            let within = std::time::Duration::from_millis(400);
            let found = vyne_core::grep(Path::new(&root), query, limit, within)?;
            Ok::<_, String>(
                found
                    .into_iter()
                    .map(|hit| {
                        let place = [hit.columns.start, hit.columns.end];
                        let mut one = vec![hit.relative, (hit.line + 1).to_string()];
                        one.extend(place.map(|column| column.to_string()));
                        one.push(hit.text);
                        one
                    })
                    .collect::<Vec<_>>(),
            )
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
    engine.register_fn("%added-projects", |directory: String| {
        let text = kept(&directory, "added-projects")?;
        Ok::<_, String>(text.lines().map(str::to_owned).collect::<Vec<_>>())
    });
    engine.register_fn("%add-project!", |directory: String, path: String| {
        let root = added_root(&path)?;
        let text = kept(&directory, "added-projects")?;
        if !text.lines().any(|kept| kept == root) {
            keep_in(&directory, "added-projects", &format!("{text}{root}\n"))?;
        }
        Ok::<_, String>(root)
    });
    engine.register_fn("%drop-added-project!", |directory: String, root: String| {
        let text = kept(&directory, "added-projects")?;
        if text.lines().any(|kept| kept == root) {
            let rest = text.lines().filter(|kept| *kept != root);
            keep_in(
                &directory,
                "added-projects",
                &rest.map(|kept| format!("{kept}\n")).collect::<String>(),
            )?;
        }
        Ok::<_, String>(())
    });
    engine.register_fn("%kept-bookmarks", |directory: String, list: String| {
        let kept = read_bookmarks(&directory, &list)?;
        Ok::<_, String>(kept.into_iter().map(|one| one.to_vec()).collect::<Vec<_>>())
    });
    engine.register_fn(
        "%change-bookmarks!",
        |directory: String, list: String, gone: Vec<String>, new: Vec<Vec<String>>| {
            // A part with the byte that parts them would shift all after it.
            let new = new.into_iter().filter_map(|one| {
                let whole = !one.iter().any(|part| part.contains('\0'));
                Bookmark::try_from(one).ok().filter(|_| whole)
            });
            let new: Vec<Bookmark> = new.collect();
            change_bookmarks(&directory, &list, |kept| {
                let before = kept.len();
                kept.retain(|one| {
                    !gone.contains(&one[0]) && !new.iter().any(|new| new[0] == one[0])
                });
                let changed = before != kept.len() || !new.is_empty();
                kept.splice(0..0, new);
                changed
            })
        },
    );
    engine.register_fn(
        "%rename-bookmark!",
        |directory: String, list: String, old: String, new: String| {
            if new.is_empty() || new.contains('\0') {
                return Ok(false);
            }
            change_bookmarks(&directory, &list, |kept| {
                if kept.iter().any(|one| one[0] == new) {
                    return false;
                }
                let Some(found) = kept.iter_mut().find(|one| one[0] == old) else {
                    return false;
                };
                found[0] = new;
                true
            })
        },
    );
    engine.register_fn(
        "%follow-bookmarks!",
        |directory: String, changes: Vec<Vec<String>>| follow_bookmarks(&directory, &changes),
    );
    engine.register_fn(
        "%project-data",
        |directory: String, root: String, key: String| {
            let found = read_data(&directory, &root)?.remove(&key);
            Ok::<_, String>(found.map_or(SteelVal::BoolV(false), string))
        },
    );
    engine.register_fn("%project-data-keys", |directory: String, root: String| {
        let all = read_data(&directory, &root)?;
        Ok::<_, String>(all.into_keys().collect::<Vec<_>>())
    });
    engine.register_fn(
        "%project-data-set!",
        |directory: String, root: String, key: String, held: String| {
            if key.is_empty() || key.contains('\0') || held.contains('\0') {
                return Err("a name is not empty and neither it nor its text holds NUL".to_owned());
            }
            change_data(&directory, &root, |all| {
                all.insert(key, held.clone()).as_ref() != Some(&held)
            })
        },
    );
    engine.register_fn(
        "%project-data-remove!",
        |directory: String, root: String, key: String| {
            change_data(&directory, &root, |all| all.remove(&key).is_some())
        },
    );
    engine.register_fn("%project-data-drop!", |directory: String, root: String| {
        change_data(&directory, &root, |all| {
            let held = !all.is_empty();
            all.clear();
            held
        })
    });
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
    engine.register_fn("%tools-trusted?", |directory: String, root: String| {
        tools_trusted(&directory, &root)
    });
    engine.register_fn(
        "%trust-tools!",
        |directory: String, root: String, trusted: bool| trust_tools(&directory, &root, trusted),
    );
}

#[cfg(test)]
mod tests {
    use vyne_core::project::project_root;

    #[test]
    fn a_path_follows_the_longest_rename_that_holds_it() {
        let change = |was: &str, is: &str| vec![was.to_owned(), is.to_owned()];
        let changes = [
            change("/a", "/b"),
            change("/b", "/a"),
            change("/a/x", "/c"),
            change("/gone", ""),
        ];
        let now = |path| super::renamed(path, &changes);
        assert_eq!(now("/a/y").as_deref(), Some("/b/y"));
        assert_eq!(now("/a/x").as_deref(), Some("/c"));
        // All happen at once, so two that change places are not moved twice.
        assert_eq!(now("/b/").as_deref(), Some("/a/"));
        assert_eq!(now("/ab"), None);
        assert_eq!(now("/gone"), None);
    }

    use super::*;

    #[test]
    fn what_is_kept_for_a_project_is_its_own() {
        let t = Temporary::new("data", &[]);
        let directory = t.0.to_str().unwrap();
        let all = |root| read_data(directory, root).unwrap();
        let put = |root: &str, key: &str, held: &str| {
            change_data(directory, root, |all| {
                all.insert(key.to_owned(), held.to_owned());
                true
            })
            .unwrap()
        };
        put("/p", "debug", "a\nb");
        put("/p", "other", "");
        put("/q", "debug", "q");
        assert_eq!(all("/p").get("debug").map(String::as_str), Some("a\nb"));
        assert_eq!(all("/p").keys().collect::<Vec<_>>(), ["debug", "other"]);
        assert_eq!(all("/q").len(), 1);
        change_data(directory, "/p", |all| all.remove("debug").is_some()).unwrap();
        assert_eq!(all("/p").keys().collect::<Vec<_>>(), ["other"]);
        change_data(directory, "/p", |all| {
            all.clear();
            true
        })
        .unwrap();
        assert!(all("/p").is_empty() && !all("/q").is_empty());
        assert!(change_data(directory, "", |_| true).is_err());
        assert!(change_data("", "/p", |all| all.insert("a".into(), "b".into()).is_none()).is_err());
    }

    /// A directory of its own, removed when done with.
    struct Temporary(std::path::PathBuf);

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
            let found = project_root(&t.0.join(path), &markers)?;
            Some(found.strip_prefix(&t.0).ok()?.to_str()?.to_owned())
        };
        let some = |root: &str| Some(root.to_owned());
        assert_eq!(of("a/member/src/lib.rs"), some("a"));
        assert_eq!(of("a/nested/x"), some("a/nested"));
        assert_eq!(of("a/chosen/deep/x"), some("a/chosen"));
        assert_eq!(of("b/inner/x"), some("b/inner"));
        assert_eq!(of("b/x"), some("b"));
        assert_eq!(project_root(Path::new("relative"), &markers), None);
        let top = format!("{}/", t.0.join("b").display());
        let found = project_root(Path::new(&top), &markers).unwrap();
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
    fn tools_are_trusted_by_their_root_until_taken_back() {
        let t = Temporary::new("tools", &[]);
        let directory = t.0.to_str().unwrap();
        assert!(!tools_trusted(directory, "/p").unwrap());
        trust_tools(directory, "/p", true).unwrap();
        trust_tools(directory, "/p/q", true).unwrap();
        trust_tools(directory, "/p", true).unwrap();
        assert!(tools_trusted(directory, "/p").unwrap());
        trust_tools(directory, "/p", false).unwrap();
        assert!(!tools_trusted(directory, "/p").unwrap());
        assert!(tools_trusted(directory, "/p/q").unwrap());
        assert!(trust_tools(directory, "", true).is_err());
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
