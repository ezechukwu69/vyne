//! Debugging over the Debug Adapter Protocol, against a small adapter written here:
//! launched or reached over TCP, several at once in two projects, requests of any
//! kind from Scheme and hooks, and breakpoints that follow edits.

use crate::common;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use common::{Directory, Silent, TestClient};
use serde_json::{Value, json};
use vyne_protocol::{Attach, Capabilities};
use vyne_server::{Options, Process, Server, Spawn};

/// Runs `fake-dap` here, and any other program as a silent language server.
pub struct Fake;

impl Spawn for Fake {
    fn spawn(&self, command: &[String], directory: &Path) -> io::Result<Process> {
        if command.first().map(String::as_str) != Some("fake-dap") {
            return Silent.spawn(command, directory);
        }
        let (ours, theirs) = UnixStream::pair()?;
        let output = ours.try_clone()?;
        let closing = ours.try_clone()?;
        thread::spawn(move || adapter(Box::new(theirs)));
        Ok(Process {
            input: Box::new(ours),
            output: Box::new(output),
            end: Box::new(move |_| {
                let _ = closing.shutdown(std::net::Shutdown::Both);
            }),
        })
    }
}

pub trait Duplex: Read + Write + Send {
    fn duplicate(&self) -> io::Result<Box<dyn Duplex>>;
}

impl Duplex for UnixStream {
    fn duplicate(&self) -> io::Result<Box<dyn Duplex>> {
        Ok(Box::new(self.try_clone()?))
    }
}

impl Duplex for TcpStream {
    fn duplicate(&self) -> io::Result<Box<dyn Duplex>> {
        Ok(Box::new(self.try_clone()?))
    }
}

fn read(input: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn said(category: &str, text: String) -> Value {
    json!({"type": "event", "event": "output", "body": {"category": category, "output": text}})
}

/// A debug adapter of the protocol's shape: it answers the start-up, says it stopped
/// at the first breakpoint it was given, answers `threads`, `echo` and Flutter's
/// `hotReload`, asks a question of its own, and ends on `disconnect`.
pub fn adapter(stream: Box<dyn Duplex>) {
    let mut writer = stream.duplicate().unwrap();
    let mut input = BufReader::new(stream);
    let mut seq = 0;
    let mut send = |mut message: Value| {
        seq += 1;
        message["seq"] = json!(seq);
        let body = message.to_string();
        let framed = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        writer.write_all(framed.as_bytes()).is_ok()
    };
    let mut breakpoints = Vec::new();
    let mut breakpoints_file = Value::Null;
    while let Some(message) = read(&mut input) {
        let command = message["command"].as_str().unwrap_or_default().to_owned();
        if message["type"] == "response" {
            // The answer to the question it asked: refused, but answered.
            let text = format!("asked and told {}\n", message["success"]);
            send(said("console", text));
            continue;
        }
        let respond = |body: Value| {
            json!({"type": "response", "request_seq": message["seq"], "success": true,
                   "command": command, "body": body})
        };
        let ok = match command.as_str() {
            "initialize" => send(respond(json!({"supportsConfigurationDoneRequest": true}))),
            "launch" | "attach" => {
                let name = message["arguments"]["name"].clone();
                let program = message["arguments"]["program"].clone();
                send(said(
                    "stdout",
                    format!(
                        "{command}ed {name} of {program} {}\n",
                        message["arguments"]["args"]
                    ),
                )) && send(json!({"type": "event", "event": "initialized"}))
                    && send(respond(json!({})))
            }
            "setBreakpoints" => {
                breakpoints_file = message["arguments"]["source"]["path"].clone();
                let given = message["arguments"]["breakpoints"].as_array().cloned();
                let lines = given.unwrap_or_default();
                breakpoints.extend(lines.iter().map(|one| one["line"].clone()));
                let verified: Vec<Value> = lines
                    .iter()
                    .map(|one| json!({"verified": true, "line": one["line"]}))
                    .collect();
                send(respond(json!({"breakpoints": verified})))
            }
            "configurationDone" => {
                let ok = send(respond(json!({})))
                    && send(json!({"type": "request", "command": "runInTerminal",
                                   "arguments": {"args": ["x"]}}));
                match breakpoints.first() {
                    Some(line) => {
                        ok && send(said("stdout", format!("stopping at {line}\n")))
                            && send(json!({"type": "event", "event": "stopped",
                                           "body": {"reason": "breakpoint", "threadId": 1}}))
                    }
                    None => ok,
                }
            }
            "threads" => send(respond(
                json!({"threads": [{"id": 1, "name": "main"}, {"id": 2, "name": "worker"}]}),
            )),
            "next" => {
                let thread = &message["arguments"]["threadId"];
                send(said("stdout", format!("next on thread {thread}\n")))
                    && send(respond(json!({})))
            }
            "stackTrace" | "scopes" | "variables" | "evaluate" => {
                // Numbers that name things must be whole, as adapters read them.
                let arguments = &message["arguments"];
                let named = ["threadId", "frameId", "variablesReference"];
                let wrong: Vec<&str> = named
                    .into_iter()
                    .filter(|name| !arguments[*name].is_null() && !arguments[*name].is_i64())
                    .collect();
                if !wrong.is_empty() {
                    send(said("stderr", format!("not whole: {wrong:?}\n")));
                }
                let path = message["arguments"]["expression"]
                    .as_str()
                    .unwrap_or_default();
                let body = match command.as_str() {
                    "stackTrace" => json!({"stackFrames": [
                        {"id": 7, "name": "main", "line": 2, "column": 1,
                         "source": {"path": breakpoints_file.clone()}}]}),
                    "scopes" => json!({"scopes": [{"name": "Locals", "variablesReference": 9}]}),
                    "variables" => {
                        json!({"variables": [{"name": "x", "value": "42", "variablesReference": 0}]})
                    }
                    _ => {
                        // `print N` has the program print that many lines.
                        let lines = path.strip_prefix("print ").and_then(|n| n.parse().ok());
                        for n in 1..=lines.unwrap_or(0_u32) {
                            send(said("stdout", format!("printed {n}\n")));
                        }
                        json!({"result": format!("{path} is 42"), "variablesReference": 0})
                    }
                };
                send(respond(body))
            }
            "echo" => send(respond(message["arguments"].clone())),
            "hotReload" => {
                let reason = message["arguments"]["reason"].as_str().unwrap_or("none");
                send(said("stdout", format!("Reloaded for {reason}\n"))) && send(respond(json!({})))
            }
            "disconnect" => {
                let _ = send(respond(json!({})));
                let _ = send(json!({"type": "event", "event": "terminated"}));
                return;
            }
            _ => send(json!({"type": "response", "request_seq": message["seq"],
                             "success": false, "command": command,
                             "message": "unknown request"})),
        };
        if !ok {
            return;
        }
    }
}

/// An adapter listening on a port, for one connection.
pub fn listening() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            adapter(Box::new(stream));
        }
    });
    port
}

