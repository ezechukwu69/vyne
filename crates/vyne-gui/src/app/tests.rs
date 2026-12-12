//! The window's close button is the system's own, which the capture harness cannot
//! press: GPUI's test window can.

use std::fs;
use std::os::unix::net::UnixStream;

use gpui::{TestAppContext, VisualTestContext, WindowHandle};
use vyne_server::{Options, Recovery, Server};

use super::*;

fn shows(editor: &Editor, wanted: &str) -> bool {
    fn walk(element: &vyne_protocol::Element, wanted: &str) -> bool {
        match element {
            vyne_protocol::Element::Window(window) => {
                window.lines.iter().any(|line| line.text == wanted)
            }
            vyne_protocol::Element::Node(node) => {
                node.children.iter().any(|child| walk(child, wanted))
            }
        }
    }
    let view = editor.frontend.model().view.as_ref();
    view.is_some_and(|view| walk(&view.root, wanted))
}

fn asks(editor: &Editor) -> bool {
    let view = editor.frontend.model().view.as_ref();
    let prompt = view.and_then(|view| view.prompt.as_ref());
    prompt.is_some_and(|prompt| prompt.label == "notes has unsaved changes: ")
}

/// Waits for what the server has to say, which comes from another thread.
fn until(cx: &mut VisualTestContext, what: &str, met: impl Fn(&mut VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        cx.run_until_parked();
        if met(cx) {
            return;
        }
        assert!(Instant::now() < deadline, "never {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A window on a server of its own with one file, typed in and not saved.
fn unsaved(cx: &mut TestAppContext, directory: &Path) -> (Server, WindowHandle<Editor>) {
    let file = directory.join("notes");
    fs::write(&file, "old\n").unwrap();
    let server = Server::start(Options {
        quit_when_alone: true,
        scheme: Some("(set-setting! 'grammar-fetching #f)".to_owned()),
        recovery: Some(Recovery {
            directory: directory.join("recovery"),
            every: Duration::from_secs(3600),
        }),
        ..Options::default()
    })
    .unwrap();
    let (near, far) = UnixStream::pair().unwrap();
    server.connect(far).unwrap();
    let (send, incoming) = unbounded();
    let mut connection = Connection::open(near, Attach::New, capabilities(), move |message| {
        send.unbounded_send(message).is_ok()
    })
    .unwrap();
    let path = file.to_str().unwrap().to_owned();
    connection.send(Request::Open { path });
    let window = cx.add_window(|window, cx| {
        let editor = Editor::new(connection, incoming, None, true, PathBuf::new(), window, cx);
        window.focus(&editor.focus, cx);
        editor
    });
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let showing = |cx: &mut VisualTestContext, wanted: &str| {
        window
            .update(cx, |editor, _, _| shows(editor, wanted))
            .unwrap()
    };
    until(cx, "showed the file", |cx| showing(cx, "old"));
    cx.simulate_keystrokes("x");
    until(cx, "showed what was typed", |cx| showing(cx, "xold"));
    (server, window)
}

#[gpui::test]
fn the_close_button_asks_before_leaving_unsaved_files(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let directory = std::env::temp_dir().join(format!("vyne-close-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    vyne_core::keep_state_in(directory.join("state"));
    let copied = |directory: &Path| {
        let copies = fs::read_dir(directory.join("recovery"));
        copies.is_ok_and(|mut copies| copies.next().is_some())
    };
    // Each answer, what is left in the file, and whether a recovery copy is.
    for (answer, left, kept) in [
        ("s a v e enter", "xold\n", false),
        ("w i t h o u t enter", "old\n", true),
    ] {
        let directory = directory.join(left.trim());
        fs::create_dir_all(&directory).unwrap();
        let (server, window) = unsaved(cx, &directory);
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let asking =
            |cx: &mut VisualTestContext| window.update(cx, |editor, _, _| asks(editor)).unwrap();

        // The button does not close the window: the server is asked, and asks back.
        assert!(!cx.simulate_close());
        until(cx, "asked", asking);
        cx.simulate_keystrokes("s t a y enter");
        until(cx, "stayed", |cx| !asking(cx));
        assert!(!cx.windows().is_empty());

        assert!(!cx.simulate_close());
        until(cx, "asked again", asking);
        cx.simulate_keystrokes(answer);
        until(cx, "closed", |cx| cx.windows().is_empty());
        server.wait().unwrap();
        let file = fs::read_to_string(directory.join("notes")).unwrap();
        assert_eq!(file, left);
        assert_eq!(copied(&directory), kept, "{answer}");
    }
    fs::remove_dir_all(&directory).unwrap();
}
