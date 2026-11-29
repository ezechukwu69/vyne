//! Documentation at the cursor: what is shown of the function whose call is being
//! typed. Scripts give the core a line for each name, by mode, so that finding the
//! one to show never waits for a script. See `docs/features/help.md`.

use std::collections::BTreeMap;

/// The setting that turns it off.
pub const HINT_SETTING: &str = "documentation-at-cursor";

/// How far before the cursor a call is looked for, in bytes.
pub(crate) const REACH: usize = 4096;

/// The line for a name in the buffers of a major mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub mode: String,
    pub name: String,
    /// Empty to say nothing of the name any more.
    pub line: String,
}

#[derive(Debug, Default)]
pub(crate) struct Hints {
    modes: BTreeMap<String, BTreeMap<String, String>>,
}

impl Hints {
    pub(crate) fn declare(&mut self, hint: Hint) {
        let names = self.modes.entry(hint.mode).or_default();
        if hint.line.is_empty() {
            names.remove(&hint.name);
        } else {
            names.insert(hint.name, hint.line);
        }
    }

    /// Whether there is anything to find in this mode.
    pub(crate) fn any(&self, mode: &str) -> bool {
        self.modes.contains_key(mode)
    }

    /// The name of the innermost call around the end of `before` that has a line in
    /// this mode, and the line.
    pub(crate) fn find<'a>(&'a self, mode: &str, before: &str) -> Option<(&'a str, &'a str)> {
        let names = self.modes.get(mode)?;
        let found = open_calls(before)
            .into_iter()
            .rev()
            .find_map(|head| names.get_key_value(head))?;
        Some((found.0, found.1))
    }
}

fn delimits(c: char) -> bool {
    c.is_whitespace() || "()[]\"';`,".contains(c)
}

/// The names that head the lists of Scheme still open at the end of the text,
/// outermost first. A list that does not begin with a name has an empty one. The text
/// is read from the last line in it that begins a list at the left margin, which is
/// taken to be outside any string or comment.
fn open_calls(text: &str) -> Vec<&str> {
    let start = text.rfind("\n(").map_or(0, |end| end + 1);
    let text = &text[start..];
    let mut open: Vec<&str> = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            ';' => while chars.next().is_some_and(|(_, c)| c != '\n') {},
            '"' => {
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => drop(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            // A character written out, such as `#\(`.
            '#' if chars.peek().is_some_and(|&(_, c)| c == '\\') => {
                chars.next();
                chars.next();
            }
            '(' | '[' => {
                let rest = &text[at + 1..];
                let end = rest.find(delimits).unwrap_or(rest.len());
                open.push(&rest[..end]);
            }
            ')' | ']' => drop(open.pop()),
            _ => {}
        }
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calls_still_open_are_found() {
        for (text, open) in [
            ("", &[][..]),
            ("(a (b c) (d ", &["a", "d"]),
            ("(a \"(b\" ; (c\n [e #\\( ", &["a", "e"]),
            ("(a)\n(b ((c) ", &["b", ""]),
            // A string left open before the last definition does not hide it.
            ("(a \"\n(b é ", &["b"]),
            (")))(f", &["f"]),
        ] {
            assert_eq!(open_calls(text), open, "{text:?}");
        }
    }

    #[test]
    fn the_innermost_call_with_a_line_is_shown() {
        let mut hints = Hints::default();
        let hint = |name: &str, line: &str| Hint {
            mode: "m".to_owned(),
            name: name.to_owned(),
            line: line.to_owned(),
        };
        hints.declare(hint("a", "A"));
        hints.declare(hint("b", "B"));
        assert_eq!(hints.find("m", "(a (b (c "), Some(("b", "B")));
        assert_eq!(hints.find("other", "(a "), None);
        hints.declare(hint("b", ""));
        assert_eq!(hints.find("m", "(a (b (c "), Some(("a", "A")));
    }
}
