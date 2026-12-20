//! The server as its clients see it.

use crate::common;

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use vyne_core::{DirEntry, Expect, FileStamp, WriteError};
use vyne_protocol::*;
use vyne_server::*;

#[test]
fn typing_shows_in_the_view() {
    let server = server();
    let mut a = TestClient::new(&server);
    assert_eq!(a.client.session(), 1);
    assert_eq!(a.window().name, "*scratch*");
    a.run("h i RET y o u C-a C-f");
    assert_eq!(a.text(), "hi\nyou");
    assert_eq!(a.window().cursor, Position { line: 1, column: 1 });
    assert_eq!(
        a.window().selections,
        [Selected {
            anchor: Position { line: 1, column: 1 },
            head: Position { line: 1, column: 1 },
            primary: true,
        }]
    );
    assert!(a.window().modified);
    // An unfinished sequence is shown, and an unbound one reported.
    a.run("C-x");
    assert_eq!(a.view.as_ref().unwrap().keys, "C-x");
    a.run("C-t");
    a.hear("C-x C-t is undefined");
    a.send(Request::Text { text: "é".into() });
    a.send(Request::Command {
        name: "undo".into(),
    });
    a.settle();
    assert_eq!(a.text(), "hi\nyou");
}

#[test]
fn the_message_area_is_part_of_the_view() {
    let server = server();
    let mut a = TestClient::new(&server);
    a.settle();
    assert_eq!(a.view.as_ref().unwrap().message, None);
    a.run("C-b");
    let message = |a: &TestClient| a.view.as_ref().unwrap().message.clone();
    assert_eq!(message(&a).as_deref(), Some("Beginning of buffer"));
    a.run("x");
    assert_eq!(message(&a), None);

    // It outlasts the client, and the messages are kept.
    a.run("C-f");
    let session = a.client.session();
    a.send(Request::Detach);
    a.ends();
    let mut a = TestClient::attach(&server, Attach::Session(session)).unwrap();
    a.settle();
    assert_eq!(message(&a).as_deref(), Some("End of buffer"));
    a.run("C-h e");
    assert_eq!(a.window().name, "*messages*");
    assert_eq!(a.text(), "Beginning of buffer\nEnd of buffer\n");
}

#[test]
fn two_clients_of_one_file_stay_consistent() {
    let d = Directory::new();
    let path = d.file("shared", "start\n");
    let server = server();
    let mut a = TestClient::new(&server);
    let mut b = TestClient::new(&server);
    assert_ne!(a.client.session(), b.client.session());
    a.show(&path);
    b.show(&path);
    assert_eq!(a.window().buffer, b.window().buffer);
    a.run("M-> a");
    b.run("b");
    b.until(|b| b.text() == "bstart\na");
    a.until(|a| a.text() == "bstart\na");
    assert_eq!(a.window().revision, b.window().revision);
    // Each keeps its own cursor.
    assert_eq!(a.window().cursor, Position { line: 1, column: 1 });
    assert_eq!(b.window().cursor, Position { line: 0, column: 1 });

    a.run("C-x C-s");
    a.hear("Wrote");
    assert_eq!(fs::read_to_string(&path).unwrap(), "bstart\na");
    b.until(|b| !b.window().modified);
}

/// A small xorshift generator, so that failures can be repeated from their seed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// Three clients editing one file at once, from their own threads, reconnecting
/// now and then: all see the same text in the end, and it is what is saved.
#[test]
fn clients_editing_at_once_end_up_with_the_same_text() {
    let keys = [
        "a", "b", "é", "RET", "DEL", "C-d", "C-f", "C-b", "C-n", "C-p", "C-a", "C-e", "M-<", "M->",
        "C-/", "C-/", "C-M-_", "C-g",
    ];
    let d = Directory::new();
    let server = Arc::new(server());
    for seed in 1..=8 {
        let path = d.file(&format!("f{seed}"), "one\ntwo\nthree\n");
        let mut clients: Vec<TestClient> = (0..3)
            .map(|_| {
                let mut client = TestClient::new(&server);
                client.send(Request::Resize { rows: 1000 });
                client.show(&path);
                client
            })
            .collect();
        let workers: Vec<_> = clients
            .drain(..)
            .enumerate()
            .map(|(number, mut client)| {
                let server = Arc::clone(&server);
                thread::spawn(move || {
                    let mut rng = Rng::new(seed * 10 + number as u64);
                    for _ in 0..150 {
                        if rng.below(40) == 0 {
                            let session = client.client.session();
                            client.settle();
                            drop(client);
                            client = TestClient::attach(&server, Attach::Session(session)).unwrap();
                        }
                        client.press(keys[rng.below(keys.len())]);
                    }
                    client.settle();
                    client
                })
            })
            .collect();
        let mut clients: Vec<TestClient> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        // With all of them done, one more round of each shows the same state.
        for client in &mut clients {
            client.send(Request::Resize { rows: 999 });
            client.send(Request::Scroll {
                lines: i64::MIN,
                offset: 0,
                window: None,
            });
            client.settle();
        }
        let text = clients[0].text();
        for client in &mut clients {
            assert_eq!(client.text(), text, "seed {seed}");
        }
        let revision = clients[0].window().revision;
        assert!(clients.iter().all(|c| c.window().revision == revision));
        assert!(
            clients.iter().all(|c| c.window().line_count < 999),
            "seed {seed}"
        );
        clients[0].run("C-x C-s");
        clients[0].until(|c| !c.window().modified);
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "seed {seed}");
        for mut client in clients {
            client.send(Request::End);
            assert_eq!(client.ends(), CloseReason::Ended);
        }
    }
}

#[test]
fn a_window_that_starts_partway_into_a_line_is_sent_one_more() {
    let d = Directory::new();
    let lines: String = (0..9).map(|n| format!("{n}\n")).collect();
    let path = d.file("f", &lines);
    let server = server();
    let mut a = TestClient::new(&server);
    a.send(Request::Resize { rows: 5 });
    a.show(&path);
    let mut at = |lines, offset| {
        a.send(Request::Scroll {
            lines,
            offset,
            window: None,
        });
        a.settle();
        let Element::Window(window) = &a.view.as_ref().unwrap().root else {
            panic!("{:?}", a.view);
        };
        let shown: Vec<&str> = window.lines.iter().map(|line| &*line.text).collect();
        (window.first_line, window.offset, shown.join(","))
    };
    assert_eq!(at(1, 0), (1, 0, "1,2,3,4,5".to_owned()));
    assert_eq!(at(0, 30_000), (1, 30_000, "1,2,3,4,5,6".to_owned()));
    // Up from partway into a line is into the line before, as a trackpad's pixels go.
    assert_eq!(at(-1, 40_000), (0, 40_000, "0,1,2,3,4,5".to_owned()));
    // There is not always one more to send.
    assert_eq!(at(7, 1), (7, 1, "7,8,".to_owned()));
    assert_eq!(at(1, 1), (8, 1, "8,".to_owned()));
}

fn search_of(client: &TestClient) -> Option<&Search> {
    client.view.as_ref()?.search.as_ref()
}

#[test]
fn a_search_is_shown_with_what_it_finds() {
    let d = Directory::new();
    let path = d.file("f", "one two\nTwo three\nfour two\n");
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("C-s t w o");
    let counted = |a: &TestClient| search_of(a).is_some_and(|search| search.total == Some(3));
    a.until(counted);
    let found = |line: u64, column: u64, face: &str| Highlight {
        start: Position { line, column },
        end: Position {
            line,
            column: column + 3,
        },
        face: face.to_owned(),
    };
    assert_eq!(
        a.window().highlights,
        [
            found(0, 4, "isearch"),
            found(1, 0, "lazy-highlight"),
            found(2, 5, "lazy-highlight"),
        ]
    );
    let search = search_of(&a).unwrap();
    assert_eq!((search.query.as_str(), search.number), ("two", Some(1)));
    assert!(search.forward && search.folds && !search.regex && !search.failing);
    a.run("C-s C-s");
    a.until(|a| search_of(a).unwrap().number == Some(3));
    assert_eq!(a.window().highlights[2], found(2, 5, "isearch"));

    // Only what reaches into the lines shown is sent.
    a.run("C-g");
    a.send(Request::Resize { rows: 1 });
    a.run("M-< C-s t w o");
    a.until(counted);
    assert_eq!(a.window().highlights, [found(0, 4, "isearch")]);
    a.run("RET");
    assert_eq!(search_of(&a), None);
    assert_eq!(a.window().highlights, []);
}

#[test]
fn a_slow_search_holds_up_only_its_own_session() {
    let d = Directory::new();
    let path = d.file("f", "");
    let server = server();
    let mut a = TestClient::new(&server);
    let mut b = TestClient::new(&server);
    // A buffer of its own, or what it types would have the other search start again.
    b.show(&path);
    a.run("C-M-s");
    // This takes long to compile, longer still in a build for testing.
    a.send(Request::Text {
        text: "[b[^a]]".repeat(120),
    });
    a.until(|a| search_of(a).is_some_and(|search| search.pending));
    b.run("o t h e r C-a C-s h");
    assert_eq!(b.window().highlights.len(), 1);
    b.run("RET");
    // A view of A's from now on still has it looking.
    a.send(Request::Resize { rows: 3 });
    a.taken();
    assert!(search_of(&a).unwrap().pending, "too quick to show anything");
    // Giving up waits for nothing.
    a.run("C-g");
    assert_eq!(search_of(&a).unwrap().query, "");
    a.send(Request::End);
    assert_eq!(a.ends(), CloseReason::Ended);
    b.run("C-e !");
    // Nor does stopping.
    let stopping = Instant::now();
    server.stop().unwrap();
    assert!(stopping.elapsed() < Duration::from_secs(5));
}

