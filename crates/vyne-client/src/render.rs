//! The seam between a client and what draws it.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Instant;

use crate::frame::{Frame, Space};
use crate::frontend::{Clipboard, Event, Frontend};
use crate::status::Words;

/// Draws frames. What the client does is the same whatever implements this.
pub trait Renderer {
    /// What drawing a frame gives: nothing for a renderer that puts it on a screen
    /// itself, or what a toolkit that draws by itself is to be handed.
    type Drawn;

    /// How much room there is.
    fn space(&self) -> Space;

    /// How many lines of text fit.
    fn rows(&self) -> u32;

    /// Words of the renderer's own for the message area.
    fn notices(&self) -> Vec<Words> {
        Vec::new()
    }

    /// Answers what the server asked of the clipboard, which only the renderer can
    /// reach: the events to hand back, such as [`Event::Clipboard`] for a read. By
    /// default nothing is held, and every read is answered with no text. [`drive`]
    /// calls it.
    fn clipboard(&mut self, asked: Vec<Clipboard>) -> Vec<Event> {
        asked
            .into_iter()
            .filter_map(|ask| match ask {
                Clipboard::Read(id) => Some(Event::Clipboard { id, text: None }),
                Clipboard::Write(_) => None,
            })
            .collect()
    }

    fn draw(&mut self, frontend: &Frontend, frame: Frame<'_>) -> Self::Drawn;
}

/// The render loop of a renderer that draws to a screen itself: it draws, waits for
/// the next event or the next thing due, and goes round again. The renderer's input
/// and the connection both send their events to `events`.
///
/// Returns why the connection ended, or `None` once nothing can send events.
pub fn drive<R: Renderer<Drawn = ()>>(
    frontend: &mut Frontend,
    renderer: &mut R,
    events: &Receiver<Event>,
) -> Option<String> {
    loop {
        // Looked at each round, since a renderer's size may change with any event.
        frontend.handle(Event::Resize(renderer.rows()), Instant::now());
        let frame = frontend.frame(renderer.space(), renderer.notices());
        renderer.draw(frontend, frame);
        let first = match frontend.deadline() {
            Some(at) => events.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => events.recv().map_err(RecvTimeoutError::from),
        };
        match first {
            Ok(first) => {
                frontend.handle(first, Instant::now());
                // Whatever else has come is taken too, so that only the latest view is
                // drawn.
                while let Ok(next) = events.try_recv() {
                    frontend.handle(next, Instant::now());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
        for answer in renderer.clipboard(frontend.take_clipboard()) {
            frontend.handle(answer, Instant::now());
        }
        frontend.tick(Instant::now());
        if let Some(why) = frontend.closed() {
            return Some(why.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bare;

    impl Renderer for Bare {
        type Drawn = ();

        fn space(&self) -> Space {
            unreachable!("only the clipboard hook is called")
        }

        fn rows(&self) -> u32 {
            0
        }

        fn draw(&mut self, _: &Frontend, _: Frame<'_>) {}
    }

    #[test]
    fn a_renderer_without_a_clipboard_answers_reads_with_no_text() {
        let asked = vec![Clipboard::Write("yanked".to_owned()), Clipboard::Read(7)];
        let answers = Bare.clipboard(asked);
        assert!(matches!(
            answers.as_slice(),
            [Event::Clipboard { id: 7, text: None }]
        ));
    }
}
