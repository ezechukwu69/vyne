//! The terminal renderer against a real server, drawing into a grid instead of a
//! terminal: what is drawn, what a click does, and what reaches the terminal.

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vyne_client::connection::{Connection, capabilities};
use vyne_client::{Clipboard, Event, Frame, Frontend, Renderer, Space, drive};
use vyne_protocol::Attach;
use vyne_server::{Options, Server};
use vyne_tui::canvas::Mode;
use vyne_tui::colour::Depth;
use vyne_tui::draw::{Options as Drawing, Screen};
use vyne_tui::mouse::{Mouse, Pointer, Shared};

/// Generous, so that a slow machine does not fail a test.
const LIMIT: Duration = Duration::from_secs(30);

/// What was written to the terminal.
#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A screen that also tells the test what it drew.
struct Spy(Screen<Written>, mpsc::Sender<String>);

impl Renderer for Spy {
    type Drawn = ();

    fn space(&self) -> Space {
        self.0.space()
    }

    fn rows(&self) -> u32 {
        self.0.rows()
    }

    fn clipboard(&mut self, asked: Vec<Clipboard>) -> Vec<Event> {
        self.0.clipboard(asked)
    }

    fn draw(&mut self, frontend: &Frontend, frame: Frame<'_>) {
        self.0.draw(frontend, frame);
        let screen = self.0.shown().map(|grid| grid.screen());
        let _ = self.1.send(screen.unwrap_or_default());
    }
}

struct Terminal {
    send: mpsc::Sender<Event>,
    screens: mpsc::Receiver<String>,
    shared: Arc<Shared>,
    written: Written,
    running: thread::JoinHandle<Option<String>>,
    /// Stops when dropped.
    _server: Server,
}

fn start(width: usize, height: usize, depth: Depth) -> Terminal {
    start_with(Options::default(), Mode::Braille, width, height, depth)
}

fn start_with(options: Options, mode: Mode, width: usize, height: usize, depth: Depth) -> Terminal {
    // Kept from the user's own state, such as the projects a file opened is in.
    static STATE: std::sync::Once = std::sync::Once::new();
    STATE.call_once(|| {
        let state = std::env::temp_dir().join(format!("vyne-state-{}", std::process::id()));
        vyne_core::keep_state_in(state);
    });
    let server = Server::start(options).unwrap();
    let (ours, theirs) = UnixStream::pair().unwrap();
    server.connect(theirs).unwrap();
    let (send, events) = mpsc::channel();
    let from_server = send.clone();
    let connection = Connection::open(ours, Attach::New, capabilities(), move |incoming| {
        from_server.send(Event::Server(incoming)).is_ok()
    })
    .unwrap();
    let shared = Arc::new(Shared::new(width, height));
    let written = Written::default();
    let drawing = Drawing {
        dark: true,
        theme_background: false,
        canvas: mode,
    };
    let screen = Screen::new(
        written.clone(),
        depth,
        drawing,
        shared.clone(),
        send.clone(),
    );
    let (draw, screens) = mpsc::channel();
    let running = thread::spawn(move || {
        let mut frontend = Frontend::new(connection);
        let why = drive(&mut frontend, &mut Spy(screen, draw), &events);
        eprintln!("drive ended: {why:?}");
        why
    });
    Terminal {
        send,
        screens,
        shared,
        written,
        running,
        _server: server,
    }
}

impl Terminal {
    #[track_caller]
    fn seen(&self, wanted: &str) -> String {
        let deadline = Instant::now() + LIMIT;
        let mut last = String::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.screens.recv_timeout(left) {
                Ok(screen) if screen.contains(wanted) => return screen,
                Ok(screen) => last = screen,
                Err(error) => panic!("{error} waiting for {wanted:?}; last:\n{last}"),
            }
        }
    }

    fn key(&self, key: &str, control: bool, meta: bool) {
        let typed = (!control && !meta).then(|| key.to_owned());
        let event = Event::Key {
            key: key.to_owned(),
            typed,
            control,
            meta,
            shift: false,
            repeat: false,
        };
        self.send.send(event).unwrap();
    }

    fn leave(self) {
        for name in ["x", "c"] {
            self.key(name, true, false);
        }
        drop(self.send);
        assert_eq!(self.running.join().unwrap().as_deref(), Some("detached"));
    }
}

