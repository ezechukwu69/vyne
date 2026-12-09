//! Measures key-press latency: from a client sending a key to it receiving the view
//! that shows the result, with the server in the same process. Painting is not
//! included, as nothing paints yet.
//!
//!     cargo run --release -p vyne-server --example latency -- <scenario> [seconds]
//!
//! The scenarios are `quiet`, `acyclic` and `cyclic` (a second Scheme thread making
//! that kind of garbage beside 100,000 live values), `tasks` (three tasks making cyclic
//! garbage beside the same values), `hooks` (hooks that follow typing, each making the
//! same garbage and saying so) and `stalled` (a file read that never ends, and another
//! session's command that never ends). Results are recorded in
//! `docs/decisions/0009-features-in-scheme.md`.
//!
//! The scenarios `scaled` and `scaled-off` type in a Markdown file of 20,000 lines, a
//! heading every 20 and wrapped paragraphs between, moving down through the headings:
//! `scaled` for a client that draws scaled faces, so the server weighs each line, and
//! `scaled-off` for one that does not.
//!
//! The scenarios `spelling` and `spelling-off` type in a text file of misspelled words,
//! pausing between bursts so that the spelling check runs beside the next, with the
//! check on and off.
//!
//! The scenario `scroll` scrolls a Scheme file by thirds of a line, as a trackpad does, and by
//! pages, timing the view each request brings.
//!
//! The scenario `commands` instead times Vyne's own heavier commands, run one after
//! another, to show how long they take and how long the collector holds them up.

use std::error::Error;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use vyne_core::{DirEntry, Expect, FileStamp, WriteError};
use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage, View};
use vyne_server::{Cancel, FileStore, Options, Server};

/// The time between one key's view arriving and the next key.
const PACE: Duration = Duration::from_millis(1);
const PATIENCE: Duration = Duration::from_secs(60);
const BUDGET: Duration = Duration::from_millis(16);

/// The same work as typing a letter, done by a command written in Scheme.
const COMMANDS: &str = r#"
(define-command "type-in-scheme" "measuring" "Insert a letter." "(type-in-scheme cx)"
  (lambda (cx)
    (define head (list-ref (list-ref (selections cx) (primary-selection cx)) 1))
    (replace! cx head head "s")
    (select! cx (list (list (+ head 1) (+ head 1))) 0)))
(bind-key "C-t" "type-in-scheme")
(define-command "spin" "measuring" "Never end." "(spin cx)"
  (lambda (cx) (let loop () (loop))))
(bind-key "C-o" "spin")
"#;

