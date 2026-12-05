//! Reverting a buffer: reading its file again and putting what it holds in place of
//! the text. See `docs/features/buffers.md`.

use super::{BufferId, Editor, Effect, Loaded, RequestId, SessionId, report};
use crate::buffer::{Origin, Transaction, Version};
use crate::change::{ChangeSet, Edit};
use crate::editorconfig::formatted;
use crate::history::Author;
use crate::selection::Selection;
use crate::text::Text;

/// A file being read to take the place of a buffer's text.
pub(super) struct Reverting {
    session: SessionId,
    buffer: BufferId,
    /// The text as it was when this was asked for, which is all it may replace.
    version: Version,
}

/// The one change that makes `old` into `new`, between what they begin and end alike
/// with, or nothing if they are the same.
pub(super) fn difference(old: &str, new: &str) -> Option<Edit> {
    if old == new {
        return None;
    }
    // Bytes alike may end partway into a character, which the whole of is changed.
    let alike = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b);
    let start = old.floor_char_boundary(alike.count());
    let ends = old[start..].bytes().rev().zip(new[start..].bytes().rev());
    let ends = ends.take_while(|(a, b)| a == b).count();
    let end = old.ceil_char_boundary(old.len() - ends);
    let kept = old.len() - end;
    let text = new[start..new.len() - kept].to_owned();
    Some(Edit { start, end, text })
}

/// The same line and column in another text, or the nearest there is.
fn alike(old: &Text, new: &Text, at: usize) -> usize {
    let line = old.line_of(at);
    let column = at - old.line_range(line).start;
    let range = new.line_range(line.min(new.line_count() - 1));
    new.floor_char_boundary((range.start + column).min(range.end))
}

impl Editor {
    /// Reads the file of a buffer again, which [`Editor::reverted`] is then given.
    pub(super) fn revert_file(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        effects: &mut Vec<Effect>,
    ) {
        let Some(open) = self.buffers.get(&buffer) else {
            return;
        };
        let refused = |text: &str| Effect::Message {
            session,
            text: text.to_owned(),
        };
        let Some(path) = open.path.clone() else {
            return effects.push(refused("This buffer visits no file"));
        };
        if open.writing.is_some() {
            return effects.push(refused("The buffer is being saved"));
        }
        let reverting = Reverting {
            session,
            buffer,
            version: open.buffer.version(),
        };
        self.next_request += 1;
        let request = RequestId(self.next_request);
        self.reverting.insert(request, reverting);
        effects.push(Effect::ReadFile { request, path });
    }

    /// Puts what was read in place of the text, as one change that can be undone.
    /// The buffer is then as saved. Nothing is done to a text changed meanwhile.
    pub(super) fn reverted(
        &mut self,
        reverting: Reverting,
        result: Result<Loaded, String>,
        effects: &mut Vec<Effect>,
    ) {
        let Reverting {
            session,
            buffer,
            version,
        } = reverting;
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return;
        };
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let name = open.name.clone();
        let said = |text: String| Effect::Message { session, text };
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                return effects.push(said(format!("cannot revert {name}: {error}")));
            }
        };
        // It may have been written under another name meanwhile.
        if open.path.as_ref() != Some(&loaded.path) {
            let text = format!("{name} now visits another file; revert it again");
            return effects.push(said(text));
        }
        let Some(file) = loaded.file else {
            let text = format!("The file of {name} is gone; its text is left");
            return effects.push(said(text));
        };
        if open.buffer.version() != version || open.writing.is_some() {
            let text = format!("{name} changed while its file was read; revert it again");
            return effects.push(said(text));
        }
        open.file_settings = loaded.settings;
        let old = open.buffer.text().clone();
        if let Some(edit) = difference(&old.to_string(), &file.text.to_string()) {
            let changes = ChangeSet::new(vec![edit]).expect("one change");
            // The cursor of the window that asked keeps its line and column.
            let window = &mut state.window;
            let view = (window.buffer == buffer).then_some(window.view);
            let head = view.and_then(|view| open.buffer.selection(view));
            let head = head.map(|selection| selection.primary().head);
            let origin = Origin::from(Author::User(state.user)).via("revert-buffer");
            let transaction = Transaction {
                view,
                selection: head.map(|head| Selection::cursor(alike(&old, &file.text, head))),
                ..Transaction::new(version, changes, origin)
            };
            match open.buffer.apply(transaction) {
                Ok(applied) => {
                    if view.is_some() {
                        window.mark_active = false;
                    }
                    report(buffer, applied, effects);
                }
                Err(error) => {
                    return effects.push(said(format!("cannot revert {name}: {error}")));
                }
            }
        }
        open.buffer
            .set_format(formatted(file.format, &open.file_settings));
        open.buffer.mark_saved(&open.buffer.snapshot());
        open.stamp = Some(file.stamp);
        effects.push(said(format!("Reverted {name}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_difference_of_two_texts_is_one_change_on_whole_characters() {
        for (old, new) in [
            ("abc", "abc"),
            ("", "a"),
            ("a", ""),
            ("one two", "one 2 two"),
            ("aaaa", "aa"),
            ("aa", "aaaa"),
            ("x é y", "x è y"),
            ("é", "ĩ"),
            ("日本", "本"),
        ] {
            let mut made = old.to_owned();
            if let Some(Edit { start, end, text }) = difference(old, new) {
                made.replace_range(start..end, &text);
            }
            assert_eq!(made, new, "{old:?}");
        }
    }
}
