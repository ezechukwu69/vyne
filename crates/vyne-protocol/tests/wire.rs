//! The wire format: what is sent arrives, and nothing else does harm.

use std::collections::BTreeMap;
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
                versions: BTreeMap::from([("split".to_owned(), u32::MAX)]),
                style: true,
                clipboard: true,
                open_windows: true,
                scaled_faces: true,
            },
            pid: Some(42),
            directory: Some("/home/me/project".to_owned()),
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
        Request::Clipboard {
            id: u64::MAX,
            text: Some("é\r\n".into()),
        },
        Request::Clipboard { id: 0, text: None },
        Request::Command {
            name: "undo".into(),
        },
        Request::Open {
            path: "/a b/c".into(),
        },
        Request::Resize { rows: u32::MAX },
        Request::Advances {
            fonts: vec![FontAdvances {
                family: "Helvetica".into(),
                bold: true,
                weight: Some(300),
                italic: false,
                advances: vec![0, u16::MAX],
            }],
        },
        Request::Columns {
            window: u64::MAX,
            columns: u32::MAX,
            margin: u32::MAX,
        },
        Request::Width { columns: u32::MAX },
        Request::Scroll {
            lines: i64::MIN,
            offset: u16::MAX,
            window: Some(u64::MAX),
        },
        Request::Divide {
            window: u64::MAX,
            share: u8::MAX,
            fine: Some(u16::MAX),
        },
        Request::Focus { window: u64::MAX },
        Request::Float {
            window: u64::MAX,
            width: Some(u16::MAX),
            height: None,
        },
        Request::SwitchWorkspace { workspace: 3 },
        Request::Choose {
            number: u64::MAX,
            text: "é".to_owned(),
        },
        Request::Detach,
        Request::End,
        Request::Shutdown { force: true },
        Request::OpenWindow {
            path: Some("/é".to_owned()),
            session: Some(u64::MAX),
            kind: WindowKind::Editor,
        },
        Request::OpenWindow {
            path: None,
            session: None,
            kind: WindowKind::Board {
                project: Some("é".to_owned()),
                goal: Some("restore".to_owned()),
            },
        },
    ]
}

fn messages() -> Vec<ServerMessage> {
    let at = |line, column| Position { line, column };
    let window = TextWindow {
        surface: None,
        terminal: None,
        id: 0,
        rows: 0,
        buffer: 3,
        name: "f".into(),
        modified: true,
        revision: 9,
        first_line: 4,
        line_count: 100,
        lines: vec![
            Line {
                start: 5,
                text: "line".into(),
                cut: true,
                continues: false,
                folded: 0,
                indent: 0,
            },
            Line {
                start: 9,
                text: "more".into(),
                cut: false,
                continues: true,
                folded: 0,
                indent: 0,
            },
        ],
        cursor: at(4, 6),
        selections: vec![Selected {
            anchor: at(4, 5),
            head: at(4, 6),
            primary: true,
        }],
        selected: 1,
        focused: true,
        offset: u16::MAX,
        modes: vec!["Scheme".into()],
        status: Vec::new(),
        tabs: Vec::new(),
        tab_status: vec![segment()],
        font_lock: vec![Highlight {
            start: at(4, 0),
            end: at(4, 2),
            face: "keyword".into(),
        }],
        signs: Vec::new(),
        changes: vec![LineChange {
            line: 4,
            kind: "added".into(),
            face: "git-added".into(),
        }],
        notes: Vec::new(),
        conceals: Vec::new(),
        popup: None,
        settings: BTreeMap::from([("line-numbers".into(), Value::Text("off".into()))]),
        highlights: vec![Highlight {
            start: at(4, 5),
            end: at(4, 6),
            face: "isearch".into(),
        }],
    };
    let reasons = [
        CloseReason::Detached,
        CloseReason::Replaced,
        CloseReason::Ended,
        CloseReason::Stopping,
        CloseReason::Refused("no".into()),
    ];
    let face = Face {
        foreground: Some(0xff_ffff),
        background: Some(0),
        bold: true,
        italic: true,
        weight: Some(300),
        scale: Some(130),
        family: Some("Helvetica".into()),
        underline: true,
        strikethrough: true,
    };
    let theme = Theme {
        name: "mine".into(),
        faces: BTreeMap::from([("text".into(), face), ("bg".into(), Face::default())]),
    };
    let style = Style {
        light: Some(theme.clone()),
        dark: None,
        settings: BTreeMap::from([("font-size".into(), Value::Integer(14))]),
    };
    let mut messages = vec![
        ServerMessage::Style(Box::new(style)),
        ServerMessage::Welcome {
            version: VERSION,
            session: 2,
            accepts: vec!["ui".into()],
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
                narrowed: 0,
                candidates: vec![Candidate {
                    text: "undo".into(),
                    note: "Undo.".into(),
                    kind: "file".to_owned(),
                    key: "C-x".to_owned(),
                    group: String::new(),
                    faces: Vec::new(),
                }],
                first: 0,
                selected: Some(0),
                matches: 1,
                loading: false,
                preview: String::new(),
                preview_faces: Vec::new(),
            }),
            search: Some(Search {
                query: "é".into(),
                forward: false,
                regex: true,
                folds: true,
                wrapped: true,
                failing: true,
                pending: true,
                error: Some("no".into()),
                number: Some(1),
                total: Some(u64::MAX),
                more: true,
            }),
            documentation: Some("é".into()),
            menu: Some(Menu {
                title: "Help".into(),
                entries: vec![MenuEntry {
                    group: "Find".into(),
                    keys: "- c".into(),
                    description: "Commands only".into(),
                    value: "é".into(),
                    active: true,
                    danger: "asks first".into(),
                    off: true,
                }],
                selected: 3,
            }),
            hints: vec![KeyHint {
                key: "C-s".into(),
                command: Some("save-buffer".into()),
            }],
            workspaces: vec![Workspace {
                id: u64::MAX,
                name: "é".into(),
                current: true,
            }],
            workspace_status: vec![segment()],
            key_row: Vec::new(),
        })),
        ServerMessage::View(Box::new(viewing(Element::Node(Node {
            kind: "split".into(),
            version: 2,
            attributes: BTreeMap::from([
                ("shown".into(), Value::Bool(false)),
                ("least".into(), Value::Integer(i64::MIN)),
                ("most".into(), Value::Integer(i64::MAX)),
                (
                    "list".into(),
                    Value::List(vec![Value::Text("é".into()), Value::List(Vec::new())]),
                ),
            ]),
            children: vec![node(Vec::new())],
        })))),
        ServerMessage::Message { text: "hi".into() },
        ServerMessage::SetClipboard {
            text: "é\n".into()
        },
        ServerMessage::ReadClipboard { id: u64::MAX },
        ServerMessage::OpenWindow {
            path: Some("/é".into()),
            session: None,
            kind: WindowKind::Board {
                project: None,
                goal: None,
            },
        },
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

