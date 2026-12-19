//! `vyne attach`: a client with no window, which does what lines of input say and
//! prints what it is told. The terminal interface is `vyne-tui`.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use vyne_client::status::printable;
use vyne_protocol::{
    Attach, Capabilities, Client, ClientError, CloseReason, Element, Highlight, Menu, Request,
    Search, ServerMessage, TextWindow, View,
};

const HELP: &str = "\
key KEYS      Press keys written as in Emacs, such as: key C-x C-s
text TEXT     Enter text
run NAME      Run a command
open PATH     Show a file
resize ROWS   Set how many lines the window shows
scroll N [P]  Scroll N lines, up if negative, to start P 65536ths into a line
show          Print the window
detach        Disconnect, as does the end of input
end           End the session
help          Print this";

/// How long the server has to close a connection that asks to be detached.
const CLOSING: Duration = Duration::from_secs(30);
/// How long to wait for the effect of a line before reading the next, which may be
/// the `key C-g` that is needed to get one.
const EFFECT: Duration = Duration::from_secs(2);
/// How often to look for news while waiting for input.
const IDLE: Duration = Duration::from_millis(50);

/// What a line of input asks for.
#[derive(Debug, PartialEq, Eq)]
enum Line {
    Send(Vec<Request>),
    Show,
    Help,
}

fn read(line: &str, directory: &Path) -> Result<Line, String> {
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let one = |request| Ok(Line::Send(vec![request]));
    let number = |text: &str| format!("not a number: {text}");
    match (verb, rest) {
        ("key", keys) if !keys.trim().is_empty() => Ok(Line::Send(
            keys.split_whitespace()
                .map(|key| Request::Key {
                    key: key.to_owned(),
                })
                .collect(),
        )),
        ("text", text) if !text.is_empty() => one(Request::Text {
            text: text.to_owned(),
        }),
        ("run", name) if !name.trim().is_empty() => one(Request::Command {
            name: name.trim().to_owned(),
        }),
        ("open", path) if !path.is_empty() => one(open(&directory.join(path))?),
        ("resize", rows) => one(Request::Resize {
            rows: rows.trim().parse().map_err(|_| number(rows))?,
        }),
        ("scroll", rest) => {
            let rest = rest.trim();
            let (lines, offset) = rest.split_once(' ').unwrap_or((rest, "0"));
            let offset = offset.trim();
            one(Request::Scroll {
                lines: lines.parse().map_err(|_| number(lines))?,
                offset: offset.parse().map_err(|_| number(offset))?,
                window: None,
            })
        }
        ("show", "") => Ok(Line::Show),
        ("help", "") => Ok(Line::Help),
        ("detach", "") => one(Request::Detach),
        ("end", "") => one(Request::End),
        _ => Err(format!("not understood: {line} (try help)")),
    }
}

fn open(path: &Path) -> Result<Request, String> {
    let path = path
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))?;
    Ok(Request::Open {
        path: path.to_owned(),
    })
}

/// What this client declares that it draws: text windows, which every client does,
/// and no kind of node.
fn capabilities() -> Capabilities {
    Capabilities::default()
}

/// A text window, as text.
fn window(window: &TextWindow) -> String {
    let modified = if window.modified { " (modified)" } else { "" };
    let mut shown = format!(
        "{}{modified}  line {} of {}, column {}",
        printable(&window.name),
        window.cursor.line + 1,
        window.line_count,
        window.cursor.column,
    );
    if !window.modes.is_empty() {
        let modes: Vec<String> = window.modes.iter().map(|mode| printable(mode)).collect();
        shown.push_str(&format!("  ({})", modes.join(", ")));
    }
    if window.offset > 0 {
        let (part, line) = (window.offset, window.first_line + 1);
        shown.push_str(&format!(", from {part}/65536 into line {line}"));
    }
    let mut number = window.first_line;
    for (index, line) in window.lines.iter().enumerate() {
        let before = if line.start > 0 { "…" } else { "" };
        let after = if line.cut { "…" } else { "" };
        let folded = if line.folded > 0 { " ⋯" } else { "" };
        let text = printable(&line.text);
        shown.push_str(&format!("\n| {before}{text}{after}{folded}"));
        // What is written about a line goes with its last row.
        let next = window.lines.get(index + 1);
        if next.is_some_and(|next| next.continues) {
            continue;
        }
        for note in window.notes.iter().filter(|note| note.line == number) {
            let said = printable(&note.text);
            match note.below {
                true => shown.push_str(&format!("\n|   {said}")),
                false => shown.push_str(&format!("  [{said}]")),
            }
        }
        number += 1 + line.folded;
    }
    for (at, row) in window
        .popup
        .iter()
        .flat_map(|popup| popup.rows.iter().enumerate())
    {
        let chosen = window.popup.as_ref().and_then(|popup| popup.selected);
        let mark = if chosen == Some(at as u64) { '>' } else { ':' };
        let (text, detail) = (printable(&row.text), printable(&row.detail));
        let icon = match row.icon.as_str() {
            "" => String::new(),
            icon => format!("{} ", printable(icon)),
        };
        shown.push_str(&format!("\n{mark} {icon}{text}  {detail}"));
    }
    shown
}

