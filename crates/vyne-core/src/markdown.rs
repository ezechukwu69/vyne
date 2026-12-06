//! Markdown as language servers write it, made into text without its marks and the
//! faces to draw it with, so that it is read at a glance. See
//! `docs/decisions/0024-markdown.md`.
//!
//! shortcut: only what servers write is understood. Emphasis and code within a line
//! end on it; tables, quotes and HTML are shown as written.

use std::ops::Range;

use vyne_syntax::{Tree, language};

use crate::wrap::{TAB_WIDTH, breaks};

/// Longer text is cut off.
const BYTES: usize = 128 * 1024;
/// A longer line keeps its marks, as looking for their ends in it would be felt.
const LINE: usize = 4_000;
/// A longer block of code is not coloured.
const CODE: usize = 16 * 1024;
/// How far marks within marks are followed.
const NESTED: usize = 8;

/// Stretches of a text, in bytes, and the face of each, a later one over an earlier.
pub type Faces = Vec<(Range<usize>, &'static str)>;

/// Text to be shown, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub faces: Faces,
}

/// A line of it, or a row of a line, with the faces counted from its start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyledLine {
    pub text: String,
    pub faces: Faces,
}

/// A block of code being read: the mark that opened it, how far in, its language and
/// its lines.
struct Fence<'a> {
    mark: char,
    length: usize,
    indent: usize,
    language: &'a str,
    lines: Vec<&'a str>,
}

/// What the Markdown of `source` says.
pub fn render(source: &str) -> Rendered {
    let source = &source[..source.floor_char_boundary(BYTES)];
    let mut out = Writer::default();
    let mut fence: Option<Fence<'_>> = None;
    for line in source.lines() {
        let said = line.trim_start();
        let indent = line.len() - said.len();
        if let Some(open) = &mut fence {
            let closing = said.trim_end();
            if closing.len() >= open.length && closing.chars().all(|c| c == open.mark) {
                if let Some(whole) = fence.take() {
                    out.code(whole);
                }
            } else {
                let cut = indent.min(open.indent);
                open.lines.push(&line[cut..]);
            }
            continue;
        }
        if said.is_empty() {
            out.gap = true;
        } else if let Some(mut opened) = opened(said).filter(|_| indent < 4) {
            opened.indent = indent;
            fence = Some(opened);
        } else if indent >= 4 && (out.gap || out.verbatim) && item(said).is_none() {
            out.line();
            out.rendered.text.push_str("  ");
            out.rendered.text.push_str(&line[4..]);
            out.verbatim = true;
        } else if rule(said) {
            out.line();
            let from = out.rendered.text.len();
            out.rendered.text.push_str(&"─".repeat(24));
            let rule = from..out.rendered.text.len();
            out.rendered.faces.push((rule, "comment"));
        } else if let Some(quoted) = said.strip_prefix('>') {
            out.line();
            let from = out.rendered.text.len();
            out.rendered.text.push_str("│ ");
            inline(quoted.trim_start(), &mut out.rendered, 0);
            let quoted = from..out.rendered.text.len();
            out.rendered.faces.push((quoted, "comment"));
        } else if let Some(heading) = heading(said) {
            out.line();
            // The first two levels have faces of their own, which are larger.
            let faces: &[&str] = match said.len() - said.trim_start_matches('#').len() {
                1 => &["keyword", "markdown-heading", "markdown-h1"],
                2 => &["keyword", "markdown-heading", "markdown-h2"],
                _ => &["keyword", "markdown-heading"],
            };
            faced(faces, heading, &mut out.rendered, 0);
        } else {
            out.line();
            // Two spaces or a backslash at the end only part one line from the next.
            let said = said.trim_end();
            let said = said.strip_suffix('\\').unwrap_or(said);
            out.rendered.text.push_str(&line[..indent]);
            match item(said) {
                Some(rest) => {
                    out.rendered.text.push_str("• ");
                    inline(rest, &mut out.rendered, 0);
                }
                None => inline(said, &mut out.rendered, 0),
            }
        }
    }
    // One left open holds the rest.
    if let Some(open) = fence {
        out.code(open);
    }
    out.rendered
}

#[derive(Default)]
struct Writer {
    rendered: Rendered,
    /// Whether a blank line is to part what comes next from what there is.
    gap: bool,
    /// Whether the last line was code set in by spaces.
    verbatim: bool,
}

