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
    a.press("k SPC k y");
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

/// The copy cursor as (column, row), once it is on view.
fn copy_at(a: &TestClient) -> Option<(u16, u16)> {
    a.terminal()?.copy.map(|copy| copy.cursor)
}

/// The copy cursor as (column, row), the row counted from the oldest of the scrollback:
/// the view moves where the cursor leaves it.
fn copy_abs(a: &TestClient) -> Option<(u16, usize)> {
    let screen = a.terminal()?;
    let (col, row) = screen.copy?.cursor;
    Some((
        col,
        usize::from(row) + (screen.history - screen.offset) as usize,
    ))
}

/// What the last copy put on the clipboard.
fn copied(a: &mut TestClient) -> String {
    a.hear("Copied");
    let text = a.clipboard.iter().rev().find_map(|message| match message {
        vyne_protocol::ServerMessage::SetClipboard { text } => Some(text.clone()),
        _ => None,
    });
    a.clipboard.clear();
    text.expect("something was copied")
}

fn copy_mode_moves_selects_searches_and_scrolls_into_the_scrollback() {
    let (_server, mut a) = client();
    // Each is waited for, so that what is typed does not mix with what is printed.
    for (command, printed) in [
        ("seq 1 60", "60"),
        ("echo alpha beta gamma", "alpha beta gamma"),
        ("echo second line", "second line"),
        ("echo third", "third"),
    ] {
        type_in(&mut a, &format!("{command}\n"));
        a.until(|c| c.rows().iter().any(|row| row == printed));
        a.until(|c| {
            c.rows()
                .last()
                .is_some_and(|row| row.trim_end().ends_with('$'))
        });
    }
    let rows = a.terminal().unwrap().rows;

    // Copy mode starts at the program's cursor, and shows its own, a block, in place of it.
    a.press("C-] [");
    a.until(|c| copy_at(c).is_some());
    assert_eq!(a.terminal().unwrap().cursor, copy_at(&a));
    assert_eq!(a.terminal().unwrap().shape, 0);
    let (_, home) = copy_at(&a).unwrap();
    let start = (a.terminal().unwrap().history - a.terminal().unwrap().offset) as usize;

    // A count: five rows up is the row alpha was printed on (each command is a row of
    // its own). 0 and w are Vim's.
    a.press("5 k 0 w");
    a.until(|c| copy_at(c) == Some((6, home - 5)));
    assert_eq!(a.rows()[usize::from(home) - 5], "alpha beta gamma");
    // v and e select a word, y copies it.
    a.press("v e y");
    assert_eq!(copied(&mut a), "beta");
    a.until(|c| c.terminal().is_some_and(|t| t.copy.is_none()));

    // V selects whole rows, and the selection is shown from the mark to the cursor.
    a.press("C-] [ 5 k V 2 j");
    a.until(|c| copy_at(c).is_some_and(|(_, row)| row == home - 3));
    let copy = a.terminal().unwrap().copy.unwrap();
    assert!(copy.lines && copy.mark.is_some_and(|(_, row)| row == i32::from(home) - 5));
    a.press("y");
    let text = copied(&mut a);
    assert!(text.starts_with("alpha beta gamma\n") && text.ends_with("second line"));
    assert_eq!(text.lines().count(), 3);

    // H, M and L go to the top, the middle and the bottom of the view; $ to a row's end.
    a.press("C-] [ H");
    a.until(|c| copy_at(c).is_some_and(|(_, row)| row == 0));
    a.press("L");
    a.until(|c| copy_at(c).is_some_and(|(_, row)| row == rows - 1));
    a.press("M");
    a.until(|c| copy_at(c).is_some_and(|(_, row)| row == rows / 2));

    // / searches on from the cursor, around the end of the text: the command that was
    // typed comes before what it printed. n goes on, N back, ? searches back.
    let home = usize::from(home) + start;
    a.press("G / s e c o n d RET");
    a.until(|c| copy_abs(c).is_some_and(|(col, row)| col > 0 && row == home - 4));
    a.press("n");
    a.until(|c| copy_abs(c) == Some((0, home - 3)));
    a.press("? a l p h a RET");
    a.until(|c| copy_abs(c) == Some((0, home - 5)));
    a.press("n");
    a.until(|c| copy_abs(c).is_some_and(|(col, row)| col > 0 && row == home - 6));
    a.press("N");
    a.until(|c| copy_abs(c) == Some((0, home - 5)));
    a.press("v $ y");
    assert_eq!(copied(&mut a), "alpha beta gamma");

    // Moving up past the top goes into the scrollback; gg reaches its start and G leaves it.
    a.press("C-] [ g g");
    a.until(|c| {
        c.terminal()
            .is_some_and(|t| t.offset > 50 && t.offset == t.history && copy_at(c) == Some((0, 0)))
    });
    a.press("G");
    a.until(|c| c.terminal().is_some_and(|t| t.offset == 0));
    a.press("C-b");
    a.until(|c| {
        c.terminal()
            .is_some_and(|t| t.offset > 0 && t.copy.is_some())
    });
    // The text of the scrollback is what is copied.
    a.press("g g 5 j V y");
    assert_eq!(copied(&mut a).lines().count(), 1);

    // ESC takes the selection off first, and leaves the second time.
    a.press("C-] [ v");
    a.until(|c| {
        c.terminal()
            .is_some_and(|t| t.copy.is_some_and(|copy| copy.mark.is_some()))
    });
    a.press("ESC");
    a.until(|c| {
        c.terminal()
            .is_some_and(|t| t.copy.is_some_and(|copy| copy.mark.is_none()))
    });
    a.press("ESC");
    a.until(|c| {
        c.terminal()
            .is_some_and(|t| t.copy.is_none() && t.offset == 0)
    });
}