pub fn server(scheme: String) -> Server {
    common::isolated(Options {
        spawn: Arc::new(Fake),
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap()
}

#[test]
fn two_projects_run_adapters_side_by_side_and_scripts_ask_them_anything() {
    let one = Directory::new();
    let two = Directory::new();
    let file = one.file("main.rs", "fn main() {\n    one();\n    two();\n}\n");
    let (first, second) = (one.0.display(), two.0.display());
    let port = listening();
    let scheme = format!(
        r#"
(define-command "t-launch" "user" "Launch." "C-c z l"
  (lambda (cx)
    (debug-set-breakpoints! cx "{file}" (list (list 3)))
    (%debug-launch! cx "first" "fake" (list "fake-dap") "{first}" "launch" "{{\"name\": \"one\"}}")))
(bind-key "C-c z l" "t-launch")
(define-command "t-connect" "user" "Connect." "C-c z c"
  (lambda (cx)
    (%debug-connect! cx "second" "fake" "127.0.0.1" {port} "{second}" "attach" "{{\"name\": \"two\"}}")))
(bind-key "C-c z c" "t-connect")
(define-command "t-ask" "user" "Ask." "C-c z a"
  (lambda (cx)
    (debug-request! cx (debug-focused cx "{first}") "echo" "{{\"x\": 1}}" "t-told")
    (debug-request! cx (debug-focused cx "{second}") "nothing" "" "t-told")))
(bind-key "C-c z a" "t-ask")
(define-command "t-told" "user" "Told." "C-c z t"
  (lambda (cx)
    (define data (command-data cx))
    (message! cx (string-append "told " (list-ref data 1) " " (list-ref data 2) " " (list-ref data 3)))))
(define-command "t-count" "user" "Count." "C-c z n"
  (lambda (cx)
    (define all (debug-sessions cx))
    (message! cx (string-append "sessions " (number->string (length all))
                                (if (null? all) "" (string-append " " (list-ref (car all) 4)))))))
(bind-key "C-c z n" "t-count")
(define-command "t-stop" "user" "Stop." "C-c z s"
  (lambda (cx)
    (debug-stop! cx (debug-focused cx "{first}"))
    (debug-stop! cx (debug-focused cx "{second}"))))
(bind-key "C-c z s" "t-stop")
(add-hook! "debug-event-hook" "t"
  (lambda (cx)
    (message! cx (string-append "event " (list-ref (hook-data cx) 1)))))
"#
    );
    let server = server(scheme);
    let mut a = TestClient::new(&server);
    a.show(&file);

    a.run("C-c z l");
    a.hear("event initialized");
    a.hear("event stopped");
    a.run("C-c z c");
    a.hear("event initialized");
    a.run("C-c z n");
    a.hear("sessions 2 stopped");

    // Any request, and the answer comes later to the command named.
    a.run("C-c z a");
    // The two adapters may answer in either order.
    a.until(|client| {
        [
            "told echo true {\"x\":1}",
            "told nothing false unknown request",
        ]
        .iter()
        .all(|told| client.said.iter().any(|said| said.contains(told)))
    });
    a.said.clear();

    // Output went to each session's buffer, the adapter's own question was answered,
    // and the breakpoint was sent before it was configured.
    a.run("C-x b * d e b u g SPC f i r s t * RET");
    a.until(|client| client.text().contains("asked and told false"));
    assert!(a.text().contains("launched \"one\""), "{}", a.text());
    assert!(a.text().contains("stopping at 3"), "{}", a.text());
    a.run("C-x b * d e b u g SPC s e c o n d * RET");
    a.until(|client| client.text().contains("attached \"two\""));

    a.run("C-c z s");
    a.hear("event ended");
    a.hear("event ended");
    a.run("C-c z n");
    a.hear("sessions 0");
}

#[test]
fn a_breakpoint_follows_lines_added_above_it() {
    let d = Directory::new();
    let file = d.file("main.rs", "a\nb\nc\n");
    let scheme = format!(
        r#"
(define-command "t-set" "user" "Set." "C-c z b"
  (lambda (cx) (debug-set-breakpoints! cx "{file}" (list (list 2 "x > 1")))))
(bind-key "C-c z b" "t-set")
(define-command "t-where" "user" "Where." "C-c z w"
  (lambda (cx)
    (message! cx (string-append "at " (number->string (list-ref (car (debug-breakpoints cx)) 1))))))
(bind-key "C-c z w" "t-where")
"#
    );
    let server = server(scheme);
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("C-c z b");
    a.run("C-c z w");
    a.hear("at 2");
    a.run("x RET y RET");
    a.run("C-c z w");
    a.hear("at 4");
    let signs = &a.window().signs;
    assert!(signs.iter().any(|sign| sign.line == 3), "{signs:?}");
}

#[test]
fn margin_marks_are_sent_in_the_order_of_their_lines() {
    let d = Directory::new();
    let file = d.file("main.rs", "a\nb\nc\nd\n");
    let scheme = r#"
(define-command "t-mark" "user" "Mark." "C-c z m"
  (lambda (cx)
    (%ui-decorate! cx "main.rs" "user" "low" "gutter" 3 0 0 "●" "warning" "")
    (%ui-decorate! cx "main.rs" "user" "high" "gutter" 1 0 0 "●" "warning" "")))
(bind-key "C-c z m" "t-mark")
"#;
    let server = server(scheme.to_owned());
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("C-c z m");
    a.until(|client| client.window().signs.len() == 2);
    let lines: Vec<u64> = a.window().signs.iter().map(|sign| sign.line).collect();
    assert_eq!(lines, [1, 3]);
}

#[test]
fn saving_a_dart_file_hot_reloads_the_flutter_app_of_its_project() {
    let d = Directory::new();
    d.file("pubspec.yaml", "name: app\n");
    d.file(
        ".vyne-launch.json",
        "{\n  // as VS Code writes it\n  \"configurations\": [\n    {\"name\": \"app\", \"type\": \"flutter\", \"request\": \"launch\", \"program\": \"${workspaceFolder}/lib/main.dart\"},\n  ]\n}\n",
    );
    let file = d.file("main.dart", "void main() {}\n");
    // The adapter Vyne declares for Flutter, pointed at the one here.
    let scheme = r#"(define-debug-adapter! "flutter" (list "fake-dap") (list "dart-mode"))"#;
    let server = server(scheme.to_owned());
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("M-x d e b u g - s t a r t RET");
    a.run("a p p RET");
    a.run("y e s RET");
    a.hear("Starting app");
    a.run("C-x b * d e b u g SPC a p p * RET");
    a.until(|client| client.text().contains("launched"));
    a.run("C-x b m a i n . d a r t RET");
    a.run("x C-x C-s");
    // The hook runs while a window shows the file it saved.
    a.hear("Wrote");
    a.settle();
    a.run("C-x b * d e b u g SPC a p p * RET");
    a.until(|client| client.text().contains("Reloaded for save"));
}

#[test]
fn a_stop_shows_its_place_and_expressions_are_evaluated_there() {
    let d = Directory::new();
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    let file = d.file("main.rs", "fn main() {\n    let x = 42;\n}\n");
    let scheme = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(scheme.to_owned());
    let mut a = TestClient::new(&server);
    a.show(&file);
    // A breakpoint on the second line, then the adapter of the buffer's mode.
    a.run("C-n C-c d b");
    a.run("C-x b * s c r a t c h * RET");
    a.show(&file);
    a.run("C-c d d");
    a.run("l l d b : SPC d e f a u l t RET");
    a.hear("Stopped: breakpoint");
    // The frame's place is shown, at its line.
    a.until(|client| client.window().name == "main.rs" && client.window().cursor.line == 1);
    a.settle();
    a.run("C-c d : x RET");
    a.hear("x is 42");
    // The console takes one expression after another, and keeps them with their values.
    a.run("C-c d C");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("y RET");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("z RET");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("C-g");
    a.until(|client| client.text().contains("> z\nz is 42"));
    assert!(a.text().contains("> y\ny is 42\n"), "{}", a.text());
    // Another thread chosen, which a step then acts on.
    a.run("C-x b m a i n . r s RET");
    a.run("C-c d t");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("w o r k e r RET");
    a.hear("Thread worker (2)");
    a.settle();
    a.run("C-c d n");
    a.run("C-c d o");
    a.run("C-x o");
    a.until(|client| client.text().contains("next on thread 2"));
    assert!(a.text().contains("launched"), "{}", a.text());
    assert!(!a.text().contains("not whole"), "{}", a.text());
}

#[test]
fn a_stop_shows_the_locals_inline_and_running_on_takes_them_away() {
    let d = Directory::new();
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    // x is named on the stop's line, in a comment and a string above it, and below it.
    let file = d.file(
        "main.rs",
        "fn main() { // x\n    let x = 42;\n    print(\"x\", x);\n}\n",
    );
    let scheme = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(scheme.to_owned());
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("C-n C-c d b");
    a.run("C-x b * s c r a t c h * RET");
    a.show(&file);
    a.run("C-c d d");
    a.run("l l d b : SPC d e f a u l t RET");
    a.hear("Stopped: breakpoint");
    a.until(|client| {
        client
            .window()
            .notes
            .iter()
            .any(|note| note.line == 1 && note.text.contains("x = 42"))
    });
    // Only the code that has run has values: not comments, strings or later lines.
    let lines: Vec<_> = (a.window().notes.iter())
        .filter(|note| note.text.contains("x = 42"))
        .map(|note| note.line)
        .collect();
    assert_eq!(lines, [1]);
    // Running on takes it away.
    a.run("C-c d n");
    a.until(|client| {
        !client
            .window()
            .notes
            .iter()
            .any(|note| note.text.contains("x = 42"))
    });
}

/// A client with a program stopped at a breakpoint on the second line of `main.rs`.
fn stopped(d: &Directory, server: &Server, capabilities: Capabilities) -> TestClient {
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    let file = d.file("main.rs", "fn main() {\n    let x = 42;\n    run();\n}\n");
    let mut a = TestClient::declaring(server, Attach::New, capabilities).unwrap();
    a.show(&file);
    a.run("C-n C-c d b");
    a.run("C-c d d");
    a.run("l l d b : SPC d e f a u l t RET");
    a.hear("Stopped: breakpoint");
    a.until(|client| {
        let notes = &client.window().notes;
        notes.iter().any(|note| note.text.contains("x = 42"))
    });
    a
}

/// The row under the cursor and the rows of the debugging panel's section of a label,
/// and whether it has the keyboard.
fn section(client: &TestClient, label: &str) -> Option<(Option<u64>, Vec<String>, bool)> {
    fn element(node: &vyne_protocol::Node, label: &str) -> Option<u64> {
        let named = matches!(
            node.attributes.get("label"),
            Some(vyne_protocol::Value::Text(found)) if found == label
        );
        if let (true, Some(vyne_protocol::Value::Integer(id))) = (named, node.attributes.get("id"))
        {
            return u64::try_from(*id).ok();
        }
        node.children.iter().find_map(|child| match child {
            vyne_protocol::Element::Node(node) => element(node, label),
            vyne_protocol::Element::Window(_) => None,
        })
    }
    client.surfaces.values().find_map(|surface| {
        let id = element(&surface.root, label)?;
        let page = surface.pages.iter().find(|page| page.element == id)?;
        let rows = page.rows.iter().map(|row| row.cells[0].text.clone());
        Some((page.cursor, rows.collect(), surface.focus == Some(id)))
    })
}

/// The window that shows the buffer of a name, whether or not it has the keyboard.
fn window_of<'a>(client: &'a TestClient, name: &str) -> Option<&'a vyne_protocol::TextWindow> {
    fn find<'a>(
        element: &'a vyne_protocol::Element,
        name: &str,
    ) -> Option<&'a vyne_protocol::TextWindow> {
        match element {
            vyne_protocol::Element::Window(window) => (window.name == name).then_some(window),
            vyne_protocol::Element::Node(node) => {
                node.children.iter().find_map(|child| find(child, name))
            }
        }
    }
    find(&client.view.as_ref()?.root, name)
}