impl Writer {
    /// Begins a line.
    fn line(&mut self) {
        let text = &mut self.rendered.text;
        if !text.is_empty() {
            text.push_str(if self.gap { "\n\n" } else { "\n" });
        }
        self.gap = false;
        self.verbatim = false;
    }

    /// Writes a block of code, set in and coloured by its grammar. Plain text is
    /// written as it is.
    fn code(&mut self, fence: Fence<'_>) {
        let named = fence.language.to_ascii_lowercase();
        let plain = matches!(named.as_str(), "text" | "plaintext");
        let inset = if plain { "" } else { "  " };
        // Where each line begins in the code, and where it is written.
        let mut starts = Vec::new();
        let mut code = String::new();
        for line in &fence.lines {
            self.line();
            self.rendered.text.push_str(inset);
            starts.push((code.len(), self.rendered.text.len()));
            self.rendered.text.push_str(line);
            code.push_str(line);
            code.push('\n');
        }
        let grammar = language(grammar_of(&named)).filter(|_| !plain && code.len() <= CODE);
        let Some(grammar) = grammar else {
            return;
        };
        let bytes = code.as_bytes();
        let read = |at: usize| bytes.get(at..).unwrap_or_default();
        let Some(tree) = Tree::parse(grammar, read, None, || false) else {
            return;
        };
        let part = |range: Range<usize>| code.get(range).unwrap_or_default().to_owned();
        for found in tree.highlights(0..code.len(), part) {
            let Some(face) = found.face else {
                continue;
            };
            let first = starts.partition_point(|&(from, _)| from <= found.range.start);
            for number in first.saturating_sub(1)..starts.len() {
                let (from, written) = starts[number];
                if from >= found.range.end {
                    break;
                }
                let to = from + fence.lines[number].len();
                let start = found.range.start.max(from);
                let end = found.range.end.min(to);
                if start < end {
                    let stretch = written + start - from..written + end - from;
                    self.rendered.faces.push((stretch, face));
                }
            }
        }
    }
}

/// The name of the grammar for the language a block of code names.
fn grammar_of(named: &str) -> &str {
    match named {
        "rs" => "rust",
        "sh" | "shell" | "zsh" => "bash",
        "js" => "javascript",
        "ts" => "typescript",
        "py" => "python",
        "c++" => "cpp",
        "golang" => "go",
        "yml" => "yaml",
        "jsonc" => "json",
        "scm" => "scheme",
        other => other,
    }
}

fn opened(said: &str) -> Option<Fence<'_>> {
    let mark = said.chars().next().filter(|&c| c == '`' || c == '~')?;
    let after = said.trim_start_matches(mark);
    let length = said.len() - after.len();
    // Backticks later in the line make it code within a line.
    if length < 3 || (mark == '`' && after.contains('`')) {
        return None;
    }
    let language = after.split([' ', ',', '{']).find(|word| !word.is_empty());
    Some(Fence {
        mark,
        length,
        indent: 0,
        language: language.unwrap_or_default(),
        lines: Vec::new(),
    })
}

/// Whether a line only parts what is above from what is below.
fn rule(said: &str) -> bool {
    let marks: Vec<char> = said.chars().filter(|c| !c.is_whitespace()).collect();
    let first = marks.first().copied();
    let first = first.filter(|c| matches!(c, '-' | '*' | '_'));
    marks.len() >= 3 && marks.iter().all(|&c| Some(c) == first)
}

fn heading(said: &str) -> Option<&str> {
    let after = said.trim_start_matches('#');
    let marks = said.len() - after.len();
    let parted = after.is_empty() || after.starts_with([' ', '\t']);
    ((1..=6).contains(&marks) && parted).then(|| after.trim().trim_end_matches('#').trim_end())
}

/// What follows the mark of an item of a list.
fn item(said: &str) -> Option<&str> {
    let after = said.strip_prefix(['-', '*', '+'])?;
    after.starts_with([' ', '\t']).then(|| after.trim_start())
}

