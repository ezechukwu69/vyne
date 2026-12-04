//! Windows, as clients are sent them.

use crate::common;

use std::sync::Arc;

use common::{Directory, Silent, TestClient, server};
use vyne_protocol::*;
use vyne_server::{Options, Server};

fn drawing_splits(server: &Server) -> TestClient {
    let capabilities = Capabilities {
        elements: vec![SPLIT.to_owned()],
        ..Capabilities::default()
    };
    TestClient::declaring(server, Attach::New, capabilities).unwrap()
}

/// The windows of the latest view, in order, and how each pair divides its room.
fn windows(client: &TestClient) -> (Vec<TextWindow>, Vec<String>) {
    fn walk(element: &Element, windows: &mut Vec<TextWindow>, divides: &mut Vec<String>) {
        match element {
            Element::Window(window) => windows.push(window.clone()),
            Element::Node(node) => {
                assert_eq!((node.kind.as_str(), node.children.len()), (SPLIT, 2));
                let Some(Value::Text(divide)) = node.attributes.get(DIVIDE) else {
                    panic!("{node:?}");
                };
                divides.push(divide.clone());
                for child in &node.children {
                    walk(child, windows, divides);
                }
            }
        }
    }
    let (mut found, mut divides) = (Vec::new(), Vec::new());
    let root = &client.view.as_ref().expect("a view").root;
    walk(root, &mut found, &mut divides);
    (found, divides)
}

/// Each window's name, rows, first line and whether it has the focus.
fn shown(client: &TestClient) -> Vec<(String, u32, u64, bool)> {
    let (windows, _) = windows(client);
    windows
        .into_iter()
        .map(|w| (w.name, w.rows, w.first_line, w.focused))
        .collect()
}

#[test]
fn windows_split_share_the_lines_and_take_the_keyboard_in_turn() {
    let d = Directory::new();
    let lines: String = (0..100).map(|n| format!("{n}\n")).collect();
    let path = d.file("f", &lines);
    let server = server();
    let mut a = drawing_splits(&server);
    a.send(Request::Resize { rows: 21 });
    a.show(&path);
    let f = |rows, first, focused| ("f".to_owned(), rows, first, focused);

    a.run("C-x 2");
    assert_eq!(shown(&a), [f(10, 0, true), f(10, 0, false)]);
    assert_eq!(windows(&a).1, [BELOW]);
    // What is typed in one shows in both.
    a.run("x");
    let (both, _) = windows(&a);
    assert!(both.iter().all(|window| window.lines[0].text == "x0"));
    assert_ne!(both[0].id, both[1].id);

    // Each keeps its own place.
    a.run("C-x o M->");
    assert_eq!(shown(&a), [f(10, 0, false), f(10, 91, true)]);
    a.run("C-x 3");
    assert_eq!(windows(&a).1, [BELOW, RIGHT]);
    assert_eq!(windows(&a).0.len(), 3);

    // A click moves the keyboard, and the wheel moves the window under it.
    let top = windows(&a).0[0].id;
    let bottom = windows(&a).0[1].id;
    a.send(Request::Focus { window: top });
    a.settle();
    assert!(windows(&a).0[0].focused);
    let before = windows(&a).0[1].first_line;
    a.send(Request::Scroll {
        lines: -5,
        offset: 0,
        window: Some(bottom),
    });
    a.settle();
    assert!(windows(&a).0[0].focused);
    assert_eq!(windows(&a).0[1].first_line, before - 5);
    // Numbers no window has are ignored.
    a.send(Request::Focus { window: 9999 });
    a.settle();
    assert!(windows(&a).0[0].focused);

    // Fewer lines are shared again.
    a.send(Request::Resize { rows: 11 });
    a.settle();
    let rows: Vec<u32> = windows(&a).0.iter().map(|window| window.rows).collect();
    assert_eq!(rows, [5, 5, 5]);

    a.run("C-x 0");
    assert_eq!(windows(&a).0.len(), 2);
    assert_eq!(windows(&a).1, [RIGHT]);
    a.run("C-x 1");
    assert_eq!(shown(&a).len(), 1);
    assert_eq!(shown(&a)[0].1, 11);
    a.press("C-x 0");
    a.hear("This is the only window");
}

#[test]
fn a_dragged_division_moves_and_balancing_takes_it_back() {
    let server = server();
    let mut a = drawing_splits(&server);
    a.send(Request::Resize { rows: 21 });
    a.run("C-x 2 C-x 3");
    let rows = |client: &TestClient| -> Vec<u32> {
        windows(client).0.iter().map(|window| window.rows).collect()
    };
    let ids: Vec<u64> = windows(&a).0.iter().map(|window| window.id).collect();
    assert_eq!(rows(&a), [10, 10, 10]);
    // The division is named by the first window after it.
    let drag = |client: &mut TestClient, window, share| {
        let fine = None;
        client.send(Request::Divide {
            window,
            share,
            fine,
        });
        client.settle();
    };
    drag(&mut a, ids[2], 25);
    assert_eq!(rows(&a), [15, 15, 5]);
    // The one between the two side by side is its own.
    drag(&mut a, ids[1], 30);
    assert_eq!(rows(&a), [15, 15, 5]);
    // However far it is dragged, each part keeps some.
    drag(&mut a, ids[2], 99);
    assert_eq!(rows(&a), [2, 2, 18]);
    drag(&mut a, ids[2], 0);
    assert_eq!(rows(&a), [18, 18, 2]);
    // No division comes before the first window.
    drag(&mut a, ids[0], 40);
    drag(&mut a, 9999, 40);
    assert_eq!(rows(&a), [18, 18, 2]);
    a.run("C-x +");
    assert_eq!(rows(&a), [10, 10, 10]);
}

