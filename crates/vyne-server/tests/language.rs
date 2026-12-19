//! Language servers, with one written here in place of any real one.

use crate::common;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use common::*;
use serde_json::{Value, json};
use vyne_protocol::*;
use vyne_server::{Options, Process, Server, Spawn};

/// The far ends of a process the server thinks it runs.
struct Fake {
    heard: BufReader<UnixStream>,
    said: UnixStream,
}

impl Fake {
    /// The next message the editor sent.
    #[track_caller]
    fn next(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(
                self.heard.read_line(&mut line).unwrap() > 0,
                "it was closed"
            );
            if line == "\r\n" {
                break;
            }
            if let Some(rest) = line.strip_prefix("Content-Length: ") {
                length = rest.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        self.heard.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// The next message, which is to be of this method, and its parameters.
    #[track_caller]
    fn expect(&mut self, method: &str) -> Value {
        let message = self.next();
        assert_eq!(message["method"], method, "{message}");
        message["params"].clone()
    }

    fn say(&mut self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        let body = message.to_string();
        write!(self.said, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    }

    /// The next message that is not about a document, which is to be of this
    /// method.
    #[track_caller]
    fn expect_request(&mut self, method: &str) -> Value {
        loop {
            let message = self.next();
            let name = message["method"].as_str().unwrap_or_default();
            if !name.starts_with("textDocument/did") {
                assert_eq!(name, method, "{message}");
                break message;
            }
        }
    }

    /// The result of the next answer to what was asked under this number.
    #[track_caller]
    fn expect_reply(&mut self, id: u64) -> Value {
        loop {
            let message = self.next();
            if message["id"] == id && message.get("method").is_none() {
                break message["result"].clone();
            }
        }
    }

    /// Answers `initialize` with these capabilities, and takes what follows.
    fn start(&mut self, capabilities: Value) -> Value {
        let asked = self.next();
        assert_eq!(asked["method"], "initialize");
        let result = json!({ "capabilities": capabilities });
        self.say(json!({ "id": asked["id"], "result": result }));
        self.expect("initialized");
        asked["params"].clone()
    }
}

/// Hands the test a [`Fake`] for each process asked for.
struct Faked(Mutex<Sender<Fake>>);

impl Spawn for Faked {
    fn spawn(&self, command: &[String], _directory: &Path) -> io::Result<Process> {
        assert_eq!(command, ["fake"]);
        let (input, heard) = UnixStream::pair()?;
        let (output, said) = UnixStream::pair()?;
        heard.set_read_timeout(Some(LIMIT))?;
        // Ending the process closes both ways, as killing one does.
        let ends = (input.try_clone()?, output.try_clone()?);
        let heard = BufReader::new(heard);
        let _ = self.0.lock().unwrap().send(Fake { heard, said });
        Ok(Process {
            input: Box::new(input),
            output: Box::new(output),
            end: Box::new(move |_| {
                let _ = ends.0.shutdown(Shutdown::Both);
                let _ = ends.1.shutdown(Shutdown::Both);
            }),
        })
    }
}

/// A server whose language server for Rust is a [`Fake`], with more in its init file.
fn faked(more: &str) -> (Server, Receiver<Fake>) {
    let (processes, started) = mpsc::channel();
    let scheme = "(define-language-server! \"rust-analyzer\" (list \"fake\")
                    (list (list \"rust-mode\" \"rust\")) (list \"Cargo.toml\"))";
    let server = common::isolated(Options {
        spawn: Arc::new(Faked(Mutex::new(processes))),
        scheme: Some(format!("{scheme}\n{more}")),
        ..Options::default()
    });
    (server.unwrap(), started)
}

fn marked(client: &TestClient) -> Vec<(u64, u64, String)> {
    let found = client.window().font_lock.iter();
    found
        .filter(|one| one.face.starts_with("diagnostic-"))
        .map(|one| (one.start.column, one.end.column, one.face.clone()))
        .collect()
}

#[test]
fn a_server_is_told_what_changes_and_what_it_says_is_shown() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "// 😀 x\nfn main() {}\n");
    let (server, started) = faked("(set-setting! 'status-line-style 'classic)");
    let mut a = TestClient::new(&server);
    a.show(&path);

    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2, "save": { "includeText": false } },
    }));
    assert_eq!(asked["rootUri"], format!("file://{}", d.0.display()));
    let opened = fake.expect("textDocument/didOpen")["textDocument"].clone();
    assert_eq!(opened["languageId"], "rust");
    assert_eq!(opened["text"], "// 😀 x\nfn main() {}\n");
    let uri = opened["uri"].clone();

    // Only what is typed is sent, counted in UTF-16 units since none other is agreed.
    a.run("C-e é");
    let changed = fake.expect("textDocument/didChange");
    assert_eq!(changed["textDocument"]["version"], 2);
    let at = json!({ "line": 0, "character": 7 });
    assert_eq!(
        changed["contentChanges"],
        json!([{ "range": { "start": at, "end": at }, "text": "é" }])
    );

    // What was found in the text before the last keys is moved along with them.
    a.run("C-a z");
    fake.expect("textDocument/didChange");
    let found = json!({
        "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 5 } },
        "severity": 2,
        "message": "a face\nand more",
        "source": "fake",
        "tags": [2],
    });
    let params = json!({ "uri": uri, "version": 2, "diagnostics": [found] });
    fake.say(json!({ "method": "textDocument/publishDiagnostics", "params": params }));
    a.until(|client| !marked(client).is_empty());
    let sign = &a.window().signs;
    assert_eq!(
        (sign.len(), sign[0].line, sign[0].text.as_str()),
        (1, 0, "▲")
    );
    assert_eq!(sign[0].face, "diagnostic-warning");
    // The status line counts it and names the server, with no key typed since.
    let reads = |client: &TestClient, name: &str| {
        let mut all = client.window().status.iter();
        all.find(|one| one.name == name).map(|one| one.text.clone())
    };
    a.until(|client| reads(client, "diagnostics").as_deref() == Some("▲ 1"));
    assert_eq!(reads(&a, "server").as_deref(), Some("rust-analyzer"));
    // The `z` is a byte before it, and the face is four bytes long.
    assert_eq!(marked(&a), [(4, 8, "diagnostic-warning".to_owned())]);
    // Tagged as deprecated, it is struck through as well.
    let mut faces = a.window().font_lock.iter();
    assert!(faces.any(|one| one.face == "deprecated" && one.start.column == 4));
    // On the cursor's line it is written in full below, and from elsewhere in brief.
    let written = |client: &TestClient| {
        let notes = client.window().notes.iter();
        notes
            .map(|note| (note.line, note.text.clone(), note.below))
            .collect::<Vec<_>>()
    };
    let note = |text: &str, below| (0, text.to_owned(), below);
    let full = [note("▲ a face", true), note("  and more [fake]", true)];
    assert_eq!(written(&a), full);
    a.run("C-n");
    assert_eq!(written(&a), [note("a face", false)]);
    // Or nothing, where only the cursor's line is to be written.
    a.run("M-: ( s e t - s e t t i n g ! SPC ' i n l i n e - d i a g n o s t i c s - l i n e s SPC ' c u r r e n t ) RET");
    a.until(|client| written(client).is_empty());
    a.run("C-p");
    assert_eq!(written(&a), full);
    let toggle = "M-x t o g g l e - i n l i n e - d i a g n o s t i c s RET";
    // Then on rows of their own under the lines, pointing at the column, for all lines.
    a.run(toggle);
    a.hear("Inline diagnostics under the lines");
    let plain = |text: &str| {
        let mut out = String::new();
        let mut face = false;
        for c in text.chars() {
            match c {
                '\u{1}' => face = true,
                '\u{2}' => face = false,
                _ if !face => out.push(c),
                _ => {}
            }
        }
        out
    };
    let rows: Vec<_> = written(&a)
        .into_iter()
        .map(|(_, text, below)| (plain(&text), below))
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|(_, below)| *below));
    assert!(rows[0].0.trim_start().starts_with("└─ a face"), "{rows:?}");
    assert!(rows[1].0.trim_start().starts_with("and more"), "{rows:?}");
    a.run(toggle);
    a.hear("Inline diagnostics off");
    assert!(written(&a).is_empty());
    a.run(toggle);
    a.hear("Inline diagnostics on");
    assert_eq!(written(&a), full);
    a.run("C-f C-f C-f");
    let view = a.view.as_ref().unwrap();
    assert_eq!(view.documentation.as_deref(), Some("a face [fake]"));
    a.run("C-a M-g n");
    a.hear("warning: a face");
    assert_eq!(a.window().cursor, Position { line: 0, column: 4 });

    // A question it asks is answered.
    fake.say(json!({
        "id": "q", "method": "workspace/configuration", "params": { "items": [{}, {}] },
    }));
    assert_eq!(fake.next()["result"], json!([null, null]));

    a.run("C-x C-s");
    a.hear("Wrote");
    assert_eq!(
        fake.expect("textDocument/didSave")["textDocument"]["uri"],
        uri
    );

    // One that stops is started again, and given the text as it is.
    drop(fake);
    a.hear("is being started again");
    a.until(|client| marked(client).is_empty());
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 1, "positionEncoding": "utf-8" }));
    let opened = fake.expect("textDocument/didOpen")["textDocument"].clone();
    assert_eq!(opened["text"], "z// 😀 xé\nfn main() {}\n");

    // One that takes whole documents gets one.
    a.run("!");
    let changed = fake.expect("textDocument/didChange");
    assert_eq!(
        changed["contentChanges"],
        json!([{ "text": "z// !😀 xé\nfn main() {}\n" }])
    );

    // Reading the file again is a change like any other.
    a.run("C-x C-s");
    a.hear("Wrote");
    assert_eq!(
        fake.expect("textDocument/didSave")["textDocument"]["uri"],
        uri
    );
    d.file("a.rs", "new\ntext\n");
    a.run("C-x x g");
    let changed = fake.expect("textDocument/didChange");
    assert_eq!(
        changed["contentChanges"],
        json!([{ "text": "new\ntext\n" }])
    );

    a.run("C-x k RET");
    fake.expect("textDocument/didClose");
}

#[test]
fn a_server_is_asked_and_its_answers_are_acted_on_unless_overtaken() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let other = d.file("b.rs", "// 😀\n/*é*/ fn two() {}\n");
    let path = d.file("a.rs", "fn one() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": 1,
        "definitionProvider": true,
        "referencesProvider": {},
        "hoverProvider": true,
    }));
    assert_eq!(
        asked["capabilities"]["textDocument"]["definition"]["linkSupport"],
        true
    );
    let uri = fake.expect("textDocument/didOpen")["textDocument"]["uri"].clone();

    // Text still due goes before the question.
    a.run("x C-a M-.");
    fake.expect("textDocument/didChange");
    let question = fake.next();
    assert_eq!(question["method"], "textDocument/definition");
    assert_eq!(
        question["params"]["position"],
        json!({ "line": 0, "character": 0 })
    );
    let at = |line: u64, character: u64| {
        let start = json!({ "line": line, "character": character });
        json!({ "start": start, "end": start })
    };
    // A link into another file, counted in UTF-16 units.
    let link = json!({
        "targetUri": format!("file://{other}"),
        "targetRange": at(1, 0),
        "targetSelectionRange": at(1, 9),
    });
    fake.say(json!({ "id": question["id"], "result": [link] }));
    a.until(|client| {
        client.window().cursor
            == Position {
                line: 1,
                column: 10,
            }
    });
    // That file is a document of the server too.
    fake.expect("textDocument/didOpen");

    // And back.
    a.run("M-,");
    a.until(|client| client.window().cursor == Position { line: 0, column: 0 });

    // Of several places, each is listed from the project's root with its line's code,
    // and the one chosen is gone to.
    a.run("M-.");
    let question = fake.next();
    let place =
        |line, character| json!({ "uri": format!("file://{other}"), "range": at(line, character) });
    fake.say(json!({ "id": question["id"], "result": [place(0, 0), place(1, 9)] }));
    a.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| prompt.candidates.len() == 2)
    });
    let listed = &a.view.as_ref().unwrap().prompt.as_ref().unwrap().candidates;
    // The second place is a column longer, so the first is padded to meet it.
    assert_eq!(listed[0].text, "b.rs:1:1   // 😀");
    assert_eq!(listed[1].kind, "location");
    assert!(listed[1].text.starts_with("b.rs:2:"), "{}", listed[1].text);
    assert!(listed[1].faces.iter().any(|one| one.face == "number"));
    a.run("C-n RET");
    a.until(|client| {
        client.window().cursor
            == Position {
                line: 1,
                column: 10,
            }
    });
    a.run("M-,");
    a.until(|client| client.window().cursor == Position { line: 0, column: 0 });

    a.run("C-h .");
    let question = fake.next();
    assert_eq!(question["method"], "textDocument/hover", "{question}");
    let contents = json!({ "kind": "markdown", "value": "```rust\nfn one()\n```\nThe first." });
    fake.say(json!({ "id": question["id"], "result": { "contents": contents } }));
    a.hear("fn one()");
    // This client draws one window, which the documentation has taken.
    a.run("C-x b a . r s RET");

    // An answer overtaken by typing is dropped.
    a.run("M-?");
    let question = fake.next();
    assert_eq!(question["method"], "textDocument/references");
    assert_eq!(question["params"]["context"]["includeDeclaration"], true);
    a.run("C-f");
    let place = json!({ "uri": uri, "range": at(0, 3) });
    fake.say(json!({ "id": question["id"], "result": [place, place] }));
    a.hear("Dropped a language server's answer");

    // One it does not offer is not put to it.
    a.run("M-x g o - t o - i m p l e m e n t a t i o n RET");
    a.hear("no language server here can answer that");
}

#[test]
fn servers_can_be_kept_from_some_buffers() {
    let d = Directory::new();
    let off = d.file("off.rs", "");
    let on = d.file("on.rs", "");
    let rule = "(set-setting-for! (list 'pattern \"^off\") 'language-servers #f)";
    let (server, started) = faked(rule);
    let mut a = TestClient::new(&server);
    a.show(&off);
    a.show(&on);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2 }));
    let opened = fake.expect("textDocument/didOpen");
    assert_eq!(
        opened["textDocument"]["uri"]
            .as_str()
            .map(|uri| uri.ends_with("/on.rs")),
        Some(true)
    );
}

/// A server with the document of one Rust file open on it.
fn opened() -> (Directory, Server, Receiver<Fake>, TestClient) {
    let d = Directory::new();
    let path = d.file("a.rs", "");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    (d, server, started, a)
}

/// The parameters of the next `workspace/didChangeWatchedFiles`, which a server's
/// registration brought about.
#[track_caller]
fn expect_files_told(fake: &mut Fake) -> Value {
    loop {
        let message = fake.next();
        if message["method"] == "workspace/didChangeWatchedFiles" {
            break message["params"].clone();
        }
    }
}