#[test]
fn opening_a_directory_lists_it() {
    let d = Directory::new();
    d.file("inside", "x");
    let server = server();
    let mut client = TestClient::new(&server);
    client.open(d.0.to_str().unwrap());
    client.until(|client| client.view.is_some() && client.text().contains("inside"));
    let name = &client.window().name;
    assert!(name.ends_with('/'), "{name}");
    // And is listed again by itself once a file is added. The wait lets the server
    // look once, so that there is something to compare with.
    std::thread::sleep(std::time::Duration::from_millis(200));
    d.file("later", "x");
    client.until(|client| client.text().contains("later"));
}

#[test]
fn a_client_can_leave_and_come_back() {
    let d = Directory::new();
    let lines: String = (0..100).map(|n| format!("{n}\n")).collect();
    let path = d.file("f", &lines);
    let server = server();
    let mut a = TestClient::new(&server);
    let session = a.client.session();
    a.send(Request::Resize { rows: 5 });
    a.show(&path);
    a.run("M-> x C-x");
    a.send(Request::Scroll {
        lines: -2,
        offset: 0,
        window: None,
    });
    a.settle();
    let left = a.view.clone().unwrap();
    // Asked to, cut off, and disconnected by a command.
    a.send(Request::Detach);
    assert_eq!(a.ends(), CloseReason::Detached);
    let back = |server| TestClient::attach(server, Attach::Session(session)).unwrap();
    let mut a = back(&server);
    let mut now = a.view.clone().unwrap();
    now.seen = left.seen;
    assert_eq!(now, left);
    drop(a);
    a = back(&server);
    assert_eq!(a.view.as_ref().unwrap().keys, "C-x");
    a.press("C-c");
    assert_eq!(a.ends(), CloseReason::Detached);
    a = back(&server);
    a.run("y");
    assert!(a.text().ends_with("xy"), "{}", a.text());

    // A second client takes the session over.
    let mut second = back(&server);
    assert_eq!(a.ends(), CloseReason::Replaced);
    second.run("z");
    assert!(second.text().ends_with("xyz"));

    // Once ended there is nothing to come back to.
    second.send(Request::End);
    assert_eq!(second.ends(), CloseReason::Ended);
    let refused = TestClient::attach(&server, Attach::Session(session));
    assert!(matches!(
        refused,
        Err(ClientError::Refused(CloseReason::Refused(why))) if why.contains("no session")
    ));
}

/// What the view says of the prompt, once no candidates are still being read.
#[track_caller]
fn prompted(client: &mut TestClient) -> Prompt {
    client.settle();
    client.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| !prompt.loading)
    });
    client.view.as_ref().unwrap().prompt.clone().unwrap()
}

fn texts(prompt: &Prompt) -> Vec<&str> {
    let candidates = prompt.candidates.iter();
    candidates
        .map(|candidate| candidate.text.as_str())
        .collect()
}

#[test]
fn a_file_under_the_home_directory_is_found_by_beginning_with_a_tilde() {
    let home = Directory::new();
    std::fs::create_dir(home.0.join("notes")).unwrap();
    home.file("notes/today", "from home");
    let elsewhere = Directory::new();
    let start = elsewhere.file("start", "start");
    let server = common::isolated(Options {
        home: Some(home.0.clone()),
        ..Options::default()
    })
    .unwrap();
    let mut a = TestClient::new(&server);
    a.show(&start);
    a.press("C-x C-f");
    assert_eq!(prompted(&mut a).input, elsewhere.path(""));

    a.press("~");
    let prompt = prompted(&mut a);
    assert_eq!(prompt.input, home.path(""));
    assert_eq!(texts(&prompt), ["notes/"]);

    a.press("/ n o t RET");
    let prompt = prompted(&mut a);
    assert_eq!(prompt.input, home.path("notes/"));
    a.run("C-n RET");
    a.until(|client| client.window().name == "today");
    assert_eq!(a.text(), "from home");
}

#[test]
fn a_file_is_found_through_a_prompt_that_outlasts_the_connection() {
    let d = Directory::new();
    std::fs::create_dir(d.0.join("more")).unwrap();
    for number in 0..25 {
        d.file(&format!("more/f{number:02}"), &format!("file {number}"));
    }
    let start = d.file("start", "start");
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&start);
    a.press("C-x C-f");
    let prompt = prompted(&mut a);
    let directory = d.path("");
    assert_eq!(prompt.label, "Find file: ");
    assert_eq!(prompt.input, directory);
    assert_eq!(prompt.cursor, directory.len() as u64);
    assert_eq!(texts(&prompt), ["more/", "start"]);
    assert_eq!((prompt.selected, prompt.matches), (None, 2));

    // Into the directory, whose candidates are sent a page at a time.
    a.press("C-n RET");
    let prompt = prompted(&mut a);
    assert_eq!(prompt.input, d.path("more/"));
    assert_eq!((prompt.first, prompt.matches), (0, 25));
    assert_eq!(prompt.candidates.len(), PAGE);
    a.run(&"C-n ".repeat(13));
    let prompt = prompted(&mut a);
    assert_eq!((prompt.first, prompt.selected), (10, Some(12)));
    assert_eq!(texts(&prompt)[2], "f12");
    a.run("C-p C-p C-p C-p C-p C-p C-p C-p C-p C-p C-p C-p C-p");
    let prompt = prompted(&mut a);
    assert_eq!((prompt.first, prompt.selected), (20, Some(24)));
    assert_eq!(texts(&prompt), ["f20", "f21", "f22", "f23", "f24"]);

    // A client that comes back finds the question still asked.
    let session = a.client.session();
    drop(a);
    let mut a = TestClient::attach(&server, Attach::Session(session)).unwrap();
    assert_eq!(prompted(&mut a), prompt);
    a.run("RET");
    a.until(|client| client.window().name == "f24");
    assert_eq!(a.view.as_ref().unwrap().prompt, None);
    assert_eq!(a.text(), "file 24");

    // Of a very long input the part by the cursor is sent.
    a.press("C-x b");
    a.send(Request::Text {
        text: "é".repeat(LINE_BYTES),
    });
    let prompt = prompted(&mut a);
    assert!(prompt.input.len() <= LINE_BYTES);
    assert_eq!(prompt.cursor, prompt.input.len() as u64);
    assert_eq!((prompt.selected, prompt.matches), (None, 0));
    a.run("C-a");
    let prompt = prompted(&mut a);
    assert_eq!(prompt.cursor, 0);
    assert!(prompt.input.starts_with('é') && prompt.input.len() <= LINE_BYTES);
}

#[test]
fn a_file_changed_elsewhere_is_not_overwritten_unasked() {
    let d = Directory::new();
    let path = d.file("f", "mine\r\n");
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("a C-x C-s");
    a.hear("Wrote");
    assert_eq!(fs::read(&path).unwrap(), b"amine\r\n");
    fs::write(&path, "theirs").unwrap();
    a.run("b C-x C-s");
    a.hear("changed on disk");
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
    assert!(a.window().modified);
    a.run("C-x M-s");
    a.hear("Wrote");
    assert_eq!(fs::read(&path).unwrap(), b"abmine\r\n");
}

#[test]
fn a_buffer_is_reverted_to_its_file_when_asked_to() {
    let d = Directory::new();
    let path = d.file("f", "one\ntwo\nthree\n");
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("C-n C-f x");
    fs::write(&path, "one\r\ntwo, theirs\r\nthree\r\n").unwrap();
    // Refused by RET alone, which loses nothing.
    a.run("C-x x g RET");
    assert!(a.window().modified);
    assert!(a.text().contains("txwo"), "{}", a.text());
    a.run("C-x x g y e s RET");
    a.hear("Reverted f");
    a.until(|a| !a.window().modified && a.text().contains("two, theirs"));
    let cursor = a.window().cursor;
    assert_eq!((cursor.line, cursor.column), (1, 2));
    // Undo brings back what there was, which is then unsaved.
    a.run("C-/");
    a.until(|a| a.window().modified && a.text().contains("txwo"));
    // Saving the reverted text keeps the file's new line endings.
    a.run("C-u C-x x g");
    a.hear("Reverted f");
    a.until(|a| !a.window().modified);
    a.run("y C-x C-s");
    a.hear("Wrote");
    let written = fs::read(&path).unwrap();
    assert_eq!(written, b"one\r\ntwyo, theirs\r\nthree\r\n");
    fs::remove_file(&path).unwrap();
    a.run("C-x x g");
    a.hear("is gone");
}

/// Files whose reading or writing waits to be let go, or fails badly.
#[derive(Default)]
struct Awkward {
    /// How many reads of `/unwanted` have started, and how many have then been told
    /// that nobody wants them.
    started: AtomicUsize,
    given_up: AtomicUsize,
    /// Whether to go on, and how many waits have ended.
    gate: Mutex<(bool, usize)>,
    changed: Condvar,
}

impl Awkward {
    fn wait(&self) {
        let open = self.gate.lock().unwrap();
        let mut open = self
            .changed
            .wait_timeout_while(open, LIMIT, |(open, _)| !*open)
            .unwrap()
            .0;
        open.1 += 1;
        self.changed.notify_all();
    }

    fn release(&self) {
        self.gate.lock().unwrap().0 = true;
        self.changed.notify_all();
    }

    fn passed(&self) -> usize {
        self.gate.lock().unwrap().1
    }
}

impl FileStore for Awkward {
    fn list(&self, path: &Path, cancel: &Cancel) -> Result<Vec<DirEntry>, String> {
        let entry = |name: &str, directory| DirEntry {
            name: name.to_owned(),
            directory,
            ..DirEntry::default()
        };
        match path.to_str().unwrap() {
            "/stalls/" => {
                self.started.fetch_add(1, Ordering::SeqCst);
                let deadline = Instant::now() + LIMIT;
                while !cancel.is_cancelled() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                if cancel.is_cancelled() {
                    self.given_up.fetch_add(1, Ordering::SeqCst);
                }
                Err("given up".to_owned())
            }
            "/panics/" => panic!("a test panics"),
            _ => Ok(vec![entry("stalls", true), entry("file", false)]),
        }
    }