/// Writes what a line, or a part of one, says.
fn inline(line: &str, out: &mut Rendered, depth: usize) {
    if line.len() > LINE || depth >= NESTED {
        out.text.push_str(line);
        return;
    }
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        // How many bytes were dealt with as a mark, if they were one.
        let marked = match c {
            '\\' if rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) => {
                out.text.push_str(&rest[1..2]);
                Some(2)
            }
            '`' => {
                let length = run(rest, '`');
                match code_end(&rest[length..], length) {
                    Some(end) => {
                        let mut code = &rest[length..length + end];
                        let padded = code.starts_with(' ') && code.ends_with(' ');
                        if padded && !code.trim().is_empty() {
                            code = &code[1..code.len() - 1];
                        }
                        let from = out.text.len();
                        out.text.push_str(code);
                        out.faces.push((from..out.text.len(), "string"));
                        Some(length * 2 + end)
                    }
                    None => {
                        out.text.push_str(&rest[..length]);
                        Some(length)
                    }
                }
            }
            '*' | '_' => {
                let length = run(rest, c);
                let before = line[..at].chars().next_back();
                match emphasis_end(rest, c, length, before) {
                    Some(end) => {
                        let faces: &[&str] = match length {
                            1 => &["markdown-emphasis"],
                            2 => &["markdown-strong"],
                            _ => &["markdown-strong", "markdown-emphasis"],
                        };
                        faced(faces, &rest[length..end], out, depth + 1);
                        Some(end + length)
                    }
                    None => {
                        out.text.push_str(&rest[..length]);
                        Some(length)
                    }
                }
            }
            '[' | '!' => {
                let image = usize::from(c == '!');
                link(&rest[image..]).map(|(text, length)| {
                    faced(&["link"], text, out, depth + 1);
                    length + image
                })
            }
            '<' => {
                let address = rest[1..].split_once('>').map(|(address, _)| address);
                let address = address.filter(|address| {
                    address.contains("://") && !address.contains(char::is_whitespace)
                });
                address.map(|address| {
                    let from = out.text.len();
                    out.text.push_str(address);
                    out.faces.push((from..out.text.len(), "link"));
                    address.len() + 2
                })
            }
            '&' => {
                let entities = [
                    ("&lt;", '<'),
                    ("&gt;", '>'),
                    ("&amp;", '&'),
                    ("&quot;", '"'),
                    ("&nbsp;", ' '),
                ];
                let found = entities.iter().find(|(name, _)| rest.starts_with(name));
                found.map(|&(name, c)| {
                    out.text.push(c);
                    name.len()
                })
            }
            _ => None,
        };
        at += marked.unwrap_or_else(|| {
            out.text.push(c);
            c.len_utf8()
        });
    }
}