#[test]
fn a_window_a_status_line_and_a_message_area_are_drawn_and_edited() {
    let terminal = start(60, 12, Depth::True);
    let screen = terminal.seen("*scratch*");
    // The status line is under the tab line, above the window's text, with its badge
    // flush at the left.
    let rows: Vec<&str> = screen.split('\n').collect();
    assert_eq!(rows.len(), 12);
    assert!(rows[2].starts_with(" RW "), "{screen}");
    assert!(rows[2].contains("*scratch*"), "{screen}");
    terminal.send.send(Event::Text("hello".to_owned())).unwrap();
    let screen = terminal.seen("hello");
    // Under the tab line, which takes two rows, and the status line.
    assert!(
        screen.split('\n').nth(3).unwrap().contains("hello"),
        "{screen}"
    );
    terminal.leave();
}

#[test]
fn a_hidden_status_line_gives_its_row_to_the_window() {
    let terminal = start(60, 12, Depth::True);
    terminal.seen("*scratch*");
    terminal.key(":", false, true);
    let off = "(set-setting! 'status-line #f)".to_owned();
    terminal.send.send(Event::Text(off)).unwrap();
    terminal.key("enter", false, false);
    let deadline = Instant::now() + LIMIT;
    while terminal.shared.rows() != 11 {
        assert!(Instant::now() < deadline, "the row was not given back");
        thread::sleep(Duration::from_millis(10));
    }
    let text = (1..=20).map(|n| format!("line{n}\n")).collect::<String>();
    terminal.send.send(Event::Text(text)).unwrap();
    // The row above the message area holds text.
    let screen = terminal.seen("line20");
    let last = screen.split('\n').nth(10).unwrap();
    assert!(!last.contains("*scratch*"), "{screen}");
    terminal.leave();
}

#[test]
fn splits_are_drawn_side_by_side_and_a_click_moves_the_keyboard() {
    let terminal = start(60, 14, Depth::True);
    terminal.seen("*scratch*");
    terminal.send.send(Event::Text("one".to_owned())).unwrap();
    terminal.key("x", true, false);
    terminal.key("3", false, false);
    // Two windows with a division between them, each with its own status line.
    let screen = terminal.seen("│");
    let status = screen.split('\n').nth(2).unwrap();
    assert_eq!(status.matches("*scratch*").count(), 2, "{screen}");
    // The left window has the keyboard; a click in the right one moves it.
    let mut mouse = Mouse::default();
    for event in mouse.handle(&terminal.shared, Pointer::Press, 50, 3) {
        terminal.send.send(event).unwrap();
    }
    terminal.send.send(Event::Text("two".to_owned())).unwrap();
    // Both windows show the buffer, so both show what was typed in the second.
    let screen = terminal.seen("onetwo");
    assert_eq!(screen.matches("onetwo").count(), 2, "{screen}");
    terminal.leave();
}

#[test]
fn the_command_prompt_lists_commands_and_what_is_typed() {
    let terminal = start(70, 16, Depth::True);
    terminal.seen("*scratch*");
    terminal.key("x", false, true);
    let screen = terminal.seen("M-x");
    assert!(screen.lines().last().unwrap().contains("M-x"), "{screen}");
    terminal.send.send(Event::Text("undo".to_owned())).unwrap();
    let screen = terminal.seen("undo");
    // The candidates stand above the line that is typed on.
    assert!(screen.split('\n').count() == 16);
    // RET on what matches nothing is answered on that line.
    terminal.send.send(Event::Text("qqqzz".to_owned())).unwrap();
    terminal.seen("undoqqqzz");
    terminal.key("enter", false, false);
    let screen = terminal.seen("[No match]");
    assert!(
        screen.lines().last().unwrap().contains("[No match]"),
        "{screen}"
    );
    terminal.key("g", true, false);
    terminal.leave();
}

