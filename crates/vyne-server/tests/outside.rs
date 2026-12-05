//! The API for programs outside the editor (M10).

use std::os::unix::fs::PermissionsExt;

use vyne_core::outside::{grant, revoke};
use vyne_protocol::{Attach, Call, Outside, Request};

use super::common::{self, Directory, TestClient};

fn call(caller: &mut TestClient, token: Option<&str>, call: Call) -> Result<String, String> {
    let token = token.map(str::to_owned);
    caller.send(Request::Outside(Outside { token, call }));
    caller.answered = None;
    caller.until(|caller| caller.answered.is_some());
    let (ok, text) = caller.answered.take().unwrap();
    if ok { Ok(text) } else { Err(text) }
}

fn edit(old: &str, new: &str) -> Call {
    Call::Edit {
        buffer: "a.txt".to_owned(),
        old: old.to_owned(),
        new: new.to_owned(),
    }
}

#[test]
fn a_caller_edits_beside_the_user_and_does_no_more_than_it_was_granted() {
    let d = Directory::new();
    let server = common::server();
    let mut user = TestClient::new(&server);
    user.show(&d.file("a.txt", "one\ntwo\n"));
    let mut outside = TestClient::attach(&server, Attach::Control).unwrap();

    // Without a token: reading only.
    let read = Call::Read {
        buffer: "a.txt".to_owned(),
    };
    assert_eq!(
        call(&mut outside, None, read.clone()).unwrap(),
        "one\ntwo\n"
    );
    let eval = Call::Eval {
        code: "(+ 40 2)".to_owned(),
    };
    for refused in [edit("two", "2"), eval.clone()] {
        let why = call(&mut outside, None, refused).unwrap_err();
        assert!(why.contains("no permission"), "{why}");
    }
    assert!(call(&mut outside, Some("made up"), read.clone()).is_err());

    // Granted to edit: it and the user both change the buffer, and neither is lost.
    let token = grant("helper", "read edit").unwrap();
    user.run("x");
    user.until(|client| client.text().starts_with("xone"));
    call(&mut outside, Some(&token), edit("two", "TWO")).unwrap();
    user.until(|client| client.text().contains("TWO"));
    user.run("y");
    user.until(|client| client.text().starts_with("xyone\nTWO"));
    assert!(call(&mut outside, Some(&token), eval.clone()).is_err());
    let command = Call::Command {
        name: "save-buffer".to_owned(),
        answers: Vec::new(),
    };
    assert!(call(&mut outside, Some(&token), command).is_err());

    // Its edits are undone as one, and what the user typed stays.
    call(&mut outside, Some(&token), edit("one", "ONE")).unwrap();
    call(&mut outside, Some(&token), Call::Undo).unwrap();
    user.until(|client| client.text().starts_with("xyone\ntwo"));

    // Granted everything.
    let all = grant("trusted", "eval").unwrap();
    let value = call(&mut outside, Some(&all), eval).unwrap();
    assert!(value.contains("42"), "{value}");
    assert!(revoke("trusted").unwrap());
    assert!(call(&mut outside, Some(&all), read.clone()).is_err());

    // Too many calls are refused.
    let limited = (0..80).any(|_| {
        call(&mut outside, Some(&token), read.clone()).is_err_and(|why| why.contains("too many"))
    });
    assert!(limited);

    // A command line replaces what the prompt began with.
    let runner = grant("runner", "read run").unwrap();
    let line = "echo outside-$((1+1))-ran".to_owned();
    call(&mut outside, Some(&runner), Call::Process { line }).unwrap();
    let output = Call::Read {
        buffer: "*compilation*".to_owned(),
    };
    let ran = (0..40).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        call(&mut outside, None, output.clone()).is_ok_and(|text| text.contains("outside-2-ran"))
    });
    assert!(ran, "{:?}", call(&mut outside, None, output));

    // What was edited can be looked over.
    let edits = Call::Read {
        buffer: "*outside edits*".to_owned(),
    };
    let edits = call(&mut outside, None, edits).unwrap();
    assert!(
        edits.contains("== outside:helper in a.txt\n- two\n+ TWO"),
        "{edits}"
    );

    // The user grants access in the editor itself.
    user.run(
        "M-x g r a n t - o u t s i d e - a c c e s s RET h e l p e r 2 RET r e a d SPC e d i t RET",
    );
    user.hear("Granted");
    user.run("M-x l i s t - o u t s i d e - a c c e s s RET");
    user.hear("helper2: read edit");

    // What was done is written down, for the user alone.
    let log = vyne_core::state_directory().unwrap().join("outside.log");
    let written = std::fs::read_to_string(&log).unwrap();
    assert!(written.contains("\"edit\":\"a.txt\""), "{written}");
    assert!(!written.contains(&token));
    assert_eq!(
        std::fs::metadata(log).unwrap().permissions().mode() & 0o777,
        0o600
    );
    server.stop().unwrap();
}
