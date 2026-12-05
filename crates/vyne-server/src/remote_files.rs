//! Files on other machines (M23): the same [`FileStore`] as the local one, for the names
//! that `vyne_core::remote` parses. Everything is done by POSIX shell scripts there.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vyne_core::remote::{self, At, Name, PATIENCE, RESOLVE};
use vyne_core::{CANDIDATES, DirEntry, Expect, FileOperation, FileStamp, Operated, WriteError};
use vyne_script::remote_forge;

use crate::files::{Cancel, DirectoryStamp, FileStore};

/// Local names to the store given, remote ones to the other machine.
pub struct Routed(pub Arc<dyn FileStore>);

const SAVE: &str = r#"set -e
t=$(dirname "$p")/.vyne-$$.tmp
trap 'rm -f "$t"' EXIT
trap 'exit 1' HUP INT TERM
old=
if [ -e "$p" ]; then
  old=1
  [ -f "$p" ] || { echo 'it is not a regular file' >&2; exit 1; }
  [ -w "$p" ] || { echo 'it is read-only' >&2; exit 1; }
  rm -f "$t"
  cp -p "$p" "$t"
  [ -w "$t" ] || chmod u+w "$t"
fi
cat > "$t"
# A connection that dropped ends the input early: nothing is replaced by part of a file.
[ "$(($(wc -c < "$t")))" -eq "$size" ] || { echo 'not all of it arrived' >&2; exit 1; }
sync "$t" 2>/dev/null || :
owner() { ls -ldn "$1" | awk '{print $3 ":" $4}'; }
if [ -n "$old" ] && { [ -n "$(find "$p" -prune -links +1)" ] || [ "$(owner "$p")" != "$(owner "$t")" ]; }; then
  # Other names or another owner would be lost by renaming: written where it is.
  cat "$t" > "$p"
else
  mv -f "$t" "$p"
fi"#;

/// What is at a name: through a shell there, or a forge's API.
fn look(name: &Name, cancelled: &dyn Fn() -> bool) -> Result<(PathBuf, At), String> {
    match remote::is_forge(&name.method) {
        true => remote_forge::read(name),
        false => remote::read(name, cancelled),
    }
}

/// Writes `contents` at `name` through a file beside it. The input must be `size` bytes.
fn save(name: &Name, contents: Vec<u8>, size: usize) -> Result<(), String> {
    let script = format!("p={}\n{RESOLVE}size={size}\n{SAVE}", name.shell_path());
    let out = remote::run(name, &script, contents, &|| false, PATIENCE)?;
    match out.code {
        0 => Ok(()),
        _ => Err(out.problem()),
    }
}

/// Runs a script that only changes things, and says what stopped it.
fn change(name: &Name, script: &str) -> Result<i32, String> {
    let out = remote::run(name, script, Vec::new(), &|| false, PATIENCE)?;
    match out.code {
        // 10 is "nothing to do".
        0 | 10 => Ok(out.code),
        _ => Err(out.problem()),
    }
}

