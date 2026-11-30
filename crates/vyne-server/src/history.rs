//! The files that keep lists of text between runs: prompts' answers, for users who
//! ask for that, and the arguments saved as menus' defaults. They are in the state
//! directory, apart from the user's configuration, and the user's alone to read.
//!
//! One line per item, a list's in order: the list's name, a tab and the item, with
//! backslashes, tabs and line breaks written as `\\`, `\t`, `\n` and `\r`.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process;

use vyne_core::Answered;
use vyne_core::state_directory;

use crate::socket::private;

/// The most of the file that is read, in bytes.
const MOST: u64 = 16 * 1024 * 1024;

/// Where answers are kept when the user names no state directory.
pub fn default_history_file() -> Option<PathBuf> {
    // A directory of its own, which can be made the user's alone whatever the
    // state directory allows.
    Some(state_directory()?.join("history").join("answers"))
}

/// Where menus' defaults are kept when the user names no state directory.
pub fn default_defaults_file() -> Option<PathBuf> {
    Some(state_directory()?.join("menus").join("defaults"))
}

/// What the file holds. None kept is no error.
pub(crate) fn read(file: &Path) -> io::Result<Answered> {
    let mut answered = Answered::new();
    for line in held(file)?.unwrap_or_default().lines() {
        if let Some((command, answer)) = line.split_once('\t') {
            let answers = answered.entry(plain(command)).or_default();
            answers.push(plain(answer));
        }
    }
    Ok(answered)
}

/// The text of a file Vyne keeps, if there is one. It is believed only if nobody but
/// the user could have written it.
pub(crate) fn held(file: &Path) -> io::Result<Option<String>> {
    let found = match fs::symlink_metadata(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        found => found?,
    };
    // Whoever could write there could put commands in front of the user, or change
    // what a menu's actions are told.
    private(directory(file)?)?;
    if !found.is_file() || found.len() > MOST {
        return Err(io::Error::other(format!(
            "{} is not a file of a sensible size",
            file.display()
        )));
    }
    fs::read_to_string(file).map(Some)
}

/// Makes the file hold these answers, whole or not at all, or with none removes it.
pub(crate) fn write(file: &Path, answers: &Answered) -> io::Result<()> {
    if answers.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        };
    }
    let mut text = String::new();
    for (command, answers) in answers {
        for answer in answers {
            text += &format!("{}\t{}\n", escaped(command), escaped(answer));
        }
    }
    keep(file, &text)
}

/// Makes a file hold this text, whole or not at all, the user's alone to read.
pub(crate) fn keep(file: &Path, text: &str) -> io::Result<()> {
    let directory = directory(file)?;
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    private(directory)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let beside = directory.join(format!(".{name}.{}", process::id()));
    let _ = fs::remove_file(&beside);
    let mut made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&beside)?;
    let done = made
        .write_all(text.as_bytes())
        .and_then(|()| made.sync_all())
        .and_then(|()| fs::rename(&beside, file));
    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }
    done
}

fn directory(file: &Path) -> io::Result<&Path> {
    file.parent()
        .ok_or_else(|| io::Error::other("the history file is in no directory"))
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// What was [escaped].
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            Some('t') => plain.push('\t'),
            Some('n') => plain.push('\n'),
            Some('r') => plain.push('\r'),
            Some(other) => plain.push(other),
            None => plain.push('\\'),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn answers_come_back_as_they_were_in_a_file_that_is_the_users_alone() {
        let directory = env::temp_dir().join(format!("vyne-h-{}", process::id()));
        let _ = fs::remove_dir_all(&directory);
        let file = directory.join("history");
        assert!(read(&file).unwrap().is_empty());
        let mut answers = Answered::new();
        answers.insert(
            "find-file".to_owned(),
            vec!["/a\tb\\c\nd\r".to_owned(), "\\n".to_owned()],
        );
        write(&file, &answers).unwrap();
        assert_eq!(read(&file).unwrap(), answers);
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // One that others can reach is not believed.
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(read(&file).is_err());
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        write(&file, &Answered::new()).unwrap();
        assert!(!file.exists());
        fs::remove_dir_all(&directory).unwrap();
    }
}
