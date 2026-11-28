//! The editor as a client drives it: events in, effects out.

use std::collections::BTreeMap;
use std::path::PathBuf;

use vyne_core::*;

const A: SessionId = SessionId(1);
const B: SessionId = SessionId(2);

/// An editor with one session per given user, numbered from one.
fn editor(users: &[u64]) -> Editor {
    let mut editor = Editor::new();
    for (index, &user) in users.iter().enumerate() {
        let session = SessionId(index as u64 + 1);
        let effects = editor.handle(Event::SessionStarted { session, user });
        assert!(effects.is_empty());
    }
    editor
}

/// Presses a sequence such as `C-x C-s`.
fn press(editor: &mut Editor, session: SessionId, keys: &str) -> Vec<Effect> {
    Key::sequence(keys)
        .unwrap()
        .into_iter()
        .flat_map(|key| editor.handle(Event::Key { session, key }))
        .collect()
}

/// Types text one key at a time.
fn typed(editor: &mut Editor, session: SessionId, text: &str) {
    for c in text.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            c => KeyCode::Char(c),
        };
        let key = Key::new(code);
        editor.handle(Event::Key { session, key });
    }
}

fn buffer_of(editor: &Editor, session: SessionId) -> &OpenBuffer {
    let id = editor.session(session).unwrap().window().buffer;
    editor.buffer(id).unwrap()
}

fn text(editor: &Editor, session: SessionId) -> String {
    buffer_of(editor, session).buffer().text().to_string()
}

fn selection(editor: &Editor, session: SessionId) -> Selection {
    let view = editor.session(session).unwrap().window().view;
    buffer_of(editor, session)
        .buffer()
        .selection(view)
        .unwrap()
        .clone()
}

fn cursor(editor: &Editor, session: SessionId) -> usize {
    selection(editor, session).primary().head
}

/// Gives the session's window these selections, as a client would.
fn select(editor: &mut Editor, session: SessionId, ranges: &[(usize, usize)]) {
    let window = editor.session(session).unwrap().window();
    let (view, buffer) = (window.view, window.buffer);
    let ranges = ranges
        .iter()
        .map(|&(anchor, head)| SelectionRange::new(anchor, head))
        .collect();
    let version = editor.buffer(buffer).unwrap().buffer().version();
    let transaction = Transaction {
        view: Some(view),
        selection: Some(Selection::new(ranges, 0).unwrap()),
        ..Transaction::new(version, ChangeSet::default(), Origin::user(0))
    };
    let effects = editor.handle(Event::Edit {
        buffer,
        transaction,
    });
    assert!(effects.is_empty(), "{effects:?}");
}

fn messages(effects: &[Effect]) -> Vec<(SessionId, String)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Message { session, text } => Some((*session, text.clone())),
            _ => None,
        })
        .collect()
}

fn said(effects: &[Effect], session: SessionId, text: &str) -> bool {
    messages(effects).contains(&(session, text.to_owned()))
}

/// Opens a file for a session and answers the read with `contents`.
fn open(editor: &mut Editor, session: SessionId, path: &str, contents: &str) {
    let path = PathBuf::from(path);
    let effects = editor.handle(Event::OpenFile { session, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let result = Ok(Some(decode(contents.as_bytes()).unwrap()));
    editor.handle(Event::FileRead { request, result });
}

/// The one write among the effects, as its request and the text to be written.
fn write_of(effects: &[Effect]) -> (RequestId, String) {
    let writes: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::WriteFile {
                request, snapshot, ..
            } => Some((*request, snapshot.text.to_string())),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1, "{effects:?}");
    writes[0].clone()
}

fn written(editor: &mut Editor, request: RequestId) -> Vec<Effect> {
    editor.handle(Event::FileWritten {
        request,
        result: Ok(()),
    })
}

#[test]
fn typing_is_undone_twenty_characters_at_a_time() {
    let mut e = editor(&[1]);
    typed(&mut e, A, &"x".repeat(25));
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "x".repeat(20));
    press(&mut e, A, "C-_");
    assert_eq!(text(&e, A), "");
    assert!(said(
        &press(&mut e, A, "C-x u"),
        A,
        "No further undo information"
    ));
    press(&mut e, A, "C-M-_");
    assert_eq!(text(&e, A), "x".repeat(20));
}

