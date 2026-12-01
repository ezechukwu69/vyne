//! Snippets, written as the language server protocol writes them: text with places
//! to stop at, such as `${1:name}`.

use std::collections::BTreeMap;
use std::iter::Peekable;
use std::ops::Range;
use std::str::Chars;

/// The deepest places are read within each other.
const DEPTH: usize = 8;

/// What a snippet puts in the text, of at most `most` bytes, and the places to stop
/// at, each with what it holds, in the order they are gone to. The last is where to
/// end up: the one the snippet names, or else the end of it, where there are others
/// to fill in first. Lines after the first begin with `indent`.
// shortcut: a place named again is filled in once and not kept the same as the
// first, and tabs stay tabs: mirror the places in the core when that is wanted.
pub fn expand_snippet(
    source: &str,
    indent: &str,
    most: usize,
) -> Option<(String, Vec<Range<usize>>)> {
    let source = source.replace("\r\n", "\n");
    let mut reader = Reader {
        rest: source.chars().peekable(),
        indent,
        most,
        out: String::new(),
        stops: BTreeMap::new(),
        held: BTreeMap::new(),
    };
    reader.body(false, 0)?;
    // Nought is where to end up, once the others have been gone to.
    let end = reader.stops.remove(&0);
    let mut stops: Vec<Range<usize>> = reader.stops.into_values().collect();
    let after = reader.out.len()..reader.out.len();
    let end = end.or_else(|| (!stops.is_empty()).then_some(after));
    stops.extend(end);
    stops.dedup();
    Some((reader.out, stops))
}

struct Reader<'a> {
    rest: Peekable<Chars<'a>>,
    indent: &'a str,
    most: usize,
    out: String,
    /// Where each place first is, by its number.
    stops: BTreeMap<u32, Range<usize>>,
    /// What each place holds, to be put where it is named again.
    held: BTreeMap<u32, String>,
}

impl Reader<'_> {
    /// Reads to the end, or with `closing` to the `}` that ends a place.
    fn body(&mut self, closing: bool, depth: usize) -> Option<()> {
        while let Some(c) = self.rest.next() {
            match c {
                '\\' => {
                    let marked = self.rest.next_if(|&c| matches!(c, '$' | '}' | '\\'));
                    self.put(marked.unwrap_or('\\'));
                }
                '}' if closing => break,
                '$' => self.dollar(depth)?,
                c => self.put(c),
            }
            if self.out.len() > self.most {
                return None;
            }
        }
        Some(())
    }

    fn put(&mut self, c: char) {
        self.out.push(c);
        if c == '\n' {
            self.out.push_str(self.indent);
        }
    }

    /// Reads what follows a `$`: a place or a variable. No variable is known, so one
    /// is what it holds by default.
    fn dollar(&mut self, depth: usize) -> Option<()> {
        let braced = self.rest.next_if_eq(&'{').is_some();
        let Some(&first) = self.rest.peek() else {
            self.out.push_str(if braced { "${" } else { "$" });
            return Some(());
        };
        let number = first.is_ascii_digit();
        if !(number || first == '_' || first.is_ascii_alphabetic()) {
            self.out.push_str(if braced { "${" } else { "$" });
            return Some(());
        }
        let mut name = String::new();
        let part = |c: &char| match number {
            true => c.is_ascii_digit(),
            false => *c == '_' || c.is_ascii_alphanumeric(),
        };
        while let Some(c) = self.rest.next_if(part) {
            name.push(c);
        }
        let number = number.then(|| name.parse::<u32>().unwrap_or(u32::MAX));
        if !braced {
            self.again(number);
            return Some(());
        }
        match self.rest.next() {
            Some('}') => self.again(number),
            Some(':') => {
                if depth >= DEPTH {
                    return None;
                }
                let start = self.out.len();
                self.body(true, depth + 1)?;
                if let Some(number) = number {
                    let held = self.out[start..].to_owned();
                    self.held.entry(number).or_insert(held);
                    self.stops.entry(number).or_insert(start..self.out.len());
                }
            }
            Some('|') => {
                let start = self.out.len();
                self.choice();
                if let Some(number) = number {
                    let held = self.out[start..].to_owned();
                    self.held.entry(number).or_insert(held);
                    self.stops.entry(number).or_insert(start..self.out.len());
                }
            }
            // A change made to what a variable holds, which here is nothing.
            Some('/') => {
                self.skip();
                self.again(number);
            }
            _ => return None,
        }
        Some(())
    }

    /// A place named without saying what it holds.
    fn again(&mut self, number: Option<u32>) {
        let Some(number) = number else {
            return;
        };
        let start = self.out.len();
        if let Some(held) = self.held.get(&number) {
            self.out.push_str(held);
        }
        self.stops.entry(number).or_insert(start..self.out.len());
    }

    /// Puts in the first of several choices, and passes the others.
    fn choice(&mut self) {
        let mut first = true;
        while let Some(c) = self.rest.next() {
            match c {
                '\\' => {
                    let marked = self
                        .rest
                        .next_if(|&c| matches!(c, '$' | '}' | '\\' | ',' | '|'));
                    if first {
                        self.put(marked.unwrap_or('\\'));
                    }
                }
                ',' => first = false,
                '|' if self.rest.next_if_eq(&'}').is_some() => break,
                c if first => self.put(c),
                _ => {}
            }
        }
    }

    /// Passes everything up to the `}` that ends a place.
    fn skip(&mut self) {
        let mut open = 0usize;
        while let Some(c) = self.rest.next() {
            match c {
                '\\' => {
                    self.rest.next();
                }
                '{' => open += 1,
                '}' if open == 0 => break,
                '}' => open -= 1,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snippet_is_its_text_and_the_places_to_stop() {
        let read = |source: &str| {
            let (text, stops) = expand_snippet(source, "  ", 100).unwrap();
            let first = stops.first().cloned();
            let selected = first.map(|stop| (stop.start, text[stop].to_owned()));
            (text, selected)
        };
        let places = |source: &str| expand_snippet(source, "", 100).unwrap().1;
        assert_eq!(places("f(${2:b}, ${1:a})$0;"), [5..6, 2..3, 7..7]);
        // Without an end of its own, a snippet ends after all of it.
        assert_eq!(places("${1:a};"), [0..1, 2..2]);
        // One range in a list is what is meant.
        #[allow(clippy::single_range_in_vec_init)]
        let ends = [2..2];
        assert_eq!(places("f $1"), ends);
        let stop = |at, held: &str| Some((at, held.to_owned()));
        assert_eq!(read("f()"), ("f()".into(), None));
        assert_eq!(read("f($0)"), ("f()".into(), stop(2, "")));
        assert_eq!(
            read("f(${1:a}, ${2:b})$0"),
            ("f(a, b)".into(), stop(2, "a"))
        );
        assert_eq!(
            read("for ${2:x} in $1 {\n$0\n}"),
            ("for x in  {\n  \n  }".into(), stop(9, ""))
        );
        assert_eq!(
            read("${1:v: ${2:T}} = $1"),
            ("v: T = v: T".into(), stop(0, "v: T"))
        );
        assert_eq!(read("${1|a\\,b,c|};"), ("a,b;".into(), stop(0, "a,b")));
        assert_eq!(
            read("\\$x ${TM_NAME:y}$TM_LINE${a/(.)/${1}/g}."),
            ("$x y.".into(), None)
        );
        assert_eq!(read("a $ ${ \\n"), ("a $ ${ \\n".into(), None));
        assert_eq!(expand_snippet("aaaa", "", 3), None);
        assert_eq!(expand_snippet(&"${1:".repeat(20), "", 100), None);
    }
}