#[test]
fn a_panel_opened_after_a_stop_is_filled_and_walked_by_keys_that_leave_it_focused() {
    let d = Directory::new();
    let scheme = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(scheme.to_owned());
    let surfaces = Capabilities {
        elements: vec!["surface".to_owned(), vyne_protocol::SPLIT.to_owned()],
        ..Capabilities::default()
    };
    let mut a = stopped(&d, &server, surfaces);
    a.run("C-n");
    assert_eq!(a.window().cursor.line, 2);
    a.run("C-c d p");
    // What the stop found is there, and the keyboard is on the call stack's first
    // row, the only one shown as chosen.
    a.until(|client| {
        section(client, "Call stack").is_some_and(|(cursor, rows, focused)| {
            focused && cursor == Some(0) && rows == ["main  main.rs:2"]
        })
    });
    assert_eq!(
        section(&a, "Debug sessions").map(|(cursor, ..)| cursor),
        Some(None)
    );
    // RET on a frame goes there in the code's window; the panel keeps the keyboard.
    a.run("RET");
    a.until(|client| window_of(client, "main.rs").is_some_and(|code| code.cursor.line == 1));
    assert!(
        !window_of(&a, "main.rs").unwrap().focused,
        "the code took the keyboard"
    );
    a.run("3");
    a.until(|client| {
        section(client, "Variables").is_some_and(|(_, rows, focused)| focused && rows == ["Locals"])
    });
    a.run("RET");
    a.until(|client| {
        section(client, "Variables").is_some_and(|(_, rows, _)| rows == ["Locals", "x = 42"])
    });
    a.run("5");
    a.until(|client| section(client, "Breakpoints").is_some_and(|(.., focused)| focused));
    a.run("C-g");
    a.until(|client| client.window().focused && client.window().name == "main.rs");
}