#[test]
fn another_command_ends_a_run_of_typing() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "ab");
    press(&mut e, A, "C-b C-f");
    typed(&mut e, A, "cd");
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "ab");
    assert_eq!(cursor(&e, A), 2);

    // So does a key that means nothing.
    typed(&mut e, A, "e");
    press(&mut e, A, "C-x z");
    typed(&mut e, A, "f");
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "abe");
}

#[test]
fn text_entered_as_a_whole_is_undone_on_its_own() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "a");
    e.handle(Event::Text {
        session: A,
        text: "pasted".into(),
    });
    typed(&mut e, A, "b");
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "apasted");
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "a");
}

#[test]
fn pasted_line_endings_match_the_file() {
    for (contents, expected) in [("a\n", "x\ny"), ("a\r\n", "x\ny"), ("a\r\nb\n", "x\r\ny")] {
        let mut e = editor(&[1]);
        open(&mut e, A, "/f", contents);
        e.handle(Event::Text {
            session: A,
            text: "x\r\ny".into(),
        });
        assert!(text(&e, A).starts_with(expected), "{contents:?}");
    }
}

#[test]
fn each_session_has_its_own_key_sequence() {
    let mut e = editor(&[1, 2]);
    assert!(press(&mut e, A, "C-x").is_empty());
    assert_eq!(e.session(A).unwrap().pending_keys().len(), 1);
    // B is not inside A's sequence.
    assert!(said(&press(&mut e, B, "C-s"), B, "C-s is undefined"));
    typed(&mut e, B, "u");
    assert_eq!(text(&e, B), "u");
    // A still is: this is C-x C-s.
    assert!(said(
        &press(&mut e, A, "C-s"),
        A,
        "*scratch* has no file to save to"
    ));
    assert!(e.session(A).unwrap().pending_keys().is_empty());
}

#[test]
fn unknown_sequences_are_reported_and_c_g_gets_out() {
    let mut e = editor(&[1]);
    assert!(said(&press(&mut e, A, "C-x z"), A, "C-x z is undefined"));
    assert_eq!(text(&e, A), "");
    assert!(said(&press(&mut e, A, "C-x C-g"), A, "Quit"));
    typed(&mut e, A, "z");
    assert_eq!(text(&e, A), "z");
    let invoked = e.handle(Event::Invoke {
        session: A,
        command: "no-such".into(),
    });
    assert!(said(&invoked, A, "no command named no-such"));
}

#[test]
fn undo_belongs_to_the_user_not_the_window() {
    let mut e = editor(&[1, 2, 1]);
    let again = SessionId(3);
    typed(&mut e, A, "one ");
    press(&mut e, B, "M->");
    typed(&mut e, B, "two");

    // The same user in another window undoes what they typed in the first.
    press(&mut e, again, "C-/");
    assert_eq!(text(&e, A), "two");
    assert!(said(
        &press(&mut e, again, "C-/"),
        again,
        "No further undo information"
    ));
}

#[test]
fn a_refused_undo_names_who_is_in_the_way() {
    let mut e = editor(&[1, 2]);
    typed(&mut e, A, "word");
    press(&mut e, B, "M-> DEL");
    assert!(said(
        &press(&mut e, A, "C-/"),
        A,
        "Cannot undo: changes by user 2 are in the way"
    ));
    assert_eq!(text(&e, A), "wor");
}

#[test]
fn commands_act_at_every_cursor() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "ab\nab\nab");
    select(&mut e, A, &[(0, 0), (3, 3), (6, 8)]);
    typed(&mut e, A, "-");
    assert_eq!(text(&e, A), "-ab\n-ab\n-");
    press(&mut e, A, "DEL");
    assert_eq!(text(&e, A), "ab\nab\n");
    assert_eq!(selection(&e, A).ranges().len(), 3);
    press(&mut e, A, "C-d");
    assert_eq!(text(&e, A), "b\nb\n");
    // Cursors that meet become one.
    select(&mut e, A, &[(1, 1), (2, 2)]);
    press(&mut e, A, "DEL");
    assert_eq!(text(&e, A), "b\n");
    assert_eq!(selection(&e, A), Selection::cursor(0));
}

#[test]
fn the_primary_cursor_stays_primary() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "ab\nab\nab");
    // The first range given is the primary one.
    select(&mut e, A, &[(6, 6), (0, 0), (3, 3)]);
    typed(&mut e, A, "--");
    assert_eq!(cursor(&e, A), 12);
    press(&mut e, A, "DEL DEL");
    assert_eq!(cursor(&e, A), 6);
}

