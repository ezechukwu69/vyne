//! Reading a ctags `tags` file, for Evil's `C-]` and `:tag` without a language server.
//!
//! The file is text from the project, so its search patterns are matched as plain text
//! and nothing in it is run.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

/// The most places one name is given, and the most of a file read to find a pattern.
const MOST: usize = 200;
const SOURCE: u64 = 8 * 1024 * 1024;
const TAGS: u64 = 64 * 1024 * 1024;

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%tags", |directory: String, name: String| {
        find(Path::new(&directory), &name)
    });
}

/// The places the nearest `tags` file at or above a directory gives a name: lists of
/// the file, its line counted from one and what the line reads.
fn find(directory: &Path, name: &str) -> Result<Vec<Vec<String>>, String> {
    let Some(tags) = directory
        .ancestors()
        .map(|at| at.join("tags"))
        .find(|at| at.is_file())
    else {
        return Ok(Vec::new());
    };
    let said = |error: std::io::Error| format!("cannot read {}: {error}", tags.display());
    let root = tags.parent().unwrap_or(directory);
    // shortcut: read from the start each time; use the sort order if large files are slow.
    let reader = BufReader::new(fs::File::open(&tags).map_err(said)?.take(TAGS));
    let mut found = Vec::new();
    let mut read: Option<(PathBuf, String)> = None;
    for line in reader.split(b'\n') {
        let line = line.map_err(said)?;
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches('\r');
        let Some((file, command)) = line
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('\t'))
            .and_then(|rest| rest.split_once('\t'))
        else {
            continue;
        };
        let file = root.join(file);
        if read.as_ref().is_none_or(|(open, _)| *open != file) {
            read = Some((file.clone(), source(&file)));
        }
        let text = read.as_ref().map_or("", |(_, text)| text.as_str());
        let (number, shown) = locate(text, command);
        found.push(vec![
            file.to_string_lossy().into_owned(),
            number.to_string(),
            shown,
        ]);
        if found.len() == MOST {
            break;
        }
    }
    Ok(found)
}

fn source(file: &Path) -> String {
    let mut text = String::new();
    // A pipe would never end; a file that cannot be read still has its first line.
    if file.is_file()
        && let Ok(opened) = fs::File::open(file)
    {
        let _ = opened.take(SOURCE).read_to_string(&mut text);
    }
    text
}

/// The line a tag's command names: a number, or `/pattern/` or `?pattern?`.
fn locate(text: &str, command: &str) -> (usize, String) {
    let command = command.split(";\"").next().unwrap_or(command);
    if let Ok(number) = command.parse::<usize>() {
        let shown = text.lines().nth(number.saturating_sub(1)).unwrap_or("");
        return (number.max(1), shown.trim().to_owned());
    }
    let inner = command
        .get(1..command.len().saturating_sub(1))
        .unwrap_or("");
    let (inner, from_start) = match inner.strip_prefix('^') {
        Some(rest) => (rest, true),
        None => (inner, false),
    };
    let (inner, to_end) = match inner.strip_suffix('$') {
        Some(rest) if !rest.ends_with('\\') => (rest, true),
        _ => (inner, false),
    };
    let mut wanted = String::new();
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => wanted.extend(characters.next()),
            other => wanted.push(other),
        }
    }
    text.lines()
        .enumerate()
        .find(|(_, line)| match (from_start, to_end) {
            (true, true) => *line == wanted,
            (true, false) => line.starts_with(&wanted),
            (false, true) => line.ends_with(&wanted),
            (false, false) => line.contains(&wanted),
        })
        .map_or_else(
            || (1, wanted.trim().to_owned()),
            |(at, line)| (at + 1, line.trim().to_owned()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tags_file_above_gives_the_places_of_a_name() {
        let root = std::env::temp_dir().join(format!("vyne-tags-{}", std::process::id()));
        let below = root.join("src");
        fs::create_dir_all(&below).unwrap();
        fs::write(below.join("a.c"), "int x;\nint go(int a) /* a/b */\n{}\n").unwrap();
        fs::write(
            root.join("tags"),
            "!_TAG_FILE_SORTED\t1\t//\ngo\tsrc/a.c\t/^int go(int a) \\/* a\\/b *\\/$/;\"\tf\n\
             go\tsrc/a.c\t3;\"\tf\ngoes\tsrc/a.c\t1\n",
        )
        .unwrap();
        let found = find(&below, "go").unwrap();
        let lines: Vec<&str> = found.iter().map(|one| one[1].as_str()).collect();
        assert_eq!(lines, ["2", "3"]);
        assert!(find(&below, "gone").unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