fn viewing(root: Element) -> View {
    View {
        seen: 1,
        root,
        running: None,
        keys: String::new(),
        message: None,
        opening: None,
        prompt: None,
        search: None,
        hints: Vec::new(),
        menu: None,
        documentation: None,
        workspaces: Vec::new(),
        workspace_status: Vec::new(),
        key_row: Vec::new(),
    }
}

fn segment() -> Segment {
    Segment {
        name: "é".into(),
        text: "é".into(),
        spans: vec![("é".into(), "é".into())],
        right: true,
        priority: u8::MAX,
        action: true,
        label: "é".into(),
    }
}

fn node(children: Vec<Element>) -> Element {
    Element::Node(Node {
        kind: "box".into(),
        version: 1,
        attributes: BTreeMap::new(),
        children,
    })
}

#[test]
fn a_greeting_may_say_less_or_more_about_what_it_draws() {
    #[derive(serde::Serialize)]
    enum Other<T> {
        Hello(T),
    }
    #[derive(serde::Serialize)]
    struct Bare {
        version: u32,
        attach: Attach,
    }
    #[derive(serde::Serialize)]
    struct Declaring<T> {
        version: u32,
        attach: Attach,
        capabilities: T,
        added: bool,
    }
    #[derive(serde::Serialize)]
    struct Earlier {
        elements: Vec<&'static str>,
    }
    #[derive(serde::Serialize)]
    struct Later {
        versions: BTreeMap<&'static str, u32>,
        added: Vec<u32>,
    }
    fn declared(hello: impl serde::Serialize) -> Capabilities {
        let bytes = encode(&Other::Hello(hello)).unwrap();
        match decode(&bytes).unwrap() {
            Request::Hello(hello) => hello.capabilities,
            other => panic!("{other:?}"),
        }
    }
    let (version, attach) = (VERSION, Attach::New);
    assert_eq!(declared(Bare { version, attach }), Capabilities::default());

    // From before kinds had versions.
    let earlier = declared(Declaring {
        version,
        attach,
        capabilities: Earlier {
            elements: vec!["panel"],
        },
        added: true,
    });
    assert!(earlier.draws("panel", 1) && !earlier.draws("panel", 2));

    let later = declared(Declaring {
        version,
        attach,
        capabilities: Later {
            versions: BTreeMap::from([("split", 2)]),
            added: vec![1],
        },
        added: true,
    });
    assert!(later.elements.is_empty());
    assert!(later.draws("split", 1) && later.draws("split", 2));
    assert!(!later.draws("split", 3) && !later.draws("panel", 1));
}