#[test]
fn leaving_waits_for_the_server_to_format_what_was_saved() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "fn one() {}\n");
    let (server, started) = faked("(set-setting! 'format-on-save #t)");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 1, "documentFormattingProvider": true }));
    fake.expect("textDocument/didOpen");
    a.run("x C-x C-s");
    let asked = fake.expect_request("textDocument/formatting");
    // Left while the server is still at it: the client stays until the file is written.
    a.run("C-x C-c");
    assert!(a.closed.is_none());
    let start = json!({ "line": 0, "character": 0 });
    let edit = json!({ "range": { "start": start, "end": start }, "newText": "// laid out\n" });
    fake.say(json!({ "id": asked["id"], "result": [edit] }));
    a.ends();
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.starts_with("// laid out\n"), "{written:?}");
}

#[test]
fn what_a_server_registers_is_taken_and_the_files_it_watches_are_told_of() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "fn one() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({ "textDocumentSync": 1 }));
    let watched = &asked["capabilities"]["workspace"]["didChangeWatchedFiles"];
    assert_eq!(watched["dynamicRegistration"], true);
    assert_eq!(
        asked["capabilities"]["textDocument"]["formatting"]["dynamicRegistration"],
        true
    );
    fake.expect("textDocument/didOpen");
    let base = format!("file://{}", d.0.join("docs").display());
    fake.say(
        json!({ "id": 70, "method": "client/registerCapability", "params": {
        "registrations": [
            { "id": "w", "method": "workspace/didChangeWatchedFiles", "registerOptions": {
                "watchers": [
                    { "globPattern": "**/*.txt" },
                    { "globPattern": { "baseUri": base, "pattern": "*.md" }, "kind": 4 },
                ],
            } },
            { "id": "f", "method": "textDocument/formatting" },
            { "id": "c", "method": "workspace/didChangeConfiguration" },
            { "id": "u", "method": "unheard/of" },
        ],
    } }),
    );
    assert_eq!(fake.expect_reply(70), Value::Null);

    // The formatting it registered is asked for.
    a.run("C-c c f");
    fake.expect_request("textDocument/formatting");
    // One registered again under another number, and the first then dropped, as
    // pyright does, is still registered.
    fake.say(
        json!({ "id": 72, "method": "client/registerCapability", "params": {
        "registrations": [{ "id": "f2", "method": "textDocument/formatting" }],
    } }),
    );
    fake.say(
        json!({ "id": 73, "method": "client/unregisterCapability", "params": {
        "unregisterations": [{ "id": "f", "method": "textDocument/formatting" }],
    } }),
    );
    assert_eq!(fake.expect_reply(73), Value::Null);
    a.run("C-c c f");
    fake.expect_request("textDocument/formatting");

    std::fs::create_dir(d.0.join("docs")).unwrap();
    std::fs::write(d.0.join("new.txt"), "x").unwrap();
    // Not matched: a file the patterns do not name, and one under what is ignored.
    std::fs::write(d.0.join("other.log"), "x").unwrap();
    std::fs::create_dir(d.0.join("target")).unwrap();
    std::fs::write(d.0.join("target/ignored.txt"), "x").unwrap();
    let told = expect_files_told(&mut fake);
    assert_eq!(
        told["changes"],
        json!([{ "uri": format!("file://{}", d.0.join("new.txt").display()), "type": 1 }])
    );

    // Only deletions are told of for the second pattern.
    std::fs::write(d.0.join("docs/a.md"), "x").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    std::fs::remove_file(d.0.join("docs/a.md")).unwrap();
    std::fs::remove_file(d.0.join("new.txt")).unwrap();
    let mut types = Vec::new();
    while types.len() < 2 {
        let told = expect_files_told(&mut fake);
        for one in told["changes"].as_array().unwrap() {
            types.push((one["uri"].as_str().unwrap().to_owned(), one["type"].clone()));
        }
    }
    types.sort_by_key(|(uri, _)| uri.clone());
    assert!(
        types[0].0.ends_with("/docs/a.md") && types[0].1 == 3,
        "{types:?}"
    );
    assert!(
        types[1].0.ends_with("/new.txt") && types[1].1 == 3,
        "{types:?}"
    );

    // Once it drops its registration, nothing more is told.
    fake.say(
        json!({ "id": 71, "method": "client/unregisterCapability", "params": {
        "unregisterations": [{ "id": "w", "method": "workspace/didChangeWatchedFiles" }],
    } }),
    );
    assert_eq!(fake.expect_reply(71), Value::Null);
    std::fs::write(d.0.join("again.txt"), "x").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    a.run("C-c c f");
    // The next thing it is sent is what was asked, and no word of the file.
    fake.expect_request("textDocument/formatting");
}

#[test]
fn a_server_that_does_not_read_is_ended_and_holds_up_no_typing() {
    let (_d, _server, started, mut a) = opened();
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    // It answers, and then reads nothing: the first request is numbered nought.
    let sync = json!({ "textDocumentSync": 2 });
    fake.say(json!({ "id": 0, "result": { "capabilities": sync } }));
    for typed in 1..=6000 {
        a.send(Request::Text { text: "x".into() });
        if typed % 100 == 0 {
            a.taken();
        }
    }
    a.hear("is being started again");
    a.settle();
    assert_eq!(a.window().cursor.column, 6000);
}

/// Waits out the delays between starts, which are some twenty seconds in all.
#[test]
fn a_server_that_keeps_stopping_is_left_until_it_is_asked_for() {
    let (_d, _server, started, mut a) = opened();
    for _ in 0..3 {
        drop(started.recv_timeout(LIMIT).unwrap());
        a.hear("is being started again");
    }
    drop(started.recv_timeout(LIMIT).unwrap());
    a.hear("is left so");
    a.run("M-x l s p - r e s t a r t RET");
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2 }));
    fake.expect("textDocument/didOpen");
}

/// Whether a program is on the path.
fn installed(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|place| place.join(program).is_file())
}

/// The servers declared by default, run as installed on this machine. Each one there is
/// is given a small project of its own with a mistake in it, and is to find it.
#[test]
#[ignore = "runs the language servers installed here"]
fn the_servers_installed_here_work_as_declared() {
    let projects = [
        (
            "rust-analyzer",
            (
                "Cargo.toml",
                "[package]\nname = \"t\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
            ),
            ("src/main.rs", "fn main() {\n    let x = ;\n}\n"),
        ),
        (
            "gopls",
            ("go.mod", "module t\n\ngo 1.21\n"),
            ("main.go", "package main\n\nfunc main() {\n\tx := 1\n}\n"),
        ),
        (
            "clangd",
            ("compile_flags.txt", ""),
            ("main.c", "int main(void) {\n    return missing;\n}\n"),
        ),
        (
            "typescript-language-server",
            ("package.json", "{}"),
            ("a.ts", "const x: number = \"a\";\n"),
        ),
        (
            "dart",
            ("pubspec.yaml", "name: t\nenvironment:\n  sdk: ^3.0.0\n"),
            ("main.dart", "void main() {\n  missing();\n}\n"),
        ),
        (
            "pyright-langserver",
            ("pyproject.toml", ""),
            ("a.py", "x: int = \"a\"\n"),
        ),
        (
            "bash-language-server",
            (".git", ""),
            ("a.sh", "echo hi\nif true; then\n  echo\n"),
        ),
        (
            "vscode-html-language-server",
            ("package.json", "{}"),
            ("a.html", "<style>\n  a { colour }\n</style>\n"),
        ),
        (
            "vscode-css-language-server",
            ("package.json", "{}"),
            ("a.css", "a {\n  colour\n}\n"),
        ),
        (
            "vscode-json-language-server",
            ("package.json", "{}"),
            ("a.json", "{\n  \"a\": ,\n}\n"),
        ),
        (
            "yaml-language-server",
            (".git", ""),
            ("a.yaml", "a: 1\n b: [\n"),
        ),
        ("taplo", ("taplo.toml", ""), ("a.toml", "a = \n")),
    ];
    // `ONLY=gopls` runs one.
    let only = std::env::var("ONLY").ok();
    for (program, (marker, marks), (name, source)) in projects {
        if only.as_deref().is_some_and(|only| only != program) {
            continue;
        }
        if !installed(program) {
            println!("{program}: not installed");
            continue;
        }
        let d = Directory::new();
        d.file(marker, marks);
        std::fs::create_dir_all(d.0.join("src")).unwrap();
        let path = d.file(name, source);
        let server = common::isolated(Options::default()).unwrap();
        let mut a = TestClient::new(&server);
        a.open(&path);
        // Bash's finds mistakes only through ShellCheck, so without it what it says
        // of the command at the cursor is looked for instead.
        if program == "bash-language-server" && !installed("shellcheck") {
            a.until(|client| {
                let view = client.view.as_ref();
                view.is_some_and(|view| view.documentation.is_some())
            });
            println!("{program}: no ShellCheck; hover answered");
            continue;
        }
        a.until(|client| client.view.is_some() && !marked(client).is_empty());
        a.run("C-n C-n C-n C-n M-g n");
        let said = a.said.join("; ");
        println!("{program}: {:?} {said}", marked(&a));
        assert!(said.contains("error: "), "{program}: {said}");
    }
}

#[test]
fn code_lenses_are_shown_above_their_lines_and_run() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\nfn t() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "codeLensProvider": { "resolveProvider": true },
        "executeCommandProvider": { "commands": ["fake.run"] },
    }));
    fake.expect("textDocument/didOpen");

    let at = |line: u64| {
        let start = json!({ "line": line, "character": 0 });
        json!({ "start": start, "end": start })
    };
    let asked = fake.next();
    assert_eq!(asked["method"], "textDocument/codeLens", "{asked}");
    let run = json!({ "title": "Run test", "command": "fake.run", "arguments": [1] });
    let bare = json!({ "range": at(0), "data": 7 });
    let lenses = json!([{ "range": at(1), "command": run }, bare]);
    fake.say(json!({ "id": asked["id"], "result": lenses }));
    let resolve = fake.next();
    assert_eq!(resolve["method"], "codeLens/resolve", "{resolve}");
    // One that was busy loading is asked for them all again.
    let busy = json!({ "code": -32801, "message": "content modified" });
    fake.say(json!({ "id": resolve["id"], "error": busy }));
    let asked = fake.next();
    assert_eq!(asked["method"], "textDocument/codeLens", "{asked}");
    fake.say(json!({ "id": asked["id"], "result": lenses }));
    let resolve = fake.next();
    assert_eq!(resolve["method"], "codeLens/resolve", "{resolve}");
    assert_eq!(resolve["params"]["data"], 7);
    let shows = json!({ "title": "2 uses", "command": "fake.show" });
    let resolved = json!({ "range": at(0), "command": shows });
    fake.say(json!({ "id": resolve["id"], "result": resolved }));
    let offered = |client: &TestClient| {
        let notes = client.window().notes.iter();
        notes
            .map(|note| (note.line, note.text.clone()))
            .collect::<Vec<_>>()
    };
    let both = [(0, "2 uses".to_owned()), (1, "Run test".to_owned())];
    a.until(|client| offered(client) == both);
    assert!(
        a.window()
            .notes
            .iter()
            .all(|note| note.above && note.clickable)
    );

    // One the server does not list as its own is not sent to it.
    a.run("C-c c l");
    a.hear("is for the editor to carry out");
    a.run("C-n C-c c l");
    let ran = fake.next();
    assert_eq!(ran["method"], "workspace/executeCommand", "{ran}");
    assert_eq!(
        ran["params"],
        json!({ "command": "fake.run", "arguments": [1] })
    );
    let error = json!({ "code": 1, "message": "no tests" });
    fake.say(json!({ "id": ran["id"], "error": error }));
    a.hear("did not run Run test: no tests");

    // A click runs it too.
    let window = a.window().id;
    a.send(Request::Lens { window, line: 1 });
    let ran = fake.next();
    assert_eq!(ran["method"], "workspace/executeCommand", "{ran}");

    // They move with the text, and are asked for again once it has been left alone.
    a.run("C-a RET");
    a.until(|client| offered(client).iter().any(|(line, _)| *line == 2));
    fake.expect("textDocument/didChange");
    let asked = fake.next();
    assert_eq!(asked["method"], "textDocument/codeLens", "{asked}");
    fake.say(json!({ "id": asked["id"], "result": [] }));
    a.until(|client| offered(client).is_empty());
}

#[test]
fn a_lens_that_runs_a_program_runs_it_without_a_shell() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "fn t() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "codeLensProvider": {},
    }));
    let carried = &asked["capabilities"]["experimental"]["commands"]["commands"];
    let carried = carried.as_array().unwrap();
    assert!(carried.contains(&json!("rust-analyzer.runSingle")));
    let lenses = fake.expect_request("textDocument/codeLens");
    let start = json!({ "line": 0, "character": 0 });
    // A word a shell would take apart arrives as the one word it is.
    let args = json!({ "cwd": path.strip_suffix("a.rs"), "overrideCargo": "echo",
        "cargoArgs": ["test", "a;  b"], "executableArgs": ["$HOME"],
        "environment": { "SET": "x y" } });
    let command = json!({ "title": "Run", "command": "rust-analyzer.runSingle",
        "arguments": [{ "kind": "cargo", "label": "t", "args": args }] });
    let lens = json!({ "range": { "start": start, "end": start }, "command": command });
    fake.say(json!({ "id": lenses["id"], "result": [lens] }));
    a.until(|client| client.window().notes.iter().any(|note| note.text == "Run"));

    a.run("C-c c l");
    a.run("C-x b * c o m p i l a t i o n * RET");
    let line = "$ SET='x y' echo test 'a;  b' -- '$HOME'";
    a.until(|client| client.text().contains(line));
    a.until(|client| client.text().contains("test a;  b -- $HOME"));
}

#[test]
fn a_debug_lens_builds_the_test_as_a_compilation_before_anything_is_debugged() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "fn t() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "codeLensProvider": {},
    }));
    let lenses = fake.expect_request("textDocument/codeLens");
    let start = json!({ "line": 0, "character": 0 });
    let args = json!({ "cwd": path.strip_suffix("a.rs"), "overrideCargo": "echo",
        "cargoArgs": ["test", "--lib"], "executableArgs": ["t", "--exact"] });
    let command = json!({ "title": "Debug", "command": "rust-analyzer.debugSingle",
        "arguments": [{ "kind": "cargo", "label": "t", "args": args }] });
    let lens = json!({ "range": { "start": start, "end": start }, "command": command });
    fake.say(json!({ "id": lenses["id"], "result": [lens] }));
    a.until(|client| {
        client
            .window()
            .notes
            .iter()
            .any(|note| note.text == "Debug")
    });

    a.run("C-c c l");
    a.run("C-x b * c o m p i l a t i o n * RET");
    a.until(|client| {
        client
            .text()
            .contains("$ echo test --no-run --message-format=json --lib")
    });
    // The build named no program, so nothing is started.
    a.hear("The build made no program to debug");
}