/// Cursors can be inside one user-visible character, and their deletions overlap.
#[test]
fn deletions_that_overlap_are_joined() {
    for (key, ranges) in [("DEL", [(1, 1), (3, 3)]), ("C-d", [(0, 0), (1, 1)])] {
        let mut e = editor(&[1]);
        typed(&mut e, A, "e\u{301}x");
        select(&mut e, A, &ranges);
        let effects = press(&mut e, A, key);
        assert!(messages(&effects).is_empty(), "{effects:?}");
        assert_eq!(text(&e, A), "x", "{key}");
        assert_eq!(selection(&e, A), Selection::cursor(0), "{key}");
    }
}

#[test]
fn undo_in_another_window_moves_to_the_change() {
    let mut e = editor(&[1, 1]);
    typed(&mut e, A, "ab");
    e.handle(Event::Text {
        session: A,
        text: "cd".into(),
    });
    assert_eq!(cursor(&e, B), 0);
    press(&mut e, B, "C-/");
    assert_eq!((text(&e, B).as_str(), cursor(&e, B)), ("ab", 2));
    press(&mut e, B, "M-< C-M-_");
    assert_eq!((text(&e, B).as_str(), cursor(&e, B)), ("abcd", 4));
}

#[test]
fn moving_between_lines_keeps_the_column() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "héllo\nx\n\nworld");
    press(&mut e, A, "M-< C-f C-f C-f C-f");
    let column = |e: &Editor| {
        let text = buffer_of(e, A).buffer().text().clone();
        let at = cursor(e, A);
        let line = text.line_range(text.line_of(at));
        text.slice(line.start..at).unwrap().chars().count()
    };
    for expected in [1, 0, 4] {
        press(&mut e, A, "C-n");
        assert_eq!(column(&e), expected);
    }
    assert!(said(&press(&mut e, A, "C-n"), A, "End of buffer"));
    // Another movement forgets the column.
    press(&mut e, A, "C-b C-p C-p C-p");
    assert_eq!(column(&e), 3);
    assert!(said(&press(&mut e, A, "C-p"), A, "Beginning of buffer"));
}

#[test]
fn edges_are_reported() {
    let mut e = editor(&[1]);
    for (keys, message) in [
        ("C-b", "Beginning of buffer"),
        ("C-f", "End of buffer"),
        ("DEL", "Beginning of buffer"),
        ("C-d", "End of buffer"),
    ] {
        assert!(said(&press(&mut e, A, keys), A, message), "{keys}");
    }
}

#[test]
fn a_file_is_read_once_and_shown_to_everyone_waiting() {
    let mut e = editor(&[1, 2]);
    let path = PathBuf::from("/dir/notes.txt");
    let first = e.handle(Event::OpenFile {
        session: A,
        path: path.clone(),
    });
    let [Effect::ReadFile { request, .. }] = first[..] else {
        panic!("{first:?}");
    };
    let second = e.handle(Event::OpenFile {
        session: B,
        path: path.clone(),
    });
    assert!(second.is_empty(), "{second:?}");
    // Editing goes on while the file is read.
    typed(&mut e, A, "meanwhile");
    let result = Ok(Some(decode(b"contents").unwrap()));
    e.handle(Event::FileRead { request, result });
    for session in [A, B] {
        assert_eq!(buffer_of(&e, session).name(), "notes.txt");
        assert_eq!(text(&e, session), "contents");
        assert!(!buffer_of(&e, session).buffer().is_modified());
    }
    // Once open, it needs no further read.
    open(&mut e, A, "/other/notes.txt", "");
    assert_eq!(buffer_of(&e, A).name(), "notes.txt<2>");
    press(&mut e, B, "C-f C-f");
    let again = e.handle(Event::OpenFile { session: A, path });
    assert!(again.is_empty());
    assert_eq!(text(&e, A), "contents");
    assert_eq!(e.buffers().count(), 3);
}

