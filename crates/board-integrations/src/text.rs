//! A block of lines that Vyne owns inside a file it cannot parse (TOML, YAML, Markdown),
//! between two marker lines. Installing adds or rewrites the block; removing it gives back
//! the bytes the file had before.

use crate::Error;
use std::path::Path;

/// The marker lines of a block, in the file's own comment syntax.
#[derive(Clone, Copy)]
pub(crate) struct Markers {
    pub begin: &'static str,
    pub end: &'static str,
}

pub(crate) const HASH: Markers = Markers {
    begin: "# >>> vyne-board (managed by Vyne, removed by `vyne integrations uninstall`) >>>",
    end: "# <<< vyne-board <<<",
};

/// The editor's own entry, beside the board's in the same file.
pub(crate) const EDITOR: Markers = Markers {
    begin: "# >>> vyne-editor (managed by Vyne, removed by `vyne integrations uninstall --editor`) >>>",
    end: "# <<< vyne-editor <<<",
};

pub(crate) const HTML: Markers = Markers {
    begin: "<!-- vyne-board:begin (managed by Vyne, removed by `vyne integrations uninstall`) -->",
    end: "<!-- vyne-board:end -->",
};

/// Byte range of the block: from the start of its begin line to the end of its end line,
/// with that line's newline if it has one.
fn find(text: &str, m: Markers) -> Option<(usize, usize)> {
    let start = text
        .match_indices(m.begin)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || text[..i].ends_with('\n'))?;
    let end_at = start + text[start..].find(m.end)? + m.end.len();
    let end = text[end_at..]
        .find('\n')
        .map_or(text.len(), |n| end_at + n + 1);
    Some((start, end))
}

/// `text` with the block holding `body` (lines, each ending in a newline). With `anchor`,
/// a new block goes right after the first line equal to it; else at the end.
pub(crate) fn install(
    path: &Path,
    text: Option<&str>,
    m: Markers,
    body: &str,
    anchor: Option<&str>,
) -> Result<String, Error> {
    let text = text.unwrap_or_default();
    let block = format!("{}\n{body}{}\n", m.begin, m.end);
    if let Some((s, e)) = find(text, m) {
        // Keep how the old block ended: no newline at the end of the file stays so.
        let block = if text[s..e].ends_with('\n') {
            block
        } else {
            block.trim_end().to_owned()
        };
        return Ok(format!("{}{block}{}", &text[..s], &text[e..]));
    }
    if let Some(anchor) = anchor {
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            at += line.len();
            if line.trim_end() == anchor {
                let (head, tail) = text.split_at(at);
                // The block is indented two spaces: another indent in the section would
                // make the YAML invalid, so it is left alone.
                let child = tail
                    .lines()
                    .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
                if let Some(child) = child.filter(|l| l.starts_with([' ', '\t'])) {
                    let indent = child.len() - child.trim_start().len();
                    if indent != 2 || child.starts_with('\t') {
                        return Err(Error::Shape {
                            path: path.to_owned(),
                            what: "the section the block goes in, which is not indented by two spaces",
                        });
                    }
                }
                return Ok(format!("{head}{block}{tail}"));
            }
        }
        // The section is there in some other form (`extensions: {}`): not ours to rewrite.
        if text.lines().any(|l| l.starts_with(anchor))
            || text
                .lines()
                .any(|l| l.trim_end() == anchor.trim_end_matches(':'))
        {
            return Err(Error::Shape {
                path: path.to_owned(),
                what: "the section the block goes in",
            });
        }
    }
    Ok(if text.is_empty() || text.ends_with('\n') {
        format!("{text}{block}")
    } else {
        // No final newline in the file: the block gets none either, which is how
        // `remove` knows to take this newline away too.
        format!("{text}\n{}", block.trim_end())
    })
}

/// `text` without the block; `None` if what is left is nothing.
pub(crate) fn remove(text: &str, m: Markers) -> Option<String> {
    let Some((s, e)) = find(text, m) else {
        return Some(text.to_owned());
    };
    let mut head = &text[..s];
    if e == text.len() && !text[s..e].ends_with('\n') {
        head = head.strip_suffix('\n').unwrap_or(head);
    }
    let out = format!("{head}{}", &text[e..]);
    (!out.is_empty()).then_some(out)
}

/// Whether a line outside the block starts with `needle`.
pub(crate) fn has_outside(text: &str, m: Markers, needle: &str) -> bool {
    let rest = remove(text, m).unwrap_or_default();
    rest.lines().any(|l| l.trim_start().starts_with(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_with_and_without_final_newline() {
        let p = Path::new("x");
        for original in ["", "a = 1\n", "a = 1", "a = 1\n\n", "x:\n  y: 1\nz: 2\n"] {
            let anchor = original.contains("x:").then_some("x:");
            let on = install(p, Some(original), HASH, "k = 1\n", anchor).unwrap();
            assert_eq!(install(p, Some(&on), HASH, "k = 1\n", anchor).unwrap(), on);
            let off = remove(&on, HASH);
            assert_eq!(off.unwrap_or_default(), original, "{original:?}");
        }
    }
}
