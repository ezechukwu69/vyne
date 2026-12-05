//! The directory editor's work on another machine (M23): what `directories` does with the
//! local disk, done by shell scripts there.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::age_text;
use vyne_core::remote::{self, Name, PATIENCE};

use crate::directories::{Entry, Kind, Stamp};

/// What `lstat` says, as words: the mode in hexadecimal, size, time, inode and device, by
/// GNU `stat` or else BSD's. Only for what is there: GNU takes `-f` to mean another thing.
const STAT: &str = r#"st() { stat -c '%f %s %Y %i %d' "$1" 2>/dev/null || stat -f '%Xp %z %m %i %d' "$1"; }
there() { [ -e "$1" ] || [ -L "$1" ]; }
"#;

/// The longest the script thread waits for another machine, outside a task.
pub(crate) const SHORT: Duration = Duration::from_secs(2);

/// Runs a script there. On a task it may log in and take its time; the script thread,
/// which keys wait behind, only uses a connection there is and gives up soon.
pub(crate) fn reach(name: &Name, script: &str) -> Result<remote::Output, String> {
    let cancelled = || !crate::tasks::wanted();
    match crate::tasks::on_task() {
        true => remote::run(name, script, Vec::new(), &cancelled, PATIENCE),
        false => remote::run_connected(name, script, &cancelled, SHORT),
    }
}

fn run(name: &Name, script: &str) -> Result<Vec<u8>, String> {
    let out = reach(name, &format!("{STAT}{script}"))?;
    match out.code {
        0 => Ok(out.stdout),
        _ => Err(out.problem()),
    }
}

fn name(path: &Path) -> Result<Name, String> {
    Name::of(path).ok_or_else(|| "both names must be on the same machine".to_owned())
}

/// Two names on one machine.
fn pair(from: &Path, to: &Path) -> Result<(Name, Name), String> {
    let (from, to) = (name(from)?, name(to)?);
    match from.prefix() == to.prefix() {
        true => Ok((from, to)),
        false => Err("both names must be on the same machine".to_owned()),
    }
}

/// The mode and stamp in what `st` printed.
fn stamped(words: &str) -> Option<(u32, Stamp)> {
    let mut words = words.split_whitespace();
    let mode = u32::from_str_radix(words.next()?, 16).ok()?;
    let mut number = || words.next()?.parse::<i64>().ok();
    let size = number()? as u64;
    let modified = (number()?, 0);
    let inode = number()? as u64;
    let device = number()? as u64;
    let stamp = Stamp {
        device,
        inode,
        size,
        modified,
    };
    Some((mode, stamp))
}

fn kind(mode: u32) -> Kind {
    match mode & 0o170_000 {
        0o040_000 => Kind::Directory,
        0o100_000 => Kind::File,
        0o120_000 => Kind::Link,
        _ => Kind::Other,
    }
}