#[test]
fn only_the_latest_file_asked_for_takes_the_window() {
    let mut e = editor(&[1, 2]);
    let mut requests = Vec::new();
    for path in ["/slow", "/fast"] {
        let path = PathBuf::from(path);
        let effects = e.handle(Event::OpenFile { session: A, path });
        let [Effect::ReadFile { request, .. }] = effects[..] else {
            panic!("{effects:?}");
        };
        requests.push(request);
    }
    for (request, contents) in [(requests[1], "fast"), (requests[0], "slow")] {
        let result = Ok(Some(decode(contents.as_bytes()).unwrap()));
        e.handle(Event::FileRead { request, result });
    }
    assert_eq!(text(&e, A), "fast");

    // A session that ends while waiting is forgotten.
    let path = PathBuf::from("/gone");
    let effects = e.handle(Event::OpenFile { session: B, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    e.handle(Event::SessionEnded { session: B });
    let after = e.handle(Event::FileRead {
        request,
        result: Ok(None),
    });
    assert!(matches!(after[..], [Effect::Opened { .. }]), "{after:?}");
}

#[test]
fn missing_and_unreadable_files() {
    let mut e = editor(&[1]);
    let path = PathBuf::from("/new");
    let effects = e.handle(Event::OpenFile { session: A, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let effects = e.handle(Event::FileRead {
        request,
        result: Ok(None),
    });
    assert!(said(&effects, A, "(New file)"));
    assert_eq!(buffer_of(&e, A).name(), "new");

    let path = PathBuf::from("/secret");
    let effects = e.handle(Event::OpenFile { session: A, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let effects = e.handle(Event::FileRead {
        request,
        result: Err("permission denied".into()),
    });
    assert!(said(&effects, A, "cannot open /secret: permission denied"));
    assert_eq!(buffer_of(&e, A).name(), "new");
}

#[test]
fn saving_marks_what_was_written() {
    let mut e = editor(&[1]);
    open(&mut e, A, "/f", "a\r\n");
    let unchanged = press(&mut e, A, "C-x C-s");
    assert!(said(&unchanged, A, "(No changes need to be saved)"));

    typed(&mut e, A, "1");
    let effects = press(&mut e, A, "C-x C-s");
    let Effect::WriteFile { path, format, .. } = &effects[0] else {
        panic!("{effects:?}");
    };
    assert_eq!(path, &PathBuf::from("/f"));
    assert_eq!(format.line_ending, LineEnding::CrLf);
    let (request, contents) = write_of(&effects);
    assert_eq!(contents, "1a\n");

    // Typing continues while the file is written.
    typed(&mut e, A, "2");
    assert!(said(&written(&mut e, request), A, "Wrote /f"));
    assert!(buffer_of(&e, A).buffer().is_modified());
    press(&mut e, A, "C-/");
    assert!(!buffer_of(&e, A).buffer().is_modified());
}

#[test]
fn writes_of_one_file_never_overlap() {
    let mut e = editor(&[1, 2]);
    open(&mut e, A, "/f", "");
    typed(&mut e, A, "1");
    let (first, _) = write_of(&press(&mut e, A, "C-x C-s"));
    typed(&mut e, A, "2");
    // Asked again while writing: nothing starts yet.
    assert!(press(&mut e, A, "C-x C-s").is_empty());
    typed(&mut e, A, "3");
    let effects = written(&mut e, first);
    let (second, contents) = write_of(&effects);
    assert_eq!(contents, "123");
    assert!(buffer_of(&e, A).buffer().is_modified());
    written(&mut e, second);
    assert!(!buffer_of(&e, A).buffer().is_modified());

    // Nothing more to write if the first write already had everything.
    typed(&mut e, A, "4");
    let (third, _) = write_of(&press(&mut e, A, "C-x C-s"));
    press(&mut e, A, "C-x C-s");
    let effects = written(&mut e, third);
    assert_eq!(effects.len(), 1, "{effects:?}");
}

#[test]
fn a_failed_write_leaves_the_buffer_modified() {
    let mut e = editor(&[1]);
    open(&mut e, A, "/f", "");
    typed(&mut e, A, "1");
    let (request, _) = write_of(&press(&mut e, A, "C-x C-s"));
    let effects = e.handle(Event::FileWritten {
        request,
        result: Err("disk full".into()),
    });
    assert!(said(&effects, A, "cannot write /f: disk full"));
    assert!(buffer_of(&e, A).buffer().is_modified());
    write_of(&press(&mut e, A, "C-x C-s"));
}

#[test]
fn outside_changes_are_rebased_or_rejected() {
    let mut e = editor(&[1]);
    typed(&mut e, A, "hello");
    let id = e.session(A).unwrap().window().buffer;
    let seen = e.buffer(id).unwrap().buffer().version();
    let agent = Origin::from(Author::Agent("helper".into()));
    typed(&mut e, A, "!");

    let effects = e.handle(Event::Edit {
        buffer: id,
        transaction: Transaction::new(seen, ChangeSet::insert(0, "> "), agent.clone()),
    });
    assert!(
        matches!(&effects[..], [Effect::Changed { buffer, .. }] if *buffer == id),
        "{effects:?}"
    );
    assert_eq!(text(&e, A), "> hello!");
    assert_eq!(cursor(&e, A), 8);

    // The user changes the text the agent is about to replace.
    let seen = e.buffer(id).unwrap().buffer().version();
    typed(&mut e, A, "?");
    press(&mut e, A, "C-b C-b DEL C-e DEL");
    let stale = Transaction::new(seen, ChangeSet::replace(2..8, "HELLO!").unwrap(), agent);
    let effects = e.handle(Event::Edit {
        buffer: id,
        transaction: stale,
    });
    assert!(
        matches!(
            effects[..],
            [Effect::EditRejected {
                error: ApplyError::Conflict { .. },
                ..
            }]
        ),
        "{effects:?}"
    );
    assert_eq!(text(&e, A), "> hell!");
}

#[test]
fn leaving_and_ending_sessions() {
    let mut e = editor(&[1, 2]);
    let effects = press(&mut e, A, "C-x C-c");
    assert!(matches!(effects[..], [Effect::Disconnect { session: A }]));
    // The session is still there until the server ends it.
    assert!(e.session(A).is_some());
    let view = e.session(A).unwrap().window().view;
    let id = e.session(A).unwrap().window().buffer;
    e.handle(Event::SessionEnded { session: A });
    assert!(e.session(A).is_none());
    assert_eq!(e.buffer(id).unwrap().buffer().selection(view), None);
    assert!(press(&mut e, A, "C-f").is_empty());
}

#[test]
fn every_command_is_documented_and_every_key_runs_one() {
    let e = Editor::new();
    for command in e.registry().iter() {
        assert!(command.description.ends_with('.'), "{}", command.name);
        assert_eq!(command.interactive, command.name != SELF_INSERT);
    }
    for (keys, command) in e.keymap().bindings() {
        assert!(
            e.registry().get(command).is_some(),
            "{keys:?} runs {command}"
        );
    }
}

/// The user page lists every command with its keys.
#[test]
fn the_documented_keys_are_the_bound_ones() {
    let page = include_str!("../../../docs/site/keys.md");
    let e = Editor::new();
    for command in e.registry().iter() {
        let mut keys: Vec<String> = e
            .keymap()
            .bindings()
            .filter(|&(_, bound)| bound == command.name)
            .map(|(keys, _)| {
                let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
                format!("`{}`", keys.join(" "))
            })
            .collect();
        keys.sort();
        let row = format!(
            "| `{}` | {} | {} |",
            command.name,
            keys.join(", "),
            command.description
        );
        assert!(page.contains(&row), "docs/site/keys.md lacks:\n{row}");
    }
}

#[test]
fn commands_can_be_added() {
    fn shout(context: &mut Context<'_>) -> Result<(), CommandError> {
        let end = context.buffer().text().len();
        context.apply(ChangeSet::insert(end, "!"), None)
    }
    let mut e = editor(&[1]);
    let command = Command {
        name: "shout".into(),
        description: "Add an exclamation mark.".into(),
        category: "test".into(),
        interactive: true,
        run: shout,
    };
    e.registry_mut().register(command.clone()).unwrap();
    assert_eq!(
        e.registry_mut().register(command.clone()),
        Err(RegisterError::Duplicate("shout".into()))
    );
    for field in 0..3 {
        let mut missing = command.clone();
        missing.name = "other".into();
        *[
            &mut missing.name,
            &mut missing.description,
            &mut missing.category,
        ][field] = " ".into();
        assert!(matches!(
            e.registry_mut().register(missing),
            Err(RegisterError::Undocumented(_))
        ));
    }
    e.keymap_mut().bind("C-c !", "shout").unwrap();
    press(&mut e, A, "C-c !");
    assert_eq!(text(&e, A), "!");
    let id = e.session(A).unwrap().window().buffer;
    let undone = e
        .buffer(id)
        .unwrap()
        .buffer()
        .undo_command(&Author::User(1));
    assert_eq!(undone, Some("shout"));
}

#[test]
fn one_command_is_one_undo_step() {
    fn wrap(context: &mut Context<'_>) -> Result<(), CommandError> {
        context.apply(ChangeSet::insert(0, "("), None)?;
        let end = context.buffer().text().len();
        context.apply(ChangeSet::insert(end, ")"), None)
    }
    let mut e = editor(&[1]);
    typed(&mut e, A, "x");
    let command = Command {
        name: "wrap".into(),
        description: "Put the buffer in parentheses.".into(),
        category: "test".into(),
        interactive: true,
        run: wrap,
    };
    e.registry_mut().register(command).unwrap();
    for _ in 0..2 {
        e.handle(Event::Invoke {
            session: A,
            command: "wrap".into(),
        });
    }
    assert_eq!(text(&e, A), "((x))");
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "(x)");
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "x");
}

#[test]
fn keys_are_written_as_in_emacs() {
    for text in [
        "a",
        "A",
        "-",
        "C-x",
        "M-<",
        "C-M-_",
        "C--",
        "M--",
        "RET",
        "DEL",
        "SPC",
        "C-SPC",
        "<left>",
        "C-<delete>",
        "é",
    ] {
        assert_eq!(text.parse::<Key>().unwrap().to_string(), text);
    }
    for text in ["", "C-", "ab", "C-ab", "<nothing>", " "] {
        assert!(text.parse::<Key>().is_err(), "{text:?}");
    }
    assert!(Key::sequence("  ").is_err());
}

#[test]
fn bindings_may_not_hide_each_other() {
    let mut keymap = Keymap::default();
    keymap.bind("C-c a b", "one").unwrap();
    for keys in ["C-c", "C-c a", "C-c a b c"] {
        assert_eq!(
            keymap.bind(keys, "two"),
            Err(BindError::Overlaps(keys.into())),
        );
    }
    keymap.bind("C-c a c", "two").unwrap();
    keymap.bind("C-c a b", "three").unwrap();
    let lookup = |keys| keymap.lookup(&Key::sequence(keys).unwrap());
    assert_eq!(lookup("C-c"), Lookup::Prefix);
    assert_eq!(lookup("C-c a"), Lookup::Prefix);
    assert_eq!(lookup("C-c a b"), Lookup::Command("three"));
    assert_eq!(lookup("C-c b"), Lookup::Unbound);
    assert_eq!(lookup("C-b"), Lookup::Unbound);
    assert_eq!(lookup("C-d"), Lookup::Unbound);
}

/// A small xorshift generator, so that failures can be repeated from their seed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// One window editing, modelled as a list of lines of characters.
struct Model {
    text: Vec<char>,
    at: usize,
    goal: Option<usize>,
}

impl Model {
    fn line_start(&self, at: usize) -> usize {
        self.text[..at]
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(self.text.len(), |i| at + i)
    }

    fn press(&mut self, key: &str) {
        let goal = self.goal.take();
        match key {
            "C-f" => self.at = (self.at + 1).min(self.text.len()),
            "C-b" => self.at = self.at.saturating_sub(1),
            "C-a" => self.at = self.line_start(self.at),
            "C-e" => self.at = self.line_end(self.at),
            "M-<" => self.at = 0,
            "M->" => self.at = self.text.len(),
            "C-n" | "C-p" => {
                let column = goal.unwrap_or(self.at - self.line_start(self.at));
                let line = if key == "C-n" {
                    let end = self.line_end(self.at);
                    (end < self.text.len()).then(|| end + 1)
                } else {
                    let start = self.line_start(self.at);
                    (start > 0).then(|| self.line_start(start - 1))
                };
                if let Some(start) = line {
                    self.at = (start + column).min(self.line_end(start));
                }
                self.goal = Some(column);
            }
            "DEL" => {
                if self.at > 0 {
                    self.at -= 1;
                    self.text.remove(self.at);
                }
            }
            "C-d" => {
                if self.at < self.text.len() {
                    self.text.remove(self.at);
                }
            }
            "RET" => {
                self.text.insert(self.at, '\n');
                self.at += 1;
            }
            typed => {
                self.text.insert(self.at, typed.chars().next().unwrap());
                self.at += 1;
            }
        }
    }
}

#[test]
fn random_keys_in_one_window_match_a_model() {
    let keys = [
        "C-f", "C-b", "C-a", "C-e", "M-<", "M->", "C-n", "C-p", "C-n", "C-p", "DEL", "C-d", "RET",
        "a", "b", "é", "漢", "🦀", "c", "d",
    ];
    for seed in 1..=500 {
        let mut rng = Rng::new(seed);
        let mut e = editor(&[1]);
        let mut model = Model {
            text: Vec::new(),
            at: 0,
            goal: None,
        };
        for step in 0..300 {
            let key = *rng.pick(&keys);
            press(&mut e, A, key);
            model.press(key);
            let expected: String = model.text.iter().collect();
            let at: usize = model.text[..model.at].iter().map(|c| c.len_utf8()).sum();
            assert_eq!(
                (text(&e, A), selection(&e, A)),
                (expected, Selection::cursor(at)),
                "seed {seed} step {step} after {key}"
            );
        }
        // Undoing everything empties the buffer again.
        for _ in 0..300 {
            press(&mut e, A, "C-/");
        }
        assert_eq!(text(&e, A), "", "seed {seed}");
    }
}

/// Everything about an editor that a client could see.
fn observe(editor: &Editor) -> String {
    let mut seen = String::new();
    for (id, open) in editor.buffers() {
        let buffer = open.buffer();
        seen += &format!(
            "{id:?} {} {:?} {:?} {:?} {}\n",
            open.name(),
            open.path(),
            buffer.version(),
            buffer.text(),
            buffer.is_modified()
        );
    }
    for session in (1..=4).map(SessionId) {
        if let Some(state) = editor.session(session) {
            let window = state.window();
            let buffer = editor.buffer(window.buffer).unwrap().buffer();
            seen += &format!(
                "{session:?} {window:?} {:?} {:?}\n",
                state.pending_keys(),
                buffer.selection(window.view)
            );
        }
    }
    seen
}

/// Many sessions, files that are slow or fail, and outside edits, in any order.
/// Replaying the same events gives the same state, selections always fit, copies
/// kept from the effects match their buffers, a file has one write at a time, and a
/// buffer called unmodified matches its file.
#[test]
fn random_events_keep_the_state_sound() {
    let keys = [
        "C-f", "C-b", "C-a", "C-e", "M-<", "M->", "C-n", "C-p", "DEL", "C-d", "RET", "a", "b", "é",
        "C-/", "C-M-_", "C-g", "C-x", "C-x C-s", "C-x C-s", "u", "C-x C-c", "C-s",
    ];
    let paths = ["/a", "/b", "/c"];
    let (mut writes_done, mut reads_done, mut matched, mut changes_seen) = (0, 0, 0, 0);
    for seed in 1..=300 {
        let mut rng = Rng::new(seed);
        let mut e = Editor::new();
        let mut log = Vec::new();
        let mut effects_log = String::new();
        let mut disk: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut reads: Vec<(RequestId, PathBuf)> = Vec::new();
        let mut writes: Vec<(RequestId, PathBuf, String)> = Vec::new();
        // Copies of the buffers, built only from what the effects report.
        let mut copies: BTreeMap<BufferId, (Text, Version)> = e
            .buffers()
            .map(|(id, open)| {
                let buffer = open.buffer();
                (id, (buffer.text().clone(), buffer.version()))
            })
            .collect();

        for step in 0..400 {
            let context = format!("seed {seed} step {step}");
            let session = SessionId(1 + rng.below(4) as u64);
            let events: Vec<Event> = match rng.below(20) {
                0 => vec![Event::SessionStarted {
                    session,
                    user: session.0 % 3,
                }],
                1 if rng.below(5) == 0 => vec![Event::SessionEnded { session }],
                2 => vec![Event::OpenFile {
                    session,
                    path: rng.pick(&paths).into(),
                }],
                3 if !reads.is_empty() => {
                    let (request, path) = reads.remove(rng.below(reads.len()));
                    reads_done += 1;
                    let result = if rng.below(8) == 0 {
                        Err("unreadable".to_owned())
                    } else {
                        Ok(disk
                            .get(&path)
                            .map(|contents| decode(contents.as_bytes()).unwrap()))
                    };
                    vec![Event::FileRead { request, result }]
                }
                4 | 5 if !writes.is_empty() => {
                    let (request, path, contents) = writes.remove(rng.below(writes.len()));
                    let result = if rng.below(5) == 0 {
                        Err("no space".to_owned())
                    } else {
                        disk.insert(path, contents);
                        writes_done += 1;
                        Ok(())
                    };
                    vec![Event::FileWritten { request, result }]
                }
                6 => vec![Event::Text {
                    session,
                    text: rng.pick(&["", "xy\r\nz", "q", "\n\n"]).to_string(),
                }],
                7 => {
                    let open: Vec<_> = e.buffers().collect();
                    let &(buffer, open) = rng.pick(&open);
                    let current = open.buffer().text();
                    let at = current.floor_char_boundary(rng.below(current.len() + 1));
                    let to = current.floor_char_boundary((at + rng.below(6)).min(current.len()));
                    let changes = ChangeSet::replace(at..to, *rng.pick(&["", "Z"])).unwrap();
                    let transaction = Transaction::new(
                        open.buffer().version(),
                        changes,
                        Author::Agent("helper".into()).into(),
                    );
                    vec![Event::Edit {
                        buffer,
                        transaction,
                    }]
                }
                8 => {
                    // Several cursors and selections.
                    let Some(state) = e.session(session) else {
                        continue;
                    };
                    let window = state.window();
                    let open = e.buffer(window.buffer).unwrap().buffer();
                    let ranges = (0..1 + rng.below(4))
                        .map(|_| {
                            let len = open.text().len();
                            let a = open.text().floor_char_boundary(rng.below(len + 1));
                            let b = open.text().floor_char_boundary(rng.below(len + 1));
                            SelectionRange::new(a, if rng.below(2) == 0 { a } else { b })
                        })
                        .collect();
                    let transaction = Transaction {
                        view: Some(window.view),
                        selection: Selection::new(ranges, 0),
                        ..Transaction::new(open.version(), ChangeSet::default(), Origin::user(0))
                    };
                    vec![Event::Edit {
                        buffer: window.buffer,
                        transaction,
                    }]
                }
                _ => Key::sequence(rng.pick(&keys))
                    .unwrap()
                    .into_iter()
                    .map(|key| Event::Key { session, key })
                    .collect(),
            };
            for event in events {
                log.push(event.clone());
                let effects = e.handle(event);
                effects_log += &format!("{effects:?}\n");
                for effect in effects {
                    match effect {
                        Effect::ReadFile { request, path } => {
                            assert!(reads.iter().all(|read| read.1 != path), "{context}");
                            reads.push((request, path));
                        }
                        Effect::WriteFile {
                            request,
                            path,
                            snapshot,
                            format,
                        } => {
                            assert!(writes.iter().all(|write| write.1 != path), "{context}");
                            let mut bytes = Vec::new();
                            encode(&snapshot.text, format, &mut bytes).unwrap();
                            writes.push((request, path, String::from_utf8(bytes).unwrap()));
                        }
                        Effect::Opened { buffer, snapshot } => {
                            let copy = (snapshot.text, snapshot.version);
                            assert!(copies.insert(buffer, copy).is_none(), "{context}");
                        }
                        Effect::Changed { buffer, applied } => {
                            let (text, version) = copies.get_mut(&buffer).expect(&context);
                            assert!(*version < applied.version, "{context}");
                            applied.changes.apply(text).expect(&context);
                            *version = applied.version;
                            changes_seen += 1;
                        }
                        _ => {}
                    }
                }
            }
            for session in (1..=4).map(SessionId) {
                if let Some(state) = e.session(session) {
                    let window = state.window();
                    let buffer = e.buffer(window.buffer).unwrap().buffer();
                    let selection = buffer.selection(window.view).expect(&context);
                    assert!(selection.fits(buffer.text()), "{context}");
                }
            }
            assert_eq!(copies.len(), e.buffers().count(), "{context}");
            for (id, open) in e.buffers() {
                let buffer = open.buffer();
                let (text, version) = &copies[&id];
                assert_eq!(
                    (text, *version),
                    (buffer.text(), buffer.version()),
                    "{context}"
                );
                if let Some(contents) = open.path().and_then(|path| disk.get(path))
                    && !open.buffer().is_modified()
                {
                    let mut bytes = Vec::new();
                    encode(open.buffer().text(), open.buffer().format(), &mut bytes).unwrap();
                    assert_eq!(&String::from_utf8(bytes).unwrap(), contents, "{context}");
                    matched += 1;
                }
            }
        }
        let mut replay = Editor::new();
        let replayed: String = log
            .into_iter()
            .map(|event| format!("{:?}\n", replay.handle(event)))
            .collect();
        assert_eq!(replayed, effects_log, "seed {seed}");
        assert_eq!(observe(&replay), observe(&e), "seed {seed}");
    }
    assert!(
        reads_done > 500 && writes_done > 500 && matched > 5000 && changes_seen > 5000,
        "{reads_done} {writes_done} {matched} {changes_seen}"
    );
}
