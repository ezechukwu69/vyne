//! What `.editorconfig` files say of how a file is indented:
//! <https://spec.editorconfig.org>.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::format::{FileFormat, LineEnding};
use crate::style::Setting;
use crate::wrap::TAB_WIDTH_SETTING;

/// The most columns a step of indentation or a tab may take.
const WIDEST: usize = 16;

/// The most numbers a `{1..9}` is spelled out as; a wider one takes any number.
const NUMBERS: i64 = 256;

/// Whether a file is the last to be looked at, going up from a file.
pub fn editorconfig_root(text: &str) -> bool {
    let mut preamble = text
        .lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['));
    preamble.any(|line| property(line) == Some(("root".to_owned(), "true".to_owned())))
}

/// The settings `.editorconfig` files give the file at `path`: `indent-unit`,
/// `tab-width`, `insert-final-newline`, `trim-trailing-whitespace`, `end-of-line` and
/// `byte-order-mark`. Each file comes with the directory it is in, the nearest first.
// shortcut: Vyne writes UTF-8 and LF or CRLF only, so `latin1`, `utf-16` and `cr` are
// not taken. Without
// `indent_style` the step is left as it is, so that a size for every file does not
// turn tabs into spaces.
pub fn editorconfig(files: &[(PathBuf, String)], path: &Path) -> Vec<(String, Setting)> {
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    // The nearest has the last word.
    for (directory, text) in files.iter().rev() {
        let Some(relative) = path.strip_prefix(directory).ok().and_then(Path::to_str) else {
            continue;
        };
        let mut applies = false;
        for line in text.lines().map(str::trim) {
            if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                applies = matches(section, relative);
            } else if let Some((name, value)) = property(line).filter(|_| applies) {
                found.insert(name, value);
            }
        }
    }
    let number = |name: &str| {
        let value: usize = found.get(name)?.parse().ok()?;
        (value > 0).then_some(value.min(WIDEST))
    };
    // A tab is as wide as a step unless it is given a width of its own.
    let tab = number("tab_width").or_else(|| number("indent_size"));
    let size = match found.get("indent_size").map(String::as_str) {
        Some("tab") => tab,
        _ => number("indent_size"),
    };
    let unit = match found.get("indent_style").map(String::as_str) {
        Some("tab") => Some("\t".to_owned()),
        Some("space") => Some(" ".repeat(size.or(tab).unwrap_or(4))),
        _ => None,
    };
    let unit = unit.map(|unit| ("indent-unit".to_owned(), Setting::Text(unit)));
    let tab = tab.and_then(|tab| i64::try_from(tab).ok());
    let tab = tab.map(|tab| (TAB_WIDTH_SETTING.to_owned(), Setting::Integer(tab)));
    // Saving reads these, through the hook in commands.scm.
    let switches = ["insert_final_newline", "trim_trailing_whitespace"]
        .into_iter()
        .filter_map(|name| {
            let on = match found.get(name).map(String::as_str) {
                Some("true") => true,
                Some("false") => false,
                _ => return None,
            };
            Some((name.replace('_', "-"), Setting::Bool(on)))
        });
    let ending = found.get("end_of_line");
    let ending = ending.filter(|ending| matches!(ending.as_str(), "lf" | "crlf"));
    let ending = ending.map(|e| ("end-of-line".to_owned(), Setting::Text(e.clone())));
    let mark = match found.get("charset").map(String::as_str) {
        Some("utf-8") => Some(false),
        Some("utf-8-bom") => Some(true),
        _ => None,
    };
    let mark = mark.map(|on| ("byte-order-mark".to_owned(), Setting::Bool(on)));
    let format = ending.into_iter().chain(mark);
    unit.into_iter()
        .chain(tab)
        .chain(switches)
        .chain(format)
        .collect()
}

