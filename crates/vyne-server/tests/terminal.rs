//! Terminals on a real pseudoterminal, with a real shell. Run with and without the
//! `ghostty` feature: the same things must hold of both emulators.

#![allow(dead_code)]

mod common;

use std::collections::BTreeMap;

use common::TestClient;
use vyne_protocol::{Attach, Capabilities, Request, TermScreen};
use vyne_server::{Options, Server};

const SCHEME: &str = r#"
(define-command "term" "processes" "Terminal." "M-x t e r m RET"
  (lambda (cx)
    (start-terminal! cx "*t*" (list "sh") "/tmp" "")
    (display-buffer cx "*t*")))
(bind-key "C-c z t" "term")"#;

fn client() -> (Server, TestClient) {
    let server = common::isolated(Options {
        scheme: Some(SCHEME.to_owned()),
        ..Options::default()
    })
    .unwrap();
    let capabilities = Capabilities {
        versions: BTreeMap::from([("terminal".to_owned(), 1)]),
        clipboard: true,
        ..Capabilities::default()
    };
    let mut a = TestClient::declaring(&server, Attach::New, capabilities).unwrap();
    a.send(Request::Resize { rows: 10 });
    a.run("C-c z t");
    a.until(|c| c.terminal().is_some());
    // The window says how many cells it has, and the program is given them.
    let window = a.window().id;
    a.send(Request::Columns {
        window,
        columns: 60,
        margin: 0,
    });
    a.until(|c| c.terminal().is_some_and(|t| t.cols == 60 && t.rows <= 10));
    (server, a)
}

/// Types text into the program, a key at a time.
fn type_in(a: &mut TestClient, text: &str) {
    for c in text.chars() {
        let key = match c {
            ' ' => "SPC".to_owned(),
            '\n' => "RET".to_owned(),
            c => c.to_string(),
        };
        a.send(Request::Key { key });
    }
}

trait Screens {
    fn terminal(&self) -> Option<&TermScreen>;
    fn rows(&self) -> Vec<String>;
}

impl Screens for TestClient {
    fn terminal(&self) -> Option<&TermScreen> {
        self.view
            .as_ref()?
            .root
            .focused_window()?
            .terminal
            .as_deref()
    }

    /// The text of each row of the screen, from its runs.
    fn rows(&self) -> Vec<String> {
        let screen = self.terminal().expect("a terminal");
        let mut rows = vec![String::new(); usize::from(screen.rows)];
        for run in &screen.runs {
            let row = &mut rows[usize::from(run.row)];
            while row.chars().count() < usize::from(run.col) {
                row.push(' ');
            }
            row.push_str(&run.text);
        }
        rows
    }
}