/// A tree of elements, as text: its windows in order. A server sends no node to this
/// client, but one that did would have it named and what is inside it shown.
fn element(element: &Element) -> String {
    match element {
        Element::Window(found) => window(found),
        Element::Node(node) => {
            let mut shown = format!("(cannot draw: {})", printable(&node.kind));
            for child in &node.children {
                shown.push('\n');
                shown.push_str(&self::element(child));
            }
            shown
        }
    }
}

/// The most of a search's matches whose places are printed.
const PLACES: usize = 10;

/// A search as text: what it has come to, and where in the lines shown it has found,
/// the current match marked with `*`.
fn search(search: &Search, highlights: &[Highlight]) -> String {
    let mut shown = String::new();
    for (so, word) in [
        (search.failing, "Failing "),
        (search.wrapped, "Wrapped "),
        (search.regex, "Regexp "),
    ] {
        if so {
            shown.push_str(word);
        }
    }
    let backward = if search.forward { "" } else { " backward" };
    shown.push_str(&format!("I-search{backward}: {}", printable(&search.query)));
    if let Some(error) = &search.error {
        shown.push_str(&format!("  [{}]", printable(error)));
    }
    if let Some(total) = search.total {
        let more = if search.more { "+" } else { "" };
        let number = search
            .number
            .map_or_else(|| "-".to_owned(), |number| number.to_string());
        shown.push_str(&format!("  [{number}/{total}{more}]"));
    }
    if !search.folds {
        shown.push_str("  [exact case]");
    }
    if search.pending {
        shown.push_str("  [looking]");
    }
    if !highlights.is_empty() {
        shown.push_str("\nmatches at");
        let current = highlights.iter().position(|h| h.face == "isearch");
        // Those around the current one, if not all.
        let first = current.map_or(0, |at| at.saturating_sub(PLACES / 2));
        for found in highlights.iter().skip(first).take(PLACES) {
            let mark = if found.face == "isearch" { "*" } else { "" };
            let (start, end) = (found.start, found.end);
            shown.push_str(&format!(
                " {}:{}-{}:{}{mark}",
                start.line + 1,
                start.column,
                end.line + 1,
                end.column
            ));
        }
        if highlights.len() > PLACES {
            shown.push_str(&format!(" of {}", highlights.len()));
        }
    }
    shown
}

/// A menu as text: its title, then its entries under their headings, those set
/// marked.
fn printed(menu: &Menu) -> String {
    let mut shown = printable(&menu.title);
    let mut heading = None;
    for entry in &menu.entries {
        if heading != Some(&entry.group) {
            heading = Some(&entry.group);
            shown.push_str(&format!("\n  {}", printable(&entry.group)));
        }
        let mark = if entry.active { '*' } else { ' ' };
        let keys = printable(&entry.keys);
        let description = printable(&entry.description);
        shown.push_str(&format!("\n  {mark} {keys}  {description}"));
        if !entry.value.is_empty() {
            shown.push_str(&format!(" ({})", printable(&entry.value)));
        }
        if !entry.danger.is_empty() {
            shown.push_str(&format!(" [{}]", printable(&entry.danger)));
        }
    }
    shown
}