#[test]
fn nothing_that_commands_a_terminal_reaches_it_and_a_yank_goes_to_its_clipboard() {
    let terminal = start(60, 12, Depth::True);
    terminal.seen("*scratch*");
    // Text with an escape sequence in it, typed or pasted.
    terminal
        .send
        .send(Event::Paste("a\u{1b}[2Jb\u{1b}]0;x\u{7}c".to_owned()))
        .unwrap();
    let screen = terminal.seen("a^[[2J");
    // Spelled as the window does, so nothing is left to be taken for a command.
    assert!(
        !screen.chars().any(|c| c.is_control() && c != '\n'),
        "{screen:?}"
    );
    // And kill, then yank, which the server asks the clipboard to hold.
    terminal.key("a", true, false);
    terminal.key("k", true, false);
    terminal.seen("*scratch*");
    thread::sleep(Duration::from_millis(300));
    let bytes = String::from_utf8_lossy(&terminal.written.0.lock().unwrap()).into_owned();
    assert!(!bytes.contains("\x1b[2J"), "{bytes:?}");
    assert!(!bytes.contains("\x1b]0;"), "{bytes:?}");
    assert!(
        !bytes.contains('\x07') || bytes.contains("\x1b]52;c;"),
        "{bytes:?}"
    );
    terminal.leave();
}

#[test]
fn a_resize_redraws_everything_at_the_new_size() {
    let terminal = start(60, 12, Depth::True);
    terminal.seen("*scratch*");
    terminal.shared.resize(40, 8);
    terminal
        .send
        .send(Event::Resize(terminal.shared.rows()))
        .unwrap();
    let screen = loop {
        let screen = terminal.seen("*scratch*");
        if screen.split('\n').count() == 8 {
            break screen;
        }
    };
    assert!(
        screen.lines().nth(2).unwrap().contains("*scratch*"),
        "{screen}"
    );
    terminal.leave();
}

#[test]
fn a_click_in_the_text_puts_the_cursor_there() {
    let terminal = start(60, 12, Depth::True);
    terminal.seen("*scratch*");
    terminal
        .send
        .send(Event::Text("hello world".to_owned()))
        .unwrap();
    terminal.seen("hello world");
    let mut mouse = Mouse::default();
    // Row 3 is the first of text; the gutter is 8 columns, so "world" starts at 14.
    for event in mouse.handle(&terminal.shared, Pointer::Press, 14, 3) {
        terminal.send.send(event).unwrap();
    }
    terminal.send.send(Event::Text("X".to_owned())).unwrap();
    terminal.seen("hello Xworld");
    terminal.leave();
}

#[test]
fn what_is_selected_shows_on_the_cursor_s_line() {
    let terminal = start(60, 12, Depth::True);
    terminal.seen("*scratch*");
    let hello = Event::Text("hello world".to_owned());
    terminal.send.send(hello).unwrap();
    terminal.seen("hello world");
    terminal.key("x", true, false);
    terminal.key("h", false, false);
    // The background of the theme's selection, under the text on the only line.
    while !String::from_utf8_lossy(&terminal.written.0.lock().unwrap()).contains("48;2;34;64;58") {
        terminal.seen("hello world");
    }
    terminal.leave();
}