/// A file's own format as `.editorconfig` would have it written. A file with both kinds
/// of line break keeps its bytes.
pub(crate) fn formatted(mut format: FileFormat, settings: &[(String, Setting)]) -> FileFormat {
    for (name, value) in settings {
        match (name.as_str(), value) {
            ("byte-order-mark", Setting::Bool(on)) => format.byte_order_mark = *on,
            ("end-of-line", Setting::Text(ending)) if format.line_ending != LineEnding::Mixed => {
                format.line_ending = match ending.as_str() {
                    "crlf" => LineEnding::CrLf,
                    _ => LineEnding::Lf,
                };
            }
            _ => {}
        }
    }
    format
}

/// A line's name and value, both in small letters.
fn property(line: &str) -> Option<(String, String)> {
    if line.starts_with(['#', ';']) {
        return None;
    }
    let (name, value) = line.split_once('=')?;
    Some((name.trim().to_lowercase(), value.trim().to_lowercase()))
}

/// Whether a section's pattern takes a path from the directory of its file.
fn matches(pattern: &str, relative: &str) -> bool {
    // Without a `/` it is about names, wherever below they are.
    let (anywhere, pattern) = match pattern.contains('/') {
        true => (false, pattern.strip_prefix('/').unwrap_or(pattern)),
        false => (true, pattern),
    };
    let before = if anywhere { "(?:.*/)?" } else { "" };
    let characters: Vec<char> = pattern.chars().collect();
    let whole = format!("^{before}{}$", translated(&characters, 0));
    Regex::new(&whole).is_ok_and(|regex| regex.is_match(relative))
}

/// A pattern as a regular expression. `depth` counts the braces it is within.
fn translated(pattern: &[char], depth: usize) -> String {
    let literal = |c: char| regex::escape(&c.to_string());
    let mut found = String::new();
    let mut at = 0;
    while at < pattern.len() {
        let next = pattern[at];
        at += 1;
        match next {
            '*' if pattern.get(at) == Some(&'*') => {
                at += 1;
                // `**/` takes no directory too.
                if pattern.get(at) == Some(&'/') {
                    at += 1;
                    found.push_str("(?:.*/)?");
                } else {
                    found.push_str(".*");
                }
            }
            '*' => found.push_str("[^/]*"),
            '?' => found.push_str("[^/]"),
            '[' => match pattern[at..].iter().position(|&c| c == ']') {
                Some(length) if length > 0 => {
                    let mut within = &pattern[at..at + length];
                    found.push('[');
                    if within.len() > 1 && within[0] == '!' {
                        found.push('^');
                        within = &within[1..];
                    }
                    for &c in within {
                        match c {
                            '-' => found.push('-'),
                            c => found.push_str(&literal(c)),
                        }
                    }
                    found.push(']');
                    at += length + 1;
                }
                _ => found.push_str("\\["),
            },
            '{' => match braced(&pattern[at..]).filter(|_| depth < 8) {
                Some((length, parts)) => {
                    found.push_str(&alternatives(&parts, depth + 1));
                    at += length + 1;
                }
                None => found.push_str("\\{"),
            },
            '\\' if at < pattern.len() => {
                found.push_str(&literal(pattern[at]));
                at += 1;
            }
            c => found.push_str(&literal(c)),
        }
    }
    found
}

