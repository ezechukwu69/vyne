//! The parts of a row of a list of candidates, each with the face that tells it
//! apart, from the row's kind and the shape of its text.

use std::ops::Range;
use std::path::Path;

use crate::Editor;
use crate::editor::syntax_faces;

/// The kind of a candidate whose text is a place in a file and what is on its line:
/// `path:line`, perhaps `:column`, then the line.
const LOCATION: &str = "location";

/// Where the numbers of the first place written in a text are: from the colon before
/// the line to the end of the line or column.
fn numbers(text: &str) -> Option<Range<usize>> {
    let digits = |from: usize| {
        let length = text[from..].bytes().take_while(u8::is_ascii_digit).count();
        (length > 0).then(|| from + length)
    };
    text.match_indices(':').find_map(|(start, _)| {
        let mut end = digits(start + 1)?;
        if text[end..].starts_with(':')
            && let Some(column) = digits(end + 1)
        {
            end = column;
        }
        let after = &text[end..];
        let ends = after.is_empty() || after.starts_with([' ', ':']);
        ends.then_some(start..end)
    })
}

/// The bytes of a path that are the directory it is in, if it names one.
fn directory(path: &str) -> Range<usize> {
    let named = path.strip_suffix('/').unwrap_or(path);
    0..named.rfind('/').map_or(0, |at| at + 1)
}

/// The faces of a row's parts, and for a place with a line of code, its path and
/// where the code begins.
type Parts<'a> = (Vec<(Range<usize>, &'static str)>, Option<(&'a str, usize)>);

/// What [`Parts`] a text of this kind has.
fn parts<'a>(text: &'a str, kind: &str) -> Parts<'a> {
    let mut faces = Vec::new();
    let mut code = None;
    let muted = |range: Range<usize>| (!range.is_empty()).then_some((range, "muted"));
    match kind {
        "file" | "directory" => faces.extend(muted(directory(text))),
        "error" | "warning" | "info" => faces.push((
            0..text.len(),
            match kind {
                "error" => "error",
                "warning" => "warning",
                _ => "info",
            },
        )),
        LOCATION => {
            if let Some(found) = numbers(text) {
                let path = &text[..found.start];
                faces.extend(muted(directory(path)));
                let after = text[found.end..].trim_start_matches(':').trim_start();
                faces.push((found, "number"));
                if !after.is_empty() {
                    code = Some((path, text.len() - after.len()));
                }
            }
        }
        _ => {
            // A symbol found in a project says its place after its name.
            let place = text.rfind("  ").map(|at| at + 2);
            let found = place.and_then(|from| {
                let found = numbers(&text[from..])?;
                (from + found.end == text.len()).then_some((from, from + found.start))
            });
            if let Some((from, colon)) = found {
                faces.extend(muted(from..colon));
                faces.push((colon..text.len(), "number"));
            } else if !kind.is_empty() {
                // What a symbol is within is told apart from its own name.
                faces.extend(text.rfind(" / ").and_then(|at| muted(0..at + 3)));
            } else {
                // A choice numbered, as one of what was killed is.
                let digits = text.bytes().take_while(u8::is_ascii_digit).count();
                if digits > 0 && text[digits..].starts_with("  ") {
                    faces.push((0..digits, "number"));
                }
            }
        }
    }
    (faces, code)
}

impl Editor {
    /// The faces that tell the parts of a candidate's text apart, later ones over
    /// earlier ones. A line of code in it has the colours of its file's grammar, if
    /// that grammar is there.
    #[must_use]
    pub fn row_faces(&self, text: &str, kind: &str) -> Vec<(Range<usize>, String)> {
        let (faces, code) = parts(text, kind);
        let mut faces: Vec<(Range<usize>, String)> = faces
            .into_iter()
            .map(|(range, face)| (range, face.to_owned()))
            .collect();
        let grammar =
            code.and_then(|(path, start)| Some((self.grammar_for(Path::new(path))?, start)));
        let Some((grammar, start)) = grammar else {
            return faces;
        };
        let line = &text[start..];
        let read = |at: usize| line.as_bytes().get(at..).unwrap_or_default();
        let Some(tree) = vyne_syntax::Tree::parse(grammar, read, None, || false) else {
            return faces;
        };
        let part = |range: Range<usize>| line.get(range).unwrap_or_default().to_owned();
        for found in tree.highlights(0..line.len(), part) {
            let range = found.range.start.min(line.len())..found.range.end.min(line.len());
            if range.is_empty() {
                continue;
            }
            let named = syntax_faces(self.style(), found.capture, found.face);
            let range = start + range.start..start + range.end;
            faces.extend(named.into_iter().map(|face| (range.clone(), face)));
        }
        faces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told<'a>(text: &'a str, kind: &str) -> Vec<(&'a str, &'static str)> {
        let (faces, _) = parts(text, kind);
        faces
            .into_iter()
            .map(|(range, face)| (&text[range], face))
            .collect()
    }

    #[test]
    fn the_parts_of_a_row_are_told_apart_by_its_kind_and_shape() {
        assert_eq!(
            told("src/a/b.ts:42:16   let x = 1;", "location"),
            [("src/a/", "muted"), (":42:16", "number")]
        );
        assert_eq!(
            parts("src/a/b.ts:42: let x", "location").1,
            Some(("src/a/b.ts", 15))
        );
        assert_eq!(told("b.ts:3:1", "location"), [(":3:1", "number")]);
        assert_eq!(told("src/a/b.ts", "file"), [("src/a/", "muted")]);
        assert_eq!(told("src/a/", "directory"), [("src/", "muted")]);
        assert_eq!(told("main.rs", "file"), []);
        assert_eq!(told("Server / serve", "function"), [("Server / ", "muted")]);
        assert_eq!(
            told("serve  src/lib.rs:7:3", "function"),
            [("src/lib.rs", "muted"), (":7:3", "number")]
        );
        assert_eq!(told("12  some text", ""), [("12", "number")]);
        assert_eq!(told("switch-to-buffer", "command"), []);
        assert_eq!(
            told("unused value", "warning"),
            [("unused value", "warning")]
        );
    }
}
