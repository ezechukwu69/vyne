//! Windows, as clients are sent them.

mod common;

use common::{Directory, TestClient, server};
use vyne_protocol::*;
use vyne_server::Server;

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
fn another_window_shows_a_buffer_and_loses_it_when_it_is_killed() {
    let d = Directory::new();
    let path = d.file("f", "text\n");
    let server = server();
    let mut a = drawing_splits(&server);
    a.send(Request::Resize { rows: 20 });
    a.run("C-x 4 b * m e s s a g e s * M-RET");
    let names = |a: &TestClient| -> Vec<(String, bool)> {
        shown(a).into_iter().map(|w| (w.0, w.3)).collect()
    };
    let named = |name: &str, focused| (name.to_owned(), focused);
    assert_eq!(
        names(&a),
        [named("*scratch*", false), named("*messages*", true)]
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