    fn read(&self, path: &Path, cancel: &Cancel) -> Result<(PathBuf, Option<Vec<u8>>), String> {
        match path.to_str().unwrap() {
            "/stalls" => {
                self.wait();
                // Told that it is not wanted, a read says what it likes.
                assert!(cancel.is_cancelled() || self.gate.lock().unwrap().0);
                Ok((path.into(), Some(b"slow".to_vec())))
            }
            "/unwanted" => {
                self.started.fetch_add(1, Ordering::SeqCst);
                let deadline = Instant::now() + LIMIT;
                while !cancel.is_cancelled() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                if cancel.is_cancelled() {
                    self.given_up.fetch_add(1, Ordering::SeqCst);
                }
                Err("given up".to_owned())
            }
            "/panics" => panic!("a test panics"),
            "/binary" => Ok((path.into(), Some(vec![0xff, 0xfe]))),
            _ => Ok((path.into(), Some(b"text".to_vec()))),
        }
    }

    fn write(
        &self,
        path: &Path,
        contents: &[u8],
        _expect: Expect,
    ) -> Result<FileStamp, WriteError> {
        match path.to_str().unwrap() {
            "/panics-writing" => panic!("a test panics"),
            _ => {
                self.wait();
                Ok(FileStamp::of(contents))
            }
        }
    }
}

fn with(files: &Arc<Awkward>, scheme: &str) -> Server {
    common::isolated(Options {
        files: Arc::clone(files) as Arc<dyn FileStore>,
        readers: 2,
        scheme: Some(scheme.to_owned()),
        ..Options::default()
    })
    .unwrap()
}

#[test]
fn a_stalled_read_holds_up_nobody_and_can_be_given_up() {
    let files = Arc::<Awkward>::default();
    let server = with(&files, "");
    let mut a = TestClient::new(&server);
    let mut b = TestClient::new(&server);
    a.open("/stalls");
    a.run("m e a n w h i l e");
    assert_eq!(a.text(), "meanwhile");
    assert_eq!(a.view.as_ref().unwrap().opening.as_deref(), Some("/stalls"));
    // Another read goes on beside it.
    b.show("/quick");
    b.run("x");
    assert_eq!(b.text(), "xtext");
    a.run("C-g");
    a.hear("Quit");
    assert_eq!(a.view.as_ref().unwrap().opening, None);
    files.release();
    // The file given up on never appears, even once its read ends.
    while files.passed() < 1 {
        thread::sleep(Duration::from_millis(5));
    }
    a.show("/after");
    assert_eq!(a.window().buffer, b.window().buffer + 1);
    a.show("/stalls");
    assert_eq!(a.text(), "slow");
}

#[test]
fn a_read_nobody_wants_is_told_to_stop() {
    let files = Arc::<Awkward>::default();
    let server = with(&files, "");
    let mut a = TestClient::new(&server);
    let until = |count: &AtomicUsize, expected| {
        let deadline = Instant::now() + LIMIT;
        while count.load(Ordering::SeqCst) < expected {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    };
    // Quitting, and ending the session, each give a read up.
    a.open("/unwanted");
    until(&files.started, 1);
    a.run("C-g");
    until(&files.given_up, 1);
    let mut b = TestClient::new(&server);
    b.open("/unwanted");
    until(&files.started, 2);
    b.send(Request::End);
    assert_eq!(b.ends(), CloseReason::Ended);
    until(&files.given_up, 2);
}

#[test]
fn a_stalled_or_failing_listing_holds_up_nobody() {
    let files = Arc::<Awkward>::default();
    let server = with(&files, "");
    let mut a = TestClient::new(&server);
    let until = |count: &AtomicUsize, expected| {
        let deadline = Instant::now() + LIMIT;
        while count.load(Ordering::SeqCst) < expected {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    };
    // Asked in the folder of the buffer's file, not where the test was started.
    a.show("/quick");
    a.press("C-x C-f");
    assert_eq!(texts(&prompted(&mut a)), ["file", "stalls/"]);
    a.run("C-p RET");
    until(&files.started, 1);
    let loading = |client: &TestClient| {
        let prompt = client.view.as_ref().unwrap().prompt.as_ref();
        prompt.is_some_and(|prompt| prompt.loading)
    };
    assert!(loading(&a));
    // Others carry on, and so does typing in the prompt.
    let mut b = TestClient::new(&server);
    b.press("C-x C-f");
    prompted(&mut b);
    a.run("x");
    assert!(loading(&a));
    assert_eq!(files.given_up.load(Ordering::SeqCst), 0);
    a.run("C-g");
    until(&files.given_up, 1);
    assert_eq!(a.view.as_ref().unwrap().prompt, None);

    a.press("C-x C-f");
    prompted(&mut a);
    a.send(Request::Text {
        text: "panics/".to_owned(),
    });
    a.hear("cannot list /panics/: listing it failed unexpectedly");
    assert_eq!(prompted(&mut a).matches, 0);
}

#[test]
fn a_refused_request_counts_as_taken() {
    let server = server();
    let mut a = TestClient::new(&server);
    // Else a client would wait for ever to hear that it had been dealt with.
    a.send(Request::Key {
        key: "no key".into(),
    });
    a.settle();
    a.hear("error: not a key");

    // A request that could not even be read, if its number could.
    #[derive(serde::Serialize)]
    struct Unknown {
        seq: u64,
        request: &'static str,
    }
    let mut stream = stream(&server);
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    stream.write_all(&greeting(VERSION, Attach::New)).unwrap();
    write_frame(
        &mut stream,
        &Unknown {
            seq: 9,
            request: "Dance",
        },
    )
    .unwrap();
    loop {
        let bytes = read_frame(&mut stream).unwrap().unwrap();
        if matches!(decode(&bytes).unwrap(), ServerMessage::View(view) if view.seen == 9) {
            break;
        }
    }
}

#[test]
fn a_command_that_never_ends_holds_up_only_its_own_session() {
    let files = Arc::<Awkward>::default();
    let code = r#"(define-command "spin" "test" "Never end." "(spin cx)"
                    (lambda (cx) (let loop () (loop))))
                  (bind-key "C-t" "spin")"#;
    let server = with(&files, code);
    let mut a = TestClient::new(&server);
    let mut b = TestClient::new(&server);
    a.press("a C-t b");
    a.until(|a| a.view.as_ref().unwrap().running.as_deref() == Some("spin"));
    b.run("o t h e r");
    // The cursor at the start stayed before what the other session typed there.
    assert_eq!(b.text(), "othera");
    a.run("C-g");
    a.hear("Quit");
    // What was typed while waiting is dropped, and the script thread is free.
    a.press("C-x C-c");
    assert_eq!(a.ends(), CloseReason::Detached);
}

#[test]
fn what_a_session_sends_while_waiting_is_bounded() {
    let files = Arc::<Awkward>::default();
    let code = r#"(define-command "spin" "test" "Never end." "(spin cx)"
                    (lambda (cx) (let loop () (loop))))
                  (bind-key "C-t" "spin")"#;
    let server = with(&files, code);
    let mut a = TestClient::new(&server);
    a.press("C-t");
    for _ in 0..10_005 {
        a.press("a");
    }
    a.hear("C-g gives up");
    a.run("C-g b");
    assert_eq!(a.text(), "b");
}

#[test]
fn work_that_panics_is_reported_and_the_server_goes_on() {
    let files = Arc::<Awkward>::default();
    files.release();
    let server = with(&files, "");
    let mut a = TestClient::new(&server);
    a.open("/panics");
    a.hear("cannot open /panics: reading it failed unexpectedly");
    a.open("/binary");
    a.hear("cannot open /binary: not valid UTF-8");
    a.show("/panics-writing");
    a.run("a C-x C-s");
    a.hear("cannot write /panics-writing: writing it failed unexpectedly");
    // Both of the pool's threads still work.
    for number in 0..6 {
        a.show(&format!("/f{number}"));
        a.run("a C-x C-s");
        a.hear("Wrote");
    }
}

#[test]
fn stopping_waits_for_writes_and_refuses_to_lose_changes() {
    let files = Arc::<Awkward>::default();
    let server = with(&files, "");
    let mut a = TestClient::new(&server);
    a.run("s c r a t c h");
    a.show("/f");
    a.run("a");
    let mut control = TestClient::attach(&server, Attach::Control).unwrap();
    assert_eq!(control.client.session(), 0);
    control.send(Request::Shutdown { force: false });
    control.hear("unsaved changes in f;");
    control.send(Request::Text { text: "x".into() });
    control.hear("no session");

    // The write is under way when the server is told to stop.
    a.run("C-x C-s");
    control.send(Request::Shutdown { force: true });
    let waiting = thread::spawn(move || {
        server.wait().unwrap();
        Instant::now()
    });
    thread::sleep(Duration::from_millis(200));
    assert!(!waiting.is_finished(), "stopped with a file half written");
    let released = Instant::now();
    files.release();
    assert!(waiting.join().unwrap() >= released);
    assert_eq!(files.passed(), 1);
    assert_eq!(a.ends(), CloseReason::Stopping);
    assert_eq!(control.ends(), CloseReason::Stopping);
}

#[test]
fn nothing_but_buffers_with_files_keeps_the_server_from_stopping() {
    let server = server();
    let mut a = TestClient::new(&server);
    a.run("a");
    a.send(Request::Shutdown { force: false });
    assert_eq!(a.ends(), CloseReason::Stopping);
    server.wait().unwrap();
}

