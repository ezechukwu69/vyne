//! Kills and yanks as they reach the clipboard of a client that has one.

use crate::common;

use common::*;
use vyne_protocol::*;

fn with_clipboard(server: &vyne_server::Server) -> TestClient {
    let capabilities = Capabilities {
        clipboard: true,
        ..Capabilities::default()
    };
    TestClient::declaring(server, Attach::New, capabilities).unwrap()
}

/// Presses `C-y` and gives the number the server asks for the clipboard by.
fn yank(client: &mut TestClient) -> u64 {
    client.press("C-y");
    client.until(|client| !client.clipboard.is_empty());
    match client.clipboard.remove(0) {
        ServerMessage::ReadClipboard { id } => id,
        other => panic!("{other:?}"),
    }
}

fn answer(client: &mut TestClient, id: u64, text: Option<&str>) {
    let text = text.map(str::to_owned);
    client.send(Request::Clipboard { id, text });
    client.settle();
}

#[test]
fn what_is_killed_goes_to_the_clipboard_and_a_yank_takes_what_it_holds() {
    let server = server();
    let mut a = with_clipboard(&server);
    a.run("o n e C-a C-k");
    a.until(|a| !a.clipboard.is_empty());
    let sent = ServerMessage::SetClipboard {
        text: "one".to_owned(),
    };
    assert_eq!(a.clipboard.remove(0), sent);

    // Something else was copied outside the editor. What is typed meanwhile waits.
    let id = yank(&mut a);
    a.press("!");
    answer(&mut a, id, Some("two\nthree"));
    assert_eq!(a.text(), "two\nthree!");
    // It is now the latest kill, behind it the editor's own.
    a.run("RET");
    let id = yank(&mut a);
    answer(&mut a, id, Some("two\nthree"));
    a.run("M-y");
    assert_eq!(a.text(), "two\nthree!\none");
    assert_eq!(a.clipboard, []);
}

#[test]
fn a_yank_goes_on_without_a_clipboard_that_cannot_be_read_or_does_not_answer() {
    let server = server();
    let mut a = with_clipboard(&server);
    a.run("o n e C-a C-k");
    a.clipboard.clear();

    let id = yank(&mut a);
    answer(&mut a, id, None);
    a.hear("yanking what was killed here");
    assert_eq!(a.text(), "one");

    let late = yank(&mut a);
    a.hear("did not answer");
    a.settle();
    assert_eq!(a.text(), "oneone");
    // An answer that comes too late says nothing.
    answer(&mut a, late, Some("late"));
    assert_eq!(a.text(), "oneone");

    // Waiting can be given up.
    let given_up = yank(&mut a);
    a.run("C-g");
    a.hear("Quit");
    answer(&mut a, given_up, Some("late"));
    a.run("x");
    assert_eq!(a.text(), "oneonex");
}

#[test]
fn a_client_without_a_clipboard_and_a_user_who_wants_none_are_asked_nothing() {
    let server = server();
    let mut plain = TestClient::new(&server);
    plain.run("o n e C-a C-k C-y");
    assert_eq!(plain.text(), "one");
    assert_eq!(plain.clipboard, []);

    let mut a = with_clipboard(&server);
    a.run("M-: ( s e t - s e t t i n g ! SPC ' c l i p b o a r d SPC # f ) RET");
    a.run("M-> C-a C-k C-y");
    assert_eq!(a.clipboard, []);
}

#[test]
fn the_list_of_kills_begins_with_what_was_copied_elsewhere() {
    let server = server();
    let mut a = with_clipboard(&server);
    a.run("o n e C-a C-k");
    a.clipboard.clear();
    // M-y after a kill, not a yank, asks the clipboard and then which to insert.
    a.press("M-y");
    a.until(|a| !a.clipboard.is_empty());
    let id = match a.clipboard.remove(0) {
        ServerMessage::ReadClipboard { id } => id,
        other => panic!("{other:?}"),
    };
    answer(&mut a, id, Some("outside"));
    a.until(|a| a.view.as_ref().unwrap().prompt.is_some());
    // The answer is taken without asking again.
    a.press("RET");
    a.until(|a| a.text() == "outside");
    server.stop().unwrap();
}

#[test]
fn a_pasted_image_is_kept_under_the_state_directory_and_said_to_go_nowhere_here() {
    let server = server();
    let mut a = TestClient::new(&server);
    // A client sends a picture only to a server that says it takes one.
    assert!(a.client.accepts().iter().any(|name| name == "image"));
    a.send(Request::Image {
        bytes: vec![1, 2, 3],
        extension: "png".to_owned(),
    });
    a.hear("Nothing here takes a pasted image");
    let pasted = vyne_core::state_directory().unwrap().join("pasted");
    let kept = std::fs::read_dir(&pasted)
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| std::fs::read(entry.path()).is_ok_and(|bytes| bytes == [1, 2, 3]));
    assert!(kept, "{pasted:?}");
    // What is not a picture is refused.
    a.send(Request::Image {
        bytes: vec![1],
        extension: "sh".to_owned(),
    });
    a.hear("not a picture to paste: sh");
}
