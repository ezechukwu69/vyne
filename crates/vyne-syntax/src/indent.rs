//! How a line is to be indented: from the language's `indents` query, and from how
//! the line before it ends, which is all there is while code is half written.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Query, QueryCursor};

use crate::Tree;

/// A line to indent.
#[derive(Clone, Copy, Debug)]
pub struct Line<'a> {
    /// Parts of the syntax that start before this may hold the line: where it starts,
    /// or where it is being broken off the line before.
    pub at: usize,
    /// Where its first character is, or where it ends if it has none.
    pub first: usize,
    /// What it holds from there.
    pub text: &'a str,
    /// Whether it is being made by breaking a line, rather than indented again.
    pub new: bool,
    /// The last line before it that holds something, as far as it is before this
    /// one: where it starts, and its text.
    pub before: Option<(usize, &'a str)>,
}

/// What a line is indented as: like another, and perhaps one step further.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indent {
    /// A position on the line to be like, or nothing for no indentation.
    pub like: Option<usize>,
    pub deeper: bool,
}

/// A part of the text whose later lines go one step further in.
struct Held {
    end: usize,
    /// The query says where it ends, rather than it being where its node does.
    closed: bool,
}

fn like(like: usize) -> Option<Indent> {
    Some(Indent {
        like: Some(like),
        deeper: false,
    })
}

fn deeper(like: usize) -> Option<Indent> {
    Some(Indent {
        like: Some(like),
        deeper: true,
    })
}

/// The part of a kind that holds a position, starting before one and ending after.
fn within<'t>(root: Node<'t>, at: usize, before: usize, kinds: &[&str]) -> Option<Node<'t>> {
    let mut node = root.descendant_for_byte_range(at, at);
    while let Some(here) = node {
        let kind = kinds.iter().any(|kind| here.kind().contains(kind));
        if kind && here.start_byte() < before && here.end_byte() > at {
            return Some(here);
        }
        node = here.parent();
    }
    None
}

impl Tree {
    /// Whether lines can be indented by this syntax.
    pub fn indents(&self) -> bool {
        !self.language.indent_query().is_empty()
    }

    /// How a line is to be indented, or nothing if it is to be left as it is: when
    /// the language says nothing of indentation, the line is within a string or a
    /// comment, or only whoever wrote it knows.
    pub fn indent(
        &self,
        line: Line<'_>,
        text: impl Fn(Range<usize>) -> String,
    ) -> Result<Option<Indent>, String> {
        if !self.indents() {
            return Ok(None);
        }
        let root = self.main.root_node();
        let Line {
            at,
            first,
            new,
            before,
            ..
        } = line;
        if within(root, first, at, &["string", "heredoc"]).is_some() {
            return Ok(None);
        }
        if within(root, first, at, &["comment"]).is_some() {
            return Ok(before.filter(|_| new).and_then(|(start, _)| like(start)));
        }
        let name = self.language.name();
        // Where the indentation is the syntax, only what is certain is changed.
        let spaced = matches!(name, "python" | "bash");
        let query = self.language.indenting()?;
        let around = first.saturating_sub(1)..first + 1;
        let (held, outdents) = self.held(query, around, &text);
        let closes = line.text.starts_with(['}', ')', ']']);
        let punctuated = closes || line.text.starts_with(['>', '<', '{']);
        // A line that closes a part is as the line that opened it.
        let closed = held
            .iter()
            .find(|(start, held)| punctuated && held.closed && held.end == first && **start < at);
        if let Some((start, _)) = closed {
            return Ok(like(*start));
        }
        let opener = before.filter(|(start, text)| self.opens(*start, text));
        if closes {
            let found = opener.or(before.filter(|_| new));
            return Ok(found.and_then(|(start, _)| like(start)));
        }
        // Go's cases are level with what holds them.
        let case =
            name == "go" && (line.text.starts_with("case ") || line.text.starts_with("default:"));
        let step = |start, level: bool| match level {
            true => like(start),
            false => deeper(start),
        };
        if let Some((start, _)) = opener {
            return Ok(step(start, case));
        }
        let holding = held.range(..at).rev().find(|(_, held)| {
            first < held.end || (held.closed && !punctuated && first == held.end)
        });
        if let Some((start, held)) = holding {
            // A brace or an `else` under a statement is level with it, as is what
            // the query says steps back out.
            let under = line.text.starts_with('{') || line.text.starts_with("else");
            let level = case || outdents.contains(&first) || (!held.closed && under);
            return Ok(step(*start, level));
        }
        if (spaced && !new) || line.text.starts_with('{') {
            return Ok(None);
        }
        Ok(Some(Indent {
            like: before.map(|(start, _)| start),
            deeper: false,
        }))
    }