/// A connection spoken to in raw bytes. Returns what the server sends until it
/// closes.
fn raw(server: &Server, frames: &[Vec<u8>]) -> Vec<ServerMessage> {
    let mut stream = stream(server);
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    for frame in frames {
        // The server may already have closed.
        if stream.write_all(frame).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut messages = Vec::new();
    while let Ok(Some(bytes)) = read_frame(&mut stream) {
        messages.push(decode(&bytes).unwrap());
    }
    messages
}

fn framed(seq: u64, request: Request) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &ClientFrame { seq, request }).unwrap();
    bytes
}

fn greeting(version: u32, attach: Attach) -> Vec<u8> {
    framed(
        1,
        Request::Hello(Hello {
            version,
            attach,
            capabilities: Capabilities::default(),
            pid: None,
            directory: None,
        }),
    )
}

fn drawing() -> Capabilities {
    Capabilities {
        style: true,
        ..Capabilities::default()
    }
}

#[test]
fn a_switch_of_the_status_lines_style_is_seen_at_once() {
    let d = Directory::new();
    let init = "(define-command \"classic\" \"user\" \"Classic.\" \"C-c 9\"
                  (lambda (cx) (set-setting! 'status-line-style 'classic)))
                (define-command \"nano\" \"user\" \"Nano.\" \"C-c y\"
                  (lambda (cx) (set-setting! 'status-line-style 'nano)))
                (bind-key \"C-c 9\" \"classic\")
                (bind-key \"C-c y\" \"nano\")";
    let (server, mut a) = started_with(&d, init);
    let mut b = TestClient::declaring(&server, Attach::New, drawing()).unwrap();
    fn has(client: &TestClient, name: &str) -> bool {
        let status = &client.window().status;
        status.iter().any(|segment| segment.name == name)
    }
    assert!(has(&a, "context") && !has(&a, "modes"));
    for (keys, style, there, gone) in [
        ("C-c 9", "classic", "modes", "context"),
        ("C-c y", "nano", "context", "modes"),
    ] {
        // Nothing more is typed or edited after the command.
        a.run(keys);
        assert!(has(&a, there) && !has(&a, gone), "{:?}", a.window().status);
        b.until(|b| {
            let told = b.style.as_ref();
            let written = told.and_then(|told| told.settings.get("status-line-style"));
            matches!(written, Some(Value::Text(word)) if word == style)
                && has(b, there)
                && !has(b, gone)
        });
    }
}

#[test]
fn a_client_that_draws_is_told_the_style_before_the_first_view() {
    let server = server();
    let mut stream = stream(&server);
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let hello = Hello {
        version: VERSION,
        attach: Attach::New,
        capabilities: drawing(),
        pid: None,
        directory: None,
    };
    write_frame(
        &mut stream,
        &ClientFrame {
            seq: 1,
            request: Request::Hello(hello),
        },
    )
    .unwrap();
    let mut next = || decode::<ServerMessage>(&read_frame(&mut stream).unwrap().unwrap()).unwrap();
    assert!(matches!(next(), ServerMessage::Welcome { .. }));
    let ServerMessage::Style(style) = next() else {
        panic!("no style");
    };
    assert!(matches!(next(), ServerMessage::View(_)));
    let (light, dark) = (style.light.unwrap(), style.dark.unwrap());
    assert_eq!((&*light.name, &*dark.name), ("vyne-day", "vyne-night"));
    assert_eq!(dark.faces["bg"].background, Some(0x0f1115));
    assert_eq!(light.faces["text"].foreground, Some(0x1a1e27));
    assert!(dark.faces["mention"].bold);
    assert!(dark.faces["diff-added-word"].underline);
    assert_eq!(style.settings["font-size"], Value::Integer(14));
    assert_eq!(style.settings["ligatures"], Value::Bool(false));
    assert_eq!(style.settings["font-family"], Value::Text(String::new()));
}

#[test]
fn a_change_of_style_reaches_the_clients_that_draw_with_it() {
    let files = Arc::<Awkward>::default();
    let code = r##"(define-command "restyle" "test" "Change the style." "(restyle cx)"
                    (lambda (cx)
                      (define-theme "black" "dark" (list (list "bg" "background" "#000000")))
                      (set-setting! "theme-dark" "black")
                      (set-setting! "theme-light" "no-such-theme")
                      (set-setting! "font-size" 20)))"##;
    let server = with(&files, code);
    let mut draws = TestClient::declaring(&server, Attach::New, drawing()).unwrap();
    // Neither of these is to be sent a style.
    let mut plain = TestClient::new(&server);
    let mut control = TestClient::declaring(&server, Attach::Control, drawing()).unwrap();
    draws.until(|client| client.style.is_some());

    plain.send(Request::Command {
        name: "restyle".into(),
    });
    plain.settle();
    draws.until(|client| {
        let style = client.style.as_ref().unwrap();
        style.settings["font-size"] == Value::Integer(20)
    });
    let style = draws.style.clone().unwrap();
    assert_eq!(style.dark.unwrap().name, "black");
    // A setting naming no theme leaves the client without one.
    assert_eq!(style.light, None);
    assert_eq!(plain.style, None);
    // It has its refusal after anything sent to it before.
    control.send(Request::Resize { rows: 1 });
    control.hear("a control connection has no session");
    assert_eq!(control.style, None);

    // Changing nothing sends nothing, and a client that comes later is told what
    // holds now.
    draws.style = None;
    draws.send(Request::Command {
        name: "restyle".into(),
    });
    draws.run("C-f");
    assert_eq!(draws.style, None);
    let session = draws.client.session();
    drop(draws);
    let mut back = TestClient::declaring(&server, Attach::Session(session), drawing()).unwrap();
    back.until(|client| client.style.is_some());
    assert_eq!(
        back.style.unwrap().settings["font-size"],
        Value::Integer(20)
    );
}

#[test]
fn a_setting_says_how_many_candidates_a_page_holds() {
    let files = Arc::<Awkward>::default();
    let code = r#"(define-command "rows" "test" "Set the candidate rows." "(rows cx)"
                    (lambda (cx)
                      (set-setting! "candidate-rows" (string->number (prompt-answer cx)))))
                  (define-command "ask" "test" "Choose a number." "(ask cx)"
                    (lambda (cx)
                      (prompt! cx "Rows: " "rows"
                               (map number->string (range 0 250)))))
                  (bind-key "C-t" "ask")"#;
    let server = with(&files, code);
    let mut a = TestClient::new(&server);
    let page = |a: &mut TestClient| {
        let prompt = a.view.as_ref().unwrap().prompt.as_ref().unwrap();
        (prompt.first, prompt.candidates.len())
    };
    a.run("C-t");
    assert_eq!(page(&mut a), (0, PAGE));
    // The candidate chosen is the number of rows from then on.
    a.run("3 RET");
    a.run("C-t C-n C-n C-n C-n");
    assert_eq!(page(&mut a), (3, 3));
    // From one to the most there may be: more or fewer is refused.
    a.run("C-g C-t 1 RET C-t C-n");
    assert_eq!(page(&mut a), (1, 1));
    a.run("C-g C-t 0 RET C-t C-n");
    assert_eq!(page(&mut a), (1, 1));
    a.run("C-g C-t 1 0 0 RET C-t");
    assert_eq!(page(&mut a), (0, PAGE_MOST));
}

/// `capabilities` were added with a default, so a greeting may do without them.
#[test]
fn a_greeting_without_capabilities_is_served() {
    #[derive(serde::Serialize)]
    struct Frame {
        seq: u64,
        request: Bare,
    }
    #[derive(serde::Serialize)]
    enum Bare {
        Hello { version: u32, attach: Attach },
    }
    let server = server();
    let mut stream = stream(&server);
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let request = Bare::Hello {
        version: VERSION,
        attach: Attach::New,
    };
    write_frame(&mut stream, &Frame { seq: 1, request }).unwrap();
    let mut next = || decode::<ServerMessage>(&read_frame(&mut stream).unwrap().unwrap()).unwrap();
    assert!(matches!(next(), ServerMessage::Welcome { session: 1, .. }));
    let ServerMessage::View(view) = next() else {
        panic!("no view");
    };
    assert!(matches!(&view.root, Element::Window(window) if window.focused));
}

#[test]
fn connections_that_do_not_greet_properly_are_refused() {
    let server = server();
    let refused = |frames: &[Vec<u8>], why: &str| {
        let messages = raw(&server, frames);
        let [
            ServerMessage::Closed {
                reason: CloseReason::Refused(said),
            },
        ] = &messages[..]
        else {
            panic!("{why}: {messages:?}");
        };
        assert!(said.contains(why), "{said}");
    };
    refused(&[framed(1, Request::Detach)], "greeting");
    refused(&[greeting(VERSION + 1, Attach::New)], "speaks version");
    refused(&[greeting(VERSION, Attach::Session(9))], "no session 9");
    refused(&[vec![3, 0, 0, 0, 0xc1, 0xc1, 0xc1]], "unreadable");
    refused(&[vec![0xff; 4]], "too long");
    assert!(raw(&server, &[vec![9, 0]]).is_empty());
    // None of them made a session.
    assert_eq!(TestClient::new(&server).client.session(), 1);
}

