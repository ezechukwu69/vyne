//! Markdown drawn as it reads: what the server says to hide, and where it does not.

use crate::common;

use std::fs;

use common::{Directory, TestClient};
use vyne_protocol::*;

const FILE: &str =
    "# Title\n\nsome **bold** text\n\n| a | **b** |\n|---|---|\n| 1 | 2 |\n\nend **x**\n";

fn lines_with_conceals(client: &TestClient) -> Vec<u64> {
    let mut lines: Vec<u64> = client
        .window()
        .conceals
        .iter()
        .map(|one| one.line)
        .collect();
    lines.dedup();
    lines
}

#[test]
fn marks_are_left_out_of_the_lines_with_a_cursor_and_a_table_stays_drawn_but_for_its_delimiter_row()
{
    let d = Directory::new();
    let path = d.path("live.md");
    fs::write(&path, FILE).unwrap();
    let server = common::server();
    let mut client = TestClient::new(&server);
    client.send(Request::Resize { rows: 20 });
    client.show(&path);
    // The cursor is on the heading, so its marks show and the others' are hidden.
    client.until(|client| !client.window().conceals.is_empty());
    assert_eq!(lines_with_conceals(&client), [2, 4, 5, 6, 8]);
    let heading = client
        .window()
        .font_lock
        .iter()
        .any(|found| found.face == "markdown-live-h1");
    assert!(heading);
    // What is hidden is the marks, by their places in their lines.
    let bold = client
        .window()
        .conceals
        .iter()
        .find(|one| one.line == 2)
        .unwrap();
    assert_eq!((bold.start, bold.end, bold.text.as_str()), (5, 6, ""));

    // The table is boxed by rows of its own, above its first line and below its last.
    let borders = |client: &TestClient| -> Vec<(u64, bool)> {
        let notes = &client.window().notes;
        let own = notes
            .iter()
            .filter(|note| note.face == "markdown-live-table");
        own.map(|note| (note.line, note.above)).collect()
    };
    assert_eq!(borders(&client), [(4, true), (6, false)]);

    // Down onto the prose, then into the table: it stays drawn, its cells' marks shown
    // on the line the cursor is on.
    client.run("C-n");
    client.run("C-n");
    client.until(|client| lines_with_conceals(client) == [0, 4, 5, 6, 8]);
    client.run("C-n");
    client.run("C-n");
    client.until(|client| client.window().cursor.line == 4);
    client.until(|client| lines_with_conceals(client) == [0, 2, 4, 5, 6, 8]);
    assert_eq!(borders(&client), [(4, true), (6, false)]);
    // On its delimiter row it is all as written.
    client.run("C-n");
    client.until(|client| client.window().cursor.line == 5);
    client.until(|client| lines_with_conceals(client) == [0, 2, 8]);
    assert!(borders(&client).is_empty());

    // A selection reaching from the prose into it reveals both.
    client.run("C-p");
    client.run("C-p");
    client.run("C-p");
    client.press("C-SPC");
    client.run("C-n");
    client.run("C-n");
    client.run("C-n");
    client.until(|client| client.window().cursor.line == 5);
    client.until(|client| lines_with_conceals(client) == [0, 8]);
    server.stop().unwrap();
}

#[test]
fn what_is_not_markdown_mode_is_drawn_as_written() {
    let d = Directory::new();
    let path = d.path("live.txt");
    fs::write(&path, FILE).unwrap();
    let server = common::server();
    let mut client = TestClient::new(&server);
    client.show(&path);
    client.settle();
    assert!(client.window().conceals.is_empty());
    server.stop().unwrap();
}

#[test]
fn a_wrapped_line_is_parted_by_what_is_drawn_of_it() {
    let d = Directory::new();
    let path = d.path("wide.md");
    // Drawn without its marks, "aa bb cc " fills eight columns and "dd" goes on.
    fs::write(&path, "top\n\naa **bb** cc dd\n").unwrap();
    let server = common::isolated(vyne_server::Options {
        scheme: Some("(set-setting! 'wrap #t)".to_owned()),
        ..vyne_server::Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    client.send(Request::Resize { rows: 10 });
    client.show(&path);
    let id = client.window().id;
    client.send(Request::Columns {
        window: id,
        columns: 8,
        margin: 0,
    });
    // The window is first drawn at its old width: wait for the line to be parted.
    client.until(|client| client.window().lines.len() > 4);
    client.until(|client| !client.window().conceals.is_empty());
    let texts: Vec<&str> = client
        .window()
        .lines
        .iter()
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(texts, ["top", "", "aa **bb** cc ", "dd", ""]);
    // The cursor's own line is as written, and measured so.
    client.run("C-n");
    client.run("C-n");
    client.until(|client| client.window().cursor.line == 2);
    client.until(|client| client.window().conceals.is_empty());
    client.until(|client| client.window().lines.len() > 5);
    let texts: Vec<&str> = client
        .window()
        .lines
        .iter()
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(texts, ["top", "", "aa ", "**bb** ", "cc dd", ""]);
    server.stop().unwrap();
}