    /// The parts that begin, end and hold what is in a stretch, by where each
    /// starts, as the query indents them, and where it says to step back out.
    fn held(
        &self,
        query: &Query,
        around: Range<usize>,
        text: &impl Fn(Range<usize>) -> String,
    ) -> (BTreeMap<usize, Held>, BTreeSet<usize>) {
        let names = query.capture_names();
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(around);
        let provider = |node: Node<'_>| std::iter::once(text(node.byte_range()).into_bytes());
        let mut matches = cursor.matches(query, self.main.root_node(), provider);
        let mut held: BTreeMap<usize, Held> = BTreeMap::new();
        let mut outdents = BTreeSet::new();
        while let Some(found) = matches.next() {
            let (mut part, mut start, mut end) = (None, None, None);
            for capture in found.captures() {
                match names[capture.index as usize] {
                    "indent" => part = part.or(Some(capture.node.byte_range())),
                    "start" => start = Some(capture.node.end_byte()),
                    "end" => end = Some(capture.node.start_byte()),
                    "outdent" => {
                        outdents.insert(capture.node.start_byte());
                    }
                    _ => {}
                }
            }
            let Some(part) = part else {
                continue;
            };
            let closed = end.is_some();
            let end = end.unwrap_or(part.end);
            let one = held
                .entry(start.unwrap_or(part.start))
                .or_insert(Held { end, closed });
            one.end = one.end.max(end);
            one.closed |= closed;
        }
        (held, outdents)
    }

    /// The parts the indentation query closes: each from its start to the first
    /// byte of what closes it, that byte taken in.
    pub(crate) fn closed_parts(
        &self,
        text: &impl Fn(Range<usize>) -> String,
    ) -> Result<Vec<Range<usize>>, String> {
        if !self.indents() {
            return Ok(Vec::new());
        }
        let query = self.language.indenting()?;
        let (held, _) = self.held(query, 0..usize::MAX, text);
        let closed = held.into_iter().filter(|(_, held)| held.closed);
        Ok(closed.map(|(start, held)| start..held.end + 1).collect())
    }