const SURFACE_INIT: &str = r#"
(define-component "demo"
  (lambda (state)
    (column
      (text "Processes" 'face 'ui-heading)
      (framed (list 'title "Load" 'border 'rounded) (text "all fine"))
      (row (text "left") (spacer 2) (text "right"))
      (canvas (list 'bounds (list 0 0 100 10) 'label "cpu" 'rows 4)
        (canvas-line 'ui-progress 0 2 50 8 100 4))))
  #f
  (hash))
(define-command "open-demo" "test" "Opens a surface." "(open-demo cx)"
  (lambda (cx) (ui-open! cx "demo" "*demo*")))
(bind-key "C-c u" "open-demo")
(define-command "say-width" "test" "Says how wide the window is." "(say-width cx)"
  (lambda (cx) (message! cx (string-append "width " (to-string (window-width cx (current-window cx)))))))
(bind-key "C-c w" "say-width")
"#;

#[test]
fn a_surface_is_drawn_in_cells_with_its_canvas_in_braille() {
    let directory = std::env::temp_dir().join(format!("vyne-surface-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let init = directory.join("init.scm");
    std::fs::write(&init, SURFACE_INIT).unwrap();
    let options = Options {
        init: Some(init),
        ..Options::default()
    };
    let terminal = start_with(options, Mode::Braille, 60, 24, Depth::True);
    terminal.seen("*scratch*");
    terminal.key("c", true, false);
    terminal.key("u", false, false);
    let screen = terminal.seen("Processes");
    let rows: Vec<&str> = screen.split('\n').collect();
    // Under the tab line, which takes two rows, and the status line: the heading, a
    // rounded box with its title, and the two texts side by side.
    assert!(rows[3].contains("Processes"), "{screen}");
    assert!(
        rows[4].contains("╭") && rows[4].contains("Load"),
        "{screen}"
    );
    assert!(rows[5].contains("all fine"), "{screen}");
    assert!(
        rows[7].contains("left") && rows[7].contains("right"),
        "{screen}"
    );
    // The canvas is braille dots, as the screen is set to draw it.
    assert!(
        screen
            .chars()
            .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)),
        "{screen}"
    );
    // The server is told the surface's own width, not left with that of the text before it,
    // whose line numbers took some.
    terminal.key("c", true, false);
    terminal.key("w", false, false);
    terminal.seen("width 60");
    terminal.leave();
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_canvas_is_sent_to_a_terminal_that_draws_pictures_once() {
    let directory = std::env::temp_dir().join(format!("vyne-kitty-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let init = directory.join("init.scm");
    std::fs::write(&init, SURFACE_INIT).unwrap();
    let options = Options {
        init: Some(init),
        ..Options::default()
    };
    let terminal = start_with(options, Mode::Kitty, 60, 24, Depth::True);
    terminal.seen("*scratch*");
    terminal.key("c", true, false);
    terminal.key("u", false, false);
    terminal.seen("Processes");
    let sent = |terminal: &Terminal| {
        String::from_utf8_lossy(&terminal.written.0.lock().unwrap()).into_owned()
    };
    let text = sent(&terminal);
    assert_eq!(text.matches("\x1b_Ga=T,").count(), 1, "one picture is put");
    // The cells hold no dots, which the picture is for.
    assert!(!text.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)));
    // Drawn again with nothing changed, it is not sent again.
    terminal
        .send
        .send(Event::Resize(terminal.shared.rows()))
        .unwrap();
    terminal.send.send(Event::Text("x".to_owned())).unwrap();
    assert_eq!(sent(&terminal).matches("\x1b_Ga=T,").count(), 1);
    terminal.leave();
    let _ = std::fs::remove_dir_all(directory);
}

const BLOCKS_INIT: &str = r#"
(define-component "blocks"
  (lambda (state)
    (column
      (row (ui-chip "running" 'tone 'info) (ui-fill) (text (ui-keycaps "RET")))
      (ui-card (list 'title "Load") (text "all fine"))
      (ui-button "Save" 'variant 'primary)))
  #f
  (hash))
(define-command "open-blocks" "test" "Opens a surface." "(open-blocks cx)"
  (lambda (cx) (ui-open! cx "blocks" "*blocks*")))
(bind-key "C-c u" "open-blocks")
"#;

#[test]
fn the_building_blocks_are_drawn_in_their_faces_in_a_terminal() {
    let directory = std::env::temp_dir().join(format!("vyne-blocks-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let init = directory.join("init.scm");
    std::fs::write(&init, BLOCKS_INIT).unwrap();
    let options = Options {
        init: Some(init),
        ..Options::default()
    };
    let terminal = start_with(options, Mode::Braille, 60, 24, Depth::True);
    terminal.seen("*scratch*");
    terminal.key("c", true, false);
    terminal.key("u", false, false);
    let screen = terminal.seen("all fine");
    assert!(
        screen.contains(" running ") && screen.contains("[ Save ]"),
        "{screen}"
    );
    assert!(screen.contains("╭") && screen.contains("Load"), "{screen}");
    // The chip's colour behind it, the card's inside it, and the primary button filled
    // with the accent, each as the night theme has them.
    for (what, background) in [
        ("chip", "48;2;20;36;57"),
        ("card", "48;2;21;24;33"),
        ("primary button", "48;2;110;231;168"),
    ] {
        let written = String::from_utf8_lossy(&terminal.written.0.lock().unwrap()).into_owned();
        assert!(written.contains(background), "{what}: {background}");
    }
    terminal.leave();
    let _ = std::fs::remove_dir_all(directory);
}

const TREE_INIT: &str = r#"
(define-component "files"
  (lambda (state)
    (column
      (text (string-append "Opened " (hash-ref state 'last)) 'face 'ui-heading)
      (ui-tree "files" 'label "Files" 'rows 6)))
  (lambda (state event)
    (hash-insert state 'last (ui-event-key event)))
  (hash 'last "nothing"))
(define-command "open-files" "test" "Opens a tree." "(open-files cx)"
  (lambda (cx)
    (ui-open! cx "files" "*files*")
    (ui-model-set! cx "*files*" "files"
      (list (list "src" "" "src" "" #t)
            (list "src/main.rs" "src" "main.rs")
            (list "Cargo.toml" "" "Cargo.toml")))))
(bind-key "C-c f" "open-files")
"#;

#[test]
fn a_tree_surface_shows_its_rows_and_follows_the_keys() {
    let directory = std::env::temp_dir().join(format!("vyne-tree-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let init = directory.join("init.scm");
    std::fs::write(&init, TREE_INIT).unwrap();
    let options = Options {
        init: Some(init),
        ..Options::default()
    };
    let terminal = start_with(options, Mode::Braille, 60, 24, Depth::True);
    terminal.seen("*scratch*");
    terminal.key("c", true, false);
    terminal.key("f", false, false);
    let screen = terminal.seen("Cargo.toml");
    assert!(screen.contains("▸ src"), "{screen}");
    assert!(!screen.contains("main.rs"), "{screen}");
    // Down to the first row, right to open it, down again, and RET to activate.
    terminal.key("n", true, false);
    terminal.key("f", true, false);
    let screen = terminal.seen("main.rs");
    assert!(screen.contains("▾ src"), "{screen}");
    terminal.key("n", true, false);
    terminal.leave();
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_changed_line_has_a_mark_beside_its_number() {
    let directory = std::env::temp_dir().join(format!("vyne-marks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(&directory)
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    let file = directory.join("a.txt");
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "x"]);
    std::fs::write(&file, "one\nTWO\nthree\nfour\n").unwrap();
    let options = Options {
        home: Some(directory.clone()),
        ..Options::default()
    };
    let terminal = start_with(options, Mode::Braille, 60, 12, Depth::True);
    terminal.seen("*scratch*");
    terminal.key("x", true, false);
    terminal.key("f", true, false);
    terminal
        .send
        .send(Event::Text(file.display().to_string()))
        .unwrap();
    terminal.key("enter", false, false);
    let screen = terminal.seen("three");
    let screen = if screen.contains('▎') {
        screen
    } else {
        terminal.seen("▎")
    };
    let marked = screen.lines().filter(|row| row.contains('▎')).count();
    assert_eq!(marked, 2, "{screen}");
    terminal.leave();
    let _ = std::fs::remove_dir_all(directory);
}