#[test]
fn a_signature_is_shown_while_arguments_are_typed() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "fn main() {\n    \n}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let triggers = json!({ "triggerCharacters": ["("], "retriggerCharacters": [","] });
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "signatureHelpProvider": triggers,
    }));
    fake.expect("textDocument/didOpen");
    // The next question, past what the server is told of the text.
    let asked = |fake: &mut Fake| loop {
        let message = fake.next();
        if message["method"] != "textDocument/didChange" {
            assert_eq!(message["method"], "textDocument/signatureHelp", "{message}");
            break message;
        }
    };
    let said = |active: u64| {
        let parameters = json!([{ "label": "a: u8" }, { "label": "b: u8" }]);
        let one = json!({ "label": "f(a: u8, b: u8)", "parameters": parameters,
            "documentation": "Adds." });
        json!({ "signatures": [one], "activeParameter": active })
    };
    // What is drawn at the cursor: the text of each row, and what stands out.
    let drawn = |client: &TestClient| {
        let rows = client.window().popup.iter().flat_map(|popup| &popup.rows);
        let marked = rows.map(|row| {
            let mark = row
                .mark
                .map(|(from, to)| &row.text[from as usize..to as usize]);
            (row.text.clone(), mark.unwrap_or_default().to_owned())
        });
        marked.collect::<Vec<_>>()
    };
    let shows = |argument: &str| {
        let first = ("f(a: u8, b: u8)".to_owned(), argument.to_owned());
        [first, ("Adds.".to_owned(), String::new())]
    };

    a.run("C-n C-e f (");
    let first = asked(&mut fake);
    let context = json!({ "triggerKind": 2, "triggerCharacter": "(", "isRetrigger": false });
    assert_eq!(first["params"]["context"], context);
    assert_eq!(
        first["params"]["position"],
        json!({ "line": 1, "character": 6 })
    );
    // Typing on before it answers asks again in its place.
    a.run("x");
    fake.expect("textDocument/didChange");
    let cancelled = fake.expect("$/cancelRequest");
    assert_eq!(cancelled["id"], first["id"]);
    let second = asked(&mut fake);
    assert_eq!(second["params"]["context"]["isRetrigger"], true);
    fake.say(json!({ "id": second["id"], "result": said(0) }));
    a.until(|client| drawn(client) == shows("a: u8"));
    let line = a.view.as_ref().unwrap().documentation.clone();
    assert_eq!(line.as_deref(), Some("f(a: u8, b: u8)  [a: u8]"));

    // It follows what is typed, until the server knows none where the cursor is.
    a.run(",");
    let again = asked(&mut fake);
    assert_eq!(again["params"]["context"]["isRetrigger"], true);
    fake.say(json!({ "id": again["id"], "result": said(1) }));
    a.until(|client| drawn(client) == shows("b: u8"));
    a.run("C-p");
    let moved = asked(&mut fake);
    assert_eq!(moved["params"]["context"]["triggerKind"], 3);
    fake.say(json!({ "id": moved["id"], "result": null }));
    a.until(|client| drawn(client).is_empty());

    // Moving asks nothing once none is shown; the command does, and says so.
    a.run("C-n C-c c s");
    let wanted = asked(&mut fake);
    assert_eq!(wanted["params"]["context"]["triggerKind"], 1);
    fake.say(json!({ "id": wanted["id"], "result": null }));
    a.hear("No signature here");
}

/// What is drawn at the cursor: each row's text, and the number of the chosen one.
fn offered(client: &TestClient) -> (Vec<String>, Option<u64>) {
    let popup = client.window().popup.as_ref();
    let rows = popup.into_iter().flat_map(|popup| &popup.rows);
    let rows = rows.map(|row| row.text.clone()).collect();
    (rows, popup.and_then(|popup| popup.selected))
}

#[test]
fn words_files_and_scripts_complete_what_is_typed() {
    let d = Directory::new();
    let path = d.file("notes.txt", "alphabet alpine\n\n");
    let source =
        "(define-completion-source! 'beasts (lambda (word) (list \"zebra\" \"gnu\" \"gnus\")))";
    let (server, _started) = faked(source);
    let mut a = TestClient::new(&server);
    a.show(&path);
    let shows = |a: &mut TestClient, rows: &[&str]| {
        a.until(|client| offered(client).0 == rows);
    };

    // The nearest word comes first and is chosen, so RET takes it.
    a.run("C-n a l");
    shows(&mut a, &["alpine", "alphabet"]);
    assert_eq!(offered(&a).1, Some(0));
    a.run("RET");
    assert_eq!(a.text(), "alphabet alpine\nalpine\n");
    a.run("RET a l");
    shows(&mut a, &["alpine", "alphabet"]);
    a.run("C-n");
    assert_eq!(offered(&a).1, Some(1));
    a.run("RET");
    assert_eq!(a.text(), "alphabet alpine\nalpine\nalphabet\n");
    // Where what is chosen is already typed, RET breaks the line.
    a.run("RET g n u");
    shows(&mut a, &["gnu", "gnus"]);
    a.run("RET");
    assert_eq!(a.text(), "alphabet alpine\nalpine\nalphabet\ngnu\n\n");
    // It narrows as the word grows, TAB takes it, and C-g leaves what is there.
    a.run("SPC a l p i");
    shows(&mut a, &["alpine"]);
    a.run("TAB SPC a l C-g");
    let taken = "alphabet alpine\nalpine\nalphabet\ngnu\n alpine al";
    assert_eq!(a.text(), format!("{taken}\n"));
    shows(&mut a, &[]);

    // A script's source, and the names in a directory.
    a.run("SPC z e");
    shows(&mut a, &["zebra"]);
    a.run("TAB SPC . / n o");
    shows(&mut a, &["notes.txt"]);
    a.run("TAB");
    assert_eq!(a.text(), format!("{taken} zebra ./notes.txt\n"));
}

#[test]
fn what_a_server_is_busy_with_is_on_the_status_line() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({ "textDocumentSync": 2 }));
    assert_eq!(asked["capabilities"]["window"]["workDoneProgress"], true);
    fake.expect("textDocument/didOpen");
    let busy = |client: &TestClient| {
        let mut all = client.window().status.iter();
        all.find(|one| one.name == "progress")
            .map(|one| one.text.clone())
    };
    let mut say = |value: Value| {
        let params = json!({ "token": "t", "value": value });
        fake.say(json!({ "method": "$/progress", "params": params }));
    };
    say(json!({ "kind": "begin", "title": "Indexing", "percentage": 5 }));
    a.until(|client| busy(client).as_deref() == Some("rust-analyzer: Indexing 5%"));
    // One that is left, having no documents, takes what it was busy with along.
    a.run("C-x k RET");
    fake.expect("textDocument/didClose");
    a.until(|client| busy(client).is_none());
}

#[test]
fn what_a_server_logs_is_kept_where_it_can_be_read() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\n");
    let (server, started) = faked("(set-language-server-trace! \"rust-analyzer\" \"verbose\")");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({ "textDocumentSync": 2 }));
    assert_eq!(asked["trace"], "verbose");
    fake.expect("textDocument/didOpen");
    a.run("M-x v i e w - l a n g u a g e - s e r v e r - l o g RET");
    a.hear("No language server has logged anything");
    let said = |method: &str, message: &str| {
        let params = json!({ "type": 3, "message": message });
        json!({ "method": method, "params": params })
    };
    fake.say(said("window/logMessage", "loading\nloaded\n"));
    fake.say(said("window/showMessage", "ready"));
    let trace = json!({ "message": "sent", "verbose": "{}" });
    fake.say(json!({ "method": "$/logTrace", "params": trace }));
    // The error that follows is heard once those before it have been taken in.
    let error = json!({ "type": 1, "message": "broke" });
    fake.say(json!({ "method": "window/showMessage", "params": error }));
    a.hear("rust-analyzer: broke");
    a.run("M-x v i e w - l a n g u a g e - s e r v e r - l o g RET");
    let all = "rust-analyzer: loading\nloaded\nrust-analyzer: ready\nrust-analyzer: sent\n{}\n";
    a.run("C-x o");
    a.until(|client| client.text() == all);
}

#[test]
fn what_a_server_says_reaches_the_message_area_of_every_editor_once() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2 }));
    fake.expect("textDocument/didOpen");
    let mut b = TestClient::new(&server);
    b.settle();
    let shows = |text: &'static str| {
        move |client: &TestClient| {
            let view = client.view.as_ref();
            view.is_some_and(|view| view.message.as_deref() == Some(text))
        }
    };
    let say = |fake: &mut Fake, message: &str| {
        let params = json!({ "type": 2, "message": message });
        fake.say(json!({ "method": "window/showMessage", "params": params }));
    };
    // What is being typed stays, and the message is drawn beside it.
    a.run("M-x a b o");
    say(&mut fake, "no toolchain\nmore");
    a.until(shows("rust-analyzer: no toolchain"));
    b.until(shows("rust-analyzer: no toolchain"));
    let prompt = a.view.as_ref().unwrap().prompt.as_ref().unwrap();
    assert_eq!(prompt.input, "abo");
    a.run("C-g");
    // Said again it is only logged.
    for _ in 0..20 {
        say(&mut fake, "no toolchain");
    }
    say(&mut fake, "indexed");
    a.until(shows("rust-analyzer: indexed"));
    // A question asked while no command of anyone's runs stays to be answered.
    let offered = json!([{ "title": "Reload" }, { "title": "Keep" }]);
    let asked = json!({ "type": 3, "message": "Changed", "actions": offered });
    fake.say(json!({ "id": 7, "method": "window/showMessageRequest", "params": asked }));
    a.until(shows("rust-analyzer: Changed (M-x answer-language-server)"));
    a.run("M-x a n s w e r - l a n g u a g e - s e r v e r RET");
    a.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| prompt.candidates.len() == 2)
    });
    a.run("K e e RET");
    assert_eq!(fake.expect_reply(7), offered[1]);
    a.run("M-x v i e w - e c h o - a r e a - m e s s a g e s RET");
    a.run("C-x o");
    a.until(|client| client.text().contains("Changed (M-x"));
    let kept = a.text();
    assert_eq!(
        kept.matches("rust-analyzer: no toolchain").count(),
        1,
        "{kept}"
    );
    assert_eq!(kept.matches("rust-analyzer: indexed").count(), 1, "{kept}");
}

#[test]
fn a_server_is_given_what_a_user_has_set_for_it() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\n");
    let set = "(set-language-server-settings! \"rust-analyzer\"
                 \"{\\\"a\\\": {\\\"b\\\": 1}, \\\"c.d\\\": 2}\")";
    let unset = "(bind-key \"C-c z\" (define-command \"unset\" \"test\" \"Unset.\" \"C-c z\"
                   (lambda (cx) (set-language-server-settings! \"rust-analyzer\" \"\"))))";
    let (server, started) = faked(&format!("{set}\n{unset}"));
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2 }));
    let told = fake.expect("workspace/didChangeConfiguration");
    let all = json!({ "a": { "b": 1 }, "c.d": 2 });
    assert_eq!(told["settings"], all);
    fake.expect("textDocument/didOpen");

    let sections = ["a", "a.b", "c.d", "e"].map(|one| json!({ "section": one }));
    let items: Vec<_> = sections.into_iter().chain([json!({})]).collect();
    let method = "workspace/configuration";
    fake.say(json!({ "id": 7, "method": method, "params": { "items": items } }));
    let answer = fake.next();
    assert_eq!(answer["result"], json!([{ "b": 1 }, 1, 2, null, all]));

    // Setting them again starts another, which has the document in its place.
    a.run("C-c z");
    let mut again = started.recv_timeout(LIMIT).unwrap();
    fake.expect("textDocument/didClose");
    again.start(json!({ "textDocumentSync": 2 }));
    again.expect("textDocument/didOpen");
}

#[test]
fn vynes_scheme_completes_the_names_a_call_takes() {
    let d = Directory::new();
    let begun = "(set-setting! '\n(bind-key \"C-c u\" \"\n(set-face! '\n(add-hook! '\n";
    let path = d.file("init.scm", begun);
    let (server, _started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let first = |a: &mut TestClient, begins: &str| {
        a.until(|client| {
            let rows = offered(client).0;
            rows.first().is_some_and(|row| row.starts_with(begins))
        });
    };

    a.run("C-e l i n e - n");
    first(&mut a, "line-numbers");
    a.run("TAB C-n C-e f o r w a r d - c");
    first(&mut a, "forward-char");
    a.run("TAB C-n C-e c u r r");
    first(&mut a, "current-line");
    a.run("TAB C-n C-e s e s s");
    first(&mut a, "session-started-hook");
    a.run("TAB");
    assert_eq!(
        a.text(),
        "(set-setting! 'line-numbers\n(bind-key \"C-c u\" \"forward-char\n\
         (set-face! 'current-line\n(add-hook! 'session-started-hook\n"
    );
}

#[test]
fn a_server_completes_after_its_mark_and_is_asked_again_while_it_has_more() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "completionProvider": { "triggerCharacters": ["."] },
    }));
    fake.expect("textDocument/didOpen");
    let asked = |fake: &mut Fake| loop {
        let message = fake.next();
        if message["method"] != "textDocument/didChange" {
            assert_eq!(message["method"], "textDocument/completion", "{message}");
            break message;
        }
    };
    let at = |character: u64| json!({ "line": 1, "character": character });

    a.run("C-n x .");
    let first = asked(&mut fake);
    let context = json!({ "triggerKind": 2, "triggerCharacter": "." });
    assert_eq!(first["params"]["context"], context);
    assert_eq!(first["params"]["position"], at(2));
    let items = json!([{ "label": "first" }, { "label": "other" }]);
    let result = json!({ "isIncomplete": true, "items": items });
    fake.say(json!({ "id": first["id"], "result": result }));
    a.until(|client| offered(client).0 == ["first", "other"]);

    // Narrowed here at once, and asked again for the rest.
    a.run("f i");
    assert_eq!(offered(&a).0, ["first"]);
    let again = asked(&mut fake);
    assert_eq!(again["params"]["context"]["triggerKind"], 3);
    // One that came while more was typed is followed by another.
    let edit = json!({ "range": { "start": at(2), "end": again["params"]["position"] },
        "newText": "field" });
    let start = json!({ "line": 0, "character": 0 });
    let import = json!({ "range": { "start": start, "end": start }, "newText": "use y;\n" });
    let item = json!({ "label": "field", "textEdit": edit, "additionalTextEdits": [import] });
    let result = json!({ "isIncomplete": false, "items": [item] });
    fake.say(json!({ "id": again["id"], "result": result }));
    a.until(|client| offered(client).0 == ["field"]);
    a.run("TAB");
    assert_eq!(a.text(), "use y;\n\nx.field\n");
}

