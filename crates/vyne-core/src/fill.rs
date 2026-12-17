//! Filling: breaking the lines of paragraphs anew so that none is wider than a column,
//! with the comment marks, quotation marks and list indentation before them kept.

use std::ops::Range;

use crate::change::Edit;
use crate::text::Text;

/// Where a filled paragraph breaks its lines.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum FillLayout {
    /// At the width, as far as words allow.
    #[default]
    Width,
    /// After each sentence, so that every sentence has a line of its own.
    Sentences,
    /// Nowhere: the paragraph is one line.
    Joined,
}

/// Whether a word ends a sentence: it ends in a full stop, `!` or `?`, perhaps with closing
/// quotes or brackets after, and is no initial or abbreviation such as `e.g.` or `Dr.`.
// shortcut: a short list of titles, not a dictionary of abbreviations; add words as they turn up.
fn ends_sentence(word: &str, next: &str) -> bool {
    let word = word.trim_end_matches(['"', '\'', ')', ']', '}', '”', '’']);
    let Some(stem) = word.strip_suffix(['.', '!', '?']) else {
        return false;
    };
    let starts = next.chars().find(|c| !"\"'([{“‘".contains(*c));
    let abbreviation = word.ends_with('.')
        && (stem.chars().count() < 2
            || stem.contains('.')
            || ["Mr", "Mrs", "Ms", "Dr", "Prof", "St", "vs", "etc", "cf"].contains(&stem));
    !abbreviation && starts.is_some_and(|c| !c.is_lowercase())
}

/// How text is filled.
pub struct Filling<'a> {
    pub layout: FillLayout,
    /// What begins each line of a comment, such as `//`; `/*` for one whose lines may
    /// begin with a star; or nothing.
    pub comment: &'a str,
    /// The column no line is to go past, if its words allow it.
    pub width: usize,
    pub tab: usize,
}

struct Line {
    /// Where the line starts, and its text.
    start: usize,
    text: String,
    /// The bytes before its words: indentation, comment marks and the blanks after them.
    lead: usize,
    /// How long a list's mark and the blanks after it are.
    item: usize,
}

impl Line {
    fn body(&self) -> &str {
        &self.text[self.lead..]
    }

    /// The marks before the words, without the blanks about them.
    fn marks(&self) -> &str {
        self.text[..self.lead].trim()
    }

    fn blank(&self) -> bool {
        self.body().trim().is_empty()
    }

    /// Markdown's headings, tables and code fences, which stay as they are.
    fn alone(&self) -> bool {
        let body = self.body();
        let heading = body.trim_start_matches('#');
        self.marks().is_empty()
            && (["|", "```", "~~~"]
                .iter()
                .any(|mark| body.starts_with(mark))
                || (heading.len() < body.len() && heading.starts_with(' ')))
    }

    fn fence(&self) -> bool {
        let body = self.body().trim_start();
        body.starts_with("```") || body.starts_with("~~~")
    }
}

/// The length of a list's mark at the start of `text` and of the blanks after it: `- `,
/// `* `, `+ `, `12. ` or `3) `. What opens a comment, `/* `, counts as one: the lines
/// after it are indented as far.
fn list_mark(text: &str) -> usize {
    let digits = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let mark = if let Some(stars) = text.strip_prefix('/').filter(|rest| rest.starts_with('*')) {
        text.len() - stars.trim_start_matches('*').len()
    } else if digits.len() < text.len() && digits.starts_with(['.', ')']) {
        text.len() - digits.len() + 1
    } else {
        usize::from(text.starts_with(['-', '*', '+']))
    };
    let rest = &text[mark..];
    let blanks = rest.len() - rest.trim_start_matches(' ').len();
    if mark > 0 && blanks > 0 {
        mark + blanks
    } else {
        0
    }
}