#[test]
fn output_is_followed_until_following_is_turned_off() {
    let d = Directory::new();
    let scheme = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(scheme.to_owned());
    let mut a = stopped(&d, &server, Capabilities::default());
    a.run("C-c d o");
    a.until(|client| client.window().name == "*debug lldb: default*");
    // The window starts at the end of what is there.
    a.until(|client| client.text().contains("stopping at 2"));
    let print = |a: &mut TestClient, lines: u32| {
        let typed: Vec<String> = lines.to_string().chars().map(String::from).collect();
        let all = a.window().line_count + u64::from(lines);
        a.run(&format!("C-c d : p r i n t SPC {} RET", typed.join(" ")));
        a.hear(&format!("print {lines} is 42"));
        // The message may be sent before the view that holds the lines.
        a.until(|client| client.window().line_count == all);
    };
    let last = |a: &TestClient| a.window().cursor.line;
    print(&mut a, 60);
    let end = last(&a);
    assert!(a.text().contains("printed 60"), "{:?}", a.window());
    // Followed: back at the end though the cursor was moved away.
    a.run("M-<");
    print(&mut a, 3);
    assert_eq!(last(&a), end + 3);
    // Not followed: neither a cursor at the start nor one at the end is moved.
    a.run("C-c d f");
    a.hear("Not following the output");
    assert!(format!("{:?}", a.window()).contains("not following"));
    a.run("M-<");
    print(&mut a, 2);
    assert_eq!(last(&a), 0);
    a.run("M->");
    let end = last(&a);
    print(&mut a, 2);
    assert_eq!(last(&a), end);
    // On again, it goes to the end at once, and the mark goes.
    a.run("C-c d f");
    a.hear("Following the output");
    assert_eq!(last(&a), end + 2);
    assert!(!format!("{:?}", a.window()).contains("not following"));
}