const LIVE: &str = r#"
(define (make-live n acc) (if (= n 0) acc (make-live (- n 1) (cons (box n) acc))))
(define live (make-live 100000 '()))
"#;

const CYCLIC: &str = r#"
(define (churn n)
  (when (> n 0)
    (let ([b (box n)]) (set-box! b b))
    (churn (- n 1))))
(define (background) (churn 10000) (background))
(define worker (spawn-native-thread background))
"#;

const ACYCLIC: &str = r#"
(define (churn n)
  (when (> n 0)
    (let ([b (box n)]) (unbox b))
    (churn (- n 1))))
(define (background) (churn 10000) (background))
(define worker (spawn-native-thread background))
"#;

/// As many tasks as run at once, started by a key.
const TASKS: &str = r#"
(define (churn n)
  (when (> n 0)
    (let ([b (box n)]) (set-box! b b))
    (churn (- n 1))))
(define (background) (churn 10000) (background))
(define-command "start-garbage" "measuring" "Start three tasks." "(start-garbage cx)"
  (lambda (cx)
    (for-each (lambda (n) (start-task! cx "garbage" "start-garbage" background))
              (list 1 2 3))))
(bind-key "C-j" "start-garbage")
"#;

/// Hooks that run beside the typing, each saying that it ran.
const HOOKS: &str = r#"
(define (churn n)
  (when (> n 0)
    (let ([b (box n)]) (set-box! b b))
    (churn (- n 1))))
(define (follow cx) (churn 10000) (message! cx "ran"))
(add-hook! 'text-changed-hook 'measure follow)
(add-hook! 'cursor-moved-hook 'measure follow)
"#;

/// A file of ten thousand lines, and one that never arrives.
struct Files;

impl FileStore for Files {
    fn read(&self, path: &Path, cancel: &Cancel) -> Result<(PathBuf, Option<Vec<u8>>), String> {
        if path == Path::new("/never") {
            while !cancel.is_cancelled() {
                thread::sleep(PACE);
            }
        }
        if path.extension().is_some_and(|found| found == "md") {
            return Ok((path.into(), Some(mixed().into_bytes())));
        }
        if path.extension().is_some_and(|found| found == "txt") {
            // Three words in a line that a dictionary lacks, so that a pause has work.
            let line = "A lien of ordinary lenth, such as sorce code has.\n";
            return Ok((path.into(), Some(line.repeat(10_000).into_bytes())));
        }
        let line = "A line of ordinary length, such as source code has.\n";
        Ok((path.into(), Some(line.repeat(10_000).into_bytes())))
    }

    fn list(&self, _: &Path, _: &Cancel) -> Result<Vec<DirEntry>, String> {
        Ok(Vec::new())
    }

    fn write(&self, _: &Path, contents: &[u8], _: Expect) -> Result<FileStamp, WriteError> {
        Ok(FileStamp::of(contents))
    }
}

/// 20,000 lines: a `#` or `##` heading, then 19 paragraph lines too long for 80 columns.
fn mixed() -> String {
    let words = "the quick brown fox jumps over the lazy dog and keeps running on ";
    let mut text = String::new();
    for n in 0..20_000 {
        match n % 20 {
            0 => text.push_str(&format!("# Heading {n}\n")),
            10 => text.push_str(&format!("## Section {n}\n")),
            _ => {
                text.push_str(&words.repeat(3));
                text.push_str(&format!("{n}\n"));
            }
        }
    }
    text
}

struct Typist {
    client: Client,
    /// Messages received, which tell how often a hook ran.
    said: usize,
}

impl Typist {
    fn new(server: &Server) -> Result<Self, Box<dyn Error>> {
        Self::declaring(server, Capabilities::default())
    }

    fn declaring(server: &Server, capabilities: Capabilities) -> Result<Self, Box<dyn Error>> {
        let (ours, theirs) = UnixStream::pair()?;
        server.connect(theirs)?;
        let client = Client::greet(ours, Attach::New, capabilities)?;
        Ok(Self { client, said: 0 })
    }

    /// Sends a request and waits for the view that `done` accepts.
    fn send(
        &mut self,
        request: Request,
        done: impl Fn(&View) -> bool,
    ) -> Result<Duration, Box<dyn Error>> {
        let started = Instant::now();
        let seq = self.client.send(request)?;
        loop {
            match self.client.receive(PATIENCE)? {
                ServerMessage::View(view) if view.seen >= seq && done(&view) => {
                    return Ok(started.elapsed());
                }
                // Quitting a prompt says so.
                ServerMessage::View(_) => {}
                ServerMessage::Message { .. } => self.said += 1,
                other => return Err(format!("{other:?}").into()),
            }
        }
    }

    fn press(&mut self, key: &str) -> Result<Duration, Box<dyn Error>> {
        let key = Request::Key { key: key.into() };
        self.send(key, |view| view.running.is_none())
    }
}

fn report(scenario: &str, path: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let at = |share: f64| times[((times.len() - 1) as f64 * share).round() as usize];
    let late = times.iter().filter(|&&time| time > BUDGET).count();
    println!(
        "| {scenario} | {path} | {} | {:.2?} | {:.2?} | {:.2?} | {:.2?} | {late} |",
        times.len(),
        at(0.5),
        at(0.99),
        at(0.999),
        at(1.0),
    );
}

/// Runs each of these over and over, timing the key that makes the command do its
/// work: the list `M-x` offers, the page of keys, and a search of all help.
fn commands(typist: &mut Typist, seconds: u64) -> Result<(), Box<dyn Error>> {
    // Many large buffers, all of which a script is told of.
    for number in 0..20 {
        let open = Request::Open {
            path: format!("/source{number}.scm"),
        };
        typist.send(open, |view| view.opening.is_none())?;
    }
    let (mut menu, mut keys, mut apropos) = (Vec::new(), Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        menu.push(typist.press("M-x")?);
        typist.press("C-g")?;
        typist.press("C-h")?;
        keys.push(typist.press("b")?);
        typist.press("q")?;
        for key in ["C-h", "a", "m", "o", "d", "e"] {
            typist.press(key)?;
        }
        apropos.push(typist.press("RET")?);
        typist.press("q")?;
    }
    report("commands", "M-x", menu);
    report("commands", "C-h b", keys);
    report("commands", "C-h a", apropos);
    std::process::exit(0);
}

/// Types letters, a line break, and moves down through the headings of a long Markdown
/// file whose lines wrap at 80 columns, so that the window scrolls.
fn scaled(server: &Server, scaled_faces: bool, seconds: u64) -> Result<(), Box<dyn Error>> {
    let capabilities = Capabilities {
        scaled_faces,
        ..Capabilities::default()
    };
    let mut typist = Typist::declaring(server, capabilities)?;
    typist.send(Request::Resize { rows: 50 }, |_| true)?;
    let open = Request::Open {
        path: "/long.md".into(),
    };
    let window = std::cell::Cell::new(0);
    typist.send(open, |view| {
        window.set(view.root.focused_window().map_or(0, |found| found.id));
        view.opening.is_none()
    })?;
    let columns = Request::Columns {
        window: window.get(),
        columns: 80,
        margin: 0,
    };
    typist.send(columns, |_| true)?;
    let (mut letters, mut breaks, mut downs) = (Vec::new(), Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        for _ in 0..10 {
            letters.push(typist.press("h")?);
            thread::sleep(PACE);
        }
        breaks.push(typist.press("RET")?);
        thread::sleep(PACE);
        for _ in 0..20 {
            downs.push(typist.press("C-n")?);
            thread::sleep(PACE);
        }
    }
    let name = if scaled_faces { "scaled" } else { "scaled-off" };
    report(name, "letter", letters);
    report(name, "RET", breaks);
    report(name, "C-n", downs);
    std::process::exit(0);
}

/// Scrolls the window a third of a line at a time, as a trackpad does, timing the view
/// each request brings, and then a page at a time.
fn scrolling(typist: &mut Typist, seconds: u64) -> Result<(), Box<dyn Error>> {
    typist.press("M-<")?;
    let (mut parts, mut pages) = (Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut offset = 0u16;
    while Instant::now() < end {
        for _ in 0..30 {
            // Down a third of a line: the part carries into a whole line every third time.
            let (lines, next) = match offset.checked_add(21_845) {
                Some(next) => (0, next),
                None => (1, offset.wrapping_add(21_845)),
            };
            offset = next;
            let scroll = Request::Scroll {
                lines,
                offset,
                window: None,
            };
            parts.push(typist.send(scroll, |_| true)?);
            thread::sleep(PACE);
        }
        for _ in 0..10 {
            let scroll = Request::Scroll {
                lines: 40,
                offset: 0,
                window: None,
            };
            pages.push(typist.send(scroll, |_| true)?);
            thread::sleep(PACE);
        }
        typist.send(
            Request::Scroll {
                lines: -400,
                offset: 0,
                window: None,
            },
            |_| true,
        )?;
    }
    report("scroll", "third of a line", parts);
    report("scroll", "page", pages);
    std::process::exit(0);
}

/// Types the letters of a word with the completion list open and takes them back, and
/// types into the `M-x` prompt, timing each key: the candidates are drawn at every one.
fn popups(typist: &mut Typist, seconds: u64) -> Result<(), Box<dyn Error>> {
    let (mut completing, mut prompting) = (Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        for key in ["d", "e", "f", "i", "n", "e"] {
            completing.push(typist.press(key)?);
            thread::sleep(PACE);
        }
        for _ in 0..6 {
            typist.press("DEL")?;
        }
        typist.press("M-x")?;
        for key in ["d", "e", "s", "c", "r", "i", "b", "e"] {
            prompting.push(typist.press(key)?);
            thread::sleep(PACE);
        }
        typist.press("C-g")?;
    }
    report("popup", "completion", completing);
    report("popup", "M-x", prompting);
    std::process::exit(0);
}

/// Types bursts of letters in a text buffer whose lines are full of misspellings, each
/// burst starting as the pause after the one before runs the spelling check beside it.
fn spelling(typist: &mut Typist, seconds: u64, name: &str) -> Result<(), Box<dyn Error>> {
    let open = Request::Open {
        path: "/notes.txt".into(),
    };
    typist.send(open, |view| view.opening.is_none())?;
    let mut letters = Vec::new();
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        for _ in 0..20 {
            letters.push(typist.press("h")?);
            thread::sleep(PACE);
        }
        // The server's pause is half a second.
        thread::sleep(Duration::from_millis(505));
    }
    report(name, "letter", letters);
    std::process::exit(0);
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let scenario = args.next().ok_or("name a scenario")?;
    let seconds = args.next().map_or(Ok(30), |text| text.parse())?;
    let background = match scenario.as_str() {
        "quiet" | "stalled" | "commands" | "popup" | "scroll" | "scaled" | "scaled-off"
        | "spelling" => "",
        "spelling-off" => "(set-setting-for! (list 'mode 'text-mode) 'spell-check #f)",
        "cyclic" => CYCLIC,
        "acyclic" => ACYCLIC,
        "tasks" => TASKS,
        "hooks" => HOOKS,
        _ => {
            return Err(
                "scenarios: quiet, acyclic, cyclic, tasks, hooks, stalled, commands, popup, scroll, scaled, scaled-off, spelling, spelling-off".into(),
            );
        }
    };
    let server = Server::start(Options {
        files: Arc::new(Files),
        scheme: Some(format!("{COMMANDS}{LIVE}{background}")),
        ..Options::default()
    })?;
    if scenario.starts_with("scaled") {
        return scaled(&server, scenario == "scaled", seconds);
    }
    let mut typist = Typist::new(&server)?;
    typist.send(Request::Resize { rows: 50 }, |_| true)?;
    let open = Request::Open {
        // A Scheme file, so that each view also looks for a call to document.
        path: "/source.scm".into(),
    };
    typist.send(open, |view| view.opening.is_none())?;
    // Far enough in for that to have as much to read as it ever does.
    typist.press("M->")?;

    if scenario == "tasks" {
        typist.press("C-j")?;
    }
    if scenario.starts_with("spelling") {
        return spelling(&mut typist, seconds, &scenario);
    }
    if scenario == "scroll" {
        return scrolling(&mut typist, seconds);
    }
    if scenario == "popup" {
        return popups(&mut typist, seconds);
    }
    if scenario == "commands" {
        return commands(&mut typist, seconds);
    }

    let stalled = scenario == "stalled";
    // Held until the end, so that what they wait for stays under way.
    let mut others = Vec::new();
    if stalled {
        let mut reader = Typist::new(&server)?;
        let never = Request::Open {
            path: "/never".into(),
        };
        reader.send(never, |view| view.opening.is_some())?;
        let mut spinner = Typist::new(&server)?;
        let spin = Request::Key { key: "C-o".into() };
        spinner.send(spin, |view| view.running.is_some())?;
        others = vec![reader, spinner];
    }

    let (mut helper, mut scheme) = (Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        for _ in 0..30 {
            helper.push(typist.press("h")?);
            thread::sleep(PACE);
            // Behind a command that never ends, Scheme keys would wait for ever.
            if !stalled {
                scheme.push(typist.press("C-t")?);
                thread::sleep(PACE);
            }
        }
        // Lines stay of ordinary length.
        typist.press("RET")?;
    }
    if scenario == "hooks" {
        println!("hooks said {} times that they ran", typist.said);
    }
    report(&scenario, "Rust helper", helper);
    if !stalled {
        report(&scenario, "Scheme", scheme);
    }
    drop(others);
    // A second Scheme thread never ends by itself.
    std::process::exit(0);
}
