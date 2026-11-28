//! The wire format: what is sent arrives, and nothing else does harm.

use std::io::Cursor;
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::Duration;

use vyne_protocol::*;

fn requests() -> Vec<Request> {
    let hello = |attach| {
        Request::Hello(Hello {
            version: VERSION,
            attach,
            capabilities: Capabilities {
                elements: vec!["panel".to_owned()],
            },
        })
    };
    vec![
        hello(Attach::New),
        hello(Attach::Session(u64::MAX)),
        hello(Attach::Control),
        Request::Key { key: "C-x".into() },
        Request::Text {
            text: "é\r\n\0 text".into(),
        },
        Request::Command {
            name: "undo".into(),
        },
        Request::Open {
            path: "/a b/c".into(),
        },
        Request::Resize { rows: u32::MAX },
        Request::Scroll { lines: i64::MIN },
        Request::Detach,
        Request::End,
        Request::Shutdown { force: true },
    ]
}

fn messages() -> Vec<ServerMessage> {
    let at = |line, column| Position { line, column };
    let window = TextWindow {
        buffer: 3,
        name: "f".into(),
        modified: true,
        revision: 9,
        first_line: 4,
        line_count: 100,
        lines: vec![Line {
            start: 5,
            text: "line".into(),
            cut: true,
        }],
        cursor: at(4, 6),
        selections: vec![Selected {
            anchor: at(4, 5),
            head: at(4, 6),
            primary: true,
        }],
    };
    let reasons = [
        CloseReason::Detached,
        CloseReason::Replaced,
        CloseReason::Ended,
        CloseReason::Stopping,
        CloseReason::Refused("no".into()),
    ];
    let mut messages = vec![
        ServerMessage::Welcome {
            version: VERSION,
            session: 2,
        },
        ServerMessage::View(Box::new(View {
            seen: 7,
            root: Element::Window(window),
            running: Some("slow".into()),
            keys: "C-x".into(),
            message: Some("Quit".into()),
            opening: Some("/f".into()),
            prompt: Some(Prompt {
                label: "M-x ".into(),
                input: "un".into(),
                cursor: 2,
                candidates: vec![Candidate {
                    text: "undo".into(),
                    note: "Undo.".into(),
                }],
                first: 0,
                selected: Some(0),
                matches: 1,
                loading: false,
            }),
        })),
        ServerMessage::Message { text: "hi".into() },
        ServerMessage::Error {
            seq: Some(1),
            text: "bad".into(),
        },
        ServerMessage::Error {
            seq: None,
            text: String::new(),
        },
    ];
    messages.extend(reasons.map(|reason| ServerMessage::Closed { reason }));
    messages
}

#[test]
fn every_message_arrives_as_sent() {
    let mut stream = Vec::new();
    let frames: Vec<ClientFrame> = requests()
        .into_iter()
        .zip(1..)
        .map(|(request, seq)| ClientFrame { seq, request })
        .collect();
    for frame in &frames {
        write_frame(&mut stream, frame).unwrap();
    }
    for message in messages() {
        write_frame(&mut stream, &message).unwrap();
    }
    let mut stream = Cursor::new(stream);
    let mut next = || read_frame(&mut stream).unwrap().unwrap();
    for frame in &frames {
        assert_eq!(&decode::<ClientFrame>(&next()).unwrap(), frame);
    }
    for message in messages() {
        assert_eq!(decode::<ServerMessage>(&next()).unwrap(), message);
    }
    assert!(read_frame(&mut stream).unwrap().is_none());
}