#[test]
fn what_a_server_changes_is_made_in_every_file_or_in_none() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "let one = 1;\n");
    let other = d.file("b.rs", "use one;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "renameProvider": { "prepareProvider": true },
        "documentFormattingProvider": true,
        "documentRangeFormattingProvider": true,
    }));
    let workspace = &asked["capabilities"]["workspace"];
    assert_eq!(workspace["applyEdit"], true);
    assert_eq!(workspace["workspaceEdit"]["snippetEditSupport"], true);
    let uri = fake.expect("textDocument/didOpen")["textDocument"]["uri"].clone();
    let elsewhere = format!("file://{other}");
    let edit = |line: u64, from: u64, to: u64, new: &str| {
        let at = |character: u64| json!({ "line": line, "character": character });
        json!({ "range": { "start": at(from), "end": at(to) }, "newText": new })
    };
    let renamed = |number: i64| {
        let a = json!({ "textDocument": { "uri": uri, "version": number },
            "edits": [edit(0, 4, 7, "two")] });
        // The other as a snippet, whose text alone is to go in.
        let mut snippet = edit(0, 4, 7, "");
        snippet["snippet"] = json!({ "kind": "snippet", "value": "${1:two}$0" });
        snippet.as_object_mut().unwrap().remove("newText");
        // 0, as `gopls` says of a file it was sent no text of.
        let b = json!({ "textDocument": { "uri": elsewhere, "version": 0 },
            "edits": [snippet] });
        json!({ "documentChanges": [a, b] })
    };

    // The server says what it is called, and that is offered to be changed.
    a.run("C-f C-f C-f C-f C-c c r");
    let wanted = fake.expect_request("textDocument/prepareRename");
    fake.say(
        json!({ "id": wanted["id"], "result": { "start": { "line": 0, "character": 4 },
        "end": { "line": 0, "character": 7 } } }),
    );
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("RET");
    let wanted = fake.expect_request("textDocument/rename");
    assert_eq!(wanted["params"]["newName"], "one");
    fake.say(json!({ "id": wanted["id"], "result": renamed(1) }));
    a.hear("Made 2 changes in 2 buffers, not yet saved");
    a.until(|client| client.text() == "let two = 1;\n");

    // Worked out from a text since changed, none of it is made.
    a.run("C-c c f");
    let wanted = fake.expect_request("textDocument/formatting");
    assert_eq!(wanted["params"]["options"]["tabSize"], 4);
    a.run("x");
    fake.say(json!({ "id": wanted["id"], "result": [edit(0, 0, 0, "  ")] }));
    a.hear("Nothing was changed: a.rs has changed since the server was asked");
    a.run("C-c c f");
    let wanted = fake.expect_request("textDocument/formatting");
    // The whole line written again, which differs only before the cursor.
    let whole = edit(0, 0, 13, "  let xtwo = 1;");
    fake.say(json!({ "id": wanted["id"], "result": [whole] }));
    a.hear("Made 1 change in 1 buffer, not yet saved");
    a.until(|client| client.text() == "  let xtwo = 1;\n");
    // The cursor is still after what was typed.
    a.run("y");
    assert_eq!(a.text(), "  let xytwo = 1;\n");
    // What is selected is laid out alone.
    a.run("C-a C-SPC C-f C-f C-f C-c c f");
    let wanted = fake.expect_request("textDocument/rangeFormatting");
    let start = json!({ "line": 0, "character": 0 });
    let end = json!({ "line": 0, "character": 3 });
    assert_eq!(
        wanted["params"]["range"],
        json!({ "start": start, "end": end })
    );
    fake.say(json!({ "id": wanted["id"], "result": [edit(0, 0, 2, "")] }));
    a.until(|client| client.text() == "let xytwo = 1;\n");

    // Nor is an edit that names the number of a text sent before, or 0 for a file
    // that is open.
    for number in [1, 0] {
        a.run("C-c c r");
        let wanted = fake.expect_request("textDocument/prepareRename");
        let found = json!({ "start": { "line": 0, "character": 4 },
            "end": { "line": 0, "character": 9 } });
        fake.say(json!({ "id": wanted["id"], "result": found }));
        a.until(|client| {
            client
                .view
                .as_ref()
                .is_some_and(|view| view.prompt.is_some())
        });
        a.run("RET");
        let wanted = fake.expect_request("textDocument/rename");
        fake.say(json!({ "id": wanted["id"], "result": renamed(number) }));
        a.hear("it was worked out from an earlier text");
    }

    // The file that was not open is now, with the change unsaved.
    a.run("C-x b b . r s RET");
    assert_eq!(a.text(), "use two;\n");

    // Nothing is changed that no command asked for.
    let params = json!({ "edit": renamed(9) });
    fake.say(json!({ "id": 700, "method": "workspace/applyEdit", "params": params }));
    assert_eq!(fake.expect_reply(700)["applied"], false);
}

#[test]
fn a_code_action_is_chosen_and_may_change_text_from_a_command() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "x\n");
    let other = d.file("b.rs", "one\ntwo\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "codeActionProvider": { "resolveProvider": true },
        "executeCommandProvider": { "commands": ["more"] },
    }));
    let uri = fake.expect("textDocument/didOpen")["textDocument"]["uri"].clone();
    let at = json!({ "line": 0, "character": 0 });
    let wrong = json!({ "range": { "start": at, "end": at }, "message": "bad" });
    let published = json!({ "uri": uri, "version": 1, "diagnostics": [wrong] });
    fake.say(json!({ "method": "textDocument/publishDiagnostics", "params": published }));
    a.until(|client| !marked(client).is_empty());
    a.run("C-c c a");
    let wanted = fake.expect_request("textDocument/codeAction");
    assert_eq!(wanted["params"]["context"]["diagnostics"], json!([wrong]));
    let off = json!({ "title": "Cannot", "disabled": { "reason": "no" } });
    let fix =
        json!({ "title": "Fix it", "data": 7, "command": { "command": "more", "title": "" } });
    let split = json!({ "title": "Split", "kind": "refactor.extract", "command": "more" });
    let mend = json!({ "title": "Mend", "kind": "quickfix", "isPreferred": true,
        "diagnostics": [wrong], "command": "more" });
    fake.say(json!({ "id": wanted["id"], "result": [off, split, fix, mend] }));
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    // Each kind goes together, marked with it, and noted.
    let view = a.view.as_ref().unwrap();
    let listed: Vec<_> = (view.prompt.iter())
        .flat_map(|prompt| &prompt.candidates)
        .map(|one| [&one.text, &one.group, &one.kind, &one.note])
        .collect();
    assert_eq!(
        listed,
        [
            ["Mend", "Quick fixes", "fix", "preferred · bad"],
            ["Split", "Refactorings", "refactor", "extract"],
            ["Fix it", "Other actions", "other", ""],
        ]
    );
    a.run("F i x RET");

    // The rest of it is asked for, its changes made, and then its command run.
    let resolve = fake.expect_request("codeAction/resolve");
    assert_eq!(resolve["params"]["data"], 7);
    let put = |new: &str| json!({ "range": { "start": at, "end": at }, "newText": new });
    let mut whole = fix.clone();
    whole["edit"] = json!({ "changes": { uri.as_str().unwrap(): [put("a")] } });
    fake.say(json!({ "id": resolve["id"], "result": whole }));
    let run = fake.expect_request("workspace/executeCommand");
    assert_eq!(run["params"]["command"], "more");
    a.until(|client| client.text() == "ax\n");

    // What the command asks to have changed is, and the server told so.
    let edit = json!({ "changes": { uri.as_str().unwrap(): [put("b")] } });
    fake.say(json!({ "id": 9, "method": "workspace/applyEdit", "params": { "edit": edit } }));
    let reply = fake.expect_reply(9);
    assert_eq!(reply["applied"], true);
    a.until(|client| client.text() == "bax\n");
    // It may have a file shown, in Vyne alone, with nothing outside it started.
    assert_eq!(
        asked["capabilities"]["window"]["showDocument"]["support"],
        true
    );
    let web = json!({ "uri": "https://example.com", "external": true });
    fake.say(json!({ "id": 10, "method": "window/showDocument", "params": web }));
    assert_eq!(fake.expect_reply(10)["success"], false);
    let there = json!({ "line": 1, "character": 2 });
    let wanted = json!({ "uri": format!("file://{other}"),
        "selection": { "start": there, "end": there } });
    fake.say(json!({ "id": 11, "method": "window/showDocument", "params": wanted }));
    assert_eq!(fake.expect_reply(11)["success"], true);
    a.until(|client| client.text() == "one\ntwo\n" && client.window().cursor.line == 1);
    assert_eq!(a.window().cursor.column, 2);
    // It may ask whoever's command it is, and is told what they choose.
    let offered = json!([{ "title": "Keep" }, { "title": "Reload", "n": 1 }]);
    let asked = json!({ "type": 3, "message": "Changed", "actions": offered });
    fake.say(json!({ "id": 12, "method": "window/showMessageRequest", "params": asked }));
    a.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| prompt.candidates.len() == 2)
    });
    a.run("R e l RET");
    assert_eq!(fake.expect_reply(12), offered[1]);
    // One left, as one asked at another time, is there to be answered later.
    fake.say(json!({ "id": 13, "method": "window/showMessageRequest", "params": asked }));
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("C-g");
    a.run("M-x a n s w e r - l a n g u a g e - s e r v e r RET");
    a.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| prompt.candidates.len() == 2)
    });
    a.run("K e e RET");
    assert_eq!(fake.expect_reply(13), offered[0]);
    a.run("M-x a n s w e r - l a n g u a g e - s e r v e r RET");
    a.hear("No language server is asking anything");
    // A command that fails is said to have.
    let error = json!({ "code": 1, "message": "no luck" });
    fake.say(json!({ "id": run["id"], "error": error }));
    a.hear("did not run Fix it: no luck");
}

#[test]
fn a_pause_asks_what_is_said_of_the_cursor_and_shows_it_while_it_stays() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one two\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "hoverProvider": true,
        "signatureHelpProvider": {},
    }));
    fake.expect("textDocument/didOpen");
    a.run("C-f");
    let wanted = fake.expect_request("textDocument/hover");
    assert_eq!(wanted["params"]["position"]["character"], 1);
    let said = json!({ "contents": { "kind": "markdown", "value": "# one: u8\n\nmore" } });
    fake.say(json!({ "id": wanted["id"], "result": said }));
    let shown = |client: &TestClient| {
        let view = client.view.as_ref().unwrap();
        view.documentation.clone()
    };
    a.until(|client| shown(client).as_deref() == Some("one: u8"));
    // It goes as soon as the cursor does.
    a.run("C-f");
    assert_eq!(shown(&a), None);

    // Once a buffer holds what the server said, a pause brings it up to date.
    let answer = |fake: &mut Fake, text: &str| {
        let wanted = fake.expect_request("textDocument/hover");
        let said = json!({ "contents": { "kind": "plaintext", "value": text } });
        fake.say(json!({ "id": wanted["id"], "result": said }));
    };
    answer(&mut fake, "second");
    a.until(|client| shown(client).as_deref() == Some("second"));
    a.run("C-h .");
    answer(&mut fake, "all of it");
    // This client draws one window, which the documentation has taken.
    a.until(|client| client.text() == "all of it");
    a.run("C-x b a . r s RET C-f");
    answer(&mut fake, "brought up to date");
    a.until(|client| shown(client).as_deref() == Some("brought up to date"));
    a.run("C-x b * d o c RET");
    assert_eq!(a.text(), "brought up to date");

    // A signature goes there too, whole, above what is said of the cursor.
    a.run("C-x b a . r s RET C-c c s");
    let wanted = fake.expect_request("textDocument/signatureHelp");
    let one = json!({ "label": "f()", "documentation": "Does it." });
    let said = json!({ "signatures": [one] });
    fake.say(json!({ "id": wanted["id"], "result": said }));
    a.until(|client| shown(client).as_deref() == Some("f()"));
    a.run("C-x b * d o c RET");
    let rule = "─".repeat(24);
    let whole = format!("  f()\n\nDoes it.\n\n{rule}\n\nbrought up to date");
    assert_eq!(a.text(), whole);
}

#[test]
fn a_pause_marks_the_other_uses_of_what_is_at_the_cursor() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "é one = one;\nz\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "documentHighlightProvider": true,
    }));
    fake.expect("textDocument/didOpen");
    let marked = |client: &TestClient| -> Vec<(u64, u64)> {
        let faces = client.window().font_lock.iter();
        let ours = faces.filter(|one| one.face == "symbol-highlight");
        ours.map(|one| (one.start.column, one.end.column)).collect()
    };
    a.run("C-f C-f");
    let wanted = fake.expect_request("textDocument/documentHighlight");
    assert_eq!(wanted["params"]["position"]["character"], 2);
    let at = |from: u64, to: u64| {
        let place = |character| json!({ "line": 0, "character": character });
        json!({ "range": { "start": place(from), "end": place(to) } })
    };
    fake.say(json!({ "id": wanted["id"], "result": [at(2, 5), at(8, 11)] }));
    // Bytes, where the server counts in units of UTF-16.
    a.until(|client| marked(client) == [(3, 6), (9, 12)]);
    // They stay while the cursor is on one of them, and go when it leaves.
    a.run("C-f");
    assert_eq!(marked(&a).len(), 2);
    a.run("C-n");
    assert_eq!(marked(&a), []);
}

#[test]
fn references_are_listed_to_be_edited_and_changed_in_every_file_at_once() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "let one = 1;\nuse one;\n");
    let other = d.file("b.rs", "one();\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2, "referencesProvider": {} }));
    fake.expect("textDocument/didOpen");
    let place = |file: &str, line: u64, character: u64| {
        let start = json!({ "line": line, "character": character });
        json!({ "uri": format!("file://{file}"), "range": { "start": start, "end": start } })
    };
    a.run("M-?");
    let question = fake.expect_request("textDocument/references");
    let found = json!([place(&other, 0, 0), place(&path, 1, 4), place(&path, 0, 4)]);
    fake.say(json!({ "id": question["id"], "result": found }));
    // Each file's places are under its name, in order of lines.
    a.until(|client| client.text().contains("b.rs"));
    let shown = a.text();
    assert!(shown.starts_with("References in "), "{shown}");
    assert!(
        shown.contains("▾ a.rs  2 matches\n     1  let one = 1;\n     2  use one;\n▾ b.rs  1 match\n     1  one();"),
        "{shown}"
    );
    // A line is edited, and the change asked about and made in the file.
    a.run("M-x p r o j e c t - r e s u l t s - e d i t RET");
    a.run("M-< C-n C-n C-n C-e !");
    a.run("C-c C-c");
    a.run("y e s RET");
    a.hear("Replaced in 1 line of 1 buffer");
    a.run("C-x w p");
    a.run("C-x b a . r s RET");
    assert_eq!(a.text(), "let one = 1;\nuse one;!\n");
    // The list reads as the file does, and the change is undone as it was made.
    a.run("C-x b * s e a r c h * RET");
    assert!(a.text().contains("     2  use one;!"), "{}", a.text());
    a.run("M-x p r o j e c t - r e s u l t s - u n d o RET");
    a.hear("Undid the replacement");
    a.run("C-x w p");
    a.run("C-x b a . r s RET");
    assert_eq!(a.text(), "let one = 1;\nuse one;\n");
}