    /// Whether a line ends so that the next is further in, a comment after it aside.
    fn opens(&self, start: usize, line: &str) -> bool {
        let mut code = line.trim_end();
        if let Some(last) = code.len().checked_sub(1) {
            let root = self.main.root_node();
            let at = start + last;
            if let Some(comment) = within(root, at, at + 1, &["comment"]) {
                let kept = comment.start_byte().saturating_sub(start);
                code = code.get(..kept).unwrap_or_default().trim_end();
            }
        }
        let word = |word: &str| {
            let rest = code.strip_suffix(word);
            rest.is_some_and(|rest| !rest.ends_with(char::is_alphanumeric))
        };
        code.ends_with(['{', '(', '['])
            || match self.language.name() {
                "python" => code.ends_with(':'),
                "bash" => word("then") || word("do") || word("else"),
                _ => false,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language;

    fn parse(name: &str, text: &str) -> Tree {
        let read = |byte: usize| text.as_bytes().get(byte..).unwrap_or_default();
        Tree::parse(language(name).unwrap(), read, None, || false).unwrap()
    }

    fn indentation(line: &str) -> usize {
        line.len() - line.trim_start().len()
    }

    /// The columns a line is indented to, with steps of four, `at` and `new` as for
    /// [`Line`].
    fn asked(tree: &Tree, text: &str, at: usize, new: bool) -> Option<usize> {
        let end = text[at..].find('\n').map_or(text.len(), |end| at + end);
        let first = at + indentation(&text[at..end]);
        let mut before = None;
        let mut start = 0;
        for line in text[..at].split_inclusive('\n') {
            if !line.trim().is_empty() {
                before = Some((start, line.trim_end_matches('\n')));
            }
            start += line.len();
        }
        let line = Line {
            at,
            first,
            text: &text[first..end],
            new,
            before,
        };
        let found = tree.indent(line, |range| text[range].to_owned()).unwrap()?;
        let like = found.like.map_or(0, |like| {
            let start = text[..like].rfind('\n').map_or(0, |at| at + 1);
            indentation(text[start..].lines().next().unwrap_or_default())
        });
        Some(like + if found.deeper { 4 } else { 0 })
    }

    #[test]
    fn well_indented_code_is_left_as_it_is() {
        for (name, text) in [
            (
                "rust",
                "fn f(\n    a: u8,\n) -> u8 {\n    let x = a\n        .max(1)\n        .min(9);\n    match x {\n        1 => g(|y| {\n            y\n        }),\n        _ => [\n            2,\n        ],\n    }\n}\n\nfn g() {}\n",
            ),
            (
                "c",
                "int f(int a)\n{\n    if (a)\n        return 1;\n    else\n        a++;\n    while (a) {\n        a--;\n    }\n    switch (a) {\n        case 1:\n            break;\n        case 2:\n            break;\n    }\n    return 0;\n}\n",
            ),
            (
                "javascript",
                "function f(a) {\n    if (a) {\n        return {\n            b: [\n                1,\n            ],\n        };\n    }\n    g(() => {\n        h();\n    });\n}\n",
            ),
            (
                "typescript",
                "interface A {\n    b: string;\n}\n\nclass C {\n    d(): void {\n        return;\n    }\n}\n",
            ),
            (
                "tsx",
                "const A = () => (\n    <div>\n        <span>\n            a\n        </span>\n    </div>\n);\n",
            ),
            (
                "go",
                "package main\n\nfunc f(a int) {\n    switch a {\n    case 1:\n        g()\n    default:\n        g()\n    }\n}\n",
            ),
            (
                "python",
                "def f(a):\n    if a:\n        return [\n            a,\n        ]\n    return a\n\n\nx = 1\n",
            ),
            ("bash", "f() {\n    if x; then\n        y\n    fi\n}\n"),
            (
                "json",
                "{\n    \"a\": [\n        1\n    ],\n    \"b\": {}\n}\n",
            ),
            ("css", "a {\n    color: red;\n}\n"),
            (
                "dart",
                "void main() {\n    print([\n        1,\n    ]);\n}\n",
            ),
            (
                "rust",
                "fn f() {\n    let s = \"a\n  b\";\n    /*\n     * c\n     */\n}\n",
            ),
        ] {
            let tree = parse(name, text);
            let mut start = 0;
            for line in text.split_inclusive('\n') {
                let blank = line.trim().is_empty();
                if let Some(found) = asked(&tree, text, start, false).filter(|_| !blank) {
                    assert_eq!(found, indentation(line), "{name}: {line:?} in {text:?}");
                }
                start += line.len();
            }
        }
    }

    #[test]
    fn a_line_broken_off_is_indented_from_where_it_was_broken() {
        // `|` is where the line is broken.
        for (name, text, columns) in [
            ("rust", "fn f() {|\n}\n", Some(4)),
            // Half written.
            ("rust", "fn f() {|", Some(4)),
            ("rust", "fn f() { // so|", Some(4)),
            ("rust", "fn f() {\n    let x = 1;|\n}\n", Some(4)),
            ("rust", "fn f() {\n    g(|)\n}\n", Some(4)),
            ("rust", "fn f() {\n    g(|1)\n}\n", Some(8)),
            ("rust", "fn f() {|}\n", Some(0)),
            ("rust", "fn f() {\n}|\n", Some(0)),
            ("rust", "fn f() {\n    // a|\n}\n", Some(4)),
            ("rust", "fn f() {\n    \"a|b\";\n}\n", None),
            ("python", "def f():|", Some(4)),
            ("python", "def f():\n    return 1|\n", Some(4)),
            ("bash", "if x; then|", Some(4)),
            ("javascript", "if (a) {|", Some(4)),
            ("json", "{|}", Some(0)),
            ("scheme", "(define (f)|", None),
        ] {
            let at = text.find('|').unwrap();
            let text = text.replacen('|', "", 1);
            let tree = parse(name, &text);
            assert_eq!(asked(&tree, &text, at, true), columns, "{name}: {text:?}");
        }
    }
}