#[test]
fn a_key_shows_the_output_in_a_panel_at_the_bottom_and_brings_it_back_at_its_size() {
    let d = Directory::new();
    let scheme = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(scheme.to_owned());
    let split = Capabilities {
        elements: vec![vyne_protocol::SPLIT.to_owned()],
        ..Capabilities::default()
    };
    let mut a = stopped(&d, &server, split);
    let output = "*debug lldb: default*";
    let console = "*debug console lldb: default*";
    // The pane: its rows, and whether it is at the end of what it holds.
    let pane = |a: &TestClient, name: &str| {
        window_of(a, name).map(|window| {
            let at_end = window.cursor.line + 1 == window.line_count;
            (window.rows, window.focused, at_end)
        })
    };
    a.run("C-c d O");
    a.until(|client| window_of(client, output).is_some());
    let (rows, focused, at_end) = pane(&a, output).unwrap();
    assert!(!focused, "the code lost the keyboard");
    assert!(at_end, "the output is not followed: {:?}", a.view);
    // Made taller from inside it, and put away with the same key.
    a.run("C-x o C-u 3 C-x ^");
    a.until(|client| pane(client, output).is_some_and(|(now, ..)| now > rows));
    let tall = pane(&a, output).unwrap().0;
    a.run("C-c d O");
    a.until(|client| window_of(client, output).is_none());
    assert!(window_of(&a, "main.rs").unwrap().focused);
    a.run("C-c d O");
    a.until(|client| pane(client, output).is_some_and(|(now, ..)| now == tall));
    // The console takes the same pane, and the key puts that away too and brings the
    // console back.
    a.run("C-c d C");
    a.until(|client| window_of(client, console).is_some());
    assert!(window_of(&a, output).is_none(), "{:?}", a.view);
    a.run("C-g C-c d O");
    a.until(|client| window_of(client, console).is_none());
    a.run("C-c d O");
    a.until(|client| pane(client, console).is_some_and(|(now, ..)| now == tall));
}