/// A program that pushes these Kitty keyboard flags and then prints, visibly, the bytes it
/// is sent.
fn echoing(flags: u8) -> (Server, TestClient) {
    let (server, mut a) = client();
    type_in(
        &mut a,
        &format!("stty raw -echo; printf '\\033[>{flags}uRE''ADY\\r\\n'; cat -v\n"),
    );
    a.until(|c| c.rows().iter().any(|row| row.starts_with("READY")));
    assert_eq!(a.terminal().unwrap().keyboard, flags);
    (server, a)
}

/// Waits until what the program printed after `READY`, its rows joined, passes.
fn gets(a: &mut TestClient, wanted: impl Fn(&str) -> bool) {
    a.until(|c| {
        let rows = c.rows();
        let from = rows.iter().position(|row| row.starts_with("READY"));
        from.is_some_and(|from| wanted(rows[from + 1..].concat().trim_end()))
    });
}

fn press(a: &mut TestClient, key: &str, shift: bool, event: u8) {
    let key = key.to_owned();
    a.send(Request::TerminalKey { key, shift, event });
}

fn a_program_that_disambiguates_gets_keys_it_can_tell_apart() {
    let (_server, mut a) = echoing(1);
    for key in ["ESC", "C-i", "A"] {
        a.send(Request::Key { key: key.into() });
    }
    press(&mut a, "C-a", true, 1);
    // No releases were asked for.
    press(&mut a, "C-a", true, 3);
    press(&mut a, "RET", true, 1);
    a.send(Request::Key { key: "TAB".into() });
    a.send(Request::Key { key: "z".into() });
    // `cat -v` leaves a tab a tab, which goes to a later column.
    gets(&mut a, |text| {
        text.strip_prefix("^[[27u^[[105;5uA^[[97;6u^[[13;2u")
            .is_some_and(|rest| rest.starts_with(' ') && rest.trim_start() == "z")
    });
}