fn a_shell_runs_takes_keys_scrolls_back_and_copies() {
    let (_server, mut a) = client();
    type_in(&mut a, "echo hello\n");
    a.until(|c| c.rows().iter().any(|row| row == "hello"));
    assert!(a.terminal().unwrap().cursor.is_some());

    // The status line says it is a terminal, its size and that it runs.
    let said = |a: &TestClient, name: &str| {
        let found = a
            .window()
            .status
            .iter()
            .find(|segment| segment.name == name);
        found.map(|segment| segment.text.clone())
    };
    assert_eq!(said(&a, "state").as_deref(), Some("TERM"));
    assert!(said(&a, "position").is_some_and(|size| size.contains('×')));
    assert_eq!(said(&a, "modes").as_deref(), Some("⟳ running"));
    assert_eq!(said(&a, "encoding"), None);

    // The escape key sent on: cat shows it as ^].
    type_in(&mut a, "cat -v\n");
    a.press("C-] C-]");
    a.until(|c| c.rows().iter().any(|row| row.contains("^]")));
    a.press("C-d C-d");

    // Scrollback: a hundred lines, scrolled back by the wheel, and typing returns.
    type_in(&mut a, "seq 1 100\n");
    a.until(|c| c.rows().iter().any(|row| row == "100"));
    assert!(a.terminal().unwrap().history > 50);
    let id = a.window().id;
    a.send(Request::Scroll {
        lines: -9,
        offset: 0,
        window: Some(id),
    });
    a.until(|c| c.terminal().is_some_and(|t| t.offset == 9));
    assert!(!a.rows().iter().any(|row| row == "100"));
    assert_eq!(a.terminal().unwrap().cursor, None);
    type_in(&mut a, "x");
    a.until(|c| c.terminal().is_some_and(|t| t.offset == 0));
    type_in(&mut a, "\n");

    // Copy mode: mark a row, move up, and copy the two.
    a.press("C-]");
    a.press("[");
    a.until(|c| c.terminal().is_some_and(|t| t.copy.is_some()));
    a.press("k SPC k w");
    a.hear("Copied");
    a.until(|c| c.terminal().is_some_and(|t| t.copy.is_none()));
    let copied = a.clipboard.iter().find_map(|message| match message {
        vyne_protocol::ServerMessage::SetClipboard { text } => Some(text.clone()),
        _ => None,
    });
    assert_eq!(copied.unwrap().lines().count(), 2);

    // C-] C-y pastes the latest kill, after taking what the clipboard holds.
    a.clipboard.clear();
    a.press("C-] C-y");
    a.until(|c| {
        c.clipboard
            .iter()
            .any(|m| matches!(m, vyne_protocol::ServerMessage::ReadClipboard { .. }))
    });
    let id = a
        .clipboard
        .iter()
        .find_map(|message| match message {
            vyne_protocol::ServerMessage::ReadClipboard { id } => Some(*id),
            _ => None,
        })
        .unwrap();
    a.send(Request::Clipboard {
        id,
        text: Some("echo pasted-$((40+2))".to_owned()),
    });
    type_in(&mut a, "\n");
    a.until(|c| {
        c.rows()
            .iter()
            .any(|row| row.trim_start_matches('$').trim() == "pasted-42")
    });
}

fn a_title_a_link_a_port_and_the_end_of_the_program() {
    let (_server, mut a) = client();
    type_in(
        &mut a,
        "printf '\\033]0;my title\\007see http://localhost:3000/x.\\n'\n",
    );
    let output = |c: &TestClient| {
        c.terminal().and_then(|t| {
            t.links
                .iter()
                .find(|l| l.col == 4 && l.url.ends_with("/x"))
                .cloned()
        })
    };
    a.until(|c| c.terminal().is_some_and(|t| t.title == "my title") && output(c).is_some());
    let link = output(&a).unwrap();
    assert_eq!(link.url, "http://localhost:3000/x");

    // The port asks where to open it, and C-] 3 answers it.
    a.hear("listens on port 3000");
    a.press("C-] 3");

    // A click on the link asks where to open it.
    let (row, col) = (u64::from(link.row), u64::from(link.col));
    let id = a.window().id;
    a.send(Request::Click {
        window: id,
        line: row,
        column: col,
    });
    a.until(|c| c.view.as_ref().is_some_and(|view| view.prompt.is_some()));
    a.press("C-g");

    // The program ends, and the screen says so.
    type_in(&mut a, "exit 3\n");
    a.until(|c| c.terminal().is_some_and(|t| t.ended.is_some()));

    // r runs it again in the same buffer.
    a.press("r");
    a.until(|c| c.terminal().is_some_and(|t| t.ended.is_none()));
    type_in(&mut a, "echo again\n");
    // The prompt may be printed before the output, on the same row.
    a.until(|c| {
        let rows = c.rows();
        rows.iter()
            .any(|row| row.trim_start_matches('$').trim() == "again")
    });
}

fn main() {
    // The program of a terminal is this binary run again with the helper's word.
    let all: Vec<String> = std::env::args().collect();
    if let Some(error) = vyne_server::terminal_helper(&all) {
        eprintln!("{error}");
        std::process::exit(1);
    }
    a_shell_runs_takes_keys_scrolls_back_and_copies();
    println!("a_shell_runs_takes_keys_scrolls_back_and_copies ... ok");
    a_title_a_link_a_port_and_the_end_of_the_program();
    println!("a_title_a_link_a_port_and_the_end_of_the_program ... ok");
}