/// The adapter of the tests, and a client that draws splits, with a program stopped.
fn split(d: &Directory, scheme: &str) -> (Server, TestClient) {
    let adapter = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(format!("{adapter}{scheme}"));
    let split = Capabilities {
        elements: vec![vyne_protocol::SPLIT.to_owned()],
        ..Capabilities::default()
    };
    let client = stopped(d, &server, split);
    (server, client)
}

const OUTPUT: &str = "*debug lldb: default*";
const CONSOLE: &str = "*debug console lldb: default*";

/// Whether a window of a buffer shows a line with a text in it.
fn shows(client: &TestClient, name: &str, text: &str) -> bool {
    let window = window_of(client, name);
    window.is_some_and(|window| window.lines.iter().any(|line| line.text.contains(text)))
}

#[test]
fn the_console_is_followed_until_following_is_turned_off_there() {
    let d = Directory::new();
    let (_server, mut a) = split(&d, "");
    // The console's prompt comes back once what was asked is answered and written.
    let asking = |client: &TestClient| {
        let view = client.view.as_ref();
        view.and_then(|view| view.prompt.as_ref())
            .is_some_and(|prompt| prompt.label == "Debug> " && prompt.input.is_empty())
    };
    a.run("C-c d C");
    a.until(asking);
    let ask = |a: &mut TestClient, letter: char| {
        a.run(&format!("{letter} RET"));
        a.until(asking);
    };
    for letter in "abcdefg".chars() {
        ask(&mut a, letter);
    }
    // More than the pane holds, and the end of it is what shows.
    a.until(|client| shows(client, CONSOLE, "g is 42"));
    // Scrolled up, it goes to the end again with the next.
    a.run("C-g C-x o M-< C-x o");
    a.until(|client| shows(client, CONSOLE, "a is 42"));
    a.run("C-c d C");
    ask(&mut a, 'h');
    a.until(|client| shows(client, CONSOLE, "h is 42"));
    // Turned off from within it, it stays where it is read.
    a.run("C-g C-x o C-c d f");
    a.hear(&format!("Not following the output of {CONSOLE}"));
    a.run("M-< C-x o C-c d C");
    ask(&mut a, 'i');
    a.run("C-g");
    a.settle();
    assert!(shows(&a, CONSOLE, "a is 42"), "{:?}", a.view);
    assert!(!shows(&a, CONSOLE, "i is 42"), "{:?}", a.view);
    // The panel reached from it is its own project's.
    a.run("C-x o C-c d p");
    a.until(|client| client.window().name.starts_with("*debug: "));
    let project = d.0.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        a.window().name.ends_with(&format!("{project}*")),
        "{}",
        a.window().name
    );
}

#[test]
fn a_new_session_starts_followed_though_the_last_of_its_name_was_not() {
    let d = Directory::new();
    let (_server, mut a) = split(&d, "");
    a.run("C-c d f");
    a.hear("Not following the output");
    a.run("C-c d q");
    a.hear("Debug session ended");
    a.run("C-c d O");
    a.until(|client| window_of(client, OUTPUT).is_some());
    let marked = |a: &TestClient| format!("{:?}", window_of(a, OUTPUT)).contains("not following");
    assert!(marked(&a));
    a.run("C-c d d");
    a.run("l l d b : SPC d e f a u l t RET");
    a.hear("Stopped: breakpoint");
    a.until(|client| shows(client, OUTPUT, "stopping at 2"));
    assert!(!marked(&a), "{:?}", a.view);
}

#[test]
fn the_pane_keeps_its_size_from_other_bottom_panels_and_shows_its_own_project() {
    let d = Directory::new();
    let logs = r#"(display-rule! 'logs (list 'name "*messages*") (list 'panel-bottom) 70 #t)"#;
    let (_server, mut a) = split(&d, logs);
    let rows = |a: &TestClient| window_of(a, OUTPUT).map(|window| window.rows);
    a.run("C-c d O");
    a.until(|client| window_of(client, OUTPUT).is_some());
    let usual = rows(&a).unwrap();
    a.run("C-c d O");
    a.until(|client| window_of(client, OUTPUT).is_none());
    // Another panel at the bottom, taller, comes and goes.
    a.run("C-x b * m e s s a g e s * RET");
    a.until(|client| client.window().name == "*messages*");
    a.run("C-x 0");
    a.until(|client| window_of(client, "*messages*").is_none());
    a.run("C-c d O");
    a.until(|client| window_of(client, OUTPUT).is_some());
    assert_eq!(rows(&a), Some(usual));
    // Once the session has ended its output is this project's still, and no other's.
    a.run("C-c d O C-c d q");
    a.hear("Debug session ended");
    let other = Directory::new();
    other.file("Cargo.toml", "[package]\nname = \"other\"\n");
    a.show(&other.file("other.rs", "fn main() {}\n"));
    a.run("C-c d O");
    a.hear("No debug session in this project");
    assert!(window_of(&a, OUTPUT).is_none(), "{:?}", a.view);
    a.run("C-x b m a i n . r s RET C-c d O");
    a.until(|client| window_of(client, OUTPUT).is_some());
}