#[test]
fn renaming_marks_every_use_until_the_name_is_given_or_dropped() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one = one;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "documentHighlightProvider": true,
        "renameProvider": { "prepareProvider": true },
    }));
    fake.expect("textDocument/didOpen");
    let marked = |client: &TestClient| -> Vec<(u64, u64)> {
        let faces = client.window().font_lock.iter();
        let ours = faces.filter(|one| one.face == "symbol-highlight");
        ours.map(|one| (one.start.column, one.end.column)).collect()
    };
    let at = |from: u64, to: u64| {
        let place = |character| json!({ "line": 0, "character": character });
        json!({ "range": { "start": place(from), "end": place(to) } })
    };
    a.run("C-c c r");
    let wanted = fake.expect_request("textDocument/prepareRename");
    fake.say(json!({ "id": wanted["id"], "result": at(0, 3)["range"] }));
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    // Asked once typing pauses, as for the cursor.
    a.run("x");
    let wanted = fake.expect_request("textDocument/documentHighlight");
    fake.say(json!({ "id": wanted["id"], "result": [at(0, 3), at(6, 9)] }));
    a.until(|client| marked(client) == [(0, 3), (6, 9)]);
    // Dropping the prompt leaves those of the cursor alone, which go as it leaves.
    a.run("C-g C-n");
    a.until(|client| marked(client).is_empty());
}

#[test]
fn imenu_lists_the_symbols_a_server_gives_and_else_those_of_the_grammar() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "// é\nmod outer {\n    fn inner() {}\n}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "documentSymbolProvider": true,
    }));
    fake.expect("textDocument/didOpen");
    let offered = |client: &TestClient| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        let rows = prompt.into_iter().flat_map(|prompt| &prompt.candidates);
        rows.map(|row| (row.text.clone(), row.group.clone()))
            .collect::<Vec<_>>()
    };

    // Listed under their kinds, as the argument asks, once the server has answered.
    a.press("C-u M-g i");
    let wanted = fake.expect_request("textDocument/documentSymbol");
    assert!(wanted["params"].get("position").is_none(), "{wanted}");
    let at = |line: u64, from: u64, to: u64| {
        json!({
            "start": { "line": line, "character": from },
            "end": { "line": line, "character": to },
        })
    };
    let inner = json!({ "name": "told", "kind": 12,
        "range": at(2, 4, 17), "selectionRange": at(2, 7, 12) });
    let outer = json!({ "name": "outer", "kind": 2,
        "range": { "start": { "line": 1, "character": 0 },
            "end": { "line": 3, "character": 1 } },
        "selectionRange": at(1, 4, 9), "children": [inner] });
    fake.say(json!({ "id": wanted["id"], "result": [outer] }));
    a.until(|client| offered(client).len() == 2);
    let listed = offered(&a);
    let wanted = ("outer / told".to_owned(), "function".to_owned());
    assert!(listed.contains(&wanted), "{listed:?}");
    a.run("t o l d RET");
    let cursor = a.window().cursor;
    assert_eq!((cursor.line, cursor.column), (2, 7));

    // What is typed before the server answers is for the list, not for the text.
    a.run("C-x C-x");
    a.press("M-g i t o l d RET");
    let wanted = fake.expect_request("textDocument/documentSymbol");
    let before = a.text();
    let told = json!({ "name": "told", "kind": 12,
        "range": at(2, 4, 17), "selectionRange": at(2, 7, 12) });
    fake.say(json!({ "id": wanted["id"], "result": [told] }));
    a.until(|client| client.window().cursor.column == 7);
    a.settle();
    assert_eq!(a.text(), before);
    // And C-g gives up on the answer, with what was typed.
    a.press("M-g i x");
    let wanted = fake.expect_request("textDocument/documentSymbol");
    a.press("C-g");
    let cancelled = fake.expect("$/cancelRequest");
    assert_eq!(cancelled["id"], wanted["id"]);
    a.hear("Quit");
    a.settle();
    assert_eq!(a.text(), before);

    // One that never answers is not waited for long.
    a.press("M-g i");
    let wanted = fake.expect_request("textDocument/documentSymbol");
    let cancelled = fake.expect("$/cancelRequest");
    assert_eq!(cancelled["id"], wanted["id"]);
    a.until(|client| !offered(client).is_empty());
    a.run("C-g");

    // A server that gives none leaves it to the grammar.
    a.press("M-g i");
    let wanted = fake.expect_request("textDocument/documentSymbol");
    fake.say(json!({ "id": wanted["id"], "result": null }));
    a.until(|client| offered(client).len() == 2);
    let listed = offered(&a);
    assert!(
        listed.iter().any(|(text, _)| text.ends_with("fn inner")),
        "{listed:?}"
    );
}

#[test]
fn two_servers_of_a_buffer_are_both_heard_and_asked_what_each_answers() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one two\n");
    let (server, started) = faked(
        "(define-language-server! \"second\" (list \"fake\")
           (list (list \"rust-mode\" \"rust\")) (list \"Cargo.toml\") \"\" \"2\")",
    );
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut both: Vec<(Value, Fake)> = (0..2)
        .map(|_| {
            let mut fake = started.recv_timeout(LIMIT).unwrap();
            let asked = fake.next();
            assert_eq!(asked["method"], "initialize");
            (asked, fake)
        })
        .collect();
    // The one declared with options is the second.
    both.sort_by_key(|(asked, _)| asked["params"]["initializationOptions"] == 2);
    let mut fakes = both.into_iter().map(|(asked, mut fake)| {
        let mut capabilities = json!({ "textDocumentSync": 1 });
        if asked["params"]["initializationOptions"] == 2 {
            capabilities["hoverProvider"] = true.into();
        }
        let result = json!({ "capabilities": capabilities });
        fake.say(json!({ "id": asked["id"], "result": result }));
        fake.expect("initialized");
        fake
    });
    let (mut first, mut second) = (fakes.next().unwrap(), fakes.next().unwrap());
    let opened = first.expect("textDocument/didOpen");
    let uri = opened["textDocument"]["uri"].clone();
    second.expect("textDocument/didOpen");

    // What each finds wrong is shown beside what the other does.
    let wrong = |from: u64, severity: u64| {
        let range = json!({
            "start": { "line": 0, "character": from },
            "end": { "line": 0, "character": from + 3 },
        });
        let found = json!({ "range": range, "severity": severity, "message": "no" });
        let params = json!({ "uri": uri, "diagnostics": [found] });
        json!({ "method": "textDocument/publishDiagnostics", "params": params })
    };
    first.say(wrong(0, 1));
    a.until(|client| marked(client).len() == 1);
    second.say(wrong(4, 2));
    a.until(|client| marked(client).len() == 2);

    // A question goes to the one that answers it, though it was declared later.
    a.run("C-h .");
    let question = second.expect_request("textDocument/hover");
    let said = json!({ "contents": "from the second" });
    second.say(json!({ "id": question["id"], "result": said }));
    a.hear("from the second");
}

#[test]
fn servers_that_work_together_pass_requests_and_answer_as_one() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let (server, started) = faked(
        "(define-language-server! \"rust-analyzer\" (list) (list) (list))
         (define (declare name n)
           (define-language-server! name (list \"fake\")
             (list (list \"rust-mode\" \"rust\")) (list \"Cargo.toml\") \"\" n))
         (declare \"back\" \"1\")
         (declare \"front\" \"2\")
         (forward-server-requests! \"front\" \"x/request\" \"back\" \"run\" \"x/response\")",
    );
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut both: Vec<(Value, Fake)> = (0..2)
        .map(|_| {
            let mut fake = started.recv_timeout(LIMIT).unwrap();
            let asked = fake.next();
            (asked, fake)
        })
        .collect();
    both.sort_by_key(|(asked, _)| asked["params"]["initializationOptions"].as_u64());
    let capabilities = json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "hoverProvider": true,
        "completionProvider": {},
        "documentFormattingProvider": true,
    });
    let answer = |fake: &mut Fake, asked: &Value| {
        let result = json!({ "capabilities": capabilities });
        fake.say(json!({ "id": asked["id"], "result": result }));
        fake.expect("initialized");
        fake.expect("textDocument/didOpen");
    };
    let (front_asked, mut front) = both.pop().unwrap();
    let (back_asked, mut back) = both.pop().unwrap();
    let request = |number: u64| {
        let params = json!([[number, "_what", { "file": "a" }]]);
        json!({ "method": "x/request", "params": params })
    };

    // What is asked before the partner is ready waits for it.
    answer(&mut front, &front_asked);
    front.say(request(1));
    answer(&mut back, &back_asked);
    let run = back.expect_request("workspace/executeCommand");
    let command = json!({ "command": "run", "arguments": ["_what", { "file": "a" }] });
    assert_eq!(run["params"], command);
    back.say(json!({ "id": run["id"], "result": { "body": { "found": 1 } } }));
    let reply = front.expect_request("x/response");
    assert_eq!(reply["params"], json!([[1, { "found": 1 }]]));

    // A question the first server has nothing for goes to the next.
    a.run("C-h .");
    let question = back.expect_request("textDocument/hover");
    back.say(json!({ "id": question["id"], "result": null }));
    let question = front.expect_request("textDocument/hover");
    let said = json!({ "contents": "from the front" });
    front.say(json!({ "id": question["id"], "result": said }));
    a.hear("from the front");

    // What each offers to complete a word is offered together.
    a.run("C-x b a . r s RET z z");
    let offer = |fake: &mut Fake, label: &str| {
        let wanted = fake.expect_request("textDocument/completion");
        let items = json!([{ "label": label }]);
        fake.say(json!({ "id": wanted["id"], "result": items }));
    };
    offer(&mut back, "zz_back");
    offer(&mut front, "zz_front");
    a.until(|client| {
        let rows = client.window().popup.iter().flat_map(|popup| &popup.rows);
        let texts: Vec<&str> = rows.map(|row| row.text.as_str()).collect();
        texts.contains(&"zz_back") && texts.contains(&"zz_front")
    });
    a.run("C-g");

    // What the first has nothing to change in, the next may lay out.
    a.run("C-c c f");
    let wanted = back.expect_request("textDocument/formatting");
    back.say(json!({ "id": wanted["id"], "result": [] }));
    let wanted = front.expect_request("textDocument/formatting");
    let start = json!({ "line": 0, "character": 0 });
    let range = json!({ "start": start, "end": start });
    let edit = json!({ "range": range, "newText": "laid " });
    front.say(json!({ "id": wanted["id"], "result": [edit] }));
    a.until(|client| client.text().starts_with("laid "));

    // A partner that stops leaves what it had been given answered with nothing.
    front.say(request(2));
    back.expect_request("workspace/executeCommand");
    drop(back);
    let reply = front.expect_request("x/response");
    assert_eq!(reply["params"], json!([[2, null]]));
}

#[test]
fn a_request_with_no_partner_to_take_it_is_answered_with_nothing() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let (server, started) = faked(
        "(forward-server-requests! \"rust-analyzer\" \"x/request\" \"nobody\" \"run\" \"x/response\")",
    );
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 1 }));
    fake.say(json!({ "method": "x/request", "params": [[7, "_what", null]] }));
    let reply = fake.expect_request("x/response");
    assert_eq!(reply["params"], json!([[7, null]]));
}

#[test]
fn the_symbol_menu_also_searches_the_project_as_you_type() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "fn here() {}\n");
    let other = d.file("b.rs", "// é\n  fn zzfar() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "documentSymbolProvider": true,
        "workspaceSymbolProvider": true,
    }));
    fake.expect("textDocument/didOpen");
    let offered = |client: &TestClient| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        let rows = prompt.into_iter().flat_map(|prompt| &prompt.candidates);
        rows.map(|row| row.text.clone()).collect::<Vec<_>>()
    };
    let symbol = |name: &str, file: &str, line: u64| {
        let at = json!({ "line": line, "character": 5 });
        let range = json!({ "start": at, "end": at });
        let location = json!({ "uri": format!("file://{file}"), "range": range });
        json!({ "name": name, "kind": 12, "location": location })
    };

    a.press("M-g i");
    let wanted = fake.expect_request("textDocument/documentSymbol");
    fake.say(json!({ "id": wanted["id"], "result": [] }));
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });

    // One question at a time: the next is of the input as it has become.
    a.run("z");
    let first = fake.expect_request("workspace/symbol");
    assert_eq!(first["params"]["query"], "z");
    a.run("z");
    let early = symbol("early", &other, 1);
    fake.say(json!({ "id": first["id"], "result": [early] }));
    let second = fake.expect_request("workspace/symbol");
    assert_eq!(second["params"]["query"], "zz");
    // Those of this buffer are the menu's own.
    let far = symbol("zzfar", &other, 1);
    let found = [far, symbol("zzown", &path, 0)];
    fake.say(json!({ "id": second["id"], "result": found }));
    a.until(|client| offered(client) == ["zzfar  b.rs:2:6"]);

    a.run("RET");
    a.until(|client| client.text().starts_with("// é"));
    let cursor = a.window().cursor;
    assert_eq!((cursor.line, cursor.column), (1, 5));
    // And back.
    a.run("M-,");
    a.until(|client| client.text().starts_with("fn here"));
}

#[test]
fn a_code_lens_that_names_places_goes_to_one_of_them() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\nfn one() {}\nfn two() {}\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": 2,
        "codeLensProvider": {},
    }));
    let carries = &asked["capabilities"]["experimental"]["commands"]["commands"];
    assert_eq!(carries[0], "rust-analyzer.showReferences");
    fake.expect("textDocument/didOpen");
    let wanted = fake.next();
    assert_eq!(wanted["method"], "textDocument/codeLens", "{wanted}");
    let uri = format!("file://{path}");
    let at = |line: u64| {
        let start = json!({ "line": line, "character": 3 });
        json!({ "uri": uri, "range": { "start": start, "end": start } })
    };
    let command = json!({ "title": "2 uses", "command": "rust-analyzer.showReferences",
        "arguments": [uri, { "line": 0, "character": 7 }, [at(1), at(2)]] });
    // One that was busy loading is asked again.
    let busy = json!({ "code": -32801, "message": "content modified" });
    fake.say(json!({ "id": wanted["id"], "error": busy }));
    let wanted = fake.next();
    assert_eq!(wanted["method"], "textDocument/codeLens", "{wanted}");
    let start = json!({ "line": 0, "character": 0 });
    let lens = json!({ "range": { "start": start, "end": start }, "command": command });
    fake.say(json!({ "id": wanted["id"], "result": [lens] }));
    a.until(|client| !client.window().notes.is_empty());

    a.run("C-c c l");
    a.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| prompt.candidates.len() == 2)
    });
    a.run("C-n RET");
    a.until(|client| client.window().cursor.line == 2);
    assert_eq!(a.window().cursor.column, 3);
    a.run("M-,");
    a.until(|client| client.window().cursor.line == 0);
}

