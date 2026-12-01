//! Which files a project holds: listing it, leaving out what its `.gitignore` files and
//! `.git/info/exclude` do, for the prompts that look in a project and for searching it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The directories of version control.
const CONTROL: [&str; 4] = [".git", ".hg", ".jj", ".svn"];

/// A line of a `.gitignore`.
pub struct Pattern {
    /// Whether what it matches is kept after all.
    pub keep: bool,
    directories: bool,
    /// What each part of a path must match, `**` being any number of parts.
    parts: Vec<String>,
}

impl Pattern {
    pub fn read(line: &str) -> Option<Self> {
        // A space at the end counts only after a backslash.
        let mut line = line.trim_end_matches('\r');
        while line.ends_with(' ') && !line.ends_with("\\ ") {
            line = &line[..line.len() - 1];
        }
        if line.starts_with('#') {
            return None;
        }
        let (keep, line) = match line.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let (directories, line) = match line.strip_suffix('/') {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        if line.is_empty() {
            return None;
        }
        // One with no / inside it matches a name at any depth.
        let mut parts = Vec::new();
        if !line.contains('/') {
            parts.push("**".to_owned());
        }
        let line = line.strip_prefix('/').unwrap_or(line);
        parts.extend(line.split('/').map(str::to_owned));
        // `a/**` is what is inside a, and not a.
        if parts.len() > 1 && parts.last().is_some_and(|part| part == "**") {
            parts.push("*".to_owned());
        }
        Some(Self {
            keep,
            directories,
            parts,
        })
    }

    pub fn matches(&self, path: &[&str], directory: bool) -> bool {
        (directory || !self.directories)
            && wild(
                &self.parts,
                path,
                |part| part == "**",
                |part, name| name_matches(part, name),
            )
    }
}

/// Whether a pattern matches all of a text, where some of its items stand for any
/// number of the text's. Goes back only to the last of those, so that no pattern
/// takes long.
fn wild<P, T>(
    pattern: &[P],
    text: &[T],
    any: impl Fn(&P) -> bool,
    one: impl Fn(&P, &T) -> bool,
) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut back = None;
    while t < text.len() {
        if p < pattern.len() && any(&pattern[p]) {
            p += 1;
            back = Some((p, t));
        } else if p < pattern.len() && one(&pattern[p], &text[t]) {
            p += 1;
            t += 1;
        } else if let Some((after, from)) = back {
            (p, t) = (after, from + 1);
            back = Some((after, t));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(any)
}

/// One character of a pattern, or what stands for one.
enum Glyph {
    Star,
    Any,
    Is(char),
    Of(bool, Vec<(char, char)>),
}

fn glyphs(pattern: &str) -> Vec<Glyph> {
    let mut rest = pattern.chars();
    let mut found = Vec::new();
    while let Some(next) = rest.next() {
        found.push(match next {
            '*' => Glyph::Star,
            '?' => Glyph::Any,
            '\\' => Glyph::Is(rest.next().unwrap_or('\\')),
            '[' => match class(rest.as_str()) {
                Some((glyph, after)) => {
                    rest = after.chars();
                    glyph
                }
                None => Glyph::Is('['),
            },
            other => Glyph::Is(other),
        });
    }
    found
}

/// The class that begins a text, its `[` taken off, and what follows it.
fn class(text: &str) -> Option<(Glyph, &str)> {
    let (not, text) = match text.strip_prefix(['!', '^']) {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    // A ] that comes first is one of the class.
    let end = text.char_indices().skip(1).find(|&(_, c)| c == ']')?.0;
    let inside: Vec<char> = text[..end].chars().collect();
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < inside.len() {
        if at + 2 < inside.len() && inside[at + 1] == '-' {
            ranges.push((inside[at], inside[at + 2]));
            at += 3;
        } else {
            ranges.push((inside[at], inside[at]));
            at += 1;
        }
    }
    Some((Glyph::Of(not, ranges), &text[end + 1..]))
}

fn name_matches(pattern: &str, name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    wild(
        &glyphs(pattern),
        &name,
        |glyph| matches!(glyph, Glyph::Star),
        |glyph, &c| match glyph {
            Glyph::Star | Glyph::Any => true,
            Glyph::Is(wanted) => *wanted == c,
            Glyph::Of(not, ranges) => {
                ranges.iter().any(|&(low, high)| (low..=high).contains(&c)) != *not
            }
        },
    )
}


/// What there is in a project: paths from its root, in order. A directory's ends in
/// `/`.
#[derive(Default)]
pub struct Listing {
    pub files: Vec<String>,
    pub directories: Vec<String>,
    /// Whether there were more files than are listed.
    pub more: bool,
}

/// The patterns of a file of them, none if it is not a small file of text.
pub fn patterns(file: &Path) -> Vec<Pattern> {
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
pub fn walk(top: &Path, most: usize, cancelled: impl Fn() -> bool) -> io::Result<Listing> {
    // Each directory with the patterns that hold in it, those that count most last,
    // each set with how many parts of a path come before what it is about.
    type Rules = Vec<(usize, Arc<Vec<Pattern>>)>;
    let mut listing = Listing::default();
    let excluded = Arc::new(patterns(&top.join(".git/info/exclude")));
    let mut waiting: Vec<(PathBuf, String, Rules)> =
        vec![(top.to_owned(), String::new(), vec![(0, excluded)])];
    'directories: while let Some((directory, below, mut rules)) = waiting.pop() {
        if cancelled() {
            break;
        }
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