#[test]
fn a_session_outlives_the_client_that_started_it() {
    let d = Directory::new();
    let root = d.0.display().to_string();
    let scheme = format!(
        r#"
(define-command "t-launch" "user" "Launch." "C-c z l"
  (lambda (cx) (%debug-launch! cx "kept" "fake" (list "fake-dap") "{root}" "launch" "{{}}")))
(bind-key "C-c z l" "t-launch")
(define-command "t-count" "user" "Count." "C-c z n"
  (lambda (cx) (message! cx (string-append "sessions " (number->string (length (debug-sessions cx)))))))
(bind-key "C-c z n" "t-count")
(define-command "t-stop" "user" "Stop." "C-c z s"
  (lambda (cx) (debug-stop! cx (debug-focused cx "{root}"))))
(bind-key "C-c z s" "t-stop")
(add-hook! "debug-event-hook" "t"
  (lambda (cx) (message! cx (string-append "event " (list-ref (hook-data cx) 1)))))
"#
    );
    let server = server(scheme);
    let mut a = TestClient::new(&server);
    a.run("C-c z l");
    a.hear("event initialized");
    drop(a);
    let mut b = TestClient::new(&server);
    b.run("C-c z n");
    b.hear("sessions 1");
    // Its events now come here.
    b.run("C-c z s");
    b.hear("event ended");
}

#[test]
fn a_configuration_builds_first_and_starts_only_if_that_succeeds() {
    let d = Directory::new();
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    d.file(
        ".vyne-launch.json",
        r#"{"configurations": [
            {"name": "fails", "type": "lldb", "request": "launch", "vyneBuild": "exit 3"},
            {"name": "builds", "type": "lldb", "request": "launch", "vyneBuild": "echo built"}]}"#,
    );
    let file = d.file("main.rs", "fn main() {}\n");
    let scheme = r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))"#;
    let server = server(scheme.to_owned());
    let mut a = TestClient::new(&server);
    a.show(&file);
    let asked = |client: &TestClient| {
        let view = client.view.as_ref();
        view.is_some_and(|view| view.prompt.is_some())
    };
    // The project's own file is asked about, and refusing, the default, runs nothing.
    a.run("C-c d d");
    a.run("f a i l s RET");
    a.until(asked);
    a.run("RET");
    a.settle();
    assert!(
        !a.said.iter().any(|said| said.contains("Compilation")),
        "{:?}",
        a.said
    );
    a.run("C-c d d");
    a.run("f a i l s RET");
    a.run("y e s RET");
    a.hear("Compilation exited with code 3");
    assert!(
        !a.said.iter().any(|said| said.contains("Starting")),
        "{:?}",
        a.said
    );
    a.run("C-x b m a i n . r s RET");
    a.run("C-c d d");
    a.run("b u i l d s RET");
    a.hear("Compilation finished");
    a.hear("Starting builds");
    a.run("C-c d o");
    a.run("C-x o");
    a.until(|client| client.text().contains("launched"));
    // Trust taken back, the project is asked about again.
    a.run("C-x b m a i n . r s RET");
    a.run("M-x p r o j e c t - r e v o k e - t r u s t RET");
    a.hear("No longer trusted");
    a.run("C-c d d");
    a.run("b u i l d s RET");
    a.until(asked);
}