#[test]
fn a_server_goes_without_what_it_refuses_and_what_is_turned_off() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "struct A;\n");
    let set =
        "(override-language-server-settings! \"rust-analyzer\" \"{\\\"a\\\": {\\\"b\\\": 3}}\")
               (set-language-server-settings! \"rust-analyzer\"
                 \"{\\\"a\\\": {\\\"b\\\": 1, \\\"c\\\": 2}}\")
               (disable-language-server-features! \"rust-analyzer\" (list \"code-lens\"))";
    let (server, started) = faked(set);
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.next();
    let documents = &asked["params"]["capabilities"]["textDocument"];
    assert!(documents.get("codeLens").is_none() && documents.get("hover").is_some());
    let error = json!({ "code": -32602, "message": "unknown capability hover" });
    fake.say(json!({ "id": asked["id"], "error": error }));
    a.hear("starting it without hover");
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let does = json!({ "textDocumentSync": 2, "definitionProvider": true });
    let params = fake.start(does);
    assert!(
        params["capabilities"]["textDocument"]
            .get("hover")
            .is_none()
    );
    let told = fake.expect("workspace/didChangeConfiguration");
    assert_eq!(told["settings"], json!({ "a": { "b": 3, "c": 2 } }));
    fake.expect("textDocument/didOpen");

    // A request it says it does not know is not made of it again.
    a.run("M-.");
    let asked = fake.expect_request("textDocument/definition");
    let error = json!({ "code": -32601, "message": "no such method" });
    fake.say(json!({ "id": asked["id"], "error": error }));
    a.hear("refused definition");
}

#[test]
fn a_server_that_stops_over_what_it_is_told_is_no_longer_told_it() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let does = json!({ "textDocumentSync": { "openClose": true, "change": 2, "save": true } });
    for said in [
        "is being started again",
        "is being started again without did-save",
    ] {
        let mut fake = started.recv_timeout(LIMIT).unwrap();
        fake.start(does.clone());
        fake.expect("textDocument/didOpen");
        a.run("x C-x C-s");
        fake.expect("textDocument/didChange");
        fake.expect("textDocument/didSave");
        drop(fake);
        a.hear(said);
    }
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let params = fake.start(does);
    let synchronization = &params["capabilities"]["textDocument"]["synchronization"];
    assert!(synchronization.get("didSave").is_none());
    fake.expect("textDocument/didOpen");
    a.run("M-x v i e w - l a n g u a g e - s e r v e r - l o g RET");
    a.until(|client| {
        let shown = format!("{:?}", client.view);
        shown.contains("being started again without did-save")
    });
    a.show(&path);
    a.run("y C-x C-s");
    a.hear("Wrote");
    // The change that follows comes with nothing between.
    fake.expect("textDocument/didChange");
    a.run("z");
    fake.expect("textDocument/didChange");
}

#[test]
fn a_server_is_asked_what_is_wrong_and_what_it_sends_stays_beside_that() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one two\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let does = json!({ "identifier": "mine", "interFileDependencies": false });
    fake.start(json!({ "textDocumentSync": 2, "diagnosticProvider": does }));
    let uri = format!("file://{path}");
    let wrong = |from: u64, said: &str| {
        let at = |character: u64| json!({ "line": 0, "character": character });
        json!({ "range": { "start": at(from), "end": at(from + 3) }, "message": said })
    };
    let sent = json!({ "uri": uri, "diagnostics": [wrong(0, "sent")] });
    fake.say(json!({ "method": "textDocument/publishDiagnostics", "params": sent }));
    // It is asked once the text has been left alone, and again after a change.
    let asked = fake.expect_request("textDocument/diagnostic");
    assert_eq!(asked["params"]["identifier"], "mine");
    let answer = json!({ "kind": "full", "items": [wrong(4, "asked")] });
    fake.say(json!({ "id": asked["id"], "result": answer }));
    a.until(|client| marked(client).len() == 2);
    a.run("x");
    let again = fake.expect_request("textDocument/diagnostic");
    let answer = json!({ "kind": "full", "items": [] });
    fake.say(json!({ "id": again["id"], "result": answer }));
    a.until(|client| marked(client).len() == 1);
}

#[test]
fn the_diagnostics_of_the_whole_project_are_asked_for_when_the_server_gives_them() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one two\n");
    let other = d.file("b.rs", "three\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let does = json!({ "identifier": "mine", "interFileDependencies": true, "workspaceDiagnostics": true });
    fake.start(json!({ "textDocumentSync": 2, "diagnosticProvider": does }));
    a.run("M-x l i s t - p r o j e c t - d i a g n o s t i c s RET");
    let asked = fake.expect_request("workspace/diagnostic");
    assert_eq!(asked["params"]["identifier"], "mine");
    let at = |character: u64| json!({ "line": 0, "character": character });
    let wrong = json!({ "range": { "start": at(0), "end": at(3) }, "message": "elsewhere" });
    let item = json!({ "kind": "full", "uri": format!("file://{other}"), "items": [wrong] });
    fake.say(json!({ "id": asked["id"], "result": { "items": [item] } }));
    a.hear("1 diagnostics in 1 files");
}

#[test]
fn a_server_that_does_not_give_project_diagnostics_says_so() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one two\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2 }));
    a.run("M-x l i s t - p r o j e c t - d i a g n o s t i c s RET");
    a.hear("does not give the diagnostics of a whole project");
}

#[test]
fn calls_types_links_and_monikers_are_asked_about() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "see b\n");
    d.file("b.rs", "one\ntwo\nthree\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": 2,
        "callHierarchyProvider": true,
        "typeHierarchyProvider": true,
        "documentLinkProvider": { "resolveProvider": true },
        "monikerProvider": true,
    }));
    let uri = format!("file://{}/b.rs", d.0.display());
    let range = |line: u64| {
        let at = json!({ "line": line, "character": 0 });
        json!({ "start": at, "end": at })
    };
    let answer = |fake: &mut Fake, method: &str, result: Value| {
        let asked = fake.expect_request(method);
        fake.say(json!({ "id": asked["id"], "result": result }));
        asked["params"].clone()
    };

    // What is there first, and then what calls it, each call a place of its own.
    let item = json!({ "name": "f", "uri": uri, "selectionRange": range(0) });
    a.run("M-x f i n d - c a l l e r s RET");
    answer(
        &mut fake,
        "textDocument/prepareCallHierarchy",
        json!([item]),
    );
    let calls = json!([{ "from": item, "fromRanges": [range(1), range(2)] }]);
    let asked = answer(&mut fake, "callHierarchy/incomingCalls", calls);
    assert_eq!(asked["item"]["name"], "f");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("C-n RET");
    a.until(|client| client.window().name == "b.rs" && client.window().cursor.line == 2);
    a.run("M-,");
    a.until(|client| client.window().name == "a.rs");

    a.run("M-x f i n d - s u p e r t y p e s RET");
    answer(
        &mut fake,
        "textDocument/prepareTypeHierarchy",
        json!([item]),
    );
    let above = json!([{ "name": "T", "uri": uri, "selectionRange": range(1) }]);
    answer(&mut fake, "typeHierarchy/supertypes", above);
    a.until(|client| client.window().name == "b.rs" && client.window().cursor.line == 1);
    a.run("M-,");
    a.until(|client| client.window().name == "a.rs");

    // A link is asked where it goes, if it has not said.
    a.run("M-x f o l l o w - d o c u m e n t - l i n k RET");
    let end = json!({ "line": 0, "character": 5 });
    let link = json!({ "range": { "start": range(0)["start"], "end": end } });
    answer(&mut fake, "textDocument/documentLink", json!([link]));
    let mut told = link.clone();
    told["target"] = format!("{uri}#L3").into();
    answer(&mut fake, "documentLink/resolve", told);
    a.until(|client| client.window().name == "b.rs" && client.window().cursor.line == 2);
    a.run("M-,");
    a.until(|client| client.window().name == "a.rs");
    // One to elsewhere is only said.
    a.run("M-x f o l l o w - d o c u m e n t - l i n k RET");
    let mut web = link;
    web["target"] = "https://example.com/".into();
    answer(&mut fake, "textDocument/documentLink", json!([web]));
    a.hear("https://example.com/, which Vyne does not open");

    a.run("M-x s h o w - m o n i k e r RET");
    let named = json!([{ "scheme": "cargo", "identifier": "a::f", "kind": "export" }]);
    answer(&mut fake, "textDocument/moniker", named);
    a.hear("cargo: a::f (export)");
}

#[test]
fn a_library_gone_to_is_opened_read_only() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one\n");
    let beside = d.file("b.rs", "ours\n");
    let elsewhere = Directory::new();
    let library = elsewhere.file("lib.rs", "theirs\n");
    let namesake = elsewhere.file("a.rs", "other\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2, "definitionProvider": true }));
    let mut go = |a: &mut TestClient, to: &str| {
        a.run("M-.");
        let asked = fake.expect_request("textDocument/definition");
        let start = json!({ "line": 0, "character": 0 });
        let range = json!({ "start": start, "end": start });
        let found = json!({ "uri": format!("file://{to}"), "range": range });
        fake.say(json!({ "id": asked["id"], "result": [found] }));
    };
    // A jump within a file, even one that spells its path another way, leaves
    // files opened later as any other.
    std::os::unix::fs::symlink(&d.0, d.0.join("alias")).unwrap();
    let respelled = format!("{}/alias/a.rs", d.0.display());
    for to in [&path, &respelled] {
        a.run("C-f");
        go(&mut a, to);
        a.until(|client| client.window().cursor.column == 0);
    }
    let first = elsewhere.file("first.rs", "first\n");
    a.show(&first);
    // The two have one name, so each is waited for by what it holds.
    a.open(&namesake);
    a.until(|client| client.text() == "other\n");
    a.run("x");
    a.until(|client| client.text() == "xother\n");
    a.open(&path);
    a.until(|client| client.text() == "one\n");
    // One of the project's own is there to be changed.
    go(&mut a, &beside);
    a.until(|client| client.text() == "ours\n");
    a.run("x");
    a.until(|client| client.text() == "xours\n");
    a.run("M-,");
    a.until(|client| client.text() == "one\n");
    go(&mut a, &library);
    a.hear("opened read-only");
    a.run("x");
    a.hear("read-only");
    assert_eq!(a.text(), "theirs\n");
    a.run("C-x C-q x");
    a.until(|client| client.text() == "xtheirs\n");
}

#[test]
fn what_is_said_of_the_chosen_completion_is_asked_for_and_shown() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let (server, started) = faked("(set-setting! 'completion-documentation #t)");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let does = json!({ "triggerCharacters": ["."], "resolveProvider": true });
    fake.start(json!({ "textDocumentSync": 2, "completionProvider": does }));
    a.run("x .");
    let asked = fake.expect_request("textDocument/completion");
    let items = json!([
        { "label": "first" },
        { "label": "other", "documentation": "Said at once." },
    ]);
    fake.say(json!({ "id": asked["id"], "result": items }));
    let about = fake.expect_request("completionItem/resolve");
    assert_eq!(about["params"]["label"], "first");
    let said = json!({ "kind": "markdown", "value": "The *first*." });
    let result = json!({ "label": "first", "documentation": said });
    fake.say(json!({ "id": about["id"], "result": result }));
    a.until(|client| offered(client).0.contains(&"The first.".to_owned()));
    // What came with the candidate is shown without waiting.
    a.run("C-n");
    a.until(|client| offered(client).0.contains(&"Said at once.".to_owned()));
    assert_eq!(offered(&a).1, Some(1));
}

#[test]
fn what_a_server_adds_to_a_completion_when_asked_is_made_with_it() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    // With no documentation shown, it is asked all the same.
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let does = json!({ "triggerCharacters": ["."], "resolveProvider": true });
    fake.start(json!({ "textDocumentSync": 2, "completionProvider": does }));
    a.run("x .");
    let asked = fake.expect_request("textDocument/completion");
    let items = json!([{ "label": "field", "documentation": "Said at once." }]);
    fake.say(json!({ "id": asked["id"], "result": items }));
    let about = fake.expect_request("completionItem/resolve");
    let start = json!({ "line": 0, "character": 0 });
    let range = json!({ "start": start, "end": start });
    let import = json!({ "range": range, "newText": "use it;\n" });
    let result = json!({ "label": "field", "additionalTextEdits": [import] });
    fake.say(json!({ "id": about["id"], "result": result }));
    // What a server says is heard in order, so the answer is in before this is.
    let said = json!({ "type": 1, "message": "answered" });
    fake.say(json!({ "method": "window/showMessage", "params": said }));
    a.hear("answered");
    a.run("RET");
    a.until(|client| client.text() == "use it;\nx.field\n");
}

#[test]
fn what_is_at_the_cursor_is_shown_beside_it_until_the_next_key() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one two\n");
    // Asking is no matter of what is said at a pause.
    let (server, started) = faked("(set-setting! 'documentation-at-cursor #f)");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 2, "hoverProvider": true }));
    fake.expect("textDocument/didOpen");
    // C-g only puts it away; another key does what it does as well.
    for (key, column) in [("C-g", 0), ("C-f", 1)] {
        a.run("C-h p");
        let wanted = fake.expect_request("textDocument/hover");
        let said = json!({ "kind": "markdown", "value": "# one\n\nThe **first**." });
        fake.say(json!({ "id": wanted["id"], "result": { "contents": said } }));
        a.until(|client| offered(client).0 == ["one", "", "The first."]);
        a.run(key);
        a.until(|client| offered(client).0.is_empty() && client.window().cursor.column == column);
    }
}

