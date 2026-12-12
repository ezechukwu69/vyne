//! What the window has been told, kept for drawing. A later view replaces an earlier
//! one entirely, so only the latest is kept.

use std::collections::BTreeMap;

use vyne_protocol::{CloseReason, ServerMessage, Style, Surface, View};

use crate::connection::Incoming;

#[derive(Debug, Default)]
pub struct Model {
    pub view: Option<View>,
    pub style: Style,
    /// The latest tree of each surface a window shows, by [`Surface::id`].
    pub surfaces: BTreeMap<u64, Surface>,
    /// A request that could not be carried out, until the next one.
    pub error: Option<String>,
    /// Why there is no connection any more.
    pub closed: Option<String>,
    /// Whether the server kept the session when it closed the connection, so that
    /// a client can attach to it again.
    pub resumable: bool,
}

impl Model {
    pub fn apply(&mut self, incoming: Incoming) {
        let message = match incoming {
            Incoming::Message(message) => *message,
            Incoming::Lost(why) => {
                // The server's own account of the end comes first and is kept.
                self.closed
                    .get_or_insert_with(|| format!("disconnected: {why}"));
                return;
            }
        };
        match message {
            ServerMessage::View(view) => self.view = Some(*view),
            ServerMessage::Style(style) => self.style = *style,
            ServerMessage::Surface(surface) => {
                self.surfaces.insert(surface.id, *surface);
            }
            ServerMessage::Dropped { surface } => {
                self.surfaces.remove(&surface);
            }
            ServerMessage::Error { text, .. } => self.error = Some(text),
            ServerMessage::Closed { reason } => {
                self.resumable = matches!(reason, CloseReason::Detached | CloseReason::Replaced);
                self.closed = Some(match reason {
                    CloseReason::Detached => "detached".to_owned(),
                    CloseReason::Replaced => "another client took the session".to_owned(),
                    CloseReason::Ended => "session ended".to_owned(),
                    CloseReason::Stopping => "the server is stopping".to_owned(),
                    CloseReason::Refused(why) => format!("disconnected: {why}"),
                });
            }
            // The message area draws what the view says it shows, which a client
            // that attaches later is told too. The welcome came before.
            ServerMessage::Message { .. } | ServerMessage::Welcome { .. } => {}
            // For the frontend, which has taken them before.
            ServerMessage::Outside { .. }
            | ServerMessage::SetClipboard { .. }
            | ServerMessage::ReadClipboard { .. }
            | ServerMessage::OpenWindow { .. } => {}
        }
    }

    /// Whether request number `sent` and everything before it has had its effect, as
    /// far as can be known (`docs/features/protocol.md`).
    pub fn settled(&self, sent: u64) -> bool {
        self.view.as_ref().is_some_and(|view| {
            view.seen >= sent
                && view.running.is_none()
                && view.opening.is_none()
                && view.prompt.as_ref().is_none_or(|prompt| !prompt.loading)
                && view.search.as_ref().is_none_or(|search| {
                    let counts = !search.query.is_empty() && search.error.is_none();
                    !search.pending && (!counts || search.total.is_some())
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(model: &mut Model, message: ServerMessage) {
        model.apply(Incoming::Message(Box::new(message)));
    }

    #[test]
    fn the_end_of_a_connection_is_told_as_the_server_told_it() {
        let mut model = Model::default();
        said(
            &mut model,
            ServerMessage::Closed {
                reason: CloseReason::Replaced,
            },
        );
        model.apply(Incoming::Lost("gone".to_owned()));
        assert_eq!(
            model.closed.as_deref(),
            Some("another client took the session")
        );
        let mut model = Model::default();
        model.apply(Incoming::Lost("gone".to_owned()));
        assert_eq!(model.closed.as_deref(), Some("disconnected: gone"));
    }

    #[test]
    fn errors_and_styles_are_kept() {
        let mut model = Model::default();
        said(
            &mut model,
            ServerMessage::Error {
                seq: Some(2),
                text: "not a key".to_owned(),
            },
        );
        assert_eq!(model.error.as_deref(), Some("not a key"));
        let mut style = Style::default();
        style
            .settings
            .insert("font-size".to_owned(), vyne_protocol::Value::Integer(9));
        said(&mut model, ServerMessage::Style(Box::new(style.clone())));
        assert_eq!(model.style, style);
        assert!(!model.settled(1));
    }
}