/// The view, as text.
fn screen(view: &View) -> String {
    let mut shown = element(&view.root);
    if let Some(path) = &view.opening {
        shown.push_str(&format!("\nopening {}", printable(path)));
    }
    if let Some(command) = &view.running {
        shown.push_str(&format!("\nwaiting for {}", printable(command)));
    }
    if !view.keys.is_empty() {
        shown.push_str(&format!("\n{}-", printable(&view.keys)));
    }
    if let Some(prompt) = &view.prompt {
        shown.push_str(&format!(
            "\n{}{}",
            printable(&prompt.label),
            printable(&prompt.input)
        ));
        if prompt.loading {
            shown.push_str("  [reading]");
        } else {
            let at = prompt.selected.map_or(0, |selected| selected + 1);
            shown.push_str(&format!("  [{at}/{}]", prompt.matches));
        }
        let mut above = "";
        for (number, candidate) in (prompt.first..).zip(&prompt.candidates) {
            if candidate.group != above && !candidate.group.is_empty() {
                shown.push_str(&format!("\n  [{}]", printable(&candidate.group)));
            }
            above = &candidate.group;
            let mark = if prompt.selected == Some(number) {
                '>'
            } else {
                ' '
            };
            shown.push_str(&format!("\n{mark} {}", printable(&candidate.text)));
            if !candidate.key.is_empty() {
                shown.push_str(&format!(" ({})", printable(&candidate.key)));
            }
            if !candidate.note.is_empty() {
                shown.push_str(&format!("  -- {}", printable(&candidate.note)));
            }
        }
    }
    if let Some(menu) = &view.menu {
        shown.push_str(&format!("\n{}", printed(menu)));
    }
    if let Some(found) = &view.search {
        let window = view.root.focused_window();
        let highlights = window.map_or(&[][..], |window| &window.highlights);
        shown.push_str(&format!("\n{}", search(found, highlights)));
    }
    // The message area, below the windows.
    if let Some(message) = &view.message {
        shown.push_str(&format!("\n{}", printable(message)));
    } else if let Some(line) = &view.documentation {
        shown.push_str(&format!("\ndoc: {}", printable(line)));
    }
    shown
}