#[test]
fn a_files_editorconfig_says_how_tab_indents_it() {
    let d = Directory::new();
    d.file(
        ".editorconfig",
        "root = true\n[*.txt]\nindent_style = space\nindent_size = 3\ntab_width = 2\n",
    );
    let path = d.file("a.txt", "x\n");
    let (server, _started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let told = |a: &TestClient| a.window().settings.get("tab-width").cloned();
    assert_eq!(told(&a), Some(vyne_protocol::Value::Integer(2)));
    // From the second column to the next step.
    a.run("C-f TAB");
    a.until(|client| client.text() == "x  \n");
}

#[test]
fn a_files_editorconfig_says_what_saving_tidies() {
    let d = Directory::new();
    d.file(
        ".editorconfig",
        "root = true\n[*.txt]\ninsert_final_newline = true\ntrim_trailing_whitespace = true\n",
    );
    let path = d.file("a.txt", "one  \ntwo\t\nthree \t");
    // A file it does not name is left as it is.
    let other = d.file("b.md", "four  ");
    let (server, _started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("M-> x C-x C-s");
    a.until(|_| std::fs::read_to_string(&path).unwrap() == "one\ntwo\nthree \tx\n");
    a.show(&other);
    a.run("M-> y C-x C-s");
    a.until(|_| std::fs::read_to_string(&other).unwrap() == "four  y");
}

#[test]
fn a_files_editorconfig_says_how_it_is_written() {
    let d = Directory::new();
    d.file(
        ".editorconfig",
        "root = true\n[*.txt]\nend_of_line = crlf\ncharset = latin1\n",
    );
    let old = d.file("a.txt", "one\ntwo\n");
    let new = std::path::Path::new(&old).with_file_name("new.txt");
    let new = new.to_str().unwrap().to_owned();
    let (server, _started) = faked("(set-setting! 'status-line-style 'classic)");
    let mut a = TestClient::new(&server);
    a.show(&old);
    // The status line says how it is to be written.
    a.until(|client| {
        let status = &client.window().status;
        status.iter().any(|segment| segment.text == "Latin-1 CRLF")
    });
    a.run("M-> x C-x C-s");
    a.until(|_| std::fs::read(&old).unwrap() == b"one\r\ntwo\r\nx");
    a.show(&new);
    a.run("y RET C-x C-s");
    a.until(|_| std::fs::read(&new).is_ok_and(|bytes| bytes == b"y\r\n"));
}

#[test]
fn a_server_may_change_a_file_before_it_is_written_but_not_hold_it_up() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "one\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let sync = json!({ "openClose": true, "change": 2, "save": true,
        "willSave": true, "willSaveWaitUntil": true });
    fake.start(json!({ "textDocumentSync": sync }));
    fake.expect("textDocument/didOpen");
    let written = || std::fs::read_to_string(&path).unwrap();
    let at = json!({ "line": 0, "character": 0 });
    let added = json!([{ "range": { "start": at, "end": at }, "newText": "// " }]);
    let asked = |fake: &mut Fake| {
        fake.expect("textDocument/didChange");
        assert_eq!(fake.expect("textDocument/willSave")["reason"], 1);
        let asked = fake.next();
        assert_eq!(asked["method"], "textDocument/willSaveWaitUntil");
        asked["id"].clone()
    };

    // What it asks for is made, and written.
    a.run("x C-x C-s");
    let id = asked(&mut fake);
    fake.say(json!({ "id": id, "result": added }));
    fake.expect("textDocument/didChange");
    fake.expect("textDocument/didSave");
    assert_eq!(written(), "// xone\n");

    // Not if the text has changed meanwhile.
    a.run("y C-x C-s");
    let id = asked(&mut fake);
    a.run("z");
    fake.expect("textDocument/didChange");
    fake.say(json!({ "id": id, "result": added }));
    fake.expect("textDocument/didSave");
    assert_eq!(written(), "// xyone\n");
    assert_eq!(a.text(), "// xyzone\n");

    // One that does not answer is not waited for long.
    a.run("C-x C-s");
    assert_eq!(fake.expect("textDocument/willSave")["reason"], 1);
    let id = fake.next()["id"].clone();
    assert_eq!(fake.expect("$/cancelRequest")["id"], id);
    fake.expect("textDocument/didSave");
    assert_eq!(written(), "// xyzone\n");
}

#[test]
fn files_are_made_renamed_and_deleted_as_a_server_asks_and_nothing_unsaved_is_lost() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "let one = 1;\n");
    let moved = d.file("c.rs", "use one;\n");
    let gone = d.file("e.rs", "old\n");
    let beyond = Directory::new();
    let far = beyond.file("far.rs", "far\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "renameProvider": true,
    }));
    let does = &asked["capabilities"]["workspace"]["workspaceEdit"];
    assert_eq!(
        does["resourceOperations"],
        json!(["create", "rename", "delete"])
    );
    fake.expect("textDocument/didOpen");
    let uri = |path: &str| format!("file://{path}");
    let beside = |name: &str| format!("{}/{name}", d.0.display());
    let (made, new) = (beside("b.rs"), beside("d.rs"));
    let edit = |path: &str, text: &str| {
        let at = json!({ "line": 0, "character": 0 });
        json!({ "textDocument": { "uri": uri(path), "version": null },
            "edits": [{ "range": { "start": at, "end": at }, "newText": text }] })
    };
    let answer = |a: &mut TestClient, fake: &mut Fake, changes: Value| {
        a.run("C-c c r");
        a.until(|client| {
            let view = client.view.as_ref();
            view.is_some_and(|view| view.prompt.is_some())
        });
        a.run("RET");
        let wanted = fake.expect_request("textDocument/rename");
        fake.say(json!({ "id": wanted["id"], "result": { "documentChanges": changes } }));
    };

    let changes = json!([
        { "kind": "create", "uri": uri(&made) },
        edit(&made, "made\n"),
        { "kind": "rename", "oldUri": uri(&moved), "newUri": uri(&new) },
        edit(&new, "// "),
        { "kind": "delete", "uri": uri(&gone) },
    ]);
    answer(&mut a, &mut fake, changes);
    a.hear("Made 2 changes in 2 buffers, not yet saved; made 3 file operations");
    let there = |path: &str| std::fs::read_to_string(path).ok();
    assert_eq!(there(&made).as_deref(), Some(""));
    // The text changed is not saved for the user.
    assert_eq!(there(&new).as_deref(), Some("use one;\n"));
    assert_eq!((there(&moved), there(&gone)), (None, None));
    a.show(&new);
    assert_eq!(a.text(), "// use one;\n");
    // It saves to where it now is.
    a.run("C-x C-s");
    a.hear("Wrote");
    assert_eq!(there(&new).as_deref(), Some("// use one;\n"));

    // A file with changes of the user's is kept, and so is all the rest.
    a.show(&path);
    a.run("x");
    let second = beside("f.rs");
    let changes = json!([
        { "kind": "create", "uri": uri(&second) },
        { "kind": "delete", "uri": uri(&path) },
    ]);
    answer(&mut a, &mut fake, changes);
    a.hear("Nothing was changed: a.rs has unsaved changes that would be lost");
    assert!(there(&path).is_some() && there(&second).is_none());
    // Nor is anything done outside the project.
    answer(
        &mut a,
        &mut fake,
        json!([{ "kind": "delete", "uri": uri(&far) }]),
    );
    a.hear("Nothing was changed: it would change files outside");
    assert!(there(&far).is_some());
}

#[test]
fn a_server_says_what_folds_and_what_to_select_where_no_grammar_does() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.txt", "a {\n  bcd\n}\n");
    let (server, started) = faked(
        "(define-language-server! \"other\" (list \"fake\")
           (list (list \"text-mode\" \"plaintext\")) (list \"Cargo.toml\"))",
    );
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "foldingRangeProvider": true,
        "selectionRangeProvider": true,
    }));
    fake.expect("textDocument/didOpen");

    a.run("C-c @ C-M-h");
    let wanted = fake.expect_request("textDocument/foldingRange");
    let part = json!({ "startLine": 0, "endLine": 1 });
    fake.say(json!({ "id": wanted["id"], "result": [part] }));
    a.until(|client| client.window().lines.iter().any(|line| line.folded == 1));

    a.run("C-c @ C-M-s C-n C-f C-f C-f C-=");
    let wanted = fake.expect_request("textDocument/selectionRange");
    let at = |line: u64, character: u64| json!({ "line": line, "character": character });
    assert_eq!(wanted["params"]["positions"], json!([at(1, 3)]));
    let word = json!({ "start": at(1, 2), "end": at(1, 5) });
    fake.say(json!({ "id": wanted["id"], "result": [{ "range": word }] }));
    a.until(|client| client.window().cursor == Position { line: 1, column: 2 });
    // The word is selected, so it is what a cut takes.
    a.run("C-w C-x C-s");
    a.until(|_| std::fs::read_to_string(&path).unwrap() == "a {\n  \n}\n");

    // One made by hand closes again without the server being asked.
    a.run("M-< C-u 3 C-c @ C-r C-c @ C-c C-n C-c @ C-c");
    a.until(|client| client.window().lines[0].folded == 2);
}

#[test]
fn a_snippet_goes_in_with_its_first_place_selected() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "    \n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "completionProvider": {},
    }));
    let taken = &asked["capabilities"]["textDocument"]["completion"]["completionItem"];
    assert_eq!(taken["snippetSupport"], true);
    fake.expect("textDocument/didOpen");

    a.run("C-e c a l");
    let wanted = loop {
        let message = fake.next();
        if message["method"] == "textDocument/completion" {
            break message;
        }
    };
    let item = json!({ "label": "call", "insertTextFormat": 2,
        "insertText": "call(${1:one}, ${2:two}) {\n$0\n}" });
    fake.say(json!({ "id": wanted["id"], "result": [item] }));
    a.until(|client| offered(client).0 == ["call"]);
    // Typing takes the place of what the first place holds.
    a.run("TAB z");
    a.until(|client| client.text() == "    call(z, two) {\n    \n    }\n");
    // The same key goes on to the next place, and another goes back to the first.
    a.run("y TAB w M-TAB x");
    a.until(|client| client.text() == "    call(x, w) {\n    \n    }\n");
    // After the last place the key is the buffer's again, and indents the line.
    a.run("TAB TAB v TAB");
    a.until(|client| client.text() == "    call(x, w) {\n        v\n    }\n");
}

#[test]
fn a_place_a_snippet_repeats_is_typed_everywhere_at_once() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "completionProvider": {},
    }));
    fake.expect("textDocument/didOpen");

    a.run("c a l");
    let wanted = fake.expect_request("textDocument/completion");
    let item = json!({ "label": "call", "insertTextFormat": 2,
        "insertText": "let ${1:x} = $1${2:;}" });
    fake.say(json!({ "id": wanted["id"], "result": [item] }));
    a.until(|client| offered(client).0 == ["call"]);
    a.run("TAB y z");
    a.until(|client| client.text() == "let yz = yz;\n");
    a.run("TAB . M-TAB q");
    a.until(|client| client.text() == "let q = q.\n");
}

#[test]
fn a_server_is_asked_for_the_changes_to_its_colouring() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "go\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let legend = json!({ "tokenTypes": ["keyword", "function"],
        "tokenModifiers": ["deprecated"] });
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "semanticTokensProvider": { "legend": legend, "full": { "delta": true } },
    }));
    let first = fake.expect_request("textDocument/semanticTokens/full");
    let result = json!({ "resultId": "1", "data": [0, 0, 2, 0, 1] });
    fake.say(json!({ "id": first["id"], "result": result }));
    let shown = |client: &TestClient, face: &str| {
        let mut all = client.window().font_lock.iter();
        all.any(|one| one.face.ends_with(face))
    };
    a.until(|client| shown(client, "keyword") && shown(client, "deprecated"));
    a.run("C-e x");
    let next = fake.expect_request("textDocument/semanticTokens/full/delta");
    assert_eq!(next["params"]["previousResultId"], "1");
    let edit = json!({ "start": 3, "deleteCount": 1, "data": [1] });
    fake.say(json!({ "id": next["id"], "result": { "resultId": "2", "edits": [edit] } }));
    a.until(|client| shown(client, "function"));
}

#[test]
fn tab_goes_through_every_place_of_a_snippet() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "    \n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "completionProvider": {},
    }));
    fake.expect("textDocument/didOpen");

    a.run("C-e c a l");
    let wanted = fake.expect_request("textDocument/completion");
    // An empty place, two that touch, and an end after them all.
    let item = json!({ "label": "call", "insertTextFormat": 2,
        "insertText": "call(${1:first}, $2, ${3:a}${4:b});$0" });
    fake.say(json!({ "id": wanted["id"], "result": [item] }));
    a.until(|client| offered(client).0 == ["call"]);
    a.run("TAB x TAB v a");
    // A completion taken within a place leaves the places after it to go to.
    let wanted = loop {
        let message = fake.expect_request("textDocument/completion");
        let at = message["params"]["position"]["character"].as_u64();
        if at >= Some(13) {
            break message;
        }
    };
    fake.say(json!({ "id": wanted["id"], "result": [{ "label": "value" }] }));
    a.until(|client| offered(client).0 == ["value"]);
    a.run("TAB TAB y TAB z TAB w");
    a.until(|client| client.text() == "    call(x, value, yz);w\n");
}

#[test]
fn a_script_offers_snippets_for_a_mode() {
    let d = Directory::new();
    let path = d.file("a.txt", "  \n");
    let (server, _started) = faked(
        r#"(define-snippet-source! 'plain
             (lambda (word mode)
               (if (equal? mode "text-mode")
                   (list (list "fnn" "fnn ${1:name}(${2:x}, ${3:y}) {\n\t$0\n}" "function"))
                   (list))))
           (define-snippet-source! 'other
             (lambda (word mode)
               (if (equal? mode "rust-mode") (list (list "fnnx" "no")) (list))))"#,
    );
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("C-e f n");
    a.until(|client| offered(client).0 == ["fnn"]);
    // Further lines go as far in as the first, and a tab is a step of indentation.
    a.run("TAB");
    a.until(|client| client.text() == "  fnn name(x, y) {\n      \n  }\n");
    a.run("a TAB b TAB c TAB d");
    a.until(|client| client.text() == "  fnn a(b, c) {\n      d\n  }\n");
}

#[test]
fn a_server_lays_out_what_is_typed_where_that_is_wanted() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "a\n");
    let (server, started) = faked("(set-setting! 'format-on-type #t)");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "documentOnTypeFormattingProvider": { "firstTriggerCharacter": ";" },
    }));
    assert!(asked["capabilities"]["textDocument"]["onTypeFormatting"].is_object());
    fake.expect("textDocument/didOpen");

    a.run("C-e ;");
    let wanted = fake.expect_request("textDocument/onTypeFormatting");
    assert_eq!(wanted["params"]["ch"], ";");
    let at = |character: u64| json!({ "line": 0, "character": character });
    assert_eq!(wanted["params"]["position"], at(2));
    let range = json!({ "start": at(0), "end": at(0) });
    fake.say(json!({ "id": wanted["id"], "result": [{ "range": range, "newText": "    " }] }));
    a.until(|client| client.text() == "    a;\n");
    let end = Position { line: 0, column: 6 };
    assert_eq!(a.window().cursor, end);
    // Nothing is said of it, and it is undone by itself.
    assert!(!a.said.iter().any(|said| said.contains("Made")));
    a.run("C-/");
    a.until(|client| client.text() == "a;\n");
}

#[test]
fn asking_again_steps_through_the_signatures_of_a_name() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "f()\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 1, "signatureHelpProvider": {} }));
    fake.expect("textDocument/didOpen");
    let shown = |client: &TestClient| {
        let rows = client.window().popup.iter().flat_map(|popup| &popup.rows);
        rows.map(|row| row.text.clone()).next().unwrap_or_default()
    };
    a.run("C-f C-f C-c c s");
    let wanted = fake.expect_request("textDocument/signatureHelp");
    let two = json!([{ "label": "f(a)" }, { "label": "f(b, c)" }]);
    fake.say(json!({ "id": wanted["id"], "result": { "signatures": two } }));
    a.until(|client| shown(client).contains("f(a)  (1 of 2)"));
    a.run("C-c c s");
    a.until(|client| shown(client).contains("f(b, c)  (2 of 2)"));
    a.run("C-c c s");
    a.until(|client| shown(client).contains("f(a)  (1 of 2)"));
}