/// A node may leave out what it has none of, and a peer of a later version may add
/// to it. What it adds to the kinds of element or value cannot be read, so it must
/// send those only to a client that declared them.
#[test]
fn nodes_of_a_later_version_are_read_as_far_as_they_are_known() {
    #[derive(serde::Serialize)]
    enum Later<T> {
        Node(T),
        Surface(u32),
    }
    #[derive(serde::Serialize)]
    struct Bare {
        kind: &'static str,
        version: u32,
        added: bool,
    }
    #[derive(serde::Serialize)]
    struct Valued {
        kind: &'static str,
        version: u32,
        attributes: BTreeMap<&'static str, LaterValue>,
    }
    #[derive(serde::Serialize)]
    enum LaterValue {
        Real(f64),
    }
    let bytes = encode(&Later::Node(Bare {
        kind: "box",
        version: 1,
        added: true,
    }))
    .unwrap();
    assert_eq!(decode::<Element>(&bytes).unwrap(), node(Vec::new()));

    let value = encode(&Later::Node(Valued {
        kind: "box",
        version: 2,
        attributes: BTreeMap::from([("size", LaterValue::Real(0.5))]),
    }))
    .unwrap();
    let element = encode(&Later::<Bare>::Surface(1)).unwrap();
    for unknown in [value, element] {
        assert!(matches!(
            decode::<Element>(&unknown),
            Err(FrameError::Unreadable(_))
        ));
    }
}

/// A window from before one was marked as having the focus.
#[test]
fn a_window_need_not_say_that_it_has_the_focus() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Unmarked {
        buffer: u64,
        name: String,
        modified: bool,
        revision: u64,
        first_line: u64,
        line_count: u64,
        lines: Vec<Line>,
        cursor: Position,
        selections: Vec<Selected>,
    }
    let bytes = encode(&Unmarked {
        buffer: 1,
        name: "f".into(),
        modified: false,
        revision: 0,
        first_line: 0,
        line_count: 1,
        lines: Vec::new(),
        cursor: Position::default(),
        selections: Vec::new(),
    })
    .unwrap();
    let window = decode::<TextWindow>(&bytes).unwrap();
    assert!(!window.focused);
    // Nor, from before that, how far into its first line it starts.
    assert_eq!(window.offset, 0);
    assert_eq!(window.highlights, []);
    // Nor what font lock shows, nor settings of its own.
    assert_eq!(window.font_lock, []);
    assert!(window.settings.is_empty());
}

/// A view from before searches were told.
#[test]
fn a_view_need_not_say_what_is_searched_for() {
    #[derive(serde::Serialize)]
    struct Before {
        seen: u64,
        root: Element,
        running: Option<String>,
        keys: String,
        message: Option<String>,
        opening: Option<String>,
        prompt: Option<Prompt>,
    }
    let bytes = encode(&Before {
        seen: 1,
        root: node(Vec::new()),
        running: None,
        keys: String::new(),
        message: None,
        opening: None,
        prompt: None,
    })
    .unwrap();
    assert_eq!(decode::<View>(&bytes).unwrap(), viewing(node(Vec::new())));
}

/// A request to scroll from before it could end partway into a line.
#[test]
fn a_request_to_scroll_need_not_say_an_offset() {
    #[derive(serde::Serialize)]
    enum Whole {
        Scroll { lines: i64 },
    }
    let bytes = encode(&Whole::Scroll { lines: -3 }).unwrap();
    assert_eq!(
        decode::<Request>(&bytes).unwrap(),
        Request::Scroll {
            lines: -3,
            offset: 0,
            window: None,
        }
    );
}

