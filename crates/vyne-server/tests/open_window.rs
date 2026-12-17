//! A request for a window goes to a connected window process (M32).

use crate::common;

use std::time::Duration;

use common::{TestClient, server, stream};
use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage, WindowKind};

const WAIT: Duration = Duration::from_secs(5);

fn ask(control: &mut TestClient, path: Option<&str>, session: Option<u64>) -> String {
    ask_for(control, path, session, WindowKind::Editor)
}

fn ask_for(
    control: &mut TestClient,
    path: Option<&str>,
    session: Option<u64>,
    kind: WindowKind,
) -> String {
    control.said.clear();
    control.send(Request::OpenWindow {
        path: path.map(str::to_owned),
        session,
        kind,
    });
    control.until(|client| !client.said.is_empty());
    control.said[0].clone()
}

#[test]
fn a_window_process_is_asked_to_open_a_window_and_the_asker_is_told() {
    let server = server();
    let mut control = TestClient::attach(&server, Attach::Control).unwrap();

    // Nobody to ask, and a client that does not open windows is not asked.
    assert!(ask(&mut control, None, None).contains("no window process"));
    let _plain = TestClient::new(&server);
    assert!(ask(&mut control, None, None).contains("no window process"));

    let declared = Capabilities {
        open_windows: true,
        ..Capabilities::default()
    };
    let mut windows = Client::greet(stream(&server), Attach::New, declared).unwrap();
    assert_eq!(
        ask(&mut control, Some("/tmp/f"), Some(7)),
        "window requested"
    );
    loop {
        if let ServerMessage::OpenWindow {
            path,
            session,
            kind,
        } = windows.receive(WAIT).unwrap()
        {
            assert_eq!((path.as_deref(), session), (Some("/tmp/f"), Some(7)));
            assert_eq!(kind, WindowKind::Editor);
            break;
        }
    }

    // The board, with no session of a window to show it in, is asked of the window process.
    let board = WindowKind::Board {
        project: Some("p1".to_owned()),
        goal: Some("restore".to_owned()),
    };
    assert_eq!(
        ask_for(&mut control, None, None, board.clone()),
        "window requested"
    );
    loop {
        if let ServerMessage::OpenWindow { kind, .. } = windows.receive(WAIT).unwrap() {
            assert_eq!(kind, board);
            break;
        }
    }

    // Asked to show it in an open window only (what `vyne board` asks after starting a
    // window, which opens its own), it is refused and no second window is asked for.
    let only_shown = ask_for(&mut control, None, Some(0), board);
    assert!(only_shown.contains("no window shows it"), "{only_shown}");
    while let Ok(message) = windows.receive(Duration::from_millis(300)) {
        assert!(!matches!(message, ServerMessage::OpenWindow { .. }));
    }

    // A path that is not absolute is refused, and nothing is passed on.
    assert!(ask(&mut control, Some("f"), None).contains("absolute"));
}

// Needs the Board: `cargo test -p vyne-server --features board`.
#[cfg(feature = "board")]
#[test]
fn the_board_is_shown_in_a_session_of_a_window_when_one_is_open() {
    let server = server();
    let mut control = TestClient::attach(&server, Attach::Control).unwrap();
    // A session of the window, which draws scaled faces; no window process is asked.
    let declared = Capabilities {
        scaled_faces: true,
        ..Capabilities::default()
    };
    let mut window = TestClient::declaring(&server, Attach::New, declared).unwrap();
    window.settle();
    let board = WindowKind::Board {
        project: None,
        goal: None,
    };
    assert_eq!(ask_for(&mut control, None, None, board), "board shown");
    window.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|_| client.window().name == "*board: goals*")
    });
}