#[test]
fn a_debug_lens_builds_a_program_and_starts_it_only_if_that_succeeds() {
    use std::os::unix::fs::PermissionsExt;
    let d = Directory::new();
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    let file = d.file("main.rs", "fn main() {}\n");
    // A build that says what it made, as cargo does, or fails.
    let build = d.file(
        "build.sh",
        "if [ \"$1\" = fail ]; then exit 3; fi\n\
         echo '{\"reason\":\"compiler-artifact\",\"target\":{\"kind\":[\"bin\"]},\"executable\":\"/made/app\"}'\n",
    );
    std::fs::set_permissions(&build, std::fs::Permissions::from_mode(0o755)).unwrap();
    let launch = r#"{\"name\": \"lens\", \"args\": [\"x\", \"--exact\"], \"cwd\": \"/p\"}"#;
    let scheme = format!(
        r#"(define-debug-adapter! "lldb" (list "fake-dap") (list "rust-mode"))
(define-command "t-lens" "user" "Debug a lens." "C-c z l"
  (lambda (cx)
    (%lens-debug cx "{root}" "build" "{launch}" (list "/bin/sh" "{build}" "ok"))))
(define-command "t-lens-fails" "user" "Debug a lens that fails." "C-c z f"
  (lambda (cx)
    (%lens-debug cx "{root}" "build" "{launch}" (list "/bin/sh" "{build}" "fail"))))
(bind-key "C-c z l" "t-lens")
(bind-key "C-c z f" "t-lens-fails")"#,
        root = d.0.display(),
    );
    let server = server(scheme);
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("C-c z f");
    a.hear("Compilation exited with code 3");
    assert!(
        !a.said.iter().any(|said| said.contains("Starting")),
        "{:?}",
        a.said
    );
    a.run("C-x b m a i n . r s RET");
    a.run("C-c z l");
    a.hear("Starting lens");
    a.run("C-c d o");
    a.run("C-x o");
    a.until(|client| {
        client
            .text()
            .contains(r#"launched "lens" of "/made/app" ["x","--exact"]"#)
    });
}

/// The Debug lens of rust-analyzer, run as the owner's lldb-dap would: a test in a small
/// crate is built by cargo, and started under the real adapter, which prints its output.
#[test]
#[ignore = "builds a crate with cargo and runs lldb-dap, which it finds with xcrun or on the path"]
fn a_debug_lens_runs_a_test_under_lldb() {
    let found = std::process::Command::new("xcrun")
        .args(["-f", "lldb-dap"])
        .output()
        .ok()
        .filter(|found| found.status.success())
        .map(|found| String::from_utf8_lossy(&found.stdout).trim().to_owned())
        .or_else(|| {
            let path = std::env::var_os("PATH")?;
            let mut places = std::env::split_paths(&path).map(|place| place.join("lldb-dap"));
            places
                .find(|one| one.is_file())
                .map(|one| one.display().to_string())
        });
    let Some(adapter) = found else {
        println!("lldb-dap: not installed");
        return;
    };
    let d = Directory::new();
    d.file(
        "Cargo.toml",
        "[package]\nname = \"lensed\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    );
    std::fs::create_dir(d.0.join("src")).unwrap();
    let file = d.file(
        "src/lib.rs",
        "#[test]\nfn t() {\n    println!(\"hello from the test\");\n}\n",
    );
    let launch = r#"{\"name\": \"lens\", \"args\": [\"t\", \"--exact\", \"--nocapture\"], \"cwd\": \"{root}\"}"#;
    let scheme = format!(
        r#"(define-debug-adapter! "lldb" (list "{adapter}") (list "rust-mode"))
(define-command "t-lens" "user" "Debug a lens." "C-c z l"
  (lambda (cx)
    (%lens-debug cx "{root}" "cargo" "{launch}"
                 (list "cargo" "test" "--no-run" "--message-format=json"))))
(bind-key "C-c z l" "t-lens")"#,
        root = d.0.display(),
        launch = launch.replace("{root}", &d.0.display().to_string()),
    );
    let server = common::isolated(Options {
        scheme: Some(scheme),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("C-c z l");
    a.until_within(std::time::Duration::from_secs(300), |client| {
        client
            .said
            .iter()
            .any(|said| said.contains("Starting lens"))
    });
    a.hear("Starting lens");
    a.run("C-c d o");
    a.run("C-x o");
    a.until_within(std::time::Duration::from_secs(60), |client| {
        client.text().contains("hello from the test")
    });
    println!("{}", a.text());
}

#[test]
fn an_adapter_is_reached_at_the_host_and_port_that_are_typed() {
    let d = Directory::new();
    let file = d.file("main.rs", "fn main() {}\n");
    let server = server(
        r#"(add-hook! "debug-event-hook" "t"
  (lambda (cx) (message! cx (string-append "event " (list-ref (hook-data cx) 1)))))"#
            .to_owned(),
    );
    let mut a = TestClient::new(&server);
    a.show(&file);
    let connect = |a: &mut TestClient, at: &str| {
        a.run("C-c d c");
        for c in "lldb".chars() {
            a.press(&c.to_string());
        }
        a.run("RET");
        a.until(|client| {
            let view = client.view.as_ref();
            view.and_then(|view| view.prompt.as_ref())
                .is_some_and(|prompt| prompt.label == "Host and port: ")
        });
        for c in at.chars() {
            a.press(&c.to_string());
        }
        a.run("RET");
    };

    connect(&mut a, &format!("127.0.0.1:{}", listening()));
    a.hear("event initialized");

    // One that was listening a moment ago, and no longer is.
    let gone = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    connect(&mut a, &gone.to_string());
    a.hear(&format!(
        "nothing could be reached at {gone}: Connection refused"
    ));
    connect(&mut a, "nowhere");
    a.hear("Give host:port, such as 127.0.0.1:4711");
    server.stop().unwrap();
}