fn operate(operation: &FileOperation) -> Result<Operated, String> {
    let name = |path: &Path| {
        Name::of(path).ok_or_else(|| "both names must be on the same machine".to_owned())
    };
    match operation {
        FileOperation::Create {
            path,
            overwrite,
            ignore_if_exists,
        } => {
            let name = name(path)?;
            let there = match *overwrite || *ignore_if_exists {
                true => "exit 10",
                false => "echo 'it is already there' >&2; exit 1",
            };
            let script = format!(
                r#"p={}
if [ -e "$p" ] || [ -L "$p" ]; then {there}; fi
mkdir -p "$(dirname "$p")" && (set -C; : > "$p")"#,
                name.shell_path()
            );
            Ok(match change(&name, &script)? {
                10 => Operated::Skipped,
                _ => Operated::Made(Some(FileStamp::of(&[]))),
            })
        }
        FileOperation::Rename {
            from,
            to,
            overwrite,
            ignore_if_exists,
        } => {
            let (old, new) = (name(from)?, name(to)?);
            if old.prefix() != new.prefix() {
                return Err("both names must be on the same machine".to_owned());
            }
            let there = match (overwrite, ignore_if_exists) {
                (true, _) => ":",
                (false, true) => "exit 10",
                (false, false) => "echo 'something is already there' >&2; exit 1",
            };
            let script = format!(
                r#"p={}
t={}
if [ -e "$t" ] || [ -L "$t" ]; then {there}; fi
mkdir -p "$(dirname "$t")" && mv -f "$p" "$t""#,
                old.shell_path(),
                new.shell_path()
            );
            if change(&old, &script)? == 10 {
                return Ok(Operated::Skipped);
            }
            let moved = match remote::read(&new, &|| false) {
                Ok((_, At::File(bytes))) => Some(FileStamp::of(&bytes)),
                _ => None,
            };
            Ok(Operated::Made(moved))
        }
        FileOperation::Delete {
            path,
            recursive,
            ignore_if_not_exists,
        } => {
            let name = name(path)?;
            let missing = match ignore_if_not_exists {
                true => "exit 10",
                false => "echo 'there is no such file' >&2; exit 1",
            };
            let remove = match recursive {
                true => r#"rm -rf -- "$p""#,
                false => {
                    r#"if [ -d "$p" ] && [ ! -L "$p" ]; then rmdir -- "$p"; else rm -f -- "$p"; fi"#
                }
            };
            let script = format!(
                r#"p={}
if [ ! -e "$p" ] && [ ! -L "$p" ]; then {missing}; fi
{remove}"#,
                name.shell_path()
            );
            Ok(match change(&name, &script)? {
                10 => Operated::Skipped,
                _ => Operated::Made(None),
            })
        }
    }
}

impl FileStore for Routed {
    fn read(&self, path: &Path, cancel: &Cancel) -> Result<(PathBuf, Option<Vec<u8>>), String> {
        let Some(name) = Name::of(path) else {
            return self.0.read(path, cancel);
        };
        match look(&name, &|| cancel.is_cancelled())? {
            (path, At::File(bytes)) => Ok((path, Some(bytes))),
            (path, At::Nothing) => Ok((path, None)),
            (_, At::Directory) => Err("it is a directory".to_owned()),
        }
    }