impl Filling<'_> {
    fn line(&self, text: &Text, number: usize) -> Line {
        let range = text.line_range(number);
        let start = range.start;
        let text = text.slice(range).expect("a line's own range");
        let after = |from: usize| text.len() - text[from..].trim_start().len();
        let mut lead = after(0);
        let rest = &text[lead..];
        let comment = self.comment;
        if comment == "/*" {
            if rest.starts_with('*') && !rest.starts_with("*/") {
                lead = after(lead + 1);
            }
        } else if !comment.is_empty() && rest.starts_with(comment) {
            // `///`, `//!` and `;;;` too.
            let more = rest[comment.len()..]
                .trim_start_matches(|c: char| c == '!' || comment.ends_with(c));
            lead = after(text.len() - more.len());
        }
        while text[lead..].starts_with('>') {
            lead = after(lead + 1);
        }
        let item = list_mark(&text[lead..]);
        Line {
            start,
            text,
            lead,
            item,
        }
    }

    /// Whether `line` goes on with the paragraph of the line `above` it.
    fn goes_on(above: &Line, line: &Line) -> bool {
        !line.blank()
            && !above.blank()
            && !line.alone()
            && !above.alone()
            && line.item == 0
            && line.marks() == above.marks()
    }

    /// The first and last line of the paragraph at a line, or of the next one after blank
    /// lines. `None` where there is none.
    #[must_use]
    pub fn paragraph(&self, text: &Text, line: usize) -> Option<(usize, usize)> {
        let lines = text.line_count();
        let mut first = (line..lines).find(|&at| !self.line(text, at).blank())?;
        let mut last = first;
        while first > 0 && Self::goes_on(&self.line(text, first - 1), &self.line(text, first)) {
            first -= 1;
        }
        while last + 1 < lines && Self::goes_on(&self.line(text, last), &self.line(text, last + 1))
        {
            last += 1;
        }
        Some((first, last))
    }

    /// The edits that fill every paragraph of these lines. Only what is between words
    /// changes, so that places in the text keep to their words.
    #[must_use]
    pub fn edits(&self, text: &Text, lines: Range<usize>) -> Vec<Edit> {
        let lines: Vec<Line> = lines.map(|at| self.line(text, at)).collect();
        let mut edits = Vec::new();
        let (mut at, mut fenced) = (0, false);
        while at < lines.len() {
            let mut end = at + 1;
            if lines[at].fence() {
                fenced = !fenced;
            } else if !fenced && !lines[at].blank() && !lines[at].alone() {
                while end < lines.len() && Self::goes_on(&lines[end - 1], &lines[end]) {
                    end += 1;
                }
                self.fill(&lines[at..end], &mut edits);
            }
            at = end;
        }
        edits
    }

    fn fill(&self, lines: &[Line], edits: &mut Vec<Edit>) {
        let wide = |text: &str| {
            let cells = text.chars().map(|c| if c == '\t' { self.tab } else { 1 });
            cells.sum::<usize>()
        };
        // What goes before each line but the first.
        let (first, second) = (&lines[0], lines.get(1));
        let lead = match second {
            Some(second) if first.item == 0 => second.text[..second.lead].to_owned(),
            _ => first.text[..first.lead].to_owned() + &" ".repeat(first.item),
        };
        let mut words = lines.iter().enumerate().flat_map(|(number, line)| {
            let from = line.lead + if number == 0 { line.item } else { 0 };
            let words = line.text[from..].split_whitespace();
            words.map(move |word| {
                let within = word.as_ptr() as usize - line.text.as_ptr() as usize;
                (line.start + within, word, number)
            })
        });
        let Some((start, word, mut on)) = words.next() else {
            return;
        };
        let mut column = wide(&first.text[..first.lead + first.item]) + wide(word);
        let (mut end, mut last) = (start + word.len(), word);
        for (start, word, number) in words {
            // A word that would make a list of the line it begins stays on the line before.
            let breaks = match self.layout {
                FillLayout::Width => {
                    column + 1 + wide(word) > self.width && list_mark(&format!("{word} ")) == 0
                }
                FillLayout::Sentences => ends_sentence(last, word),
                FillLayout::Joined => false,
            };
            let gap = if breaks {
                format!("\n{lead}")
            } else {
                " ".to_owned()
            };
            let was = if number == on {
                let line = &lines[number];
                line.text[end - line.start..start - line.start].to_owned()
            } else {
                let (above, line) = (&lines[on], &lines[number]);
                // Lines of blanks only are in no paragraph, so the two are neighbours.
                let blanks = &above.text[end - above.start..];
                format!("{blanks}\n{}", &line.text[..start - line.start])
            };
            if was != gap {
                edits.push(Edit::new(end..start, gap));
            }
            column = if breaks { wide(&lead) } else { column + 1 } + wide(word);
            (end, on, last) = (start + word.len(), number, word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::ChangeSet;

    fn filled(comment: &str, text: &str) -> String {
        let filling = Filling {
            layout: FillLayout::Width,
            comment,
            width: 20,
            tab: 4,
        };
        let mut text = Text::from(text);
        let lines = 0..text.line_count();
        let edits = filling.edits(&text, lines.clone());
        ChangeSet::new(edits).unwrap().apply(&mut text).unwrap();
        let lines = 0..text.line_count();
        assert_eq!(
            filling.edits(&text, lines),
            [],
            "filling again changes nothing"
        );
        text.to_string()
    }

    #[test]
    fn paragraphs_are_filled_and_what_parts_them_stays() {
        for (comment, text, expected) in [
            (
                "",
                "one two\nthree four five six",
                "one two three four\nfive six",
            ),
            (
                "",
                "one\ntwo\n\n  three\nfour five six\n",
                "one two\n\n  three four five\nsix\n",
            ),
            ("", "one   two \nthree", "one two three"),
            (
                "",
                "a_word_far_too_long_for_it and more",
                "a_word_far_too_long_for_it\nand more",
            ),
            (
                "//",
                "    /// one two three four\n    /// five\n    fn f()",
                "    /// one two\n    /// three four\n    /// five\n    fn f()",
            ),
            ("//", "//! one\n//! two\n// three", "//! one two\n// three"),
            (
                ";",
                ";; one two three four five",
                ";; one two three\n;; four five",
            ),
            ("/*", "/**\n * one\n * two\n */", "/**\n * one two\n */"),
            (
                "/*",
                "/* one two three four\n   five */",
                "/* one two three\n   four five */",
            ),
            ("", "<!-- one two three -->", "<!-- one two three\n-->"),
            (
                "",
                "- one two three four five\n- six\nseven",
                "- one two three four\n  five\n- six seven",
            ),
            (
                "",
                "> one two three four five",
                "> one two three four\n> five",
            ),
            (
                "",
                "# a heading that is long\ntext\n```\nlet a;\nlet b;\n```\none\ntwo",
                "# a heading that is long\ntext\n```\nlet a;\nlet b;\n```\none two",
            ),
            (
                "",
                "one two three four - five",
                "one two three four -\nfive",
            ),
        ] {
            assert_eq!(filled(comment, text), expected, "{text:?}");
        }
    }

    fn laid(layout: FillLayout, comment: &str, text: &str) -> String {
        let filling = Filling {
            layout,
            comment,
            width: 20,
            tab: 4,
        };
        let mut text = Text::from(text);
        let edits = filling.edits(&text, 0..text.line_count());
        ChangeSet::new(edits).unwrap().apply(&mut text).unwrap();
        text.to_string()
    }

    #[test]
    fn sentences_get_a_line_each_and_a_paragraph_can_be_joined() {
        for (layout, comment, text, expected) in [
            (
                FillLayout::Sentences,
                "",
                "One two. Three
four! Five?",
                "One two.
Three four!
Five?",
            ),
            (
                FillLayout::Sentences,
                "",
                "See e.g. this. Dr. Who said \"no.\" Then v1.2 ok.",
                "See e.g. this.\nDr. Who said \"no.\"\nThen v1.2 ok.",
            ),
            (
                FillLayout::Sentences,
                "//",
                "// A bc. C d\n// e.",
                "// A bc.\n// C d e.",
            ),
            (
                FillLayout::Sentences,
                "",
                "- One. Two\n  three.",
                "- One.\n  Two three.",
            ),
            (
                FillLayout::Joined,
                "",
                "one\ntwo\n\nthree\nfour five six seven",
                "one two\n\nthree four five six seven",
            ),
            (FillLayout::Joined, "//", "// one\n// two", "// one two"),
        ] {
            assert_eq!(laid(layout, comment, text), expected, "{text:?}");
        }
    }

    #[test]
    fn a_paragraph_is_found_from_any_line_of_it() {
        let filling = Filling {
            layout: FillLayout::Width,
            comment: "//",
            width: 80,
            tab: 4,
        };
        let text = Text::from("let a;\n// one\n// two\n\n\nthree\n");
        assert_eq!(filling.paragraph(&text, 1), Some((1, 2)));
        assert_eq!(filling.paragraph(&text, 2), Some((1, 2)));
        assert_eq!(filling.paragraph(&text, 3), Some((5, 5)));
        assert_eq!(filling.paragraph(&text, 6), None);
    }
}