/// The lines of standard input, read by a thread so that waiting for them does not
/// hold up what the server says.
fn input() -> Result<mpsc::Receiver<io::Result<String>>, String> {
    let (send, lines) = mpsc::sync_channel(0);
    thread::Builder::new()
        .name("vyne-input".to_owned())
        .spawn(move || {
            for line in io::stdin().lock().lines() {
                if send.send(line).is_err() {
                    return;
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(lines)
}

/// Whether a search has nothing more to come: it has looked, and counted if there
/// is anything to count.
fn finished(search: &Search) -> bool {
    let counts = !search.query.is_empty() && search.error.is_none();
    !search.pending && (!counts || search.total.is_some())
}

struct Attached {
    client: Client,
    view: Option<View>,
    closed: Option<CloseReason>,
    sent: u64,
}

impl Attached {
    /// Takes messages until what was sent has had its effect, the connection has
    /// closed or the patience is spent, printing what is said.
    fn settle(&mut self, patience: Duration, out: &mut impl Write) -> Result<(), String> {
        let deadline = Instant::now() + patience;
        while self.closed.is_none() {
            let settled = self.view.as_ref().is_some_and(|view| {
                view.seen >= self.sent
                    && view.running.is_none()
                    && view.opening.is_none()
                    && view.prompt.as_ref().is_none_or(|prompt| !prompt.loading)
                    && view.search.as_ref().is_none_or(finished)
            });
            let left = if settled {
                // Whatever else has arrived already.
                Duration::ZERO
            } else {
                deadline.saturating_duration_since(Instant::now())
            };
            let said = |out: &mut dyn Write, text: String| {
                writeln!(out, "{text}").map_err(|error| error.to_string())
            };
            match self.client.receive(left) {
                Ok(ServerMessage::View(view)) => self.view = Some(*view),
                Ok(ServerMessage::Message { text }) => {
                    said(out, format!("message: {}", printable(&text)))?;
                }
                Ok(ServerMessage::Error { text, .. }) => {
                    said(out, format!("error: {}", printable(&text)))?;
                }
                Ok(ServerMessage::Closed { reason }) => self.closed = Some(reason),
                // Sent to a client that declares it draws with a style, which this
                // one does not.
                Ok(
                    ServerMessage::Welcome { .. }
                    | ServerMessage::Style(_)
                    | ServerMessage::Surface(_)
                    | ServerMessage::Dropped { .. }
                    | ServerMessage::Outside { .. },
                ) => {}
                // Not sent to a client that declares no clipboard.
                Ok(
                    ServerMessage::SetClipboard { .. }
                    | ServerMessage::ReadClipboard { .. }
                    | ServerMessage::OpenWindow { .. },
                ) => {}
                Err(ClientError::TimedOut) => break,
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(())
    }

    fn send(&mut self, request: Request) -> Result<(), String> {
        self.sent = self
            .client
            .send(request)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

pub fn attach(socket: &Path, session: Option<u64>, file: Option<PathBuf>) -> Result<(), String> {
    let directory = std::env::current_dir().map_err(|error| error.to_string())?;
    let file = file.map(|file| open(&directory.join(file))).transpose()?;
    let attach = session.map_or(Attach::New, Attach::Session);
    // A server, if one is needed, is this program run again.
    let program =
        std::env::current_exe().map_err(|error| format!("cannot start a server: {error}"))?;
    let stream = vyne_server::connect_or_start(socket, &program)?;
    let client =
        Client::greet(stream, attach, capabilities()).map_err(|error| error.to_string())?;
    let mut out = io::stdout().lock();
    let say = |out: &mut dyn Write, text: &str| {
        writeln!(out, "{text}").map_err(|error| error.to_string())
    };
    say(&mut out, &format!("session {}", client.session()))?;
    let mut attached = Attached {
        client,
        view: None,
        closed: None,
        sent: 1,
    };
    attached.settle(EFFECT, &mut out)?;
    if let Some(open) = file {
        attached.send(open)?;
        attached.settle(EFFECT, &mut out)?;
    }
    let lines = input()?;
    while attached.closed.is_none() {
        let line = match lines.recv_timeout(IDLE) {
            Ok(line) => line.map_err(|error| error.to_string())?,
            Err(RecvTimeoutError::Timeout) => {
                // What happens meanwhile is said at once.
                attached.settle(Duration::ZERO, &mut out)?;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if line.is_empty() {
            continue;
        }
        match read(&line, &directory) {
            Ok(Line::Send(requests)) => {
                for request in requests {
                    attached.send(request)?;
                }
                attached.settle(EFFECT, &mut out)?;
            }
            Ok(Line::Show) => {
                // A file may have arrived since the last line.
                attached.settle(EFFECT, &mut out)?;
                if let Some(view) = &attached.view {
                    say(&mut out, &screen(view))?;
                }
            }
            Ok(Line::Help) => say(&mut out, HELP)?,
            Err(error) => say(&mut out, &format!("error: {error}"))?,
        }
    }
    if attached.closed.is_none() {
        attached.send(Request::Detach)?;
        // Nothing but the connection closing settles this.
        attached.sent = u64::MAX;
        attached.settle(CLOSING, &mut out)?;
    }
    let how = match attached.closed {
        Some(CloseReason::Detached) => format!(
            "detached; attach again with --session {}",
            attached.client.session()
        ),
        Some(CloseReason::Ended) => "session ended".to_owned(),
        Some(CloseReason::Replaced) => "another client took the session".to_owned(),
        Some(CloseReason::Stopping) => "the server is stopping".to_owned(),
        Some(CloseReason::Refused(why)) => return Err(format!("disconnected: {why}")),
        None => return Ok(()),
    };
    say(&mut out, &how)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_input_become_requests() {
        let directory = Path::new("/here");
        let sent = |line| match read(line, directory) {
            Ok(Line::Send(requests)) => requests,
            other => panic!("{line}: {other:?}"),
        };
        let key = |key: &str| Request::Key { key: key.into() };
        assert_eq!(sent("key C-x  C-s"), [key("C-x"), key("C-s")]);
        let text = |text: &str| Request::Text { text: text.into() };
        assert_eq!(sent("text  two  words "), [text(" two  words ")]);
        let run = |name: &str| Request::Command { name: name.into() };
        assert_eq!(sent("run undo "), [run("undo")]);
        let open = |path: &str| Request::Open { path: path.into() };
        assert_eq!(sent("open a b"), [open("/here/a b")]);
        assert_eq!(sent("open /there"), [open("/there")]);
        assert_eq!(sent("resize 5"), [Request::Resize { rows: 5 }]);
        assert_eq!(
            sent("scroll -5"),
            [Request::Scroll {
                lines: -5,
                offset: 0,
                window: None,
            }]
        );
        assert_eq!(
            sent("scroll 2 32768"),
            [Request::Scroll {
                lines: 2,
                offset: 32768,
                window: None,
            }]
        );
        assert_eq!(sent("detach"), [Request::Detach]);
        assert_eq!(sent("end"), [Request::End]);
        assert_eq!(read("show", directory), Ok(Line::Show));
        assert_eq!(read("help", directory), Ok(Line::Help));
        for wrong in [
            "key",
            "key  ",
            "text",
            "run",
            "open",
            "resize x",
            "resize -1",
            "scroll",
            "show me",
            "quit",
        ] {
            assert!(read(wrong, directory).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_node_is_named_and_what_is_inside_it_shown() {
        use vyne_protocol::{Line as Text, Node, Position};
        let window = |name: &str| {
            Element::Window(TextWindow {
                surface: None,
                terminal: None,
                id: 0,
                rows: 0,
                buffer: 0,
                name: name.to_owned(),
                modified: false,
                revision: 0,
                first_line: 0,
                line_count: 1,
                lines: vec![Text {
                    start: 0,
                    text: format!("in {name}"),
                    cut: false,
                    continues: false,
                    folded: 0,
                    indent: 0,
                }],
                cursor: Position::default(),
                selections: Vec::new(),
                selected: 0,
                focused: false,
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
            })
        };
        let node = |kind: &str, children| {
            Element::Node(Node {
                kind: kind.to_owned(),
                version: 1,
                attributes: Default::default(),
                children,
            })
        };
        let tree = node(
            "split",
            vec![window("a"), node("bad\u{1b}", Vec::new()), window("b")],
        );
        assert_eq!(
            element(&tree),
            "(cannot draw: split)\n\
             a  line 1 of 1, column 0\n| in a\n\
             (cannot draw: bad\u{fffd})\n\
             b  line 1 of 1, column 0\n| in b"
        );
    }

    #[test]
    fn a_menu_is_printed_under_its_headings() {
        use vyne_protocol::MenuEntry;
        let entry = |group: &str, keys: &str, value: &str, active| MenuEntry {
            group: group.into(),
            keys: keys.into(),
            description: format!("Does {keys}"),
            value: value.into(),
            active,
            danger: String::new(),
            off: false,
        };
        let menu = Menu {
            title: "Greet\u{1b}".into(),
            entries: vec![
                entry("How", "- l", "loud", true),
                entry("How", "g", "", false),
                entry("Menu", "?", "", false),
            ],
            selected: 0,
        };
        assert_eq!(
            printed(&menu),
            "Greet\u{fffd}\n  How\n  * - l  Does - l (loud)\n    g  Does g\n  Menu\n    ?  Does ?"
        );
    }

    #[test]
    fn a_search_says_what_it_has_come_to_and_where_it_found() {
        use vyne_protocol::Position;
        let mut looking = Search {
            query: "a\u{1b}".into(),
            forward: true,
            regex: false,
            folds: true,
            wrapped: false,
            failing: false,
            pending: true,
            error: None,
            number: None,
            total: None,
            more: false,
        };
        assert_eq!(search(&looking, &[]), "I-search: a\u{fffd}  [looking]");
        assert!(!finished(&looking));
        looking.pending = false;
        // It has still to count.
        assert!(!finished(&looking));
        looking.error = Some("unclosed group".into());
        assert!(finished(&looking));

        let at = |line, column| Position { line, column };
        let found = |line, face: &str| Highlight {
            start: at(line, 1),
            end: at(line, 3),
            face: face.into(),
        };
        let done = Search {
            query: "ab".into(),
            forward: false,
            regex: true,
            folds: false,
            wrapped: true,
            failing: true,
            pending: false,
            error: None,
            number: Some(2),
            total: Some(9),
            more: true,
        };
        assert!(finished(&done));
        let mut highlights: Vec<Highlight> =
            (0..30).map(|line| found(line, "lazy-highlight")).collect();
        highlights[20] = found(20, "isearch");
        let shown = search(&done, &highlights);
        let (line, places) = shown.split_once('\n').unwrap();
        assert_eq!(
            line,
            "Failing Wrapped Regexp I-search backward: ab  [2/9+]  [exact case]"
        );
        // The current one is among those printed.
        assert!(
            places.starts_with("matches at 16:1-16:3 17:1-17:3"),
            "{places}"
        );
        assert!(places.contains(" 21:1-21:3* "), "{places}");
        assert!(places.ends_with(" 25:1-25:3 of 30"), "{places}");
    }
}
