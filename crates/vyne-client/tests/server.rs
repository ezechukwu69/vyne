//! The client against a server, with everything but the window: what is typed is
//! named, sent, and what comes back is turned into what would be drawn.

use std::fs;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use vyne_client::connection::{Connection, Incoming, capabilities};
use vyne_client::keys::{self, Pressed};
use vyne_client::layout;
use vyne_client::look::Palette;
use vyne_client::model::Model;
use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage, Value};
use vyne_server::{Options, Server};

/// Generous, so that a slow machine does not fail a test.
const LIMIT: Duration = Duration::from_secs(30);

/// A file of a test's own, removed afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str, contents: &str) -> Self {
        let name = format!("vyne-client-t-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, contents).unwrap();
        // The temporary directory may itself be reached through a link.
        Self(fs::canonicalize(path).unwrap())
    }

    fn path(&self) -> String {
        self.0.to_str().unwrap().to_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The window's connection and what it has been told.
struct Window {
    connection: Connection,
    incoming: mpsc::Receiver<Incoming>,
    model: Model,
}

impl Window {
    fn attach(server: &Server, attach: Attach) -> Self {
        let (ours, theirs) = UnixStream::pair().unwrap();
        server.connect(theirs).unwrap();
        let (send, incoming) = mpsc::channel();
        let deliver = move |message| send.send(message).is_ok();
        let connection = Connection::open(ours, attach, capabilities(), deliver).unwrap();
        let mut window = Self {
            connection,
            incoming,
            model: Model::default(),
        };
        window.settle();
        window
    }

    fn until(&mut self, done: impl Fn(&Model, u64) -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done(&self.model, self.connection.sent()) {
            let left = deadline.saturating_duration_since(Instant::now());
            let next = self.incoming.recv_timeout(left).unwrap_or_else(|error| {
                panic!("{error}: {:?}", self.model);
            });
            self.model.apply(next);
        }
    }

    fn settle(&mut self) {
        self.until(|model, sent| model.settled(sent));
    }

    fn send(&mut self, request: Request) {
        self.connection.send(request);
        self.settle();
    }

    /// Presses a key as the window system would report it.
    fn press(&mut self, pressed: Pressed<'_>) {
        let key = keys::name(pressed).unwrap();
        self.send(Request::Key { key });
    }

    fn control(&mut self, key: &str) {
        self.press(Pressed {
            key,
            control: true,
            ..Pressed::default()
        });
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let typed = c.to_string();
            self.press(Pressed {
                key: if c == ' ' { "space" } else { "" },
                typed: Some(&typed),
                ..Pressed::default()
            });
        }
    }

    /// The text of the rows that would be drawn.
    fn rows(&self) -> Vec<String> {
        let view = self.model.view.as_ref().unwrap();
        let window = view.root.focused_window().unwrap();
        layout::rows(window)
            .into_iter()
            .map(|row| row.text)
            .collect()
    }
}

fn server() -> Server {
    Server::start(Options::default()).unwrap()
}

#[test]
fn the_server_sends_every_face_and_setting_the_window_draws_with() {
    let server = server();
    let window = Window::attach(&server, Attach::New);
    let style = &window.model.style;
    let themes = [style.light.as_ref(), style.dark.as_ref()];
    for theme in themes.map(Option::unwrap) {
        for face in [
            "bg",
            "surface",
            "raised",
            "current-line",
            "selection",
            "border",
            "text",
            "muted",
            "subtle",
            "accent",
            "cursor",
            "menu",
            "menu-selected",
            "prompt",
            "key",
            "error",
            "warning",
            "isearch",
            "lazy-highlight",
        ] {
            assert!(theme.faces.contains_key(face), "{}: {face}", theme.name);
        }
    }
    for setting in [
        "font-family",
        "interface-font-family",
        "font-size",
        "line-height",
        "ligatures",
        "spacing",
        "border-width",
        "status-line-height",
        "message-area-height",
        "menu-row-height",
        "font-weight",
        "font-fallbacks",
        "font-features",
        "interface-font-size",
        "text-rendering",
        "text-scale",
        "cursor-shape",
        "window-padding",
        "margin-width",
        "title-bar",
        "scrollbar",
        "wrap",
        "prompt-position",
        "window-opacity",
        "window-blur",
        "window-width",
        "window-height",
        "cursor-blink",
        "show-whitespace",
        "indent-guides",
        "scroll-margin",
        "which-key",
        "which-key-delay",
    ] {
        assert!(style.settings.contains_key(setting), "{setting}");
    }
    let palette = |dark| Palette::new(style, dark);
    assert_ne!(palette(false).base(), palette(true).base());
    assert_eq!(
        style.settings.get("font-size"),
        Some(&Value::Integer(palette(true).metrics().font_size as i64))
    );
}