/// What is in a directory, by name, and how many names that are not text were left out.
pub(crate) fn read(directory: &Name) -> Result<(Vec<Entry>, usize), String> {
    if remote::is_forge(&directory.method) {
        return forge(directory);
    }
    // shortcut: `stat` is run once for each entry; ask for all at once if big directories
    // are slow.
    let script = format!(
        r#"cd {} || exit 1
for n in * .*; do
  case $n in .|..) continue ;; esac
  there "./$n" || continue
  s=$(st "./$n") || continue
  l=; if [ -L "./$n" ]; then l=$(readlink "./$n"); fi
  printf '%s\0%s\0%s\0' "$n" "$s" "$l"
done"#,
        directory.shell_path()
    );
    let said = run(directory, &script)?;
    let now = SystemTime::now();
    let mut entries = Vec::new();
    let mut skipped = 0;
    let fields: Vec<&[u8]> = said.split(|&byte| byte == 0).collect();
    for entry in fields.as_chunks::<3>().0 {
        let Ok(name) = std::str::from_utf8(entry[0]) else {
            skipped += 1;
            continue;
        };
        let Some((mode, stamp)) = std::str::from_utf8(entry[1]).ok().and_then(stamped) else {
            continue;
        };
        if name.is_empty() || name.contains('/') {
            continue;
        }
        let changed = UNIX_EPOCH + Duration::from_secs(stamp.modified.0.max(0) as u64);
        entries.push(Entry {
            name: name.to_owned(),
            kind: kind(mode),
            mode,
            age: age_text(now.duration_since(changed).unwrap_or_default()),
            link: String::from_utf8_lossy(entry[2]).into_owned(),
            stamp,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((entries, skipped))
}

/// A repository's directory as the directory editor takes it. A forge tells no times or
/// permissions, and nothing there can be changed.
fn forge(directory: &Name) -> Result<(Vec<Entry>, usize), String> {
    let mut entries: Vec<Entry> = crate::remote_forge::list(directory)?
        .into_iter()
        .map(|entry| {
            let (kind, mode) = match entry.directory {
                true => (Kind::Directory, 0o040_555),
                false => (Kind::File, 0o100_444),
            };
            Entry {
                name: entry.name,
                kind,
                mode,
                age: String::new(),
                link: String::new(),
                stamp: Stamp {
                    device: 0,
                    inode: 0,
                    size: entry.size,
                    modified: (0, 0),
                },
            }
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((entries, 0))
}

/// What is at a path now, or none if nothing is.
pub(crate) fn stamp(path: &Path) -> Result<Option<Stamp>, String> {
    let name = name(path)?;
    let script = format!(
        "p={}\nif there \"$p\"; then st \"$p\"; fi",
        name.shell_path()
    );
    let said = run(&name, &script)?;
    Ok(std::str::from_utf8(&said)
        .ok()
        .and_then(stamped)
        .map(|(_, stamp)| stamp))
}

/// A script about two paths, `$f` and `$t`, in which nothing may be at `$t` yet.
fn onto_nothing(from: &Path, to: &Path, then: &str) -> Result<(), String> {
    let (from, to) = pair(from, to)?;
    let script = format!(
        r#"f={}
t={}
if there "$t"; then echo 'something is in the way' >&2; exit 1; fi
{then}"#,
        from.shell_path(),
        to.shell_path()
    );
    run(&from, &script).map(drop)
}

pub(crate) fn rename_new(from: &Path, to: &Path) -> Result<(), String> {
    // shortcut: something made at the new name between the look and the move is
    // replaced; use `mv -n` once it is on every machine that matters.
    onto_nothing(from, to, r#"mv -- "$f" "$t""#)
}

pub(crate) fn copy_new(from: &Path, to: &Path) -> Result<(), String> {
    onto_nothing(
        from,
        to,
        r#"case $t/ in "$f"/*) echo 'cannot be put into itself' >&2; exit 1 ;; esac
cp -pR -- "$f" "$t""#,
    )
}

/// Makes an empty file, or a directory, where nothing is.
pub(crate) fn create_new(path: &Path, directory: bool) -> Result<(), String> {
    let name = name(path)?;
    let make = if directory {
        r#"mkdir -- "$p""#
    } else {
        r#"(set -C; : > "$p")"#
    };
    let script = format!(
        r#"p={}
if there "$p"; then echo 'something is in the way' >&2; exit 1; fi
{make}"#,
        name.shell_path()
    );
    run(&name, &script).map(drop)
}

pub(crate) fn remove(path: &Path, directory: bool) -> Result<(), String> {
    let name = name(path)?;
    let remove = if directory { "rm -rf" } else { "rm -f" };
    run(&name, &format!("{remove} -- {}", name.shell_path())).map(drop)
}

/// A file that something run in `directory` named: on another machine, a full path is
/// one there, whatever it looks like, so that what is printed there opens nothing else.
fn remote_join(directory: &str, file: &str) -> String {
    match Name::parse(directory) {
        Some(name) if file.starts_with('/') => name.at(file).display().to_string(),
        _ => file.to_owned(),
    }
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%remote-file", |directory: String, file: String| {
        remote_join(&directory, &file)
    });
    engine.register_fn("add-remote-method!", |name: String, argv: Vec<String>| {
        remote::add_method(&name, argv).map(|()| true)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_printed_on_another_machine_is_one_there() {
        let directory = "/ssh:h:/src";
        assert_eq!(remote_join(directory, "/etc/x"), "/ssh:h:/etc/x");
        assert_eq!(
            remote_join(directory, "/ssh:evil:/x"),
            "/ssh:h:/ssh:evil:/x"
        );
        assert_eq!(remote_join(directory, "a.rs"), "a.rs");
        assert_eq!(remote_join("/src", "/etc/x"), "/etc/x");
    }
}