#[test]
fn another_window_shows_a_buffer_and_loses_it_when_it_is_killed() {
    let d = Directory::new();
    let path = d.file("f", "text\n");
    let server = server();
    let mut a = drawing_splits(&server);
    a.send(Request::Resize { rows: 20 });
    a.run("C-x 2 C-x o");
    let names = |a: &TestClient| -> Vec<(String, bool)> {
        shown(a).into_iter().map(|w| (w.0, w.3)).collect()
    };
    let named = |name: &str, focused| (name.to_owned(), focused);
    assert_eq!(
        names(&a),
        [named("*scratch*", false), named("*scratch*", true)]
    );
    a.show(&path);
    assert_eq!(names(&a), [named("*scratch*", false), named("f", true)]);

    // Both showing the file, killing it has each show something else.
    a.run("C-x o C-x b f M-RET");
    assert_eq!(names(&a), [named("f", true), named("f", false)]);
    a.run("C-x k RET");
    assert!(
        shown(&a).iter().all(|window| window.0 != "f"),
        "{:?}",
        shown(&a)
    );
}

#[test]
fn a_client_that_draws_no_splits_is_sent_the_focused_window() {
    let server = server();
    let mut a = TestClient::new(&server);
    a.send(Request::Resize { rows: 20 });
    a.run("C-x 2 C-x o");
    let root = &a.view.as_ref().unwrap().root;
    let Element::Window(window) = root else {
        panic!("{root:?}");
    };
    assert!(window.focused);
    assert_eq!(window.rows, 9);
}

#[test]
fn a_window_too_short_to_split_says_so() {
    let server = server();
    let mut a = drawing_splits(&server);
    a.send(Request::Resize { rows: 4 });
    a.press("C-x 2");
    a.hear("This window is too small to split");
    assert_eq!(windows(&a).0.len(), 1);
}

/// Windows side by side each show all the lines there are room for, so many of
/// them are sent shorter parts of long lines, to fit one message.
#[test]
fn many_windows_of_long_lines_fit_in_a_message() {
    let d = Directory::new();
    let lines = format!("{}\n", "x".repeat(5000)).repeat(1100);
    let path = d.file("f", &lines);
    let server = server();
    let mut a = drawing_splits(&server);
    a.show(&path);
    a.run(&["C-x 3"; 15].join(" "));
    a.send(Request::Resize { rows: 1000 });
    a.settle();
    let (all, _) = windows(&a);
    assert_eq!(all.len(), 16);
    for window in &all {
        assert_eq!(window.lines.len(), 1000);
        assert!(window.lines.iter().take(999).all(|line| line.cut));
        assert!(window.lines[0].text.len() >= 200);
    }
    // One window again is sent as much as ever.
    a.run("C-x 1");
    assert_eq!(a.window().lines[0].text.len(), vyne_server::LINE_BYTES);
}

#[test]
fn a_file_s_syntax_is_parsed_beside_typing_and_sent_as_faces() {
    let d = Directory::new();
    let path = d.file("a.rs", "// é\nfn a() {}\n");
    let init = d.file(
        "init.scm",
        "(set-face! 'syntax.keyword 'foreground \"#ff0000\")
         (syntax-query! 'rust 'highlights \"(function_item name: (identifier) @mine.name)\")
         (set-face! 'syntax.mine 'foreground \"#00ff00\")",
    );
    let options = Options {
        init: Some(init.into()),
        spawn: Arc::new(Silent),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    a.show(&path);
    let faces = |client: &TestClient| -> Vec<(u64, u64, String)> {
        let found = client.window().font_lock.iter();
        found
            .map(|found| (found.start.line, found.start.column, found.face.clone()))
            .collect()
    };
    let keyword = |line| (line, 0, "keyword".to_owned());
    a.until(|a| faces(a).contains(&keyword(1)));
    assert!(faces(&a).contains(&(0, 0, "comment".to_owned())));
    // The user's faces for a capture's name lie over Vyne's own.
    let at = |face: &str| {
        faces(&a)
            .iter()
            .position(|found| *found == (1, 0, face.to_owned()))
    };
    assert!(at("keyword") < at("syntax.keyword"));
    assert!(faces(&a).contains(&(1, 3, "syntax.mine".to_owned())));
    // A line typed above moves it along.
    a.run("RET");
    a.until(|a| faces(a).contains(&keyword(2)));
    // The preview of a symbol is in the same colours.
    a.run("M-g i");
    a.until(|a| {
        let prompt = a.view.as_ref().and_then(|view| view.prompt.as_ref());
        prompt.is_some_and(|prompt| {
            let fn_keyword = prompt
                .preview_faces
                .iter()
                .any(|found| found.face == "keyword" && (found.start, found.end) == (0, 2));
            prompt.preview.starts_with("fn a") && fn_keyword
        })
    });
}

#[test]
fn folded_lines_are_left_out_and_those_after_them_still_coloured() {
    let d = Directory::new();
    let body = "    one();\n".repeat(5000);
    let path = d.file("a.rs", &format!("fn a() {{\n{body}}}\nfn b() {{}}\n"));
    let server = server();
    let mut a = TestClient::new(&server);
    a.show(&path);
    let keyword = |a: &TestClient, line| {
        let mut found = a.window().font_lock.iter();
        found.any(|found| found.face == "keyword" && found.start.line == line)
    };
    a.until(|a| keyword(a, 0));
    a.run("C-c @ C-c");
    a.until(|a| a.window().lines[0].folded == 5000 && keyword(a, 5002));
    let shown = &a.window().lines;
    assert_eq!(shown[0].text, "fn a() {");
    assert_eq!(
        (shown[1].text.as_str(), shown[2].text.as_str()),
        ("}", "fn b() {}")
    );
}