#[test]
fn the_margin_is_widened_to_fit_the_signs_set() {
    let margin = |scheme: &str| {
        let server = Server::start(Options {
            scheme: Some(scheme.to_owned()),
            ..Options::default()
        })
        .unwrap();
        let window = Window::attach(&server, Attach::New);
        let style = &window.model.style;
        Palette::new(style, false).metrics().margin
    };
    assert_eq!(margin("(set-setting! 'margin-width 5)"), 5);
    // The signs it starts with are a column wide.
    assert_eq!(margin("(set-setting! 'margin-width 0)"), 2);
    assert_eq!(
        margin("(set-setting! 'margin-width 1) (set-setting! 'diagnostic-error-sign \"!!\")"),
        3
    );
    let none = "(set-setting! 'margin-width 0)
        (set-setting! 'diagnostic-error-sign \"\") (set-setting! 'diagnostic-warning-sign \"\")
        (set-setting! 'diagnostic-info-sign \"\") (set-setting! 'diagnostic-hint-sign \"\")";
    assert_eq!(margin(none), 0);
}

#[test]
fn what_is_typed_is_edited_drawn_and_saved() {
    let file = Scratch::new("edit", "one\ntwo\n");
    let server = server();
    let mut window = Window::attach(&server, Attach::New);
    window.send(Request::Resize { rows: 10 });
    window.send(Request::Open { path: file.path() });
    assert_eq!(window.rows(), ["one", "two", ""]);

    window.control("e");
    window.type_text(" more!");
    assert_eq!(window.rows(), ["one more!", "two", ""]);

    // Select the second line and see it marked.
    window.control("n");
    window.control("a");
    window.control("space");
    window.control("e");
    let view = window.model.view.as_ref().unwrap();
    let rows = layout::rows(view.root.focused_window().unwrap());
    assert_eq!(rows[1].marks.len(), 1);
    assert_eq!(rows[1].marks[0].face, layout::SELECTION);
    assert_eq!(rows[1].marks[0].range, 0..3);

    // A prompt comes with candidates, and goes.
    window.press(Pressed {
        key: "x",
        meta: true,
        ..Pressed::default()
    });
    let prompt = |window: &Window| window.model.view.as_ref().unwrap().prompt.clone();
    assert!(!prompt(&window).unwrap().candidates.is_empty());
    window.control("g");
    assert_eq!(prompt(&window), None);

    window.control("x");
    window.control("s");
    // The file may still be being written when the view says the key was taken.
    window.until(|model, _| {
        let view = model.view.as_ref().unwrap();
        view.message.as_deref().is_some_and(|m| m.contains("Wrote"))
    });
    assert_eq!(fs::read_to_string(&file.0).unwrap(), "one more!\ntwo\n");
}

#[test]
fn the_window_follows_another_client_and_keeps_its_session() {
    let file = Scratch::new("shared", "shared\n");
    let server = server();
    let mut window = Window::attach(&server, Attach::New);
    window.send(Request::Open { path: file.path() });

    let (ours, theirs) = UnixStream::pair().unwrap();
    server.connect(theirs).unwrap();
    let mut other = Client::greet(ours, Attach::New, Capabilities::default()).unwrap();
    other.send(Request::Open { path: file.path() }).unwrap();
    // Its view shows the file once it has been read.
    loop {
        if let ServerMessage::View(view) = other.receive(LIMIT).unwrap()
            && view.root.focused_window().unwrap().lines[0].text == "shared"
        {
            break;
        }
    }
    other
        .send(Request::Text {
            text: "also ".to_owned(),
        })
        .unwrap();
    window.until(|model, _| {
        let view = model.view.as_ref().unwrap();
        view.root.focused_window().unwrap().lines[0].text == "also shared"
    });

    // Leaving keeps the session, which a new window can take up.
    let session = window.connection.session();
    drop(window);
    let again = Window::attach(&server, Attach::Session(session));
    assert_eq!(again.connection.session(), session);
    assert_eq!(again.rows(), ["also shared", ""]);
}

#[test]
fn the_window_is_told_when_the_server_closes_the_connection() {
    let server = server();
    let mut window = Window::attach(&server, Attach::New);
    for key in ["x", "c"] {
        let key = keys::name(Pressed {
            key,
            control: true,
            ..Pressed::default()
        });
        window.connection.send(Request::Key { key: key.unwrap() });
    }
    window.until(|model, _| model.closed.is_some());
    assert_eq!(window.model.closed.as_deref(), Some("detached"));
}