/// Whatever one client sends, others are not disturbed and the server goes on.
#[test]
fn a_hostile_client_cannot_harm_the_others() {
    let d = Directory::new();
    let path = d.file("f", "safe");
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&path);
    let before = a.view.clone().unwrap();

    let hostile = vec![
        framed(2, greeting_again()),
        framed(3, Request::Key { key: "".into() }),
        framed(
            4,
            Request::Key {
                key: "C-x C-s".into(),
            },
        ),
        framed(
            5,
            Request::Key {
                key: "C-".repeat(100_000),
            },
        ),
        framed(
            6,
            Request::Open {
                path: "relative".into(),
            },
        ),
        framed(7, Request::Open { path: "/\0".into() }),
        framed(
            8,
            Request::Command {
                name: "no".repeat(100_000),
            },
        ),
        framed(9, Request::Resize { rows: u32::MAX }),
        framed(
            10,
            Request::Scroll {
                lines: i64::MIN,
                offset: 0,
                window: None,
            },
        ),
        framed(11, Request::Resize { rows: 0 }),
        framed(
            0,
            Request::Text {
                text: "t\r\n".repeat(100_000),
            },
        ),
        vec![2, 0, 0, 0, 0xc1, 0xc1],
        framed(12, Request::Key { key: "z".into() }),
        vec![0xff; 4],
        framed(13, Request::Shutdown { force: true }),
    ];
    let mut frames = vec![greeting(VERSION, Attach::New)];
    frames.extend(hostile);
    let messages = raw(&server, &frames);
    assert!(matches!(
        messages[0],
        ServerMessage::Welcome { session: 2, .. }
    ));
    let errors: Vec<(Option<u64>, &str)> = messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Error { seq, text } => Some((*seq, text.as_str())),
            _ => None,
        })
        .collect();
    let numbers: Vec<Option<u64>> = errors.iter().map(|&(seq, _)| seq).collect();
    assert_eq!(
        numbers,
        [Some(2), Some(3), Some(4), Some(5), Some(6), None],
        "{errors:?}"
    );
    assert!(errors.iter().all(|(_, text)| text.len() < 200));
    // The over-long frame ends the connection, before the order to stop.
    assert!(
        matches!(
            messages.last(),
            Some(ServerMessage::Closed { reason: CloseReason::Refused(why) })
                if why.contains("too long")
        ),
        "{:?}",
        messages.last()
    );

    // Random bytes, framed and not.
    for seed in 1..=300 {
        let mut rng = Rng::new(seed);
        let mut bytes: Vec<u8> = (0..rng.below(200)).map(|_| rng.below(256) as u8).collect();
        if rng.below(2) == 0 {
            let mut frame = (bytes.len() as u32).to_le_bytes().to_vec();
            frame.append(&mut bytes);
            bytes = frame;
        }
        raw(&server, &[greeting(VERSION, Attach::New), bytes]);
    }

    a.send(Request::Resize { rows: 24 });
    a.settle();
    let now = a.view.clone().unwrap();
    assert_eq!(now.root, before.root);
    assert_eq!(fs::read_to_string(&path).unwrap(), "safe");
    assert!(a.said.is_empty(), "{:?}", a.said);
}

fn greeting_again() -> Request {
    Request::Hello(Hello {
        version: VERSION,
        attach: Attach::Session(1),
        capabilities: Capabilities::default(),
        pid: None,
        directory: None,
    })
}

#[test]
fn a_client_that_stops_reading_holds_up_nobody() {
    let server = server();
    let mut stuck = stream(&server);
    stuck.write_all(&greeting(VERSION, Attach::New)).unwrap();
    let wide = framed(
        2,
        Request::Text {
            text: "w".repeat(100_000),
        },
    );
    stuck.write_all(&wide).unwrap();
    // Many views, none of them read.
    for seq in 3..3000 {
        let key = if seq % 2 == 0 { "C-b" } else { "C-f" };
        let request = Request::Key { key: key.into() };
        stuck.write_all(&framed(seq, request)).unwrap();
    }
    let started = Instant::now();
    let mut a = TestClient::new(&server);
    a.run("a b c");
    assert!(started.elapsed() < Duration::from_secs(5));
    // When it reads at last, it gets the state as it is now, not every step.
    stuck.set_read_timeout(Some(LIMIT)).unwrap();
    let mut views = 0;
    loop {
        let bytes = read_frame(&mut stuck).unwrap().unwrap();
        if let ServerMessage::View(view) = decode(&bytes).unwrap() {
            views += 1;
            if view.seen == 2999 {
                break;
            }
        }
    }
    assert!(views < 1000, "{views}");
}

#[test]
fn long_lines_are_sent_in_part_around_the_cursor() {
    let d = Directory::new();
    let long = "é".repeat(100_000);
    let path = d.file("f", &format!("{long}\n{long}"));
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&path);
    let lines = &a.window().lines;
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l.start == 0 && l.cut));
    assert_eq!(lines[0].text.len(), LINE_BYTES);
    a.run("C-e");
    let lines = &a.window().lines;
    let end = 200_000;
    assert_eq!(a.window().cursor.column, end);
    assert!(!lines[0].cut);
    assert!(lines[0].start < end && end - lines[0].start <= LINE_BYTES as u64);
    assert_eq!(lines[0].start + lines[0].text.len() as u64, end);
    assert_eq!(lines[1].start, 0);
}

#[test]
fn the_socket_is_the_owners_alone() {
    let d = Directory::new();
    let socket = d.0.join("run/server.sock");
    let server = server();
    let listening = listen(&socket, server.connector()).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(socket.parent().unwrap()), 0o700);
    assert_eq!(mode(&socket), 0o600);
    let connect = || {
        let stream = vyne_server::connect(&socket)?;
        Ok::<_, std::io::Error>(Client::greet(stream, Attach::New, Capabilities::default()))
    };
    // A client does not talk to a server where others could have put one.
    let exposed = socket.parent().unwrap();
    fs::set_permissions(exposed, fs::Permissions::from_mode(0o755)).unwrap();
    let refused = connect().map(|_| ()).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    fs::set_permissions(exposed, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(connect().unwrap().unwrap().session(), 1);
    // A second server leaves the first alone.
    let second = common::isolated(Options::default()).unwrap();
    let taken = listen(&socket, second.connector()).map(|_| ()).unwrap_err();
    assert!(taken.to_string().contains("already listening"), "{taken}");
    assert!(connect().unwrap().is_ok());
    drop(listening);
    assert!(!socket.exists());
    assert!(connect().is_err());
    // A socket left by a server that died is taken over.
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    assert!(socket.exists());
    let listening = listen(&socket, second.connector()).unwrap();
    assert!(connect().unwrap().is_ok());
    drop(listening);

    // Anything else in its place is left alone.
    fs::write(&socket, "keep").unwrap();
    assert!(listen(&socket, second.connector()).is_err());
    assert_eq!(fs::read_to_string(&socket).unwrap(), "keep");

    // A directory others can enter, and a link to a directory, are refused.
    let open = d.0.join("open");
    fs::create_dir(&open).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(listen(&open.join("s.sock"), second.connector()).is_err());
    std::os::unix::fs::symlink(socket.parent().unwrap(), d.0.join("link")).unwrap();
    assert!(listen(&d.0.join("link/s.sock"), second.connector()).is_err());
}

#[test]
fn scheme_that_does_not_load_stops_the_start() {
    let result = common::isolated(Options {
        scheme: Some("(".to_owned()),
        ..Options::default()
    });
    assert!(result.is_err());
}

/// What the message area of a client says.
fn told(client: &TestClient) -> String {
    let view = client.view.as_ref().expect("a view");
    view.message.clone().unwrap_or_default()
}