/// What follows a `{`: the characters before its `}`, and the parts that commas
/// part them into.
fn braced(rest: &[char]) -> Option<(usize, Vec<&[char]>)> {
    let (mut inner, mut from) = (0, 0);
    let mut parts = Vec::new();
    for (at, &c) in rest.iter().enumerate() {
        match c {
            '{' => inner += 1,
            '}' if inner > 0 => inner -= 1,
            '}' => {
                parts.push(&rest[from..at]);
                return Some((at, parts));
            }
            ',' if inner == 0 => {
                parts.push(&rest[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    None
}

/// `{a,b}` and `{1..3}`; braces around anything else stand for themselves.
fn alternatives(parts: &[&[char]], depth: usize) -> String {
    if let [one] = parts {
        let written: String = one.iter().collect();
        let range = written
            .split_once("..")
            .and_then(|(from, to)| Some((from.parse::<i64>().ok()?, to.parse::<i64>().ok()?)));
        return match range {
            Some((from, to)) if from <= to && to.saturating_sub(from) < NUMBERS => {
                let all: Vec<String> = (from..=to).map(|n| n.to_string()).collect();
                format!("(?:{})", all.join("|"))
            }
            Some(_) => "[+-]?[0-9]+".to_owned(),
            None => format!("\\{{{}\\}}", translated(one, depth)),
        };
    }
    let all: Vec<String> = parts.iter().map(|part| translated(part, depth)).collect();
    format!("(?:{})", all.join("|"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_take_the_files_their_patterns_name() {
        for (pattern, path, taken) in [
            ("*", "src/a.rs", true),
            ("*.rs", "src/a.rs", true),
            ("*.rs", "a.rsx", false),
            ("src/*.rs", "src/a.rs", true),
            ("src/*.rs", "src/deep/a.rs", false),
            ("/src/**/a.rs", "src/a.rs", true),
            ("src/**", "src/deep/a.rs", true),
            ("*.{js,ts}", "x/b.ts", true),
            ("*.{js,ts}", "b.tsx", false),
            ("{Makefile,*.mk}", "Makefile", true),
            ("v{1..3}.txt", "v2.txt", true),
            ("v{1..3}.txt", "v4.txt", false),
            ("[!a]?.c", "bc.c", true),
            ("[!a]?.c", "ac.c", false),
            ("{one}", "{one}", true),
        ] {
            assert_eq!(matches(pattern, path), taken, "{pattern} {path}");
        }
    }

    #[test]
    fn the_nearest_file_has_the_last_word() {
        let far = "root = true\n[*]\nindent_style = tab\nindent_size = 8\n";
        let near = "# ours\n[*.js]\nIndent_Style = Space\nindent_size=2\n";
        let files = [
            (PathBuf::from("/p/web"), near.to_owned()),
            (PathBuf::from("/p"), far.to_owned()),
        ];
        let given = |path: &str| editorconfig(&files, Path::new(path));
        let text = |unit: &str| ("indent-unit".to_owned(), Setting::Text(unit.to_owned()));
        let wide = |tab| ("tab-width".to_owned(), Setting::Integer(tab));
        assert_eq!(given("/p/web/a.js"), [text("  "), wide(2)]);
        assert_eq!(given("/p/web/a.c"), [text("\t"), wide(8)]);
        assert!(editorconfig_root(far) && !editorconfig_root(near));
        let on = [(
            PathBuf::from("/p"),
            "[*]\ninsert_final_newline = true\ntrim_trailing_whitespace = FALSE\n".to_owned(),
        )];
        assert_eq!(
            editorconfig(&on, Path::new("/p/a.txt")),
            [
                ("insert-final-newline".to_owned(), Setting::Bool(true)),
                ("trim-trailing-whitespace".to_owned(), Setting::Bool(false)),
            ]
        );
        let sized = [(PathBuf::from("/p"), "[*]\nindent_size = 4\n".to_owned())];
        assert_eq!(editorconfig(&sized, Path::new("/p/a.go")), [wide(4)]);
    }

    #[test]
    fn line_endings_and_the_mark_are_taken_but_mixed_files_are_left() {
        let files = "[*]\nend_of_line = crlf\ncharset = utf-8-bom\n".to_owned();
        let settings = editorconfig(&[(PathBuf::from("/p"), files)], Path::new("/p/a"));
        let wanted = formatted(FileFormat::default(), &settings);
        assert_eq!(wanted.line_ending, LineEnding::CrLf);
        assert!(wanted.byte_order_mark);
        let mixed = FileFormat {
            line_ending: LineEnding::Mixed,
            byte_order_mark: false,
        };
        assert_eq!(formatted(mixed, &settings).line_ending, LineEnding::Mixed);
    }
}
