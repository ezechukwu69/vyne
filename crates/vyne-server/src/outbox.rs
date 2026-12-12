//! What waits to be sent to one client, so that the core never waits for a client.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use vyne_protocol::{CloseReason, ServerMessage};

/// How many messages besides the view wait for a client that is not reading. Older
/// ones are dropped.
const WAITING: usize = 1000;

#[derive(Default)]
struct State {
    queue: VecDeque<ServerMessage>,
    /// No more will be added.
    closed: bool,
    /// Everything has been sent, or never will be.
    done: bool,
}

#[derive(Default)]
pub struct Outbox {
    state: Mutex<State>,
    changed: Condvar,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, message: ServerMessage) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        let is_view = |message: &ServerMessage| matches!(message, ServerMessage::View(_));
        let is_style = |message: &ServerMessage| matches!(message, ServerMessage::Style(_));
        if is_style(&message)
            && let Some(waiting) = state.queue.iter_mut().find(|waiting| is_style(waiting))
        {
            // It takes the older one's place, ahead of whatever came to need it.
            *waiting = message;
            self.changed.notify_all();
            return;
        }
        // A surface's tree is the latest word on its id: it takes the place of an
        // older one, so that a flood of updates costs one message.
        if let ServerMessage::Surface(new) = &message
            && let Some(waiting) = state
                .queue
                .iter_mut()
                .find(|waiting| matches!(waiting, ServerMessage::Surface(old) if old.id == new.id))
        {
            *waiting = message;
            self.changed.notify_all();
            return;
        }
        // A view, a style or a surface is the latest word on what it covers, and is never
        // dropped for want of room.
        let kept = |message: &ServerMessage| {
            is_view(message) || is_style(message) || matches!(message, ServerMessage::Surface(_))
        };
        if is_view(&message) {
            // An older view says nothing the new one does not.
            state.queue.retain(|waiting| !is_view(waiting));
        } else if !is_style(&message)
            && state.queue.iter().filter(|m| !kept(m)).count() >= WAITING
            && let Some(oldest) = state.queue.iter().position(|m| !kept(m))
        {
            state.queue.remove(oldest);
        }
        state.queue.push_back(message);
        self.changed.notify_all();
    }

    /// Adds the last message.
    pub fn close(&self, reason: CloseReason) {
        let mut state = self.lock();
        if !state.closed {
            state.queue.push_back(ServerMessage::Closed { reason });
            state.closed = true;
            self.changed.notify_all();
        }
    }

    /// Adds nothing more, for a client that has said all it will. What waits is
    /// still sent, if it will take it.
    pub fn finish(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    /// Drops what waits, for a connection that nothing can be sent on.
    pub fn abandon(&self) {
        let mut state = self.lock();
        state.queue.clear();
        state.closed = true;
        self.changed.notify_all();
    }

    /// The next message to send, once there is one. `None` after the last.
    pub fn next(&self) -> Option<ServerMessage> {
        let mut state = self.lock();
        while state.queue.is_empty() && !state.closed {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.queue.pop_front()
    }

    /// Says that sending is over.
    pub fn done(&self) {
        self.lock().done = true;
        self.changed.notify_all();
    }

    /// Waits a while for sending to be over.
    pub fn wait_until_done(&self, patience: Duration) {
        let state = self.lock();
        let _ = self
            .changed
            .wait_timeout_while(state, patience, |state| !state.done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(message: &ServerMessage) -> String {
        match message {
            ServerMessage::Message { text } => text.clone(),
            ServerMessage::View(view) => format!("view {}", view.seen),
            other => format!("{other:?}"),
        }
    }

    fn view(seen: u64) -> ServerMessage {
        use vyne_protocol::{Element, Position, TextWindow, View};
        let window = TextWindow {
            surface: None,
            terminal: None,
            id: 0,
            rows: 0,
            buffer: 0,
            name: String::new(),
            modified: false,
            revision: 0,
            first_line: 0,
            line_count: 1,
            lines: Vec::new(),
            cursor: Position::default(),
            selections: Vec::new(),
            selected: 0,
            focused: true,
            offset: 0,
            highlights: Vec::new(),
            font_lock: Vec::new(),
            signs: Vec::new(),
            changes: Vec::new(),
            notes: Vec::new(),
            conceals: Vec::new(),
            popup: None,
            settings: Default::default(),
            modes: Vec::new(),
            status: Vec::new(),
            tabs: Vec::new(),
            tab_status: Vec::new(),
        };
        ServerMessage::View(Box::new(View {
            seen,
            root: Element::Window(window),
            running: None,
            keys: String::new(),
            message: None,
            opening: None,
            prompt: None,
            search: None,
            hints: Vec::new(),
            menu: None,
            documentation: None,
            workspaces: Vec::new(),
            workspace_status: Vec::new(),
            key_row: Vec::new(),
        }))
    }

    fn style(size: i64) -> ServerMessage {
        let mut style = vyne_protocol::Style::default();
        let value = vyne_protocol::Value::Integer(size);
        style.settings.insert("font-size".into(), value);
        ServerMessage::Style(Box::new(style))
    }

    #[test]
    fn only_the_latest_style_waits_where_the_first_did_and_is_never_dropped() {
        let outbox = Outbox::default();
        outbox.push(style(1));
        outbox.push(view(1));
        outbox.push(style(2));
        for number in 0..WAITING + 2 {
            let text = number.to_string();
            outbox.push(ServerMessage::Message { text });
        }
        outbox.push(style(3));
        outbox.finish();
        assert_eq!(outbox.next(), Some(style(3)));
        assert_eq!(outbox.next(), Some(view(1)));
        let rest = drain(&outbox);
        assert_eq!(rest.len(), WAITING);
        assert_eq!(rest[0], "2");
    }

    fn drain(outbox: &Outbox) -> Vec<String> {
        outbox.close(CloseReason::Ended);
        std::iter::from_fn(|| outbox.next())
            .map(|message| text(&message))
            .collect()
    }

    #[test]
    fn a_new_view_replaces_the_one_waiting_and_follows_what_came_before_it() {
        let outbox = Outbox::default();
        let say = |text: &str| ServerMessage::Message { text: text.into() };
        outbox.push(view(1));
        outbox.push(say("a"));
        outbox.push(view(2));
        outbox.push(say("b"));
        outbox.push(view(3));
        assert_eq!(
            drain(&outbox),
            ["a", "b", "view 3", "Closed { reason: Ended }"]
        );
        // Nothing is added after the last.
        outbox.push(say("late"));
        outbox.close(CloseReason::Replaced);
        assert!(outbox.next().is_none());
    }

    #[test]
    fn the_oldest_messages_give_way_to_new_ones() {
        let outbox = Outbox::default();
        outbox.push(view(1));
        for number in 0..WAITING + 3 {
            let text = number.to_string();
            outbox.push(ServerMessage::Message { text });
        }
        let sent = drain(&outbox);
        assert_eq!(sent.len(), WAITING + 2);
        assert_eq!(sent[0], "view 1");
        assert_eq!(sent[1], "3");
        assert_eq!(sent[WAITING], (WAITING + 2).to_string());
    }
}