/// A server with this as its init file, and a client of it.
fn started_with(directory: &Directory, init: &str) -> (Server, TestClient) {
    let options = Options {
        init: Some(directory.file("init.scm", init).into()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let client = TestClient::new(&server);
    (server, client)
}

#[test]
fn the_init_file_is_loaded_before_anyone_is_served() {
    let d = Directory::new();
    let init = "(define-command \"greet\" \"user\" \"Say hello.\" \"C-t\"
                  (lambda (cx) (message! cx \"hello\")))
                (bind-key \"C-t\" \"greet\")";
    let (_server, mut a) = started_with(&d, init);
    assert!(a.said.is_empty(), "{:?}", a.said);
    a.run("C-t");
    a.hear("hello");
}

#[test]
fn an_init_file_s_documented_functions_are_described_and_their_source_shown() {
    let d = Directory::new();
    let init = "; my own
                (define-documented (twice n)
                  \"user\" \"Double a number.\" \"(twice 2)\"
                  (* 2 n))";
    let (_server, mut a) = started_with(&d, init);
    assert!(a.said.is_empty(), "{:?}", a.said);
    a.run("C-h f t w i c e RET");
    assert!(a.text().contains("(twice n)"), "{}", a.text());
    a.run("s");
    let shown = a.text();
    assert!(
        shown.starts_with(&format!(
            "twice is defined in {}, line 2:",
            d.path("init.scm")
        )),
        "{shown}"
    );
    assert!(shown.contains("(define-documented (twice n)"), "{shown}");
}

#[test]
fn an_init_file_that_fails_is_told_of_and_does_not_stop_the_start() {
    let d = Directory::new();
    let (server, a) = started_with(&d, "(define ok 1) (no-such-thing)");
    assert!(told(&a).starts_with("init file failed: "), "{}", told(&a));
    // Whoever comes later is told too, and the editor works.
    let mut b = TestClient::new(&server);
    assert!(told(&b).contains("no-such-thing"), "{}", told(&b));
    b.run("o k");
    assert_eq!(b.text(), "ok");
}

#[test]
fn an_init_form_that_fails_is_named_with_its_line_and_the_rest_is_run() {
    let define = |name: &str, key: &str| {
        format!(
            "(define-command \"{name}\" \"user\" \"Say.\" \"{key}\"\n  (lambda (cx) (message! cx \"{name}\")))\n(bind-key \"{key}\" \"{name}\")\n"
        )
    };
    // A form that stops as it runs, and one naming what is not there.
    for broken in ["(error \"boom\")", "(no-such-thing)"] {
        let d = Directory::new();
        let init = format!(";; mine\n\n{broken}\n{}", define("after", "C-t"));
        let (_server, mut a) = started_with(&d, &init);
        let shown = told(&a);
        assert!(shown.contains("line 3, "), "{shown}");
        assert!(shown.contains(broken), "{shown}");
        a.run("C-t");
        a.hear("after");
    }
    // Of a file that cannot be read, what stands before the broken form is run.
    let d = Directory::new();
    let init = format!("{}\n(define half\n", define("before", "C-t"));
    let (_server, mut a) = started_with(&d, &init);
    let shown = told(&a);
    assert!(shown.contains("line 5, (define half: "), "{shown}");
    assert!(
        shown.contains("nothing from that line on was run"),
        "{shown}"
    );
    a.run("C-t");
    a.hear("before");
}

#[test]
fn an_init_file_has_room_for_status_segments_of_its_own() {
    let d = Directory::new();
    let init: String = (0..60)
        .map(|n| format!("(define-status-segment! 'mine{n} 'right 5 (lambda (cx) \"\"))\n"))
        .collect();
    let (_server, a) = started_with(&d, &init);
    assert!(!told(&a).contains("init file failed"), "{}", told(&a));
}

#[test]
fn a_value_a_setting_does_not_take_leaves_the_rest_of_the_init_file() {
    let d = Directory::new();
    let init = "(set-setting! 'font-size 200)
                (define-command \"greet\" \"user\" \"Say hello.\" \"C-t\"
                  (lambda (cx) (message! cx (number->string (setting 'font-size)))))
                (bind-key \"C-t\" \"greet\")";
    let (_server, mut a) = started_with(&d, init);
    let said = told(&a);
    assert!(said.contains("font-size takes 6 to 96, not 200"), "{said}");
    a.run("C-t");
    a.hear("14");
}

#[test]
fn an_init_file_that_never_ends_is_stopped() {
    let d = Directory::new();
    let (_server, mut a) = started_with(&d, "(define (spin) (spin)) (spin)");
    assert!(told(&a).contains("took too long"), "{}", told(&a));
    a.run("M-: 7 RET");
    a.hear("7");
}

#[test]
fn a_view_says_what_can_follow_a_prefix() {
    let server = server();
    let mut a = TestClient::new(&server);
    a.run("C-x");
    let hints = &a.view.as_ref().unwrap().hints;
    let save = hints.iter().find(|hint| hint.key == "C-s").unwrap();
    assert_eq!(save.command.as_deref(), Some("save-buffer"));
    a.run("C-g");
    assert!(a.view.as_ref().unwrap().hints.is_empty());
}

#[test]
fn saved_history_is_there_in_the_next_run() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/history/answers"));
    let started = |setting: &str| {
        let options = Options {
            history: Some(file.clone()),
            scheme: Some(format!(
                "(define-command \"ask\" \"user\" \"Ask.\" \"C-t\"
                   (lambda (cx)
                     (define answer (prompt-answer cx))
                     (if answer
                         (message! cx (string-append \"got \" answer))
                         (prompt-text! cx \"Text: \" \"ask\" \"\"))))
                 (bind-key \"C-t\" \"ask\")
                 (set-setting! \"save-history\" {setting})"
            )),
            ..Options::default()
        };
        common::isolated(options).unwrap()
    };
    // Off, nothing is written.
    let server = started("#f");
    let mut a = TestClient::new(&server);
    a.run("C-t o f f RET");
    a.hear("got off");
    server.stop().unwrap();
    assert!(!file.exists());

    let server = started("#t");
    let mut a = TestClient::new(&server);
    a.run("C-t o n e RET");
    a.hear("got one");
    server.stop().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "ask\tone\n");

    let server = started("#t");
    let mut a = TestClient::new(&server);
    // The file is read as the server starts; the keys come after.
    let since = Instant::now();
    loop {
        a.run("C-t M-p");
        let prompt = a.view.as_ref().and_then(|view| view.prompt.as_ref());
        if prompt.is_some_and(|prompt| prompt.input == "one") {
            break;
        }
        a.run("C-g");
        assert!(since.elapsed() < LIMIT, "the answer is never recalled");
        thread::sleep(Duration::from_millis(5));
    }
    server.stop().unwrap();
}

#[test]
fn a_menu_s_saved_defaults_are_there_in_the_next_run() {
    let d = Directory::new();
    let file = PathBuf::from(d.path("state/menus/defaults"));
    let started = || {
        let options = Options {
            defaults: Some(file.clone()),
            scheme: Some(
                "(define-menu \"say-menu\" \"Say\" \"Say.\"
                   (list (list \"How\"
                     (menu-switch \"l\" \"Loudly\" \"loud\")
                     (menu-action \"g\" \"Go\"
                       (lambda (cx arguments)
                         (message! cx (to-string (length arguments))))))))
                 (bind-key \"C-t\" \"say-menu\")"
                    .to_owned(),
            ),
            ..Options::default()
        };
        common::isolated(options).unwrap()
    };
    let server = started();
    let mut a = TestClient::new(&server);
    a.run("C-t l C-x s");
    a.hear("Saved as the defaults of Say");
    server.stop().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "say-menu\tl\\ton\n");

    let server = started();
    let mut a = TestClient::new(&server);
    a.run("C-t g");
    a.hear("1");
    server.stop().unwrap();
}

#[test]
fn a_view_says_what_font_lock_shows_and_follows_changes_to_it() {
    let options = Options {
        scheme: Some(
            "(define-command \"mark\" \"user\" \"Mark.\" \"C-t\"
               (lambda (cx) (font-lock! \"b\" (list \"any\") \"b+\" \"key\")))
             (bind-key \"C-t\" \"mark\")"
                .to_owned(),
        ),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    // A view comes with the new rule's stretches although no text changed.
    a.run("a b b RET b C-t");
    a.until(|a| !a.window().font_lock.is_empty());
    let found = &a.window().font_lock;
    let places: Vec<(u64, u64, u64)> = found
        .iter()
        .map(|found| (found.start.line, found.start.column, found.end.column))
        .collect();
    assert_eq!(places, [(0, 1, 3), (1, 0, 1)]);
    assert_eq!(found[0].face, "key");
    server.stop().unwrap();
}

#[test]
fn font_lock_asks_procedures_beside_typing_and_removes_one_that_never_answers() {
    let options = Options {
        scheme: Some(
            // Every b of a line, by the character it is at; and one that never ends.
            "(font-lock! 'b (list \"any\")
               (lambda (line)
                 (let loop ([left (string->list line)] [at 0] [found '()])
                   (cond [(null? left) (reverse found)]
                         [(equal? (car left) #\\b)
                          (loop (cdr left) (+ at 1) (cons (list at (+ at 1)) found))]
                         [else (loop (cdr left) (+ at 1) found)])))
               \"key\")
             (define-command \"stick\" \"user\" \"Stick.\" \"C-t\"
               (lambda (cx)
                 (font-lock! \"stuck\" (list \"any\")
                             (lambda (line) (let loop () (loop)))
                             \"muted\")))
             (bind-key \"C-t\" \"stick\")"
                .to_owned(),
        ),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    // Columns are bytes, and the stretches a procedure gives are characters.
    a.run("é b RET b");
    a.until(|a| a.window().font_lock.len() == 2);
    let places: Vec<(u64, u64, u64)> = a
        .window()
        .font_lock
        .iter()
        .map(|found| (found.start.line, found.start.column, found.end.column))
        .collect();
    assert_eq!(places, [(0, 2, 3), (1, 0, 1)]);
    // Each run past the time limit is a failure; the third removes the rule. Typing
    // goes on beside it.
    a.run("C-t x y z");
    a.hear("removed the font lock rule stuck");
    server.stop().unwrap();
}

#[test]
fn font_lock_finds_its_place_in_a_line_sent_in_part_and_looks_no_further_than_it_may() {
    let d = Directory::new();
    let file = d.path("long.txt");
    let line = format!("{}needle{}", "a".repeat(6000), "b".repeat(10));
    fs::write(&file, &line).unwrap();
    // Enough rules that find nothing to use up what one view may look through, and
    // then one more.
    // Vyne has some of its own too, none of them for this buffer.
    // About 120 KB a rule against the 2 MiB a view looks through: 40 is plenty, and
    // leaves room under the most rules there may be.
    let idle: String = (0..40)
        .map(|n| format!("(font-lock! \"idle{n}\" (list \"any\") \"z\" \"key\")"))
        .collect();
    let options = Options {
        scheme: Some(
            "(define-command \"mark\" \"user\" \"Mark.\" \"C-t\"
               (lambda (cx) (font-lock! \"n\" (list \"any\") \"needle\" \"key\")))
             (bind-key \"C-t\" \"mark\")"
                .to_owned(),
        ),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    a.show(&file);
    a.run("C-e C-t");
    a.until(|a| !a.window().font_lock.is_empty());
    let window = a.window();
    let sent = &window.lines[0];
    let found = &window.font_lock[0];
    assert!(sent.start > 0, "the line is sent in part");
    assert_eq!((found.start.column, found.end.column), (6000, 6006));
    let within = (found.start.column - sent.start) as usize;
    assert_eq!(&sent.text[within..within + 6], "needle");
    server.stop().unwrap();

    // Nothing of the budget is a matter of time: with a window of many long lines,
    // the last rule is left out.
    let many = vec!["c".repeat(4000); 30].join("\n") + "\nneedle";
    fs::write(&file, many).unwrap();
    let options = Options {
        scheme: Some(format!(
            "(font-lock! \"first\" (list \"any\") \"^c\" \"key\") {idle}
             (font-lock! \"last\" (list \"any\") \"needle\" \"muted\")"
        )),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    a.send(Request::Resize { rows: 40 });
    a.show(&file);
    a.until(|a| !a.window().font_lock.is_empty());
    let found = &a.window().font_lock;
    // The first rule marks each long line once; the last, though its text is in
    // sight, is not reached.
    assert_eq!(a.window().lines.len(), 31);
    assert_eq!(found.len(), 30);
    assert!(found.iter().all(|found| found.face == "key"));
    server.stop().unwrap();
}

#[test]
fn each_window_of_a_view_says_what_settings_differ_in_it() {
    let d = Directory::new();
    let file = d.path("notes.txt");
    fs::write(&file, "x").unwrap();
    let options = Options {
        scheme: Some(
            "(set-setting-for! (list \"buffer\" \"notes.txt\") \"line-numbers\" \"off\")"
                .to_owned(),
        ),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    a.send(Request::Resize { rows: 20 });
    // The scratch buffer's mode has settings of its own, but not this one.
    assert_eq!(a.window().settings.get("line-numbers"), None);
    a.show(&file);
    let off = vyne_protocol::Value::Text("off".to_owned());
    assert_eq!(a.window().settings.get("line-numbers"), Some(&off));
    server.stop().unwrap();
}

/// A server that keeps recovery copies in `directory`.
fn keeping(directory: &Path, every: Duration) -> Server {
    common::isolated(Options {
        recovery: Some(Recovery {
            directory: directory.to_owned(),
            every,
        }),
        ..Options::default()
    })
    .unwrap()
}

/// The copies in a directory, leaving out any still being written, whose names start
/// with a dot.
fn copy_files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            !name.starts_with('.')
        })
        .collect()
}

/// What the copies in a directory hold, in order.
fn kept(directory: &Path) -> Vec<String> {
    let mut kept: Vec<String> = copy_files(directory)
        .into_iter()
        // One may go between being listed and being read.
        .filter_map(|path| fs::read_to_string(path).ok())
        .collect();
    kept.sort();
    kept
}

#[track_caller]
fn eventually(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "never: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn unsaved_files_are_copied_privately_until_they_are_saved() {
    let d = Directory::new();
    let copies = PathBuf::from(d.path("state/recovery"));
    let path = d.file("notes", "old\r\n");
    let server = keeping(&copies, Duration::from_millis(20));
    let mut a = TestClient::new(&server);
    // The scratch buffer has no file to be recovered through.
    a.run("s c r a t c h");
    a.show(&path);
    a.run("n e w SPC");
    // As it would be saved, line endings and all.
    eventually("a copy", || kept(&copies) == ["new old\r\n"]);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&copies), 0o700);
    assert_eq!(mode(&copy_files(&copies)[0]), 0o600);
    assert_eq!(fs::read_to_string(&path).unwrap(), "old\r\n");

    a.run("C-x C-s");
    eventually("no copy", || kept(&copies).is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "new old\r\n");
    assert_eq!(fs::read_dir(&copies).unwrap().count(), 0);
}

#[test]
fn a_stopping_server_copies_what_is_unsaved_for_the_next() {
    let d = Directory::new();
    let copies = PathBuf::from(d.path("recovery"));
    let path = d.file("notes", "old\n");
    // So long between rounds that only stopping makes a copy.
    let hour = Duration::from_secs(3600);
    for round in ["first ", "second "] {
        let server = keeping(&copies, hour);
        let mut a = TestClient::new(&server);
        a.show(&path);
        for key in round.chars() {
            a.send(Request::Text {
                text: key.to_string(),
            });
        }
        a.settle();
        a.send(Request::Shutdown { force: false });
        a.hear("unsaved changes in notes; stopping must be forced, and then only recovery copies");
        a.send(Request::Shutdown { force: true });
        a.ends();
        server.wait().unwrap();
    }
    // Each run keeps its own, and neither touched the file.
    assert_eq!(kept(&copies), ["first old\n", "second old\n"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "old\n");

    // The newest is offered. Recovered and saved, it goes; the older one, which
    // holds what the newer does not, is offered next.
    let server = keeping(&copies, hour);
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.hear(
        "notes has unsaved changes from an earlier run: recover-this-file (C-x M-r) puts them back",
    );
    assert_eq!(a.text(), "old\n");
    a.run("C-x M-r");
    assert_eq!(a.text(), "second old\n");
    a.run("C-x C-s");
    eventually("the offered one discarded", || {
        kept(&copies) == ["first old\n"]
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "second old\n");
    server.stop().unwrap();

    // Saving without it keeps it, and says so.
    let server = keeping(&copies, hour);
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.hear("notes has unsaved changes from an earlier run");
    a.run("z C-x C-s");
    a.hear("changes from an earlier run are still kept");
    server.stop().unwrap();
    assert_eq!(kept(&copies), ["first old\n"]);
}

#[test]
fn unsaved_changes_of_restored_files_are_told_of_to_whoever_attaches() {
    let d = Directory::new();
    let copies = PathBuf::from(d.path("recovery"));
    let workspaces = PathBuf::from(d.path("state/workspaces"));
    let paths = [d.file("one", "1\n"), d.file("two", "2\n")];
    let options = || Options {
        recovery: Some(Recovery {
            directory: copies.clone(),
            every: Duration::from_millis(10),
        }),
        workspaces: Some(workspaces.clone()),
        // The files are brought back as it starts, not once the user asks.
        scheme: Some("(set-setting! 'session-restore 'always)".to_owned()),
        ..Options::default()
    };
    let lost = |changed: usize| {
        let server = common::isolated(options()).unwrap();
        let mut a = TestClient::new(&server);
        for path in &paths[..changed] {
            a.show(path);
            a.run("x");
        }
        a.settle();
        a.send(Request::Shutdown { force: true });
        a.ends();
        server.wait().unwrap();
    };
    let told = |what: &str| {
        let server = common::isolated(options()).unwrap();
        let mut a = TestClient::new(&server);
        a.hear(what);
        // A client asks for the start screen next, which is not the user going on.
        a.send(Request::Command {
            name: "start-screen-at-start".to_owned(),
        });
        a.settle();
        let shown = a.view.as_ref().unwrap().message.clone().unwrap_or_default();
        assert!(shown.starts_with(what), "{shown:?}");
        a.send(Request::Shutdown { force: true });
        a.ends();
        server.wait().unwrap();
    };
    lost(1);
    told("one has unsaved changes from an earlier run: recover-this-file (C-x M-r) puts them back");
    lost(2);
    told("2 files have unsaved changes from an earlier run (one, two): go to each with C-x b");
}

#[test]
fn leaving_the_last_client_with_unsaved_files_asks_first() {
    let d = Directory::new();
    let copies = PathBuf::from(d.path("recovery"));
    let path = d.file("notes", "old\n");
    let alone = |scheme: &str| {
        let options = Options {
            quit_when_alone: true,
            scheme: Some(scheme.to_owned()),
            recovery: Some(Recovery {
                directory: copies.clone(),
                every: Duration::from_secs(3600),
            }),
            ..Options::default()
        };
        common::isolated(options).unwrap()
    };
    let asked = |a: &mut TestClient| {
        a.until(|a| {
            let view = a.view.as_ref().and_then(|view| view.prompt.as_ref());
            view.is_some_and(|prompt| prompt.label == "notes has unsaved changes: ")
        });
    };
    // Typed and saved and left at once: there is nothing to ask of.
    let server = alone("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.press("s C-x C-s C-x C-c");
    a.ends();
    server.wait().unwrap();

    // RET alone stays; the choices are not reordered by what was chosen before.
    let server = alone("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("u C-x C-c");
    asked(&mut a);
    a.run("RET");
    a.hear("Not quitting");
    a.run("C-x C-c");
    asked(&mut a);
    a.press("s a v e RET");
    a.ends();
    server.wait().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "usold\n");

    // Not saving leaves the file as it was.
    let server = alone("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("x C-x C-c");
    asked(&mut a);
    a.press("w i t h o u t RET");
    a.ends();
    server.wait().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "usold\n");

    // A save that fails does not quit.
    let server = alone("");
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("y");
    fs::write(&path, "changed by another\n").unwrap();
    a.run("C-x C-c");
    asked(&mut a);
    a.run("s a v e RET");
    a.hear("Not quitting: notes is not saved");
    a.run("z");
    assert!(a.closed.is_none());
    server.stop().unwrap();

    // Where the server stays, or another client keeps it, the text stays: no question.
    for (scheme, other) in [
        ("(set-setting! 'keep-server-running #t)", false),
        ("", true),
    ] {
        let server = alone(scheme);
        let mut a = TestClient::new(&server);
        let _b = other.then(|| TestClient::new(&server));
        a.show(&path);
        a.press("q C-x C-c");
        assert_eq!(a.ends(), CloseReason::Detached);
        server.stop().unwrap();
    }
}

#[test]
fn a_stopping_server_leaves_no_copy_of_what_was_saved() {
    let d = Directory::new();
    let copies = PathBuf::from(d.path("recovery"));
    let path = d.file("notes", "old\n");
    let server = keeping(&copies, Duration::from_millis(10));
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("x");
    eventually("a copy", || !kept(&copies).is_empty());
    // The save is still on its way, or just done, as the server is stopped.
    a.run("C-x C-s");
    server.stop().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "xold\n");
    assert_eq!(fs::read_dir(&copies).unwrap().count(), 0);
}

#[test]
fn copies_that_cannot_be_kept_are_told_of_and_hold_nothing_up() {
    let d = Directory::new();
    // A file where the directory should be.
    let copies = PathBuf::from(d.file("recovery", ""));
    let path = d.file("notes", "old\n");
    let server = keeping(&copies, Duration::from_millis(10));
    let mut a = TestClient::new(&server);
    a.show(&path);
    a.run("x");
    a.until(|a| {
        a.said
            .iter()
            .any(|told| told.starts_with("cannot keep a recovery copy of notes"))
    });
    // Opening, editing, saving and stopping go on.
    thread::sleep(Duration::from_millis(100));
    a.run("y C-x C-s");
    a.until(|a| a.said.iter().any(|told| told.starts_with("Wrote ")));
    let told = a
        .said
        .iter()
        .filter(|told| told.starts_with("cannot keep"))
        .count();
    assert_eq!(told, 1, "{:?}", a.said);
    a.run("z");
    a.send(Request::Shutdown { force: true });
    a.ends();
    server.wait().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "xyold\n");
}

#[test]
fn the_candidates_of_a_source_reach_a_client() {
    let code = r#"(define-command "ask" "test" "Ask." "(ask cx)"
                    (lambda (cx)
                      (prompt! cx "Twice: " "told"
                               (lambda (input) (list (string-append input input))))))
                  (define-command "told" "test" "Tell." "(told cx)"
                    (lambda (cx) (message! cx (prompt-answer cx))))
                  (bind-key "C-t" "ask")"#;
    let server = with(&Arc::<Awkward>::default(), code);
    let mut client = TestClient::new(&server);
    client.press("C-t");
    assert_eq!(texts(&prompted(&mut client)), [""]);
    client.run("a b");
    client.until(|client| {
        let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| !prompt.loading && texts(prompt) == ["abab"])
    });
    client.press("RET");
    client.hear("abab");
}

#[test]
fn the_hooks_that_follow_typing_run_by_themselves_and_hold_up_no_key() {
    let directory = Directory::new();
    let init = "(add-hook! 'text-changed-hook 'spin (lambda (cx) (let loop () (loop))))
                (add-hook! 'idle-hook 'say (lambda (cx) (message! cx \"idle\")))";
    let (_server, mut a) = started_with(&directory, init);
    a.run("a b c");
    assert_eq!(a.text(), "abc");
    a.hear("idle");
    // Stopped for running too long, and said once it has failed often enough.
    for key in ["d", "e"] {
        thread::sleep(Duration::from_millis(2600));
        a.run(key);
    }
    a.hear("turned off text-changed-hook");
    assert_eq!(a.text(), "abcde");
}

#[test]
fn a_floating_popup_is_sent_its_width_and_takes_a_dragged_one() {
    let scheme = r#"(display-rule! 'help (list 'name "*help*") (list 'popup-float) #f #f)"#;
    let options = Options {
        scheme: Some(scheme.to_owned()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let capabilities = Capabilities {
        elements: vec![SPLIT.to_owned(), FLOAT.to_owned()],
        ..Capabilities::default()
    };
    let mut a = TestClient::declaring(&server, Attach::New, capabilities).unwrap();
    a.send(Request::Resize { rows: 20 });
    a.run("C-h f u n d o RET");
    fn float(a: &TestClient) -> Option<(u64, i64)> {
        let Element::Node(node) = &a.view.as_ref()?.root else {
            return None;
        };
        let (Element::Window(over), Value::Integer(wide)) =
            (node.children.get(1)?, node.attributes.get(WIDE_SHARE)?)
        else {
            return None;
        };
        Some((over.id, *wide))
    }
    a.until(|a| float(a).is_some_and(|(_, wide)| wide == 8_000));
    let window = float(&a).unwrap().0;
    a.send(Request::Float {
        window,
        width: Some(6_000),
        height: None,
    });
    a.until(|a| float(a).is_some_and(|(_, wide)| wide == 6_000));
}

#[test]
fn the_tab_line_and_workspace_bar_have_segments_of_ones_own() {
    let d = Directory::new();
    let file = d.path("notes.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    let scheme = "(define-tab-segment! \"file\" 'right 5
                    (lambda (cx) (and (buffer-path cx) (buffer-name cx))))
                  (define-workspace-segment! \"count\" 'left 4
                    (lambda (cx) (number->string (line-count cx))))
                  (define-workspace-segment! \"position\" 'right 2)
                  (define-command \"drop\" \"user\" \"Drop.\" \"C-t\"
                    (lambda (cx)
                      (remove-status-segment! \"count\")
                      (remove-status-segment! \"position\")))
                  (bind-key \"C-t\" \"drop\")";
    let options = Options {
        scheme: Some(scheme.to_owned()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let capabilities = Capabilities {
        elements: vec![TAB_LINE.to_owned()],
        ..Capabilities::default()
    };
    let mut a = TestClient::declaring(&server, Attach::New, capabilities).unwrap();
    a.send(Request::Resize { rows: 20 });
    a.show(&file);
    fn said(segments: &[Segment]) -> Vec<(&str, &str)> {
        let pairs = segments.iter();
        pairs.map(|one| (&one.name[..], &one.text[..])).collect()
    }
    a.until(|a| said(&a.window().tab_status) == [("file", "notes.txt")]);
    // The bar shows for one workspace, and reads of the buffer with the keyboard.
    // What was moved off the status line is no longer on it, and keeps its place
    // among the segments.
    a.until(|a| {
        let view = a.view.as_ref().unwrap();
        view.workspaces.len() == 1
            && said(&view.workspace_status) == [("position", ""), ("count", "3")]
    });
    assert!(a.window().status.iter().all(|one| one.name != "position"));
    a.run("C-t");
    a.until(|a| a.view.as_ref().unwrap().workspaces.is_empty());
}

#[test]
fn tabs_read_what_scheme_says_and_the_workspace_bar_can_be_hidden() {
    let d = Directory::new();
    let file = d.path("notes.txt");
    fs::write(&file, "x").unwrap();
    let scheme = "(define-tab-label!
                    (lambda (cx) (and (buffer-path cx) (string-append \"+ \" (buffer-name cx)))))
                  (define-command \"hide\" \"user\" \"Hide.\" \"C-t\"
                    (lambda (cx) (set-setting! 'workspace-line #f)))
                  (bind-key \"C-t\" \"hide\")";
    let options = Options {
        scheme: Some(scheme.to_owned()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let capabilities = Capabilities {
        elements: vec![TAB_LINE.to_owned()],
        ..Capabilities::default()
    };
    let mut a = TestClient::declaring(&server, Attach::New, capabilities).unwrap();
    a.send(Request::Resize { rows: 20 });
    a.show(&file);
    a.until(|a| {
        let mut tabs = a.window().tabs.iter();
        tabs.any(|tab| tab.label == "+ notes.txt")
    });
    // A buffer for which it says nothing keeps its own name.
    assert!(a.window().tabs.iter().any(|tab| tab.label == "*scratch*"));
    a.run("C-x t 2 o t h e r RET");
    a.until(|a| a.view.as_ref().unwrap().workspaces.len() == 2);
    a.run("C-t");
    a.until(|a| a.view.as_ref().unwrap().workspaces.is_empty());
    a.send(Request::Command {
        name: "toggle-workspace-line".into(),
    });
    a.until(|a| a.view.as_ref().unwrap().workspaces.len() == 2);
    a.send(Request::Command {
        name: "toggle-workspace-line".into(),
    });
    a.until(|a| a.view.as_ref().unwrap().workspaces.is_empty());
    server.stop().unwrap();
}

#[test]
fn the_context_menus_open_link_asks_where_to_open_the_link_under_the_cursor() {
    let server = server();
    let mut a = TestClient::new(&server);
    a.send(Request::Text {
        text: "see https://example.com/a".into(),
    });
    a.send(Request::Command {
        name: "context-menu".into(),
    });
    prompted(&mut a);
    a.run("RET");
    let prompt = prompted(&mut a);
    assert!(
        format!("{prompt:?}").contains("Open https://example.com/a in: "),
        "{prompt:?}"
    );
}

#[test]
fn a_status_item_chosen_from_the_list_runs_its_command() {
    let d = Directory::new();
    let init = "(define-command \"greet\" \"user\" \"Say hello.\" \"C-t\"
                  (lambda (cx) (message! cx \"hello\")))
                (define-command \"arm\" \"user\" \"Make an item clickable.\" \"C-o\"
                  (lambda (cx) (segment-action! cx \"buffer\" \"Buffer name\" \"greet\")))
                (bind-key \"C-o\" \"arm\")";
    let (_server, mut a) = started_with(&d, init);
    a.run("C-o");
    a.send(Request::Command {
        name: "status-items".into(),
    });
    prompted(&mut a);
    a.run("RET");
    a.hear("hello");
}

#[test]
fn a_click_on_a_link_in_a_read_only_buffer_asks_where_to_open_it() {
    let server = server();
    let mut a = TestClient::new(&server);
    a.send(Request::Text {
        text: "see https://example.com/a here".into(),
    });
    a.run("C-x C-q");
    a.settle();
    let window = a.window().id;
    // Beside the link, nothing is asked.
    a.send(Request::Click {
        window,
        line: 0,
        column: 1,
        add: false,
    });
    a.settle();
    assert!(a.view.as_ref().unwrap().prompt.is_none());
    a.send(Request::Click {
        window,
        line: 0,
        column: 8,
        add: false,
    });
    let prompt = prompted(&mut a);
    assert!(
        format!("{prompt:?}").contains("Open https://example.com/a in: "),
        "{prompt:?}"
    );
    // The menu a right click asks for next is not left waiting behind the question.
    a.send(Request::Command {
        name: "context-menu".into(),
    });
    a.settle();
    a.run("C-g");
    a.settle();
    let left = &a.view.as_ref().unwrap().prompt;
    assert!(left.is_none(), "{left:?}");
}

#[test]
fn files_are_asked_for_in_the_folder_the_client_was_started_in() {
    let server = server();
    // A test client is this process, started in the folder of the crate.
    let mut a = TestClient::new(&server);
    let here = format!("{}/", std::env::current_dir().unwrap().display());
    a.run("C-x C-f");
    let asked = a.view.as_ref().unwrap().prompt.as_ref().unwrap();
    assert_eq!(asked.input, here);
    server.stop().unwrap();
}
