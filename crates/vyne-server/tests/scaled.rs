//! Lines of a scaled face count for more rows, for a client that draws them so.

use crate::common;

use std::fs;

use common::{Directory, TestClient};
use vyne_protocol::*;
use vyne_server::{Options, Server, row_weights};

/// A line of text, or a heading of twice the height every ten lines and at the end.
fn file() -> String {
    let lines: Vec<String> = (0..31)
        .map(|n| match n % 10 == 0 {
            true => format!("# heading {n}"),
            false => format!("line {n}"),
        })
        .collect();
    lines.join("\n")
}

fn server() -> Server {
    common::isolated(Options {
        scheme: Some(
            "(define-face 'big 'scale \"2.0\")
             (font-lock! \"headings\" (list \"any\") \"^# .*$\" 'big)"
                .to_owned(),
        ),
        ..Options::default()
    })
    .unwrap()
}

fn client(server: &Server, scaled: bool) -> TestClient {
    let capabilities = Capabilities {
        scaled_faces: scaled,
        ..Capabilities::default()
    };
    TestClient::declaring(server, Attach::New, capabilities).unwrap()
}

fn weights(client: &TestClient) -> Vec<u16> {
    let window = client.window();
    let faced = window.highlights.iter().chain(&window.font_lock);
    let scale = |name: &str| (name == "big").then_some(200);
    row_weights(window.first_line, &window.lines, faced, scale)
}

#[test]
fn a_scaled_client_gets_the_lines_that_fit_by_weight_and_the_cursor_in_sight() {
    let d = Directory::new();
    let path = d.path("h.md");
    fs::write(&path, file()).unwrap();
    let server = server();
    let mut plain = client(&server, false);
    let mut scaled = client(&server, true);
    for client in [&mut plain, &mut scaled] {
        client.send(Request::Resize { rows: 12 });
        client.show(&path);
        client.until(|client| !client.window().font_lock.is_empty());
    }
    let rows = plain.window().rows as usize;
    // Without the capability every line that fits is sent, whatever its face.
    assert_eq!(plain.window().lines.len(), rows);
    // With it, the heading on the first line counts for two, and the next heading
    // would not fit whole in what is left.
    scaled.until(|client| client.window().lines.len() < rows);
    let sum: usize = weights(&scaled).iter().map(|&w| usize::from(w)).sum();
    assert_eq!(
        scaled.window().lines.len(),
        10,
        "{:?}",
        scaled.window().lines
    );
    assert_eq!(sum, 1100);
    assert!(sum + 200 > rows * 100);
    assert!(scaled.window().lines[0].text.starts_with("# heading 0"));

    // At the end, which is a heading, it is in the window and fits whole.
    for client in [&mut plain, &mut scaled] {
        client.run("M->");
        client.until(|client| client.window().cursor.line == 30);
    }
    let window = scaled.window();
    let last = window.first_line + window.lines.len() as u64;
    assert_eq!(last, 31, "the last line is the last shown");
    let sum: usize = weights(&scaled).iter().map(|&w| usize::from(w)).sum();
    assert!(sum <= rows * 100, "{sum}");
    // The terminal's window still holds as many lines as it did.
    assert_eq!(plain.window().lines.len(), rows);
    server.stop().unwrap();
}

#[test]
fn a_scaled_face_of_syntax_keeps_the_cursor_in_sight_as_one_of_font_lock_does() {
    let d = Directory::new();
    let path = d.path("h.md");
    fs::write(&path, file()).unwrap();
    // Markdown's headings are the grammar's, not a rule of font lock.
    let server = common::isolated(Options {
        scheme: Some("(define-face 'syntax.title.markup.h1 'scale \"2.0\")".to_owned()),
        ..Options::default()
    })
    .unwrap();
    let mut scaled = client(&server, true);
    scaled.send(Request::Resize { rows: 12 });
    scaled.show(&path);
    let heading = |client: &TestClient| {
        let window = client.window();
        let named = |found: &&Highlight| found.face == "syntax.title.markup.h1";
        window.font_lock.iter().any(|found| named(&found))
    };
    scaled.until(heading);
    scaled.run("M->");
    scaled.until(|client| client.window().cursor.line == 30 && heading(client));
    let window = scaled.window();
    let faced = window.highlights.iter().chain(&window.font_lock);
    let scale = |name: &str| (name == "syntax.title.markup.h1").then_some(200);
    let weights = row_weights(window.first_line, &window.lines, faced, scale);
    let last = window.first_line + window.lines.len() as u64;
    assert_eq!(last, 31, "the last line is the last shown");
    let sum: usize = weights.iter().map(|&w| usize::from(w)).sum();
    assert!(sum <= 1200, "{sum}");
    assert!(sum > 1000, "the heading counted for two: {sum}");
    server.stop().unwrap();
}
