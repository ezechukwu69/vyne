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

/// Wrapping, `wrapped-rows`, the goal of next-line and paging go by how wide and
/// tall what is drawn is.
#[test]
fn larger_text_is_wrapped_moved_over_and_paged_by_its_own_size() {
    let d = Directory::new();
    let path = d.path("w.md");
    fs::write(&path, "AAAA bbbb cccc dddd eeee\nabcdefghij").unwrap();
    let long = d.path("h.md");
    fs::write(&long, file()).unwrap();
    let server = common::isolated(Options {
        scheme: Some(
            "(define-face 'big 'scale \"2.0\")
             (set-setting! 'wrap #t)
             (set-setting! 'markdown-live #f)
             (font-lock! \"big\" (list \"any\") \"^AAAA|^# .*$\" 'big)
             (define-command \"second-row\" \"test\" \"To the second row.\" \"(second-row cx)\"
               (lambda (cx)
                 (define at (list-ref (wrapped-rows cx 0 20 8) 1))
                 (select! cx (list (list at at)) 0)))
             (bind-key \"C-t\" \"second-row\")"
                .to_owned(),
        ),
        ..Options::default()
    })
    .unwrap();
    for (scaled, second, below) in [(false, 20, 2), (true, 15, 4)] {
        let mut client = client(&server, scaled);
        client.send(Request::Resize { rows: 12 });
        client.show(&path);
        let window = client.window().id;
        client.send(Request::Columns {
            window,
            columns: 20,
            margin: 0,
        });
        client.until(|client| {
            let window = client.window();
            window.lines.len() > 2 && !window.font_lock.is_empty()
        });
        assert_eq!(client.window().lines[1].start, second, "scaled: {scaled}");
        client.run("C-t");
        client.until(|client| client.window().cursor.column == second);
        client.run("M-< C-f C-f C-n");
        client.until(|client| client.window().cursor.line == 1);
        assert_eq!(client.window().cursor.column, below, "scaled: {scaled}");
        client.run("C-p");
        client.until(|client| client.window().cursor.line == 0);
        assert_eq!(client.window().cursor.column, 2);

        // The headings count for two, so a page is shorter, and following the cursor
        // leaves it where paging put it.
        client.show(&long);
        client.until(|client| client.window().line_count == 31);
        client.until(|client| !client.window().font_lock.is_empty());
        client.run("C-v");
        client.until(|client| client.window().first_line > 0);
        // The first heading, twice as wide as written, takes two rows.
        let first = if scaled { 7 } else { 10 };
        assert_eq!(client.window().first_line, first, "scaled: {scaled}");
    }
    server.stop().unwrap();
}

/// A face's family is sent on, and rows are parted by the widths the client says.
#[test]
fn a_family_is_wrapped_by_the_widths_the_client_measured() {
    let d = Directory::new();
    let path = d.path("f.txt");
    fs::write(&path, "iiiiiiiiiiiiiiiiiiiiiiiiiiiiii").unwrap();
    let server = common::isolated(Options {
        scheme: Some(
            "(define-face 'prose 'family \"Some Serif\")
             (set-setting! 'wrap #t)
             (font-lock! \"prose\" (list \"any\") \"^i+$\" 'prose)"
                .to_owned(),
        ),
        ..Options::default()
    })
    .unwrap();
    let mut scaled = client(&server, true);
    scaled.show(&path);
    let window = scaled.window().id;
    scaled.send(Request::Columns {
        window,
        columns: 20,
        margin: 0,
    });
    scaled.until(|client| client.window().lines.len() == 2);
    let font = |advances| FontAdvances {
        family: "Some Serif".to_owned(),
        bold: false,
        weight: None,
        italic: false,
        advances,
    };
    // Half a cell each: thirty fit in a row of twenty.
    scaled.send(Request::Advances {
        fonts: vec![font(vec![50; 95])],
    });
    scaled.until(|client| client.window().lines.len() == 1);
    // A table that is not whole is refused.
    scaled.send(Request::Advances {
        fonts: vec![font(vec![50; 3])],
    });
    scaled.hear("at most 64 fonts are measured, each by 95 widths of at most 1000");
    server.stop().unwrap();
}

/// The rows after a wrapped line's first are sent with the indentation of the line,
/// unless the setting is off.
#[test]
fn wrapped_rows_keep_the_indent_of_their_line() {
    let d = Directory::new();
    let path = d.path("k.txt");
    fs::write(
        &path,
        "  - alpha beta gamma delta epsilon\nplain words go on and on and on",
    )
    .unwrap();
    for (keep, indent) in [(true, 4), (false, 0)] {
        let server = common::isolated(Options {
            scheme: Some(format!(
                "(set-setting! 'wrap #t) (set-setting! 'wrap-keeps-indent {})",
                if keep { "#t" } else { "#f" }
            )),
            ..Options::default()
        })
        .unwrap();
        let mut client = client(&server, false);
        client.send(Request::Resize { rows: 12 });
        client.show(&path);
        let window = client.window().id;
        client.send(Request::Columns {
            window,
            columns: 20,
            margin: 0,
        });
        client.until(|client| client.window().lines.len() > 3);
        let lines = client.window().lines.clone();
        assert_eq!(lines[0].indent, 0);
        assert!(
            lines[1].continues && lines[1].indent == indent,
            "{keep}: {lines:?}"
        );
        // A line without a marker or indentation has nothing to keep.
        let plain = lines
            .iter()
            .find(|line| line.text.starts_with("plain"))
            .unwrap();
        assert_eq!(plain.indent, 0);
        server.stop().unwrap();
    }
}

/// Where there is no grammar the lines indented under another fold, and the margin marks
/// them when the setting says so.
#[test]
fn indented_lines_fold_and_the_margin_marks_the_folds() {
    let d = Directory::new();
    let path = d.path("f.txt");
    fs::write(&path, "top:\n  a\n  b\nnext\n  c\n").unwrap();
    let server = common::isolated(Options {
        scheme: Some("(set-setting! 'fold-markers #t)".to_owned()),
        ..Options::default()
    })
    .unwrap();
    let mut client = client(&server, false);
    client.send(Request::Resize { rows: 12 });
    client.show(&path);
    let marks = |client: &TestClient| -> Vec<(u64, String)> {
        let signs = &client.window().signs;
        signs
            .iter()
            .map(|sign| (sign.line, sign.text.clone()))
            .collect()
    };
    client.until(|client| client.window().lines.len() == 6);
    assert_eq!(marks(&client), [(0, "▾".to_owned()), (3, "▾".to_owned())]);
    let window = client.window().id;
    // What a click on the mark sends.
    client.send(Request::Click {
        window,
        line: 0,
        column: 0,
        add: false,
    });
    client.send(Request::Command {
        name: "toggle-fold".to_owned(),
    });
    client.until(|client| client.window().lines[0].folded == 2);
    assert_eq!(marks(&client), [(0, "▸".to_owned()), (3, "▾".to_owned())]);
    client.run("C-c @ C-M-h");
    client.until(|client| client.window().lines.len() == 3);
    client.run("C-c @ C-M-s");
    client.until(|client| client.window().lines.len() == 6);
    // One made by hand is marked as the rest are, closed and open, and only once.
    client.run("M-< C-n C-u 2 C-c @ C-r");
    client.until(|client| client.window().lines[1].folded == 1);
    let open = |line| (line, "▾".to_owned());
    assert_eq!(marks(&client), [open(0), (1, "▸".to_owned()), open(3)]);
    client.run("C-c @ C-c");
    client.until(|client| client.window().lines.len() == 6);
    assert_eq!(marks(&client), [open(0), open(1), open(3)]);
    server.stop().unwrap();
}