/// The decoder allows 63 arrays and maps one inside another. In a view, `depth`
/// nodes with `lists` lists in the innermost take `2 * depth + 1 + lists`.
#[test]
fn the_deepest_tree_a_server_sends_can_be_read() {
    let message = |depth: usize, lists: usize| {
        let mut value = Value::Bool(true);
        for _ in 0..lists {
            value = Value::List(vec![value]);
        }
        let mut element = Element::Node(Node {
            kind: "box".into(),
            version: 1,
            attributes: BTreeMap::from([("value".into(), value)]),
            children: Vec::new(),
        });
        for _ in 1..depth {
            element = node(vec![element]);
        }
        ServerMessage::View(Box::new(viewing(element)))
    };
    let read = |message: &ServerMessage| decode::<ServerMessage>(&encode(message).unwrap());

    let deepest = message(MAX_ELEMENT_DEPTH, MAX_VALUE_DEPTH);
    assert_eq!(read(&deepest).unwrap(), deepest);
    // A window at the bottom takes less than a node with the deepest value.
    let mut window = messages()
        .into_iter()
        .find_map(|message| match message {
            ServerMessage::View(view) => view.root.focused_window().cloned(),
            _ => None,
        })
        .map(Element::Window)
        .unwrap();
    for _ in 1..MAX_ELEMENT_DEPTH {
        window = node(vec![window]);
    }
    let with_window = ServerMessage::View(Box::new(viewing(window)));
    assert_eq!(read(&with_window).unwrap(), with_window);

    // Where the decoder stops.
    assert!(read(&message(27, 8)).is_ok());
    assert!(read(&message(27, 9)).is_err());
    assert!(read(&message(28, 6)).is_ok());
    assert!(read(&message(28, 7)).is_err());
    const { assert!(2 * MAX_ELEMENT_DEPTH + 1 + MAX_VALUE_DEPTH <= 63) };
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
        accepts: vec![],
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

#[test]
fn a_line_from_a_server_that_does_not_wrap_is_a_line_of_its_own() {
    #[derive(serde::Serialize)]
    struct Earlier {
        start: u64,
        text: &'static str,
        cut: bool,
    }
    let earlier = encode(&Earlier {
        start: 0,
        text: "a",
        cut: false,
    })
    .unwrap();
    let line: Line = decode(&earlier).unwrap();
    assert!(!line.continues);
}

#[test]
fn a_surface_at_the_depth_cap_and_its_events_arrive_as_sent() {
    let mut root = Node {
        kind: "text".into(),
        version: 1,
        attributes: BTreeMap::new(),
        children: Vec::new(),
    };
    for _ in 1..MAX_SURFACE_DEPTH {
        root = Node {
            kind: "column".into(),
            version: 1,
            attributes: BTreeMap::from([("id".into(), Value::Integer(1))]),
            children: vec![Element::Node(root)],
        };
    }
    let surface = ServerMessage::Surface(Box::new(Surface {
        id: u64::MAX,
        revision: 3,
        root,
        focus: Some(1),
        pages: vec![ModelPage {
            element: 1,
            first: 0,
            total: 1,
            cursor: Some(0),
            sort: Some(1),
            descending: true,
            rows: vec![ModelRow {
                key: "é".into(),
                depth: 1,
                children: true,
                open: false,
                icon: "▸".into(),
                cells: vec![Cell {
                    text: "xy".into(),
                    face: "ui-text".into(),
                    spans: vec![
                        ("x".into(), "vc-keycap".into()),
                        ("y".into(), "ui-text".into()),
                    ],
                }],
            }],
        }],
    }));
    let bytes = encode(&surface).unwrap();
    assert_eq!(decode::<ServerMessage>(&bytes).unwrap(), surface);
    let dropped = ServerMessage::Dropped { surface: 2 };
    assert_eq!(
        decode::<ServerMessage>(&encode(&dropped).unwrap()).unwrap(),
        dropped
    );
    let event = Request::Ui {
        window: 1,
        target: UiTarget::Element {
            surface: 2,
            element: 3,
        },
        event: "activate".into(),
        value: Some(Value::Text("é".into())),
    };
    assert_eq!(decode::<Request>(&encode(&event).unwrap()).unwrap(), event);
    let click = Request::Ui {
        window: 1,
        target: UiTarget::Segment { name: "é".into() },
        event: "activate".into(),
        value: None,
    };
    assert_eq!(decode::<Request>(&encode(&click).unwrap()).unwrap(), click);
    // A welcome that says nothing of what is accepted still reads.
    #[derive(serde::Serialize)]
    enum Old {
        Welcome { version: u32, session: u64 },
    }
    let old = encode(&Old::Welcome {
        version: VERSION,
        session: 1,
    })
    .unwrap();
    assert!(matches!(
        decode::<ServerMessage>(&old).unwrap(),
        ServerMessage::Welcome { accepts, .. } if accepts.is_empty()
    ));
}

#[test]
fn a_candidate_without_faces_is_written_as_it_always_was() {
    // So a client or server of before reads it, and one of before is read.
    let plain = Candidate {
        text: "undo".into(),
        note: String::new(),
        kind: String::new(),
        key: String::new(),
        group: String::new(),
        faces: Vec::new(),
    };
    let written = rmp_serde::to_vec_named(&plain).unwrap();
    assert!(!written.windows(5).any(|key| key == b"faces"));
    assert_eq!(rmp_serde::from_slice::<Candidate>(&written).unwrap(), plain);
}
