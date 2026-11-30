//! Text as the language server protocol speaks of it: positions in lines and units,
//! changes, and files named by URI.

use std::ffi::OsString;
use std::fmt::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vyne_core::{ChangeSet, Text};

/// Text as a server is given it. The protocol takes a CR alone to end a line, which
/// Vyne does not, so each is given as a space, which is as long in every encoding.
// shortcut: a server sees a space for every CR left in a buffer; give it the CRs, and
// count its lines as it does, if one is found to care.
pub(super) fn sent(text: &str) -> String {
    text.replace('\r', " ")
}

pub(super) fn whole(text: &Text) -> String {
    sent(&text.chunks().collect::<String>())
}

/// Where an offset is: a line, and how many UTF-8 or UTF-16 units into it.
pub(super) fn position(text: &Text, offset: usize, utf8: bool) -> Value {
    let line = text.line_of(offset);
    let start = text.line_range(line).start;
    let character = if utf8 {
        offset - start
    } else {
        text.utf16_of(offset) - text.utf16_of(start)
    };
    json!({ "line": line, "character": character })
}

/// The offset a server's position names. One past the end of a line or of the text
/// means that end, and one within a character the character's start.
pub(super) fn offset(text: &Text, position: &Value, utf8: bool) -> Option<usize> {
    let number = |name: &str| usize::try_from(position.get(name)?.as_u64()?).ok();
    Some(text.offset_at(number("line")?, number("character")?, utf8))
}

/// The `contentChanges` that make a server's copy of `before` into the text after
/// `changes`. They are given from the last to the first, so that each range is
/// right in the text the earlier ones leave.
pub(super) fn content_changes(before: &Text, changes: &ChangeSet, utf8: bool) -> Vec<Value> {
    let edits = changes.edits().iter().rev();
    let ranged = edits.map(|edit| {
        let start = position(before, edit.start, utf8);
        let end = position(before, edit.end, utf8);
        json!({ "range": { "start": start, "end": end }, "text": sent(&edit.text) })
    });
    ranged.collect()
}

pub(super) fn uri(path: &Path) -> String {
    let mut uri = "file://".to_owned();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// The path a `file` URI names.
pub(super) fn path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = rest.bytes();
    let mut path = Vec::with_capacity(rest.len());
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            path.push(byte);
            continue;
        }
        let digit = |byte: u8| char::from(byte).to_digit(16);
        let high = digit(bytes.next()?)?;
        let low = digit(bytes.next()?)?;
        path.push(u8::try_from(high * 16 + low).ok()?);
    }
    Some(OsString::from_vec(path).into())
}

#[cfg(test)]
mod tests {
    use vyne_core::Edit;

    use super::*;

    /// Applies content changes in turn, as a server does, knowing only the protocol.
    fn apply(mut text: String, changes: &[Value], utf8: bool) -> String {
        let at = |text: &str, position: &Value| {
            let line = position["line"].as_u64().unwrap() as usize;
            let mut units = position["character"].as_u64().unwrap() as usize;
            let mut offset: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
            for next in text[offset..].chars() {
                if units == 0 {
                    break;
                }
                units -= if utf8 {
                    next.len_utf8()
                } else {
                    next.len_utf16()
                };
                offset += next.len_utf8();
            }
            assert_eq!(units, 0);
            offset
        };
        for change in changes {
            let range = &change["range"];
            let (start, end) = (at(&text, &range["start"]), at(&text, &range["end"]));
            text.replace_range(start..end, change["text"].as_str().unwrap());
        }
        text
    }

    #[test]
    fn changes_sent_make_a_server_copy_equal_to_the_text() {
        const PIECES: [&str; 8] = ["a", "bc", "é", "€", "😀", "\n", "\r", "\r\n"];
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut below = move |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound as u64) as usize
        };
        for utf8 in [true, false] {
            let mut text = Text::from("one\ntwo 😀\n\nlast");
            let mut copy = whole(&text);
            for _ in 0..2000 {
                // A few edits apart from one another, as one change may make.
                let mut edits = Vec::new();
                let mut from = 0;
                for _ in 0..=below(3) {
                    if from > text.len() {
                        break;
                    }
                    let at = from + below(text.len() - from + 1);
                    let start = text.floor_char_boundary(at).max(from);
                    if !text.is_char_boundary(start) {
                        break;
                    }
                    let end = text.floor_char_boundary(start + below(6)).max(start);
                    let new: String = (0..below(4)).map(|_| PIECES[below(8)]).collect();
                    edits.push(Edit::new(start..end, new));
                    from = end + 1;
                }
                let changes = ChangeSet::new(edits).unwrap();
                let sent = content_changes(&text, &changes, utf8);
                changes.apply(&mut text).unwrap();
                copy = apply(copy, &sent, utf8);
                assert_eq!(copy, whole(&text));
                let at = text.floor_char_boundary(below(text.len() + 1));
                assert_eq!(offset(&text, &position(&text, at, utf8), utf8), Some(at));
            }
        }
    }

    #[test]
    fn a_uri_names_the_path_it_was_made_of() {
        let named = Path::new("/a b/é#?%.rs");
        assert_eq!(uri(named), "file:///a%20b/%C3%A9%23%3F%25.rs");
        assert_eq!(path(&uri(named)).as_deref(), Some(named));
        assert_eq!(path("untitled:1"), None);
        assert_eq!(path("file:///a%2"), None);
    }
}