    fn list(&self, path: &Path, cancel: &Cancel) -> Result<Vec<DirEntry>, String> {
        let Some(name) = Name::of(path) else {
            // Beginnings of names on other machines, for the file prompt to complete.
            let offer = |names: Vec<String>| {
                names.into_iter().map(|name| DirEntry {
                    name,
                    directory: true,
                    note: String::new(),
                })
            };
            if let Some(found) = path.to_str().and_then(remote_forge::repositories) {
                return Ok(offer(found?).take(CANDIDATES).collect());
            }
            let mut listed = self.0.list(path, cancel)?;
            if path == Path::new("/") {
                listed.extend(offer(remote_forge::machines()));
            }
            return Ok(listed);
        };
        if remote::is_forge(&name.method) {
            let listed = remote_forge::list(&name)?
                .into_iter()
                .map(|entry| DirEntry {
                    name: entry.name,
                    directory: entry.directory,
                    note: String::new(),
                });
            return Ok(listed.take(CANDIDATES).collect());
        }
        let script = format!(
            r#"p={}
[ -e "$p" ] || exit 0
cd "$p" || exit 1
for n in * .*; do
  case $n in .|..) continue ;; esac
  [ -e "$n" ] || [ -L "$n" ] || continue
  if [ -d "$n" ]; then printf 'd%s\0' "$n"; else printf 'f%s\0' "$n"; fi
done"#,
            name.shell_path()
        );
        let cancelled = || cancel.is_cancelled();
        let out = remote::run(&name, &script, Vec::new(), &cancelled, PATIENCE)?;
        if out.code != 0 {
            return Err(out.problem());
        }
        let entries = out.stdout.split(|&byte| byte == 0).filter_map(|entry| {
            let (&kind, entry) = entry.split_first()?;
            // A name that would break its line, or is not one, is left out.
            let entry = std::str::from_utf8(entry).ok()?;
            (!entry.is_empty() && !entry.chars().any(|c| c == '/' || c.is_control())).then(|| {
                DirEntry {
                    name: entry.to_owned(),
                    directory: kind == b'd',
                    note: String::new(),
                }
            })
        });
        Ok(entries.take(CANDIDATES).collect())
    }

    fn directory(&self, path: &Path) -> Option<PathBuf> {
        let Some(name) = Name::of(path) else {
            return self.0.directory(path);
        };
        // A failure is said by the read that comes next.
        if remote::is_forge(&name.method) {
            return match remote_forge::read(&name) {
                Ok((path, At::Directory)) => Some(path),
                _ => None,
            };
        }
        // Without what a file holds, which the read that follows fetches.
        let script = format!(
            "p={}\n{RESOLVE}[ -d \"$p\" ] && printf %s \"$p\"",
            name.shell_path()
        );
        let out = remote::run(&name, &script, Vec::new(), &|| false, PATIENCE).ok()?;
        let at = String::from_utf8(out.stdout).ok()?;
        let fine = out.code == 0 && at.starts_with('/') && !at.chars().any(char::is_control);
        fine.then(|| name.at(&at))
    }

    // Nothing is watched on another machine: it would be a connection every few moments.
    fn directory_stamp(&self, path: &Path) -> Option<DirectoryStamp> {
        match Name::of(path) {
            Some(_) => None,
            None => self.0.directory_stamp(path),
        }
    }

    fn write(&self, path: &Path, contents: &[u8], expect: Expect) -> Result<FileStamp, WriteError> {
        let Some(name) = Name::of(path) else {
            return self.0.write(path, contents, expect);
        };
        if remote::is_forge(&name.method) {
            let why = format!("a repository on {} can only be read", name.method);
            return Err(WriteError::Failed(why));
        }
        if expect != Expect::Anything {
            // shortcut: the file is read back whole to see that it has not changed, and a
            // change made between this and the rename is lost, as it is for local files.
            let found = match remote::read(&name, &|| false)
                .map_err(WriteError::Failed)?
                .1
            {
                At::File(found) => Some(FileStamp::of(&found)),
                At::Nothing => None,
                At::Directory => return Err(WriteError::Failed("it is a directory".to_owned())),
            };
            match (expect, found) {
                (_, None) => {}
                (Expect::Same(stamp), Some(found)) if stamp == found => {}
                _ => return Err(WriteError::Changed),
            }
        }
        save(&name, contents.to_vec(), contents.len()).map_err(WriteError::Failed)?;
        Ok(FileStamp::of(contents))
    }

    fn operate(&self, operation: &FileOperation) -> Result<Operated, String> {
        let remote = match operation {
            FileOperation::Create { path, .. } | FileOperation::Delete { path, .. } => {
                Name::of(path).is_some()
            }
            FileOperation::Rename { from, to, .. } => {
                Name::of(from).is_some() || Name::of(to).is_some()
            }
        };
        match remote {
            true => operate(operation),
            false => self.0.operate(operation),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    use super::*;
    use crate::files::LocalFiles;

    struct Directory(PathBuf);

    impl Directory {
        fn new(tag: &str) -> Self {
            remote::add_test_method();
            let path =
                std::env::temp_dir().join(format!("vyne-remote-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }

        fn name(&self, file: &str) -> PathBuf {
            PathBuf::from(format!("/fake:h:{}/{file}", self.0.display()))
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn files() -> Routed {
        Routed(Arc::new(LocalFiles))
    }

    #[test]
    fn a_file_there_is_read_and_replaced_keeping_its_permissions() {
        let d = Directory::new("save");
        let (files, cancel) = (files(), Cancel::default());
        let odd = "a b'$(touch pwned);.txt";
        fs::write(d.0.join(odd), "one\n").unwrap();
        fs::set_permissions(d.0.join(odd), fs::Permissions::from_mode(0o751)).unwrap();
        symlink(odd, d.0.join("link")).unwrap();

        let (path, contents) = files.read(&d.name("link"), &cancel).unwrap();
        assert_eq!(
            path,
            d.name(odd),
            "the one name is the file the link leads to"
        );
        assert_eq!(contents.as_deref(), Some(b"one\n".as_slice()));
        let stamp = FileStamp::of(b"one\n");
        files.write(&path, b"two\n", Expect::Same(stamp)).unwrap();
        assert_eq!(fs::read(d.0.join(odd)).unwrap(), b"two\n");
        assert_eq!(fs::metadata(d.0.join(odd)).unwrap().mode() & 0o777, 0o751);
        assert!(fs::symlink_metadata(d.0.join("link")).unwrap().is_symlink());

        // Changed over there since it was read.
        fs::write(d.0.join(odd), "theirs\n").unwrap();
        let refused = files.write(&path, b"mine\n", Expect::Same(stamp));
        assert_eq!(refused, Err(WriteError::Changed));
        assert_eq!(
            files.write(&path, b"x", Expect::Absent),
            Err(WriteError::Changed)
        );
        files.write(&path, b"mine\n", Expect::Anything).unwrap();
        files.write(&d.name("new"), b"", Expect::Absent).unwrap();
        assert_eq!(
            d.names(),
            [odd, "link", "new"],
            "nothing else, and nothing ran"
        );
    }

    #[test]
    fn a_save_that_is_cut_short_leaves_the_file_as_it_was() {
        let d = Directory::new("cut");
        fs::write(d.0.join("f"), "whole\n").unwrap();
        let name = Name::of(&d.name("f")).unwrap();
        let why = save(&name, b"hal".to_vec(), 6).unwrap_err();
        assert_eq!(why, "not all of it arrived");
        assert_eq!(fs::read(d.0.join("f")).unwrap(), b"whole\n");
        assert_eq!(d.names(), ["f"]);
    }

    #[test]
    fn other_names_of_a_file_keep_its_new_text() {
        let d = Directory::new("links");
        fs::write(d.0.join("f"), "one").unwrap();
        fs::hard_link(d.0.join("f"), d.0.join("g")).unwrap();
        files()
            .write(&d.name("f"), b"two", Expect::Anything)
            .unwrap();
        assert_eq!(fs::read(d.0.join("g")).unwrap(), b"two");
    }

    #[test]
    fn a_directory_is_listed_and_files_are_made_renamed_and_deleted() {
        let d = Directory::new("list");
        let (files, cancel) = (files(), Cancel::default());
        fs::create_dir(d.0.join("sub")).unwrap();
        fs::write(d.0.join(".hidden"), "").unwrap();
        fs::write(d.0.join("two\nlines"), "").unwrap();
        let mut listed = files.list(&d.name(""), &cancel).unwrap();
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        let listed: Vec<(&str, bool)> = listed.iter().map(|e| (&*e.name, e.directory)).collect();
        assert_eq!(listed, [(".hidden", false), ("sub", true)]);
        assert!(files.list(&d.name("none"), &cancel).unwrap().is_empty());
        assert!(files.directory(&d.name("sub")).is_some());

        let create = FileOperation::Create {
            path: d.name("deep/new"),
            overwrite: false,
            ignore_if_exists: false,
        };
        assert!(matches!(
            files.operate(&create),
            Ok(Operated::Made(Some(_)))
        ));
        assert!(files.operate(&create).is_err());
        let rename = FileOperation::Rename {
            from: d.name("deep/new"),
            to: d.name(".hidden"),
            overwrite: false,
            ignore_if_exists: false,
        };
        assert!(files.operate(&rename).is_err());
        let delete = FileOperation::Delete {
            path: d.name("deep"),
            recursive: true,
            ignore_if_not_exists: false,
        };
        assert_eq!(files.operate(&delete), Ok(Operated::Made(None)));
        assert!(!d.0.join("deep").exists());
    }

    #[test]
    #[ignore = "needs a real machine: VYNE_TEST_HOST=/ssh:root@vps: cargo test -- --ignored"]
    fn a_real_machine_is_read_written_and_listed() {
        let host = std::env::var("VYNE_TEST_HOST").unwrap_or_else(|_| "/ssh:root@vps:".to_owned());
        let (files, cancel) = (files(), Cancel::default());
        let directory = format!("{host}/tmp/vyne-m23-{}", std::process::id());
        let file = PathBuf::from(format!("{directory}/it's a file"));
        let create = FileOperation::Create {
            path: file.clone(),
            overwrite: false,
            ignore_if_exists: false,
        };
        files.operate(&create).unwrap();
        let empty = Expect::Same(FileStamp::of(b""));
        files.write(&file, b"over ssh\n", empty).unwrap();
        let (_, contents) = files.read(&file, &cancel).unwrap();
        let listed = files.list(Path::new(&directory), &cancel).unwrap();
        files
            .operate(&FileOperation::Delete {
                path: PathBuf::from(&directory),
                recursive: true,
                ignore_if_not_exists: false,
            })
            .unwrap();
        assert_eq!(contents.as_deref(), Some(b"over ssh\n".as_slice()));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "it's a file");
    }
}