fn a_program_that_asks_for_everything_gets_events_alternates_and_text() {
    let (_server, mut a) = echoing(31);
    press(&mut a, "A", true, 1);
    press(&mut a, "A", true, 3);
    // A release of a key the program was not sent is not sent either.
    press(&mut a, "b", false, 3);
    press(&mut a, "RET", false, 1);
    press(&mut a, "RET", false, 2);
    gets(&mut a, |text| {
        text == "^[[97:65;2;65u^[[97:65;2:3u^[[13u^[[13;1:2u"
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
        add: false,
    });
    a.until(|c| c.view.as_ref().is_some_and(|view| view.prompt.is_some()));
    a.press("C-g");

    // The program ends, and the screen says so.
    type_in(&mut a, "exit 3\n");
    a.until(|c| c.terminal().is_some_and(|t| t.ended.is_some()));
    let screen = a.terminal().unwrap();
    assert_eq!(screen.ended.as_deref(), Some("Process exited 3"));
    assert!(screen.failed);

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

fn prompts_marked_by_osc_133_are_jumped_between() {
    let (_server, mut a) = client();
    type_in(
        &mut a,
        "i=1; while [ $i -le 12 ]; do printf '\\033]133;A\\007prompt%d\\nout\\nout\\n' $i; i=$((i+1)); done\n",
    );
    a.until(|c| c.rows().iter().any(|row| row.starts_with("prompt12")));
    let top = |c: &TestClient| c.rows().first().cloned().unwrap_or_default();
    // Back: the top of the view is a prompt each time, and each one is an earlier one.
    a.press("C-] p");
    a.until(|c| c.terminal().is_some_and(|t| t.offset > 0));
    let first = top(&a);
    assert!(first.starts_with("prompt"), "{first}");
    a.press("C-] p");
    a.until(|c| top(c).starts_with("prompt") && top(c) != first);
    // Forward: back to the one jumped from.
    a.press("C-] n");
    a.until(|c| top(c) == first);
    // Past the last, the live screen.
    for _ in 0..12 {
        a.press("C-] n");
    }
    a.until(|c| c.terminal().is_some_and(|t| t.offset == 0));
}

fn an_osc_8_link_shows_its_target_and_only_a_web_one_is_a_link() {
    let (_server, mut a) = client();
    type_in(
        &mut a,
        "printf '\\033]8;;https://a.example/t\\007docs\\033]8;;\\007 \\033]8;;file:///etc/passwd\\007file\\033]8;;\\007\\n'\n",
    );
    let printed = |c: &TestClient| c.rows().iter().position(|row| row.starts_with("docs file"));
    a.until(|c| c.terminal().is_some_and(|_| printed(c).is_some()));
    let row = printed(&a).unwrap();
    let links = &a.terminal().unwrap().links;
    let on_it: Vec<_> = links.iter().filter(|l| usize::from(l.row) == row).collect();
    assert_eq!(on_it.len(), 1, "{on_it:?}");
    assert_eq!(
        (on_it[0].col, on_it[0].len, on_it[0].url.as_str()),
        (0, 4, "https://a.example/t")
    );
    // The question shows the target, not the text.
    let id = a.window().id;
    a.send(Request::Click {
        window: id,
        line: row as u64,
        column: 1,
        add: false,
    });
    a.until(|c| {
        c.view
            .as_ref()
            .and_then(|view| view.prompt.as_ref())
            .is_some_and(|prompt| format!("{prompt:?}").contains("https://a.example/t"))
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
    copy_mode_moves_selects_searches_and_scrolls_into_the_scrollback();
    println!("copy_mode_moves_selects_searches_and_scrolls_into_the_scrollback ... ok");
    a_title_a_link_a_port_and_the_end_of_the_program();
    println!("a_title_a_link_a_port_and_the_end_of_the_program ... ok");
    a_program_that_disambiguates_gets_keys_it_can_tell_apart();
    println!("a_program_that_disambiguates_gets_keys_it_can_tell_apart ... ok");
    a_program_that_asks_for_everything_gets_events_alternates_and_text();
    println!("a_program_that_asks_for_everything_gets_events_alternates_and_text ... ok");
    prompts_marked_by_osc_133_are_jumped_between();
    println!("prompts_marked_by_osc_133_are_jumped_between ... ok");
    an_osc_8_link_shows_its_target_and_only_a_web_one_is_a_link();
    println!("an_osc_8_link_shows_its_target_and_only_a_web_one_is_a_link ... ok");
}