#[test]
fn names_a_server_links_are_edited_together() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "<a></a>\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "linkedEditingRangeProvider": true,
    }));
    fake.expect("textDocument/didOpen");
    a.run("C-f M-x s e l e c t - l i n k e d - n a m e s RET");
    let wanted = fake.expect_request("textDocument/linkedEditingRange");
    let range = |from: u64, to: u64| {
        let at = |character| json!({ "line": 0, "character": character });
        json!({ "start": at(from), "end": at(to) })
    };
    let ranges = json!({ "ranges": [range(1, 2), range(5, 6)] });
    fake.say(json!({ "id": wanted["id"], "result": ranges }));
    a.until(|client| client.window().cursor == Position { line: 0, column: 2 });
    a.run("e m");
    a.until(|client| client.text() == "<em></em>\n");
}

#[test]
fn a_servers_hints_are_written_at_the_ends_of_lines_once_wanted() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "let one = 1;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({ "textDocumentSync": 1, "inlayHintProvider": true }));
    fake.expect("textDocument/didOpen");
    a.run("M-x t o g g l e - i n l a y - h i n t s RET");
    let wanted = fake.expect_request("textDocument/inlayHint");
    let at = |line: u64, character: u64| json!({ "line": line, "character": character });
    assert_eq!(wanted["params"]["range"]["end"], at(1, 0));
    // One that was too busy is asked again.
    let busy = json!({ "code": -32801, "message": "content modified" });
    fake.say(json!({ "id": wanted["id"], "error": busy }));
    let wanted = fake.expect_request("textDocument/inlayHint");
    let hint = json!({ "position": at(0, 7), "label": ": i32", "kind": 1 });
    fake.say(json!({ "id": wanted["id"], "result": [hint] }));
    let written = |client: &TestClient| {
        let notes = client.window().notes.iter();
        notes.map(|note| note.text.clone()).collect::<Vec<_>>()
    };
    a.until(|client| written(client) == ["one: i32"]);
    // Where the window can, it writes the type after the name.
    let within = a.window().notes[0].within.clone().unwrap();
    assert_eq!((within.column, within.text.as_str()), (7, ": i32"));
    a.run("M-x t o g g l e - i n l a y - h i n t s RET");
    a.until(|client| written(client).is_empty());
}

#[test]
fn a_server_changes_what_imports_a_file_before_it_is_renamed() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "let one = 1;\n");
    let other = d.file("b.rs", "mod a;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "workspace": { "fileOperations": {
            "willRename": { "filters": [] }, "didRename": { "filters": [] } } },
    }));
    let told = &asked["capabilities"]["workspace"]["fileOperations"];
    assert_eq!(told["willRename"], true);
    fake.expect("textDocument/didOpen");
    a.run("C-x d RET");
    // The whole listing, since a key pressed before it is there goes elsewhere.
    a.until(|client| client.text().contains("b.rs"));
    // Down to the second name, which is a.rs.
    a.run("C-n C-n R");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    let new = path.replace("a.rs", "c.rs");
    a.run("C-a C-k");
    let spelled: Vec<_> = new.chars().map(String::from).collect();
    a.run(&spelled.join(" "));
    a.run("RET");
    let wanted = fake.expect_request("workspace/willRenameFiles");
    let old = format!("file://{path}");
    let files = json!([{ "oldUri": old, "newUri": format!("file://{new}") }]);
    assert_eq!(wanted["params"]["files"], files);
    // Nothing is done to the file while the server is asked.
    assert!(std::path::Path::new(&path).exists());
    let at = |line: u64, character: u64| json!({ "line": line, "character": character });
    let renamed = json!({ "range": { "start": at(0, 4), "end": at(0, 5) }, "newText": "c" });
    // An edit within the renamed file goes with it.
    let own = json!({ "range": { "start": at(0, 4), "end": at(0, 7) }, "newText": "two" });
    let mut changes = serde_json::Map::new();
    changes.insert(format!("file://{other}"), json!([renamed]));
    changes.insert(old, json!([own]));
    fake.say(json!({ "id": wanted["id"], "result": { "changes": changes } }));
    fake.expect_request("workspace/didRenameFiles");
    assert!(!std::path::Path::new(&path).exists());
    a.run("C-x b c . r s RET");
    a.until(|client| client.text() == "let two = 1;\n");
    // Saving it writes the new file, and does not bring the old one back.
    a.run("C-x C-s");
    a.until(|_| std::fs::read_to_string(&new).unwrap() == "let two = 1;\n");
    assert!(!std::path::Path::new(&path).exists());
    a.run("C-x b b . r s RET");
    a.until(|client| client.text() == "mod c;\n");
}

#[test]
fn a_server_is_asked_before_a_file_is_made() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let made = path.replace("a.rs", "new.rs");
    let ask = format!(
        "(define-command \"make\" \"files\" \"Ask.\" \"M-x m a k e RET\"
           (lambda (cx)
             (ask-servers-before-files! cx (list (list \"\" \"{made}\")) \"beginning-of-buffer\" (list))))"
    );
    let (server, started) = faked(&ask);
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "workspace": { "fileOperations": { "willCreate": { "filters": [] } } },
    }));
    let told = &asked["capabilities"]["workspace"]["fileOperations"];
    assert_eq!(told["willCreate"], true);
    fake.expect("textDocument/didOpen");
    a.run("M-x m a k e RET");
    let wanted = fake.expect_request("workspace/willCreateFiles");
    assert_eq!(
        wanted["params"]["files"],
        json!([{ "uri": format!("file://{made}") }])
    );
    fake.say(json!({ "id": wanted["id"], "result": null }));
}

#[test]
fn every_server_is_asked_about_each_kind_of_change_in_turn_and_its_changes_made() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let gone = d.file("g.rs", "\n");
    let x = d.file("x.rs", "one\n");
    let y = d.file("y.rs", "two\n");
    let new = path.replace("a.rs", "c.rs");
    let mix = format!(
        "(define-command \"mix\" \"files\" \"Mix.\" \"M-x m i x RET\"
           (lambda (cx)
             (ask-servers-before-files! cx (list (list \"{path}\" \"{new}\") (list \"{gone}\" \"\"))
                                        \"beginning-of-buffer\" (list))))"
    );
    let second = "(define-language-server! \"second\" (list \"fake\")
           (list (list \"rust-mode\" \"rust\")) (list \"Cargo.toml\") \"\" \"2\")";
    let (server, started) = faked(&format!("{second}\n{mix}"));
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut both: Vec<(Value, Fake)> = (0..2)
        .map(|_| {
            let mut fake = started.recv_timeout(LIMIT).unwrap();
            let asked = fake.next();
            (asked, fake)
        })
        .collect();
    both.sort_by_key(|(asked, _)| asked["params"]["initializationOptions"] == 2);
    let mut fakes = both.into_iter().map(|(asked, mut fake)| {
        // The first asks of renames and deletions, the second of renames in rs files.
        let operations = match asked["params"]["initializationOptions"] == 2 {
            true => json!({ "willRename": { "filters": [
                { "pattern": { "glob": "**/*.{rs,toml}" } }] } }),
            false => json!({ "willRename": { "filters": [] },
                "willDelete": { "filters": [{ "scheme": "file", "pattern": { "glob": "**/*.rs",
                    "matches": "file" } }] } }),
        };
        let capabilities =
            json!({ "textDocumentSync": 1, "workspace": { "fileOperations": operations } });
        fake.say(json!({ "id": asked["id"], "result": { "capabilities": capabilities } }));
        fake.expect("initialized");
        fake
    });
    let (mut first, mut second) = (fakes.next().unwrap(), fakes.next().unwrap());
    first.expect("textDocument/didOpen");
    second.expect("textDocument/didOpen");
    a.run("M-x m i x RET");
    let change = |file: &str, text: &str| {
        let at = |character: u64| json!({ "line": 0, "character": character });
        let edit = json!({ "range": { "start": at(0), "end": at(3) }, "newText": text });
        let mut changes = serde_json::Map::new();
        changes.insert(format!("file://{file}"), json!([edit]));
        json!({ "changes": changes })
    };
    let wanted = first.expect_request("workspace/willRenameFiles");
    let files = json!([{ "oldUri": format!("file://{path}"), "newUri": format!("file://{new}") }]);
    assert_eq!(wanted["params"]["files"], files);
    first.say(json!({ "id": wanted["id"], "result": change(&x, "uno") }));
    // The deletion is asked of it once its changes are made, and of the other, which
    // does not ask of deletions, not at all.
    let wanted = first.expect_request("workspace/willDeleteFiles");
    assert_eq!(
        wanted["params"]["files"],
        json!([{ "uri": format!("file://{gone}") }])
    );
    first.say(json!({ "id": wanted["id"], "result": null }));
    let wanted = second.expect_request("workspace/willRenameFiles");
    assert_eq!(wanted["params"]["files"], files);
    second.say(json!({ "id": wanted["id"], "result": change(&y, "dos") }));
    a.run("C-x b x . r s RET");
    a.until(|client| client.text() == "uno\n");
    a.run("C-x b y . r s RET");
    a.until(|client| client.text() == "dos\n");
}

#[test]
fn a_server_that_says_nothing_holds_up_no_typing_and_no_deleting() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "completionProvider": {},
        "hoverProvider": true,
        "workspace": { "fileOperations": { "willDelete": { "filters": [] } } },
    }));
    fake.expect("textDocument/didOpen");
    // Neither what completes nor what is at the cursor is ever answered.
    a.run(&["x"; 200].join(" "));
    a.until(|client| client.text() == format!("{}\n", "x".repeat(200)));
    // It has been asked, and is left without an answer.
    while fake.next()["method"] != "textDocument/completion" {}
    a.run("C-x C-s");
    // A listing made while the file is written would have its temporary file in it.
    a.until(|client| !client.window().modified);
    a.run("C-x d RET");
    a.until(|client| client.text().contains("a.rs"));
    a.run("C-n C-n D");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("y e s RET");
    a.until(|client| {
        let said = client.view.as_ref().and_then(|view| view.message.as_ref());
        said.is_some_and(|said| said.contains("it did not answer in time"))
    });
    assert!(!std::path::Path::new(&path).exists());
}

#[test]
fn buffers_stay_with_files_whose_names_are_swapped() {
    let d = Directory::new();
    let one = d.file("one", "1");
    let two = d.file("two", "2");
    let swap = format!(
        "(define-command \"swap\" \"files\" \"Swap.\" \"M-x s w a p RET\"
           (lambda (cx)
             (tell-servers-of-files! cx (list (list \"{one}\" \"{two}\")
                                              (list \"{two}\" \"{one}\")))))"
    );
    let (server, _started) = faked(&swap);
    let mut a = TestClient::new(&server);
    a.show(&one);
    a.show(&two);
    a.run("M-x s w a p RET");
    // The buffer shown held what is now under the first name.
    a.until(|client| client.window().name == "one");
    assert_eq!(a.text(), "2");
    a.run("C-x b t w o RET");
    assert_eq!(a.text(), "1");
}

#[test]
fn a_server_hears_of_files_deleted_in_a_listing() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let path = d.file("a.rs", "let one = 1;\n");
    let (server, started) = faked("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let asked = fake.start(json!({
        "textDocumentSync": { "openClose": true, "change": 2 },
        "workspace": { "fileOperations": { "didDelete": { "filters": [] } } },
    }));
    let told = &asked["capabilities"]["workspace"]["fileOperations"];
    assert_eq!(told["didRename"], true);
    fake.expect("textDocument/didOpen");
    a.run("C-x d RET");
    // The listing itself: "Listing..." is three lines too, and D before it is refused.
    a.until(|client| client.text().contains("a.rs"));
    // Down to the second name, which is a.rs.
    a.run("C-n C-n D");
    a.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_some())
    });
    a.run("y e s RET");
    let heard = fake.expect_request("workspace/didDeleteFiles");
    let uri = format!("file://{path}");
    assert_eq!(heard["params"]["files"], json!([{ "uri": uri }]));
}

#[test]
fn what_is_wrong_in_a_file_not_open_is_listed_and_marked_once_it_is() {
    let d = Directory::new();
    d.file("Cargo.toml", "");
    let main = d.file("main.rs", "fn main() {}\n");
    let price = d.file("price.rs", "fn price() {}\n");
    let (server, started) = faked("");
    // The list is a surface, which only a client that says it draws one is sent.
    let drawing = vyne_protocol::Capabilities {
        elements: vec!["surface".to_owned()],
        ..Default::default()
    };
    let mut a = TestClient::declaring(&server, vyne_protocol::Attach::New, drawing).unwrap();
    a.show(&main);
    let mut fake = started.recv_timeout(LIMIT).unwrap();
    let abilities = json!({ "textDocumentSync": { "openClose": true, "change": 2 } });
    fake.start(abilities);
    fake.expect("textDocument/didOpen");
    let publish = |fake: &mut Fake, messages: &[&str]| {
        let found = messages.iter().map(|message| {
            let range = json!({
                "start": { "line": 0, "character": 3 },
                "end": { "line": 0, "character": 8 },
            });
            json!({ "range": range, "message": message })
        });
        let found: Vec<Value> = found.collect();
        let params = json!({ "uri": format!("file://{price}"), "diagnostics": found });
        fake.say(json!({ "method": "textDocument/publishDiagnostics", "params": params }));
    };
    let lists = |client: &TestClient, what: &str| format!("{:?}", client.surfaces).contains(what);

    // The list, left open, follows what is said with no key pressed.
    a.run("C-c !");
    a.until(|client| !client.surfaces.is_empty());
    publish(&mut fake, &["price is wrong", "and again"]);
    a.until(|client| lists(client, "price.rs:1") && lists(client, "and again"));
    publish(&mut fake, &["price is wrong"]);
    a.until(|client| !lists(client, "and again"));
    publish(&mut fake, &[]);
    a.until(|client| !lists(client, "price.rs"));
    publish(&mut fake, &["price is wrong"]);
    a.until(|client| lists(client, "price.rs:1"));

    // It goes to the file, which is marked at once.
    let marked_price =
        |client: &TestClient| client.window().name == "price.rs" && !marked(client).is_empty();
    a.run("RET");
    a.until(marked_price);
    fake.expect("textDocument/didOpen");
    assert_eq!(marked(&a), [(3, 8, "diagnostic-error".to_owned())]);

    // Killed, what was wrong in it is still so: listed, and marked when it is back.
    a.run("C-x k RET");
    fake.expect("textDocument/didClose");
    a.run("C-c !");
    a.until(|client| lists(client, "price.rs:1"));
    a.run("RET");
    a.until(marked_price);

    // A server that stops takes with it what it had said.
    a.run("C-x k RET");
    fake.expect("textDocument/didOpen");
    fake.expect("textDocument/didClose");
    a.run("C-c !");
    a.until(|client| lists(client, "price.rs:1"));
    drop(fake);
    a.until(|client| !lists(client, "price.rs"));
    server.stop().unwrap();
}
