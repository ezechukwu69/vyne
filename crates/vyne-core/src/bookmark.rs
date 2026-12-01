//! Finding a place kept by name again, by the text about it, after lines have come or
//! gone above it. See `docs/site/bookmarks.md`.

use crate::text::Text;

/// The most characters of a line that are kept of it.
const KEPT: usize = 120;

/// A line as it is kept and compared: without the blanks at its ends, so that a change
/// of indentation does not hide it, and cut short. Empty past the end of the text.
fn kept(text: &Text, line: usize) -> String {
    if line >= text.line_count() {
        return String::new();
    }
    let whole = text.slice(text.line_range(line)).unwrap_or_default();
    whole.trim().chars().take(KEPT).collect()
}

/// What is kept of the text about a line, counted from zero: the line before it, the
/// line and the one after, a line each.
pub fn text_around(text: &Text, line: usize) -> String {
    let before = line.checked_sub(1).map(|before| kept(text, before));
    let before = before.unwrap_or_default();
    format!("{before}\n{}\n{}", kept(text, line), kept(text, line + 1))
}

/// The line, from zero, that a place kept on `line` with this text about it is on now:
/// the nearest of those that agree best, which is the line itself or, where that has
/// changed, both its neighbours. Where none does, the line it was on.
pub fn line_found(text: &Text, line: usize, around: &str) -> usize {
    let mut parts = around.split('\n');
    let [before, at, after]: [&str; 3] = std::array::from_fn(|_| parts.next().unwrap_or(""));
    if before.is_empty() && at.is_empty() && after.is_empty() {
        return line;
    }
    // A blank line tells nothing.
    let agrees = |wanted: &str, found: &str| !wanted.is_empty() && wanted == found;
    let mut best = None;
    let mut previous = String::new();
    let mut current = kept(text, 0);
    for here in 0..text.line_count() {
        let next = kept(text, here + 1);
        let score = 2 * u8::from(agrees(at, &current))
            + u8::from(agrees(before, &previous))
            + u8::from(agrees(after, &next));
        let rank = (std::cmp::Reverse(score), here.abs_diff(line), here);
        if score >= 2 && best.is_none_or(|best| rank < best) {
            best = Some(rank);
        }
        previous = std::mem::replace(&mut current, next);
    }
    best.map_or(line, |(_, _, found)| found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &str) -> Text {
        crate::decode(lines.as_bytes()).unwrap().0
    }

    #[test]
    fn a_place_is_found_again_by_its_text() {
        let was = text("a\nfn one() {\n}\nfn two() {\n}\n");
        let around = text_around(&was, 3);
        assert_eq!(around, "}\nfn two() {\n}");
        assert_eq!(line_found(&was, 3, &around), 3);
        // Lines added above, and taken from above.
        let added = text("x\ny\na\nfn one() {\n}\nfn two() {\n}\n");
        assert_eq!(line_found(&added, 3, &around), 5);
        let removed = text("fn two() {\n}\n");
        assert_eq!(line_found(&removed, 3, &around), 0);
        // The line itself changed, between neighbours that did not.
        let renamed = text("x\na\nfn one() {\n}\nfn three() {\n}\n");
        assert_eq!(line_found(&renamed, 3, &around), 4);
        // Nothing left to know it by, or nothing kept of it.
        let gone = text("q\nr\ns\nt\nu\n");
        assert_eq!(line_found(&gone, 3, &around), 3);
        assert_eq!(line_found(&added, 3, ""), 3);
    }

    #[test]
    fn of_lines_alike_the_one_with_its_neighbours_or_the_nearest_is_taken() {
        let was = text("a\n}\nb\n}\n");
        let around = text_around(&was, 3);
        let now = text("new\na\n}\nb\n  }\n");
        assert_eq!(line_found(&now, 3, &around), 4);
        let alike = text("}\n}\n}\n}\n}\n");
        assert_eq!(line_found(&alike, 3, "\n}\n"), 3);
    }
}