/// A peer of a later version may add fields, which are passed over.
#[test]
fn unknown_fields_are_passed_over_and_unknown_requests_refused() {
    #[derive(serde::Serialize)]
    struct Later {
        seq: u64,
        added: Vec<u32>,
        request: LaterRequest,
    }
    #[derive(serde::Serialize)]
    enum LaterRequest {
        Key { key: &'static str, held: bool },
        Dance { steps: u32 },
    }
    let known = encode(&Later {
        seq: 1,
        added: vec![1, 2],
        request: LaterRequest::Key {
            key: "a",
            held: true,
        },
    })
    .unwrap();
    let frame: ClientFrame = decode(&known).unwrap();
    assert_eq!(frame.request, Request::Key { key: "a".into() });

    let unknown = encode(&Later {
        seq: 2,
        added: Vec::new(),
        request: LaterRequest::Dance { steps: 3 },
    })
    .unwrap();
    assert!(matches!(
        decode::<ClientFrame>(&unknown),
        Err(FrameError::Unreadable(_))
    ));
}

#[test]
fn broken_frames_are_errors() {
    let read = |bytes: &[u8]| read_frame(&mut Cursor::new(bytes.to_vec()));
    assert!(read(&[]).unwrap().is_none());
    // Cut off in the length, and in the message.
    for broken in [&[1][..], &[1, 0, 0], &[2, 0, 0, 0, 7]] {
        assert!(matches!(read(broken), Err(FrameError::Io(_))), "{broken:?}");
    }
    let too_long = (MAX_FRAME as u32 + 1).to_le_bytes();
    assert!(matches!(read(&too_long), Err(FrameError::TooLong(_))));
    // The longest allowed is read, and a length promising it costs nothing.
    let mut longest = (MAX_FRAME as u32).to_le_bytes().to_vec();
    assert!(matches!(read(&longest), Err(FrameError::Io(_))));
    longest.resize(4 + MAX_FRAME, 0);
    assert_eq!(read(&longest).unwrap().unwrap().len(), MAX_FRAME);

    let text = "x".repeat(MAX_FRAME);
    let request = Request::Text { text };
    assert!(matches!(encode(&request), Err(FrameError::TooLong(_))));

    let mut followed = encode(&Request::Detach).unwrap();
    followed.push(0);
    assert!(decode::<Request>(&followed).is_err());
}

/// Nesting that would overflow a stack, and lengths far beyond the bytes sent.
#[test]
fn hostile_shapes_are_refused() {
    // A frame with an unknown field holding arrays inside arrays.
    let mut deep = vec![0x83, 0xa5];
    deep.extend_from_slice(b"extra");
    deep.extend(std::iter::repeat_n(0x91, 1_000_000));
    deep.push(0xc0);
    assert!(decode::<ClientFrame>(&deep).is_err());
    // An array, a map, a string and bytes that claim four billion items.
    for marker in [0xdd, 0xdf, 0xdb, 0xc6] {
        let mut huge = vec![0x81, 0xa5];
        huge.extend_from_slice(b"extra");
        huge.extend_from_slice(&[marker, 0xff, 0xff, 0xff, 0xff, 1, 2, 3]);
        assert!(decode::<ClientFrame>(&huge).is_err(), "{marker:x}");
        let mut named = vec![0x82, 0xa3];
        named.extend_from_slice(b"seq");
        named.extend_from_slice(&[1, 0xa7]);
        named.extend_from_slice(b"request");
        named.extend_from_slice(&[marker, 0xff, 0xff, 0xff, 0xff, 1, 2, 3]);
        assert!(decode::<ClientFrame>(&named).is_err(), "{marker:x}");
    }
}

/// A small xorshift generator, so that failures can be repeated from their seed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// Damaged messages are read as some message or refused, and never panic.
#[test]
fn damaged_messages_do_no_harm() {
    let sound: Vec<Vec<u8>> = requests()
        .into_iter()
        .map(|request| encode(&ClientFrame { seq: 1, request }).unwrap())
        .collect();
    let (mut accepted, mut refused) = (0, 0);
    for seed in 1..=20_000_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut bytes = sound[rng.below(sound.len())].clone();
        for _ in 0..1 + rng.below(6) {
            if bytes.is_empty() {
                break;
            }
            let at = rng.below(bytes.len());
            match rng.below(4) {
                0 => bytes[at] = rng.below(256) as u8,
                1 => bytes.truncate(at),
                2 => bytes.insert(at, rng.below(256) as u8),
                _ => {
                    let end = at + rng.below(bytes.len() - at);
                    let copy = bytes[at..end].to_vec();
                    bytes.splice(at..at, copy);
                }
            }
        }
        match decode::<ClientFrame>(&bytes) {
            Ok(_) => accepted += 1,
            Err(_) => refused += 1,
        }
        let _ = decode::<ServerMessage>(&bytes);
    }
    assert!(accepted > 100 && refused > 5000, "{accepted} {refused}");
}

#[test]
fn a_client_greets_before_anything_else() {
    let serve = |answer: ServerMessage| {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let bytes = read_frame(&mut theirs).unwrap().unwrap();
            let hello: ClientFrame = decode(&bytes).unwrap();
            write_frame(&mut theirs, &answer).unwrap();
            (theirs, hello)
        });
        let client = Client::greet(ours, Attach::Session(4), Capabilities::default());
        let (theirs, hello) = server.join().unwrap();
        (client, theirs, hello)
    };

    let (client, mut theirs, hello) = serve(ServerMessage::Welcome {
        version: VERSION,
        session: 4,
    });
    let mut client = client.unwrap();
    assert_eq!(client.session(), 4);
    assert_eq!(hello.seq, 1);
    assert!(
        matches!(hello.request, Request::Hello(h) if h.version == VERSION && h.attach == Attach::Session(4))
    );
    assert_eq!(client.send(Request::Detach).unwrap(), 2);
    assert!(matches!(
        client.receive(Duration::from_millis(10)),
        Err(ClientError::TimedOut)
    ));
    // Dropping the client closes the connection.
    read_frame(&mut theirs).unwrap().unwrap();
    drop(client);
    assert!(read_frame(&mut theirs).unwrap().is_none());

    let reason = CloseReason::Refused("full".into());
    let (client, theirs, _) = serve(ServerMessage::Closed {
        reason: reason.clone(),
    });
    assert!(matches!(client, Err(ClientError::Refused(r)) if r == reason));
    drop(theirs);

    let (client, theirs, _) = serve(ServerMessage::Message { text: "?".into() });
    assert!(matches!(client, Err(ClientError::Unexpected(_))));
    drop(theirs);

    let (ours, theirs) = UnixStream::pair().unwrap();
    let server = thread::spawn(move || drop(theirs));
    server.join().unwrap();
    assert!(Client::greet(ours, Attach::New, Capabilities::default()).is_err());
}