/// Writes what is within a pair of marks, in the faces they give it.
fn faced(faces: &[&'static str], within: &str, out: &mut Rendered, depth: usize) {
    let from = out.text.len();
    let first = out.faces.len();
    let opened = faces.iter().map(|&face| (from..from, face));
    out.faces.extend(opened);
    inline(within, out, depth);
    let to = out.text.len();
    for one in &mut out.faces[first..first + faces.len()] {
        one.0.end = to;
    }
}

/// How many times a mark is repeated at the start of a text.
fn run(text: &str, mark: char) -> usize {
    text.len() - text.trim_start_matches(mark).len()
}

/// Where the code opened by so many backticks ends, in what follows them.
fn code_end(after: &str, length: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = after[at..].find('`') {
        let start = at + found;
        let closing = run(&after[start..], '`');
        if closing == length {
            return Some(start);
        }
        at = start + closing;
    }
    None
}

/// Where in a text that begins with so many of a mark of emphasis the matching ones
/// are, if what they hold begins and ends as emphasis does.
fn emphasis_end(rest: &str, mark: char, length: usize, before: Option<char>) -> Option<usize> {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    // An underscore within a word is part of it.
    let inside = mark == '_' && word(before);
    let opens = rest[length..].starts_with(|c: char| !c.is_whitespace());
    if length > 3 || inside || !opens {
        return None;
    }
    let mut at = length;
    while let Some(c) = rest[at..].chars().next() {
        match c {
            '\\' => at += 1 + rest[at + 1..].chars().next().map_or(0, char::len_utf8),
            '`' => {
                let ticks = run(&rest[at..], '`');
                let end = code_end(&rest[at + ticks..], ticks);
                at += ticks + end.map_or(0, |end| end + ticks);
            }
            c if c == mark => {
                let closing = run(&rest[at..], mark);
                let held = rest[..at].ends_with(|c: char| !c.is_whitespace());
                let after = rest[at + closing..].chars().next();
                if closing == length && held && !(mark == '_' && word(after)) {
                    return Some(at);
                }
                at += closing;
            }
            c => at += c.len_utf8(),
        }
    }
    None
}

/// The text of a link a text begins with, and how long the whole of it is.
fn link(rest: &str) -> Option<(&str, usize)> {
    // Where the bracket that closes the one a text begins with is.
    let closing = |text: &str, open: char, close: char| {
        let mut depth = 0_usize;
        let mut escaped = false;
        text.char_indices().find_map(|(at, c)| {
            if std::mem::take(&mut escaped) {
                return None;
            }
            escaped = c == '\\';
            if c == open {
                depth += 1;
            } else if c == close {
                depth = depth.saturating_sub(1);
                return (depth == 0).then_some(at);
            }
            None
        })
    };
    if !rest.starts_with('[') {
        return None;
    }
    let text = closing(rest, '[', ']')?;
    let address = &rest[text + 1..];
    if !address.starts_with('(') {
        return None;
    }
    let end = closing(address, '(', ')')?;
    Some((&rest[1..text], text + 1 + end + 1))
}

/// The one line of Markdown that says what it is about: the first declaration it
/// quotes as code, or else the first line that says something.
pub fn summary(source: &str) -> Option<String> {
    let fence = |line: &str| line.starts_with("```") || line.starts_with("~~~");
    let mut code = false;
    let mut quoted = source.lines().map(str::trim).filter(|line| {
        let fence = fence(line);
        code ^= fence;
        code && !fence
    });
    // A single word is a path or the like, and a comment is about what follows it.
    let declared = quoted.find(|line| line.contains(' ') && !line.starts_with("//"));
    declared.map(str::to_owned).or_else(|| {
        let mut lines = source.lines().filter(|line| !fence(line));
        // A line of dashes only parts what is above from what is below.
        lines.find_map(|line| {
            let said = line
                .trim()
                .chars()
                .any(|c| !matches!(c, '-' | '_' | '*' | '`' | '#'));
            let line = said.then(|| render(line.trim()).text)?;
            (!line.is_empty()).then_some(line)
        })
    })
}

impl Rendered {
    /// What its first paragraph says, in rows of so many columns, at most `most` of
    /// them, the last ending in `…` where there is more of the paragraph.
    pub fn opening(&self, columns: usize, most: usize) -> Vec<StyledLine> {
        let parting = |line: &str| line.is_empty() || line.starts_with('─');
        let mut rows = Vec::new();
        for (from, line) in self.lines() {
            if parting(line) {
                match rows.is_empty() {
                    true => continue,
                    false => break,
                }
            }
            if !self.wrap(from, line, (columns, most), &mut rows) {
                break;
            }
        }
        rows
    }

    /// All it says, in rows of so many columns, at most `most` of them, the last
    /// ending in `…` where there is more.
    pub fn rows(&self, columns: usize, most: usize) -> Vec<StyledLine> {
        let mut rows = Vec::new();
        for (from, line) in self.lines() {
            if !self.wrap(from, line, (columns, most), &mut rows) {
                break;
            }
        }
        rows
    }

    /// Its lines, each with where it begins.
    fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
        self.text.split('\n').scan(0, |next, line| {
            let from = *next;
            *next += line.len() + 1;
            Some((from, line))
        })
    }

    /// Adds the rows of a line that begins at `from`, and says whether there was
    /// room for all of them.
    fn wrap(
        &self,
        from: usize,
        line: &str,
        (columns, most): (usize, usize),
        rows: &mut Vec<StyledLine>,
    ) -> bool {
        let starts = [0].into_iter().chain(breaks(line, columns, TAB_WIDTH));
        let starts: Vec<usize> = starts.collect();
        let ends = starts.iter().skip(1).copied().chain([line.len()]);
        for (&start, end) in starts.iter().zip(ends) {
            if rows.len() == most {
                if let Some(StyledLine { text, .. }) = rows.last_mut() {
                    text.push('…');
                }
                return false;
            }
            let part = from + start..from + start + line[start..end].trim_end().len();
            rows.push(self.part(part));
        }
        true
    }

    fn part(&self, part: Range<usize>) -> StyledLine {
        let faces = self.faces.iter().filter_map(|(range, face)| {
            let start = range.start.max(part.start);
            let end = range.end.min(part.end);
            (start < end).then(|| (start - part.start..end - part.start, *face))
        });
        StyledLine {
            faces: faces.collect(),
            text: self.text[part].to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text, and each stretch in a face as `face:text`.
    fn shown(source: &str) -> (String, Vec<String>) {
        let rendered = render(source);
        let faces = rendered.faces.iter();
        let faces = faces.map(|(at, face)| format!("{face}:{}", &rendered.text[at.clone()]));
        let faces = faces.collect();
        (rendered.text, faces)
    }

    #[test]
    fn what_servers_say_is_shown_without_its_marks() {
        // As rust-analyzer says it.
        let (text, faces) = shown(
            "Adds, **wrapping**.\n\n# Arguments\n\n* `left` - the _first_ one, see \
             [`i32`](https://doc.rust-lang.org/std/primitive.i32.html)\n* `right_side`",
        );
        assert_eq!(
            text,
            "Adds, wrapping.\n\nArguments\n\n• left - the first one, see i32\n• right_side"
        );
        assert_eq!(
            faces,
            [
                "markdown-strong:wrapping",
                "keyword:Arguments",
                "markdown-heading:Arguments",
                "markdown-h1:Arguments",
                "string:left",
                "markdown-emphasis:first",
                "link:i32",
                "string:i32",
                "string:right_side",
            ]
        );
        // As gopls and clangd say it: marks that are meant, and code set in.
        let (text, faces) = shown(
            "are \\*not\\* checked:  \n\n  - right\\_side is `a*b`\n\n    Add(1, 2) == *p*\n\n---\n→",
        );
        let rule = "─".repeat(24);
        assert_eq!(
            text,
            format!(
                "are *not* checked:\n\n  • right_side is a*b\n\n  Add(1, 2) == *p*\n\n{rule}\n→"
            )
        );
        assert_eq!(faces, ["string:a*b", &format!("comment:{rule}")]);
        // Nothing that is not a mark is taken for one.
        let same = "a * b, snake_case_name, x[0] != y, 2 ** 3, <T> & `";
        assert_eq!(shown(same), (same.to_owned(), Vec::new()));
    }

    #[test]
    fn code_is_set_in_and_coloured_and_plain_text_left_alone() {
        let (text, faces) = shown("\n```rust\nfn a() {}\n// b\n```\ntext\n\n\n\n```\n**c**");
        assert_eq!(text, "  fn a() {}\n  // b\ntext\n\n  **c**");
        assert_eq!(shown("> *q*").0, "│ q");
        assert!(faces.contains(&"keyword:fn".to_owned()), "{faces:?}");
        assert!(faces.contains(&"comment:// b".to_owned()), "{faces:?}");
        let (text, faces) = shown("~~~~text\n**a** _b_\n~~~\n~~~~");
        assert_eq!((text.as_str(), faces.len()), ("**a** _b_\n~~~", 0));
    }

    #[test]
    fn a_declaration_or_else_the_first_line_that_says_something_is_the_summary() {
        let says = |told: &str, line: &str| assert_eq!(summary(told).as_deref(), Some(line));
        says("\n---\n### function `add`\n\ntext", "function add");
        says("```c\nx\n```", "x");
        // As clangd and rust-analyzer say it.
        let c = "### function `add`\n\n---\n```cpp\n// In main\nint add(int a)\n```";
        says(c, "int add(int a)");
        let rust = "```rust\ncrate\n```\n\n```rust\nfn add()\n```\n---\nAdds.";
        says(rust, "fn add()");
        says("**Adds** two.", "Adds two.");
        assert_eq!(summary("\n```\n```\n"), None);
    }

    #[test]
    fn the_first_paragraph_is_wrapped_and_cut_off() {
        let rendered = render("\n---\nOne `two` three four.\nFive.\n\nSix.");
        let rows = rendered.opening(10, 2);
        assert_eq!(rows[0].text, "One two");
        assert_eq!(rows[0].faces, [(4..7, "string")]);
        assert_eq!(rows[1].text, "three…");
        let all = rendered.opening(80, 5);
        let all: Vec<&str> = all.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(all, ["One two three four.", "Five."]);
    }
}
