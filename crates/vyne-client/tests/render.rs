//! A renderer other than the window's, driven by the same loop against a server: it
//! draws frames as lines of characters.

use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use vyne_client::connection::{Connection, capabilities};
use vyne_client::{Event, Frame, Frontend, Renderer, Space, drive};
use vyne_protocol::Attach;
use vyne_server::{Options, Server};

/// Generous, so that a slow machine does not fail a test.
const LIMIT: Duration = Duration::from_secs(30);

/// Sends each screen it draws to the test.
struct Characters(mpsc::Sender<String>);

impl Renderer for Characters {
    type Drawn = ();

    fn space(&self) -> Space {
        Space {
            columns: 100.,
            inside: 98.,
            icon: 2.,
            hint_rows: 8,
        }
    }

    fn rows(&self) -> u32 {
        5
    }

    fn draw(&mut self, _: &Frontend, frame: Frame<'_>) {
        let mut lines = Vec::new();
        let panes = frame.panes.as_ref();
        for pane in panes.map_or_else(Vec::new, |panes| panes.windows()) {
            let (text, status) = (&pane.text, &pane.status);
            for row in text.rows(false) {
                lines.push(format!("{} {}", text.number(&row), row.text));
            }
            let focus = if status.focused { "--" } else { "  " };
            let id = text.window.id;
            // The first on the right says where the cursor is.
            let position = status.segments.iter().find(|one| one.right);
            let position = position.map_or("", |one| &one.text);
            lines.push(format!("{focus} {} {position} #{id}", status.name));
        }
        if let Some(prompt) = &frame.prompt {
            lines.push(format!(
                "{} {}{}",
                prompt.count, prompt.label, prompt.input.text
            ));
            for candidate in &prompt.candidates {
                let mark = if candidate.chosen { '>' } else { ' ' };
                lines.push(format!("{mark} {}", candidate.name));
            }
        }
        if let Some(menu) = frame.menu {
            lines.push(format!("menu {}", menu.title));
        }
        if let Some(hints) = &frame.hints {
            for hint in hints.columns.iter().flat_map(|column| column.iter()) {
                lines.push(format!("hint {}", hint.key));
            }
        }
        for words in frame.messages.iter().flatten() {
            lines.push(words.text.clone());
        }
        // The test may have seen what it was looking for.
        let _ = self.0.send(lines.join("\n"));
    }
}

#[track_caller]
fn seen(screens: &mpsc::Receiver<String>, wanted: &str) -> String {
    let deadline = Instant::now() + LIMIT;
    let mut last = String::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match screens.recv_timeout(left) {
            Ok(screen) if screen.contains(wanted) => return screen,
            Ok(screen) => last = screen,
            Err(error) => panic!("{error} waiting for {wanted:?}; last:\n{last}"),
        }
    }
}

fn key(key: &str, control: bool, meta: bool) -> Event {
    let typed = (!control && !meta).then(|| key.to_owned());
    Event::Key {
        key: key.to_owned(),
        typed,
        control,
        meta,
        shift: false,
        repeat: false,
    }
}

/// A command is said to be waited for only once it has been for a while, so that one
/// done at once, as a click's hooks are, changes nothing on the way.
#[test]
fn a_command_is_said_to_be_waited_for_only_after_a_while() {
    let init = std::env::temp_dir().join(format!("vyne-slow-{}.scm", std::process::id()));
    let spin = "(define-command \"spin\" \"test\" \"Never end.\" \"(spin cx)\"
                    (lambda (cx) (let loop () (loop))))
                (bind-key \"C-t\" \"spin\")";
    std::fs::write(&init, spin).unwrap();
    let server = Server::start(Options {
        init: Some(init.clone()),
        ..Options::default()
    })
    .unwrap();
    let (ours, theirs) = UnixStream::pair().unwrap();
    server.connect(theirs).unwrap();
    let (send, events) = mpsc::channel();
    let from_server = send.clone();
    let connection = Connection::open(ours, Attach::New, capabilities(), move |incoming| {
        from_server.send(Event::Server(incoming)).is_ok()
    })
    .unwrap();
    let (draw, screens) = mpsc::channel();
    let running = thread::spawn(move || {
        let mut frontend = Frontend::new(connection);
        drive(&mut frontend, &mut Characters(draw), &events)
    });
    seen(&screens, "-- *scratch* 1:1");
    let asked = Instant::now();
    send.send(key("t", true, false)).unwrap();
    seen(&screens, "waiting for spin");
    assert!(asked.elapsed() >= Duration::from_millis(200));
    send.send(key("g", true, false)).unwrap();
    seen(&screens, "Quit");
    // Leaves the session, which ends the loop.
    for name in ["x", "c"] {
        send.send(key(name, true, false)).unwrap();
    }
    drop(send);
    running.join().unwrap();
    let _ = std::fs::remove_file(init);
}

#[test]
fn another_renderer_draws_what_the_server_says_and_sends_what_happens() {
    let server = Server::start(Options::default()).unwrap();
    let (ours, theirs) = UnixStream::pair().unwrap();
    server.connect(theirs).unwrap();
    let (send, events) = mpsc::channel();
    let from_server = send.clone();
    let connection = Connection::open(ours, Attach::New, capabilities(), move |incoming| {
        from_server.send(Event::Server(incoming)).is_ok()
    })
    .unwrap();
    let (draw, screens) = mpsc::channel();
    let running = thread::spawn(move || {
        let mut frontend = Frontend::new(connection);
        drive(&mut frontend, &mut Characters(draw), &events)
    });

    seen(&screens, "-- *scratch* 1:1");
    send.send(Event::Text("hello".to_owned())).unwrap();
    seen(&screens, "   1 hello");
    send.send(Event::Compose("wor".to_owned())).unwrap();
    send.send(Event::Text("world".to_owned())).unwrap();
    seen(&screens, "   1 helloworld");
    send.send(Event::Paste("a\r\nb".to_owned())).unwrap();
    seen(&screens, "   2 b");
    // Two windows, each drawn with its line beneath it.
    for (name, control) in [("x", true), ("2", false)] {
        send.send(key(name, control, false)).unwrap();
    }
    let screen = seen(&screens, "   *scratch* 2:2");
    assert_eq!(screen.matches("   1 helloworld").count(), 2, "{screen}");
    let marked = |start: &str| -> u64 {
        let line = screen.lines().find(|line| line.starts_with(start));
        let id = line.and_then(|line| line.rsplit_once('#'));
        id.expect("a status line").1.parse().unwrap()
    };
    let (top, bottom) = (marked("-- "), marked("   *scratch*"));
    // A click moves the keyboard, and the wheel moves only the window under it.
    send.send(Event::Focus(bottom)).unwrap();
    seen(&screens, &format!("-- *scratch* 2:2 #{bottom}"));
    send.send(Event::Scroll {
        window: Some(top),
        lines: 1.,
    })
    .unwrap();
    seen(
        &screens,
        &format!("   2 b\n   *scratch* 2:2 #{top}\n   1 helloworlda\n   2 b"),
    );
    send.send(key("x", false, true)).unwrap();
    seen(&screens, "M-x");
    send.send(key("g", true, false)).unwrap();
    // What can follow a prefix comes after the delay, with nothing more happening.
    send.send(key("x", true, false)).unwrap();
    seen(&screens, "hint C-c");
    send.send(key("c", true, false)).unwrap();
    drop(send);
    let why = running.join().unwrap();
    assert_eq!(why.as_deref(), Some("detached"));
}
