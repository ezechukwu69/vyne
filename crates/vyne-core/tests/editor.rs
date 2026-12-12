//! The editor as a client drives it: events in, effects out.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use common::*;
use vyne_core::*;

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
    e.handle(read(request, "/dir/notes.txt", "contents"));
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
    assert_eq!(e.buffers().count(), 4);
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
        e.handle(read(request, format!("/{contents}"), contents));
    }
    assert_eq!(text(&e, A), "fast");

    // A session that ends while waiting is forgotten.
    let path = PathBuf::from("/gone");
    let effects = e.handle(Event::OpenFile { session: B, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let after = e.handle(Event::SessionEnded { session: B });
    assert!(
        matches!(after[..], [Effect::CancelRead { request: r }] if r == request),
        "{after:?}"
    );
    assert!(e.handle(missing(request, "/gone")).is_empty());
}

#[test]
fn a_session_knows_which_file_it_is_waiting_for() {
    let mut e = editor(&[1, 2]);
    assert_eq!(e.opening(A), None);
    let ask = |e: &mut Editor, session, path: &str| {
        e.handle(Event::OpenFile {
            session,
            path: path.into(),
        })
    };
    let first = ask(&mut e, A, "/one");
    ask(&mut e, A, "/two");
    assert_eq!(e.opening(A), Some(Path::new("/two")));
    assert_eq!(e.opening(B), None);
    ask(&mut e, B, "/two");
    assert_eq!(e.opening(B), Some(Path::new("/two")));
    press(&mut e, B, "C-g");
    assert_eq!(e.opening(B), None);
    // A read replaced by a later one changes nothing when it ends.
    let [Effect::ReadFile { request, .. }] = first[..] else {
        panic!("{first:?}");
    };
    e.handle(Event::FileRead {
        request,
        result: Err("gone".to_owned()),
    });
    assert_eq!(e.opening(A), Some(Path::new("/two")));
}

#[test]
fn quitting_cancels_a_read_nobody_else_waits_for() {
    let mut e = editor(&[1, 2]);
    let ask = |e: &mut Editor, session| {
        let path = "/slow".into();
        e.handle(Event::OpenFile { session, path })
    };
    let [Effect::ReadFile { request, .. }] = ask(&mut e, A)[..] else {
        panic!("no read");
    };
    assert!(ask(&mut e, B).is_empty());
    // The other session still wants it.
    let effects = press(&mut e, A, "C-g");
    assert!(
        !effects
            .iter()
            .any(|f| matches!(f, Effect::CancelRead { .. }))
    );
    // A read a session has turned away from is not another session's to cancel,
    // or its own: it finishes and the file is kept.
    let other = |e: &mut Editor, path: &str| {
        let path = path.into();
        e.handle(Event::OpenFile { session: B, path })
    };
    let mut third = editor(&[1, 2]);
    other(&mut third, "/first");
    other(&mut third, "/second");
    let cancelled = |effects: Vec<Effect>| {
        let cancels = effects
            .iter()
            .filter(|f| matches!(f, Effect::CancelRead { .. }));
        cancels.count()
    };
    assert_eq!(cancelled(press(&mut third, A, "C-g")), 0);
    assert_eq!(cancelled(press(&mut third, B, "C-g")), 1);

    // A session that waits for nothing cancels nothing.
    assert!(
        !press(&mut e, A, "C-g")
            .iter()
            .any(|f| matches!(f, Effect::CancelRead { .. }))
    );
    let effects = press(&mut e, B, "C-g");
    assert!(matches!(
        effects[0],
        Effect::CancelRead { request: r } if r == request
    ));
    assert!(e.handle(read(request, "/slow", "late")).is_empty());
    assert_eq!(e.buffers().count(), 2);
    // Asking again reads again.
    let [Effect::ReadFile { request: next, .. }] = ask(&mut e, A)[..] else {
        panic!("no read");
    };
    assert_ne!(next, request);
}

#[test]
fn a_file_asked_for_by_another_name_is_not_opened_twice() {
    let mut e = editor(&[1, 2]);
    open(&mut e, A, "/real/f", "one");
    typed(&mut e, A, "!");
    let path = "/link/f".into();
    let effects = e.handle(Event::OpenFile { session: B, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    assert!(e.handle(read(request, "/real/f", "one")).is_empty());
    assert_eq!(text(&e, B), "!one");
    assert_eq!(e.buffers().count(), 3);
}

#[test]
fn a_write_says_what_it_may_replace() {
    let mut e = editor(&[1]);
    let expect = |effects: &[Effect]| {
        let found = effects.iter().find_map(|effect| match effect {
            Effect::WriteFile {
                request, expect, ..
            } => Some((*request, *expect)),
            _ => None,
        });
        found.expect("a write")
    };
    let path = "/new".into();
    let effects = e.handle(Event::OpenFile { session: A, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    e.handle(missing(request, "/new"));
    typed(&mut e, A, "1");
    let (request, first) = expect(&press(&mut e, A, "C-x C-s"));
    assert_eq!(first, Expect::Absent);
    let stamp = FileStamp::of(b"1");
    e.handle(Event::FileWritten {
        request,
        result: Ok(stamp),
    });
    typed(&mut e, A, "2");
    let (request, second) = expect(&press(&mut e, A, "C-x C-s"));
    assert_eq!(second, Expect::Same(stamp));

    // Refused: the buffer stays modified and says what would overwrite.
    let effects = e.handle(Event::FileWritten {
        request,
        result: Err(WriteError::Changed),
    });
    assert!(said(
        &effects,
        A,
        "/new has changed on disk, so it was not written; save-buffer-anyway overwrites it"
    ));
    assert!(buffer_of(&e, A).buffer().is_modified());
    let (request, third) = expect(&press(&mut e, A, "C-x C-s"));
    assert_eq!(third, Expect::Same(stamp));
    // A file that was there when read is expected to be as it was then.
    open(&mut e, A, "/old", "was");
    typed(&mut e, A, "1");
    let (other, of_old) = expect(&press(&mut e, A, "C-x C-s"));
    assert_eq!(of_old, Expect::Same(FileStamp::of(b"was")));
    written(&mut e, other);
    open(&mut e, A, "/new", "");

    // Asked to overwrite while a write is under way: the next one does, even
    // after a plain save asks too.
    assert!(press(&mut e, A, "C-x M-s").is_empty());
    typed(&mut e, A, "3");
    assert!(press(&mut e, A, "C-x C-s").is_empty());
    let effects = e.handle(Event::FileWritten {
        request,
        result: Err(WriteError::Changed),
    });
    let (request, fourth) = expect(&effects);
    assert_eq!(fourth, Expect::Anything);
    written(&mut e, request);
    // Overwriting works on an unchanged buffer too: the file may differ.
    assert_eq!(expect(&press(&mut e, A, "C-x M-s")).1, Expect::Anything);
}

#[test]
fn a_window_follows_its_cursor_and_scrolls_apart_from_it() {
    let mut e = editor(&[1, 2]);
    let lines: String = (0..100).map(|n| format!("{n}\n")).collect();
    open(&mut e, A, "/f", &lines);
    open(&mut e, B, "/f", &lines);
    let rows = |e: &mut Editor, session, rows| e.handle(Event::Viewport { session, rows });
    rows(&mut e, A, 10);
    assert_eq!(e.first_line(A), Some(0));
    for _ in 0..9 {
        press(&mut e, A, "C-n");
    }
    assert_eq!(e.first_line(A), Some(0));
    press(&mut e, A, "C-n");
    assert_eq!(e.first_line(A), Some(1));
    press(&mut e, A, "M->");
    assert_eq!(e.first_line(A), Some(91));
    press(&mut e, A, "C-p C-p C-p C-p C-p C-p C-p C-p C-p");
    assert_eq!(e.first_line(A), Some(91));
    press(&mut e, A, "C-p");
    assert_eq!(e.first_line(A), Some(90));
    // Each window scrolls on its own, and a smaller one keeps its cursor in view.
    assert_eq!(e.first_line(B), Some(0));
    rows(&mut e, A, 1);
    assert_eq!(e.first_line(A), Some(90));
    rows(&mut e, A, 10);
    press(&mut e, A, "C-n C-n C-n");
    rows(&mut e, A, 1);
    assert_eq!(e.first_line(A), Some(93));
    press(&mut e, A, "C-p C-p C-p");
    rows(&mut e, A, 10);

    // Scrolling leaves the cursor, until a command uses it again.
    let at = cursor(&e, A);
    let scroll = |e: &mut Editor, lines| {
        let session = A;
        e.handle(Event::Scroll {
            session,
            window: None,
            lines,
            offset: 0,
        });
        e.first_line(A).unwrap()
    };
    assert_eq!(scroll(&mut e, -50), 40);
    assert_eq!(scroll(&mut e, i64::MIN), 0);
    assert_eq!(scroll(&mut e, i64::MAX), 100);
    assert_eq!(scroll(&mut e, -90), 10);
    assert_eq!(cursor(&e, A), at);
    press(&mut e, A, "C-f");
    assert_eq!(e.first_line(A), Some(81));

    // Lines added above leave the window on the same text.
    scroll(&mut e, -31);
    assert_eq!(e.first_line(A), Some(50));
    press(&mut e, B, "M-< RET RET RET");
    assert_eq!(e.first_line(A), Some(53));

    // Shown again, a buffer brings its cursor into view.
    open(&mut e, A, "/g", "x");
    assert_eq!(e.first_line(A), Some(0));
    open(&mut e, A, "/f", "");
    assert_eq!(e.first_line(A), Some(84));

    // Otherwise the place is as it was left.
    press(&mut e, A, "M-< C-n C-n C-n C-n C-n");
    assert_eq!(scroll(&mut e, 3), 3);
    open(&mut e, A, "/g", "");
    open(&mut e, A, "/f", "");
    assert_eq!(e.first_line(A), Some(3));
}

#[test]
fn a_window_can_start_partway_into_a_line() {
    let mut e = editor(&[1, 2]);
    let lines: String = (0..100).map(|n| format!("{n}\n")).collect();
    open(&mut e, A, "/f", &lines);
    open(&mut e, B, "/f", &lines);
    let rows = |e: &mut Editor, rows| e.handle(Event::Viewport { session: A, rows });
    let scroll = |e: &mut Editor, lines, offset| {
        e.handle(Event::Scroll {
            session: A,
            window: None,
            lines,
            offset,
        });
        (e.first_line(A).unwrap(), e.scroll_offset(A).unwrap())
    };
    rows(&mut e, 10);
    assert_eq!(e.scroll_offset(A), Some(0));
    assert_eq!(scroll(&mut e, 20, 700), (20, 700));
    // Within the line it is on.
    assert_eq!(scroll(&mut e, 0, u16::MAX), (20, u16::MAX));
    assert_eq!(scroll(&mut e, 1, 0), (21, 0));
    assert_eq!(scroll(&mut e, -1, 5), (20, 5));
    // Exactly to an end is a line there is, and further is not.
    assert_eq!(scroll(&mut e, -20, 5), (0, 5));
    assert_eq!(scroll(&mut e, -1, 5), (0, 0));
    assert_eq!(scroll(&mut e, 100, 5), (100, 5));
    assert_eq!(scroll(&mut e, 1, 5), (100, 0));
    assert_eq!(scroll(&mut e, i64::MIN, 5), (0, 0));
    // Each window has its own.
    scroll(&mut e, 30, 9);
    assert_eq!((e.first_line(B), e.scroll_offset(B)), (Some(0), Some(0)));

    // It stays with its line when others add lines above.
    press(&mut e, B, "RET RET");
    assert_eq!((e.first_line(A), e.scroll_offset(A)), (Some(32), Some(9)));

    // A buffer keeps its own while the window shows another.
    press(&mut e, A, "M-< C-n C-n C-n C-n C-n C-n C-n C-n");
    let to_five = 5 - e.first_line(A).unwrap() as i64;
    assert_eq!(scroll(&mut e, to_five, 9), (5, 9));
    open(&mut e, A, "/g", "x");
    assert_eq!(e.scroll_offset(A), Some(0));
    open(&mut e, A, "/f", "");
    assert_eq!((e.first_line(A), e.scroll_offset(A)), (Some(5), Some(9)));

    // A cursor brought to the first line is brought wholly into view.
    press(&mut e, A, "C-p C-p");
    assert_eq!((e.first_line(A), e.scroll_offset(A)), (Some(5), Some(9)));
    press(&mut e, A, "C-p");
    assert_eq!((e.first_line(A), e.scroll_offset(A)), (Some(5), Some(0)));
    // So is one brought from below, and one that was out of sight.
    scroll(&mut e, 0, 9);
    press(&mut e, A, "M->");
    assert_eq!(e.scroll_offset(A), Some(0));
    scroll(&mut e, -50, 9);
    press(&mut e, A, "C-b");
    assert_eq!(e.scroll_offset(A), Some(0));
    // And paging starts from the top of a line, wherever the cursor ends up in it.
    press(&mut e, A, "M-< C-n C-n C-n C-n C-n C-n C-n C-n C-n");
    scroll(&mut e, 0, 9);
    press(&mut e, A, "C-v");
    assert_eq!((e.first_line(A), e.scroll_offset(A)), (Some(8), Some(0)));
}

#[test]
fn the_world_is_told_of_a_style_only_when_it_changes() {
    let mut e = editor(&[1]);
    assert_eq!(e.style(), &Style::default());
    let size = |value| StyleChange::Setting {
        name: "font-size".into(),
        value: Setting::Integer(value),
    };
    let theme = |dark| {
        StyleChange::Theme(Theme {
            name: "t".into(),
            dark,
            faces: Default::default(),
        })
    };
    let mut restyle = |changes| e.handle(Event::Restyle { changes }).len();
    assert_eq!(restyle(vec![]), 0);
    assert_eq!(restyle(vec![size(1), theme(true)]), 1);
    assert_eq!(restyle(vec![size(1), theme(true)]), 0);
    // One change among several is enough.
    assert_eq!(restyle(vec![size(2), theme(true)]), 1);
    assert_eq!(restyle(vec![size(2), theme(false)]), 1);
    let style = e.style();
    assert_eq!(style.setting("font-size"), Some(&Setting::Integer(2)));
    assert!(!style.theme("t").unwrap().dark);
    assert_eq!(style.chosen(DARK_THEME), None);
}

#[test]
fn missing_and_unreadable_files() {
    let mut e = editor(&[1]);
    let path = PathBuf::from("/new");
    let effects = e.handle(Event::OpenFile { session: A, path });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let effects = e.handle(missing(request, "/new"));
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
    let wrote = |effect: &Effect| matches!(effect, Effect::WriteFile { .. });
    assert!(!effects.iter().any(wrote), "{effects:?}");
}

#[test]
fn a_failed_write_leaves_the_buffer_modified() {
    let mut e = editor(&[1]);
    open(&mut e, A, "/f", "");
    typed(&mut e, A, "1");
    let (request, _) = write_of(&press(&mut e, A, "C-x C-s"));
    let effects = e.handle(Event::FileWritten {
        request,
        result: Err(WriteError::Failed("disk full".into())),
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
    assert!(matches!(
        effects[..],
        [Effect::Disconnect { session: A, .. }]
    ));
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
fn definitions_and_bindings_that_do_not_work_are_refused() {
    let mut e = editor(&[1]);
    let definition = Definition {
        name: "fly".into(),
        description: "Fly.".into(),
        category: "test".into(),
        example: "C-c f".into(),
        interactive: true,
        runs: Runs::Helper("flight".into()),
    };
    let effects = e.handle(Event::Define {
        definitions: vec![definition],
    });
    let [Effect::NotDefined { ref error }, Effect::Changed { .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(*error, RegisterError::NoHelper("flight".into()));
    assert!(e.registry().get("fly").is_none());

    // The first binding stands, and so do those after the refused one.
    let binding = |keys: &str, command: &str| Binding {
        keymap: None,
        keys: keys.into(),
        command: command.into(),
    };
    let effects = e.handle(Event::Bind {
        bindings: vec![
            binding("C-c a", "newline"),
            binding("C-c a b", "newline"),
            binding("C-c", "newline"),
            binding("nonsense-", "newline"),
            binding("C-c c", "newline"),
        ],
    });
    // The three refusals, and the change that notes them in the messages buffer.
    assert_eq!(effects.len(), 4, "{effects:?}");
    let refused = effects
        .iter()
        .filter(|e| matches!(e, Effect::NotBound { .. }));
    assert_eq!(refused.count(), 3, "{effects:?}");
    typed(&mut e, A, "x");
    press(&mut e, A, "C-c a C-c c");
    assert_eq!(text(&e, A), "x\n\n");
}

/// A key may run a command nobody has defined, which says so.
#[test]
fn a_key_bound_to_no_command_says_so() {
    let mut e = editor(&[1]);
    e.handle(Event::Bind {
        bindings: vec![Binding {
            keymap: None,
            keys: "C-t".into(),
            command: "later".into(),
        }],
    });
    assert!(said(&press(&mut e, A, "C-t"), A, "no command named later"));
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
        example: "M-x shout".into(),
        interactive: true,
        run: Run::Rust(shout),
    };
    e.registry_mut().register(command.clone()).unwrap();
    assert_eq!(
        e.registry_mut().register(command.clone()),
        Err(RegisterError::Duplicate("shout".into()))
    );
    for field in 0..4 {
        let mut missing = command.clone();
        missing.name = "other".into();
        *[
            &mut missing.name,
            &mut missing.description,
            &mut missing.category,
            &mut missing.example,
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
        example: "M-x wrap".into(),
        interactive: true,
        run: Run::Rust(wrap),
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
        "C-@",
        "<next>",
        "<prior>",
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
            let prompt = state.prompt().map(|prompt| {
                (
                    prompt.input(),
                    prompt.cursor(),
                    prompt.selected(),
                    prompt.matches(),
                    prompt.is_loading(),
                )
            });
            seen += &format!(
                "{session:?} {window:?} {:?} {:?} {:?} {prompt:?}\n",
                editor.first_line(session),
                state.pending_keys(),
                buffer.selection(window.view)
            );
        }
    }
    seen
}

/// The tests' editor with script commands that ask something.
fn asking() -> Editor {
    let mut editor = fresh();
    let definitions = ["ask", "find", "got", "kill", "move"]
        .map(|name| Definition {
            name: name.to_owned(),
            description: "A command of the tests.".to_owned(),
            category: "test".to_owned(),
            example: "C-g".to_owned(),
            interactive: true,
            runs: Runs::Script,
        })
        .into();
    let bindings = [
        ("C-t", "ask"),
        ("C-o", "find"),
        ("C-k", "kill"),
        ("C-w", "move"),
    ]
    .map(|(keys, command)| Binding {
        keymap: None,
        keys: keys.to_owned(),
        command: command.to_owned(),
    })
    .into();
    assert!(editor.handle(Event::Define { definitions }).is_empty());
    assert!(editor.handle(Event::Bind { bindings }).is_empty());
    editor
}

/// What a command of [`asking`] does.
fn asked_for(call: &ScriptCall, rng: &mut Rng) -> ScriptOutcome {
    if call.command == "kill" {
        return killed(call, rng);
    }
    let prompt = |candidates, initial: &str| {
        Action::Prompt(Box::new(PromptRequest {
            label: "Which: ".to_owned(),
            command: "got".to_owned(),
            initial: initial.to_owned(),
            candidates,
        }))
    };
    let listed = ["ab", "b", "a\u{e9}"].map(|text| Candidate {
        text: text.to_owned(),
        note: String::new(),
        ..Default::default()
    });
    let action = match call.command.as_str() {
        // Told of a file in the way, or run to move there.
        "ask" if !call.data.is_empty() && rng.below(2) == 0 => Some(Action::WriteTo {
            path: call.data[0].clone(),
            ask: None,
        }),
        "move" => Some(Action::WriteTo {
            path: (*rng.pick(&["/a", "/b", "/c", "/d"])).to_owned(),
            ask: (rng.below(2) == 0).then(|| "ask".to_owned()),
        }),
        "ask" => Some(prompt(Candidates::Listed(listed.into()), "")),
        "find" => Some(prompt(Candidates::Files, rng.pick(&["/", "/a/", "a"]))),
        _ => match rng.below(7) {
            0 => Some(Action::Open("/a".to_owned())),
            1 => Some(Action::Run("minibuffer-accept".to_owned())),
            2 => Some(Action::Run("ask".to_owned())),
            3 => Some(Action::Run("move".to_owned())),
            4 => Some(prompt(Candidates::Text, "t")),
            _ => None,
        },
    };
    let changes = if rng.below(4) == 0 {
        ChangeSet::replace(0..0, "b/").unwrap()
    } else {
        ChangeSet::default()
    };
    let mut actions: Vec<Action> = action.into_iter().collect();
    // A candidate it saw, and the prompt it ran in, though there may have been none.
    if let Some(prompt) = &call.prompt
        && let Some(choice) = prompt.choice(rng.below(prompt.matches() + 1))
        && rng.below(2) == 0
    {
        actions.push(Action::SelectCandidate(choice));
    }
    if rng.below(6) == 0 {
        let input = rng.below(2) == 0;
        actions.insert(rng.below(actions.len() + 1), Action::Accept { input });
    }
    ScriptOutcome {
        changes,
        actions,
        ..ScriptOutcome::default()
    }
}

/// Any of the things a command may do with the text, the marks and the kills.
fn killed(call: &ScriptCall, rng: &mut Rng) -> ScriptOutcome {
    let text = &call.snapshot.text;
    let at = |rng: &mut Rng, text: &Text| text.floor_char_boundary(rng.below(text.len() + 1));
    let (a, b) = (at(rng, text), at(rng, text));
    let (from, to) = (a.min(b), a.max(b));
    let changes = match rng.below(3) {
        0 => ChangeSet::default(),
        1 => ChangeSet::replace(from..to, "").unwrap(),
        _ => ChangeSet::replace(from..from, "k k\n").unwrap(),
    };
    let mut after = text.clone();
    changes.apply(&mut after).unwrap();
    let marks: Vec<SelectionRange> = (0..1 + rng.below(3))
        .map(|_| {
            // Now and then a place the text does not have.
            let beyond = usize::from(rng.below(10) == 0) * (after.len() + 1);
            SelectionRange::cursor(at(rng, &after) + beyond)
        })
        .collect();
    let piece = text.slice(from..to).unwrap();
    let action = match rng.below(4) {
        0 => Some(Action::Kill {
            pieces: vec![piece],
            join: *rng.pick(&[Join::New, Join::After, Join::Before]),
        }),
        1 => Some(Action::Copy(vec![piece])),
        2 => Some(Action::Yanked(rng.below(3))),
        _ => None,
    };
    ScriptOutcome {
        changes,
        mark: (rng.below(2) == 0).then(|| Selection::new(marks, 0).unwrap()),
        mark_active: (rng.below(2) == 0).then(|| rng.below(2) == 0),
        actions: action.into_iter().collect(),
        ..ScriptOutcome::default()
    }
}

/// Many sessions, files that are slow or fail, and outside edits, in any order.
/// Replaying the same events gives the same state, selections always fit, copies
/// kept from the effects match their buffers, a file has one write at a time, and a
/// buffer called unmodified matches its file. A prompt's selection is among what
/// matches, and the directory listings wanted are those the prompts wait for.
#[test]
fn random_events_keep_the_state_sound() {
    let keys = [
        "C-f", "C-b", "C-a", "C-e", "M-<", "M->", "C-n", "C-p", "DEL", "C-d", "RET", "a", "b", "é",
        "C-/", "C-M-_", "C-g", "C-x", "C-x C-s", "C-x C-s", "u", "C-x C-c", "C-s", "C-t", "C-o",
        "/", "TAB", "M-RET", "RET", "C-k", "C-k", "M-f", "M-b", "C-v", "M-v", "C-w", "C-w",
    ];
    let paths = ["/a", "/b", "/c"];
    let (mut writes_done, mut reads_done, mut matched, mut changes_seen) = (0, 0, 0, 0);
    let (mut reads_cancelled, mut scrolled) = (0, 0);
    let (mut copies_made, mut copies_checked) = (0, 0);
    let (mut listings_done, mut answered, mut prompted) = (0, 0, 0);
    let (mut told_kills, mut told_marks) = (0, 0);
    let mut moved = 0;
    for seed in 1..=300 {
        let mut rng = Rng::new(seed);
        let mut e = asking();
        let mut log = Vec::new();
        // The scripts and directory listings under way.
        let mut calls: Vec<ScriptCall> = Vec::new();
        let mut listings: Vec<RequestId> = Vec::new();
        // The paths asked about before writing to them.
        let mut finds: Vec<(RequestId, PathBuf)> = Vec::new();
        let mut effects_log = String::new();
        let mut disk: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut reads: Vec<(RequestId, PathBuf)> = Vec::new();
        let mut writes: Vec<(RequestId, PathBuf, String)> = Vec::new();
        // The recovery copies, and the requests about them not yet answered.
        let mut kept: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut keeping: Vec<(RequestId, PathBuf, Option<String>)> = Vec::new();
        // Copies of the buffers, built only from what the effects report.
        let mut copies: BTreeMap<BufferId, (Text, Version)> = e
            .buffers()
            .map(|(id, open)| {
                let buffer = open.buffer();
                (id, (buffer.text().clone(), buffer.version()))
            })
            .collect();

        for step in 0..550 {
            let context = format!("seed {seed} step {step}");
            let session = SessionId(1 + rng.below(4) as u64);
            let events: Vec<Event> = match rng.below(36) {
                26..=29 if !calls.is_empty() => {
                    let call = calls.remove(rng.below(calls.len()));
                    answered += usize::from(call.answer.is_some());
                    vec![Event::ScriptDone {
                        ticket: call.ticket,
                        result: Ok(asked_for(&call, &mut rng)),
                    }]
                }
                30 | 31 if !listings.is_empty() => {
                    let request = listings.remove(rng.below(listings.len()));
                    listings_done += 1;
                    let result = if rng.below(6) == 0 {
                        Err("unreadable".to_owned())
                    } else {
                        let names = [("ab", false), ("a", true), ("b", true), (".c", false)];
                        let names = names.iter().skip(rng.below(3));
                        Ok(names
                            .map(|&(name, directory)| DirEntry {
                                name: name.to_owned(),
                                directory,
                                ..DirEntry::default()
                            })
                            .collect())
                    };
                    vec![Event::DirectoryListed { request, result }]
                }
                32 | 33 if !finds.is_empty() => {
                    let (request, path) = finds.remove(rng.below(finds.len()));
                    let result = if rng.below(8) == 0 {
                        Err("unreadable".to_owned())
                    } else {
                        let exists = disk.contains_key(&path);
                        Ok(Found { path, exists })
                    };
                    vec![Event::FileFound { request, result }]
                }
                22 => vec![Event::AutoSave],
                23 | 24 if !keeping.is_empty() => {
                    let (request, path, text) = keeping.remove(rng.below(keeping.len()));
                    let result = if rng.below(6) == 0 {
                        Err("no space".to_owned())
                    } else {
                        match text {
                            Some(text) => kept.insert(path, text),
                            None => kept.remove(&path),
                        };
                        copies_made += 1;
                        Ok(())
                    };
                    vec![Event::AutoSaved { request, result }]
                }
                20 => vec![Event::Viewport {
                    session,
                    rows: rng.below(5),
                }],
                21 => vec![Event::Scroll {
                    session,
                    window: None,
                    lines: rng.below(9) as i64 - 4,
                    offset: (rng.below(3) * 30_000) as u16,
                }],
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
                    vec![if rng.below(8) == 0 {
                        let result = Err("unreadable".to_owned());
                        Event::FileRead { request, result }
                    } else {
                        match disk.get(&path) {
                            Some(contents) => common::read(request, path, contents),
                            None => missing(request, path),
                        }
                    }]
                }
                4 | 5 if !writes.is_empty() => {
                    let (request, path, contents) = writes.remove(rng.below(writes.len()));
                    let result = if rng.below(5) == 0 {
                        Err(WriteError::Failed("no space".to_owned()))
                    } else {
                        let stamp = FileStamp::of(contents.as_bytes());
                        disk.insert(path, contents);
                        writes_done += 1;
                        Ok(stamp)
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
                            ..
                        } => {
                            assert!(writes.iter().all(|write| write.1 != path), "{context}");
                            let mut bytes = Vec::new();
                            encode(&snapshot.text, format, &mut bytes).unwrap();
                            writes.push((request, path, String::from_utf8(bytes).unwrap()));
                        }
                        Effect::AutoSave {
                            request,
                            path,
                            contents,
                        } => {
                            // Never two at once for one file.
                            assert!(keeping.iter().all(|copy| copy.1 != path), "{context}");
                            let text = contents.map(|(snapshot, _)| snapshot.text.to_string());
                            keeping.push((request, path, text));
                        }
                        Effect::Opened { buffer, snapshot } => {
                            let copy = (snapshot.text, snapshot.version);
                            assert!(copies.insert(buffer, copy).is_none(), "{context}");
                        }
                        Effect::CancelRead { request } => {
                            let before = reads.len() + listings.len() + finds.len();
                            reads.retain(|read| read.0 != request);
                            listings.retain(|&listing| listing != request);
                            finds.retain(|find| find.0 != request);
                            let after = reads.len() + listings.len() + finds.len();
                            assert_eq!(after + 1, before, "{context}");
                            reads_cancelled += 1;
                        }
                        Effect::ListDirectory { request, .. } => listings.push(request),
                        Effect::FindFile { request, path } => finds.push((request, path)),
                        Effect::RunScript(call) => {
                            told_kills += usize::from(!call.kills.is_empty());
                            told_marks += usize::from(call.mark.is_some());
                            let fits = |mark: &Selection| mark.fits(&call.snapshot.text);
                            assert!(call.mark.as_ref().is_none_or(fits), "{context}");
                            calls.push(*call);
                        }
                        Effect::InterruptScript { ticket } => {
                            calls.retain(|call| call.ticket != ticket);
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
                    let first = e.first_line(session).expect(&context);
                    assert!(first < buffer.text().line_count(), "{context}");
                    scrolled += usize::from(first > 0);
                    if let Some(prompt) = state.prompt() {
                        prompted += 1;
                        let matches = prompt.matches();
                        // A directory in a file prompt may have nothing selected.
                        let directory = prompt.input().ends_with('/');
                        let some = prompt.selected().is_some();
                        assert!(some == (matches > 0) || (directory && !some), "{context}");
                        assert!(prompt.selected().is_none_or(|at| at < matches), "{context}");
                        assert_eq!(prompt.candidates_from(0).count(), matches, "{context}");
                        assert!(prompt.cursor() <= prompt.input().len(), "{context}");
                        assert!(!prompt.input().contains('\r'), "{context}");
                    }
                }
            }
            let loading = (1..=4)
                .filter_map(|session| e.session(SessionId(session))?.prompt())
                .filter(|prompt| prompt.is_loading())
                .count();
            // Beside prompts, completion lists the directory of a path being typed.
            let completing = (1..=4).filter(|&session| e.completion_is_listing(SessionId(session)));
            assert_eq!(listings.len(), loading + completing.count(), "{context}");
            assert_eq!(copies.len(), e.buffers().count(), "{context}");
            // One buffer at most visits a file, and names are each one buffer's.
            let mut visited = BTreeSet::new();
            let mut names = BTreeSet::new();
            for (_, open) in e.buffers() {
                assert!(open.path().is_none_or(|p| visited.insert(p)), "{context}");
                assert!(names.insert(open.name()), "{context}");
            }
            // Only writing there makes a buffer visit /d, which nothing opens.
            moved += usize::from(visited.contains(Path::new("/d")));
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
        let mut replay = asking();
        let replayed: String = log
            .into_iter()
            .map(|event| format!("{:?}\n", replay.handle(event)))
            .collect();
        assert_eq!(replayed, effects_log, "seed {seed}");
        assert_eq!(observe(&replay), observe(&e), "seed {seed}");

        // Left to catch up, the copies are exactly the files with unsaved changes.
        let mut asked = e.handle(Event::AutoSave);
        loop {
            keeping.extend(copies_asked(&asked));
            let Some((request, path, text)) = keeping.pop() else {
                break;
            };
            match text {
                Some(text) => kept.insert(path, text),
                None => kept.remove(&path),
            };
            asked = copied(&mut e, request);
            asked.extend(e.handle(Event::AutoSave));
        }
        let unsaved: BTreeMap<PathBuf, String> = e
            .buffers()
            .filter(|(_, open)| open.buffer().is_modified())
            .filter_map(|(_, open)| {
                Some((open.path()?.to_owned(), open.buffer().text().to_string()))
            })
            .collect();
        assert_eq!(kept, unsaved, "seed {seed}");
        copies_checked += unsaved.len();
    }
    assert!(
        told_kills > 500 && told_marks > 500,
        "{told_kills} {told_marks}"
    );
    assert!(
        listings_done > 300 && answered > 500 && prompted > 5000,
        "{listings_done} {answered} {prompted}"
    );
    assert!(
        copies_made > 500 && copies_checked > 100,
        "{copies_made} {copies_checked}"
    );
    assert!(
        reads_done > 500 && writes_done > 500 && matched > 5000 && changes_seen > 5000,
        "{reads_done} {writes_done} {matched} {changes_seen}"
    );
    assert!(
        reads_cancelled > 50 && scrolled > 1000,
        "{reads_cancelled} {scrolled}"
    );
    assert!(moved > 500, "{moved}");
}

/// The lines of the messages buffer.
fn logged(e: &Editor) -> Vec<String> {
    let log = messages_buffer(e).1.buffer().text().to_string();
    log.lines().map(str::to_owned).collect()
}

fn messages_buffer(e: &Editor) -> (BufferId, &OpenBuffer) {
    e.buffers()
        .find(|(_, open)| open.name() == MESSAGES)
        .expect("there is always one")
}

fn echo(e: &Editor, session: SessionId) -> Option<&str> {
    e.session(session).unwrap().echo()
}

/// Shows the messages buffer in a session's window.
fn view_messages(e: &mut Editor, session: SessionId) {
    e.handle(Event::Define {
        definitions: vec![Definition {
            name: "view".into(),
            description: "Show the messages.".into(),
            category: "test".into(),
            example: "C-t".into(),
            interactive: true,
            runs: Runs::Script,
        }],
    });
    let effects = e.handle(Event::Invoke {
        session,
        command: "view".into(),
    });
    let [Effect::RunScript(ref call)] = effects[..] else {
        panic!("{effects:?}");
    };
    assert!(call.buffers.iter().any(|name| name == MESSAGES));
    let ticket = call.ticket;
    let result = Ok(ScriptOutcome {
        actions: vec![Action::Show(MESSAGES.into())],
        ..ScriptOutcome::default()
    });
    e.handle(Event::ScriptDone { ticket, result });
    assert_eq!(buffer_of(e, session).name(), MESSAGES);
}

#[test]
fn the_message_area_shows_the_latest_message_until_the_next_input() {
    let mut e = editor(&[1, 2]);
    assert_eq!(echo(&e, A), None);
    press(&mut e, A, "C-x z");
    assert_eq!(echo(&e, A), Some("C-x z is undefined"));
    assert_eq!(echo(&e, B), None);

    // Another session's input, and things that are not input, leave it.
    typed(&mut e, B, "b");
    e.handle(Event::Viewport {
        session: A,
        rows: 3,
    });
    e.handle(Event::Scroll {
        session: A,
        window: None,
        lines: 1,
        offset: 0,
    });
    assert_eq!(echo(&e, A), Some("C-x z is undefined"));

    // The next input ends it, even one that only begins a key sequence.
    press(&mut e, A, "C-x");
    assert_eq!(echo(&e, A), None);
    assert_eq!(logged(&e), ["C-x z is undefined"]);
}

#[test]
fn the_messages_buffer_keeps_what_everyone_was_told() {
    let mut e = editor(&[1, 2]);
    press(&mut e, A, "C-b");
    press(&mut e, B, "C-x z");
    press(&mut e, A, "C-b");
    assert_eq!(
        logged(&e),
        [
            "Beginning of buffer",
            "C-x z is undefined",
            "Beginning of buffer"
        ]
    );
    assert!(!messages_buffer(&e).1.buffer().is_modified());
}

#[test]
fn only_the_editor_changes_the_messages_buffer() {
    let mut e = editor(&[1]);
    press(&mut e, A, "C-b");
    view_messages(&mut e, A);
    let told = "Beginning of buffer\n";
    assert_eq!(text(&e, A), told);

    for keys in ["x", "RET", "DEL", "C-d"] {
        press(&mut e, A, keys);
        assert!(text(&e, A).starts_with(told), "{keys}");
    }
    assert!(said(&press(&mut e, A, "x"), A, "the buffer is read-only"));
    assert!(said(&press(&mut e, A, "C-/"), A, "the buffer is read-only"));

    // Nor may a client or a script.
    let id = messages_buffer(&e).0;
    let version = messages_buffer(&e).1.buffer().version();
    let transaction = Transaction::new(
        version,
        ChangeSet::insert(0, "forged"),
        Author::Agent("helper".into()).into(),
    );
    let effects = e.handle(Event::Edit {
        buffer: id,
        transaction,
    });
    assert!(matches!(
        effects[..],
        [Effect::EditRejected {
            error: ApplyError::ReadOnly,
            ..
        }]
    ));
    let effects = e.handle(Event::Invoke {
        session: A,
        command: "view".into(),
    });
    let [Effect::RunScript(ref call)] = effects[..] else {
        panic!("{effects:?}");
    };
    let ticket = call.ticket;
    let result = Ok(ScriptOutcome {
        changes: ChangeSet::insert(0, "forged"),
        ..ScriptOutcome::default()
    });
    let effects = e.handle(Event::ScriptDone { ticket, result });
    assert!(said(
        &effects,
        A,
        "view did nothing: the buffer is read-only"
    ));
    assert!(!text(&e, A).contains("forged"));

    // Moving and selecting are allowed.
    press(&mut e, A, "M-<");
    assert_eq!(cursor(&e, A), 0);
    press(&mut e, A, "C-f");
    assert_eq!(cursor(&e, A), 1);
}

#[test]
fn a_window_at_the_end_of_the_messages_follows_them_and_others_stay() {
    let mut e = editor(&[1, 2, 3]);
    for session in [A, B] {
        view_messages(&mut e, session);
        e.handle(Event::Viewport { session, rows: 3 });
    }
    // B reads from the start; A stays at the end.
    let c = SessionId(3);
    press(&mut e, c, "C-b");
    press(&mut e, B, "M-<");
    for _ in 0..9 {
        press(&mut e, c, "C-b");
    }
    assert_eq!(cursor(&e, A), text(&e, A).len());
    assert_eq!(e.first_line(A), Some(8));
    assert_eq!(cursor(&e, B), 0);
    assert_eq!(e.first_line(B), Some(0));

    // A window scrolled away from its cursor is not pulled back.
    e.handle(Event::Scroll {
        session: B,
        window: None,
        lines: 4,
        offset: 0,
    });
    press(&mut e, c, "C-b");
    assert_eq!(e.first_line(B), Some(4));
}

#[test]
fn old_and_long_messages_are_cut_short() {
    let mut e = editor(&[1]);
    view_messages(&mut e, A);
    for number in 0..MESSAGE_LINES + 5 {
        e.handle(Event::Invoke {
            session: A,
            command: format!("none-{number}"),
        });
    }
    let lines = logged(&e);
    assert_eq!(lines.len(), MESSAGE_LINES);
    assert_eq!(lines[0], "no command named none-5");
    assert_eq!(
        lines[MESSAGE_LINES - 1],
        format!("no command named none-{}", MESSAGE_LINES + 4)
    );

    // Cut between characters.
    let effects = e.handle(Event::Invoke {
        session: A,
        command: "é".repeat(MESSAGE_BYTES),
    });
    let told = &common::messages(&effects)[0].1;
    assert!(told.len() <= MESSAGE_BYTES && told.len() > MESSAGE_BYTES - 4);
    assert_eq!(echo(&e, A), Some(told.as_str()));
    assert_eq!(logged(&e).last(), Some(told));
}

#[test]
fn a_command_may_show_a_buffer_which_must_exist() {
    let mut e = editor(&[1]);
    view_messages(&mut e, A);
    let effects = e.handle(Event::Invoke {
        session: A,
        command: "view".into(),
    });
    let [Effect::RunScript(ref call)] = effects[..] else {
        panic!("{effects:?}");
    };
    let ticket = call.ticket;
    let result = Ok(ScriptOutcome {
        actions: vec![
            Action::Show("*scratch*".into()),
            Action::Show("nowhere".into()),
        ],
        ..ScriptOutcome::default()
    });
    // The last request to show counts.
    let effects = e.handle(Event::ScriptDone { ticket, result });
    assert!(said(&effects, A, "no buffer named nowhere"));
    assert_eq!(buffer_of(&e, A).name(), MESSAGES);
}

/// The requests for recovery copies among the effects: the path and, unless the copy
/// is to be removed, the text it is to hold.
fn copies_asked(effects: &[Effect]) -> Vec<(RequestId, PathBuf, Option<String>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AutoSave {
                request,
                path,
                contents,
            } => {
                let text = contents.as_ref().map(|(kept, _)| kept.text.to_string());
                Some((*request, path.clone(), text))
            }
            _ => None,
        })
        .collect()
}

/// Ticks, and gives the one copy asked for, if any is.
fn tick(e: &mut Editor) -> Option<(RequestId, Option<String>)> {
    let mut asked = copies_asked(&e.handle(Event::AutoSave));
    assert!(asked.len() <= 1, "{asked:?}");
    asked.pop().map(|(request, _, text)| (request, text))
}

fn copied(e: &mut Editor, request: RequestId) -> Vec<Effect> {
    e.handle(Event::AutoSaved {
        request,
        result: Ok(()),
    })
}

#[test]
fn only_unsaved_changes_to_files_are_copied() {
    let mut e = editor(&[1]);
    // Neither a buffer with no file nor the messages.
    typed(&mut e, A, "scratch");
    press(&mut e, A, "C-x z");
    assert_eq!(tick(&mut e), None);
    open(&mut e, A, "/f", "");
    assert_eq!(tick(&mut e), None);

    typed(&mut e, A, "one");
    let (first, text) = tick(&mut e).unwrap();
    assert_eq!(text.as_deref(), Some("one"));
    // One at a time, and not again while nothing changes.
    typed(&mut e, A, " two");
    assert_eq!(tick(&mut e), None);
    assert!(copied(&mut e, first).is_empty());
    let (second, text) = tick(&mut e).unwrap();
    assert_eq!(text.as_deref(), Some("one two"));
    copied(&mut e, second);
    assert_eq!(tick(&mut e), None);

    // Saved, the copy goes at once.
    let (write, _) = write_of(&press(&mut e, A, "C-x C-s"));
    let asked = copies_asked(&written(&mut e, write));
    let [(remove, ref path, None)] = asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(path, Path::new("/f"));
    copied(&mut e, remove);
    assert_eq!(tick(&mut e), None);

    // So does one whose changes are all undone, at the next tick.
    typed(&mut e, A, "!");
    let (third, _) = tick(&mut e).unwrap();
    copied(&mut e, third);
    press(&mut e, A, "C-/");
    let (remove, text) = tick(&mut e).unwrap();
    assert_eq!(text, None);
    copied(&mut e, remove);
    assert_eq!(tick(&mut e), None);
}

#[test]
fn a_file_saved_while_it_is_being_copied_loses_the_copy() {
    let mut e = editor(&[1]);
    open(&mut e, A, "/f", "");
    typed(&mut e, A, "x");
    let (copy, _) = tick(&mut e).unwrap();
    let (write, _) = write_of(&press(&mut e, A, "C-x C-s"));
    // Not while the copy is under way, or the two could finish in either order.
    assert!(copies_asked(&written(&mut e, write)).is_empty());
    assert!(e.is_writing());
    let asked = copies_asked(&copied(&mut e, copy));
    let [(remove, _, None)] = asked[..] else {
        panic!("{asked:?}");
    };
    copied(&mut e, remove);
    assert!(!e.is_writing());
}

#[test]
fn a_copy_that_fails_is_told_once_and_tried_again() {
    let mut e = editor(&[1, 2]);
    open(&mut e, A, "/f", "");
    typed(&mut e, A, "x");
    let fail = |e: &mut Editor| {
        let (request, text) = tick(e).unwrap();
        assert_eq!(text.as_deref(), Some("x"));
        let result = Err("no space".to_owned());
        common::messages(&e.handle(Event::AutoSaved { request, result }))
    };
    let told = "cannot keep a recovery copy of f: no space".to_owned();
    assert_eq!(fail(&mut e), [(A, told.clone()), (B, told.clone())]);
    assert_eq!(fail(&mut e), []);
    let (request, _) = tick(&mut e).unwrap();
    copied(&mut e, request);
    // After one that worked, the next failure is news again.
    typed(&mut e, A, "y");
    let (request, _) = tick(&mut e).unwrap();
    let result = Err("no space".to_owned());
    let effects = e.handle(Event::AutoSaved { request, result });
    assert!(said(&effects, A, &told));
}

/// Opens `/f` where an earlier run has kept `kept`.
fn open_kept(e: &mut Editor, session: SessionId, contents: &str, kept: &str) -> Vec<Effect> {
    let effects = e.handle(Event::OpenFile {
        session,
        path: "/f".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let Event::FileRead { request, result } = common::read(request, "/f", contents) else {
        unreachable!()
    };
    let mut found = result.unwrap();
    found.recovery = Some(decode(kept.as_bytes()).unwrap().0);
    e.handle(Event::FileRead {
        request,
        result: Ok(found),
    })
}

/// Runs a command that asks the core for `action`.
fn act(e: &mut Editor, session: SessionId, action: Action) -> Vec<Effect> {
    e.handle(Event::Define {
        definitions: vec![Definition {
            name: "act".into(),
            description: "Act.".into(),
            category: "test".into(),
            example: "C-t".into(),
            interactive: true,
            runs: Runs::Script,
        }],
    });
    let effects = e.handle(Event::Invoke {
        session,
        command: "act".into(),
    });
    let [Effect::RunScript(ref call)] = effects[..] else {
        panic!("{effects:?}");
    };
    let ticket = call.ticket;
    let result = Ok(ScriptOutcome {
        actions: vec![action],
        ..ScriptOutcome::default()
    });
    e.handle(Event::ScriptDone { ticket, result })
}

fn discards(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::DiscardRecovery { .. }))
        .count()
}

#[test]
fn recovered_text_is_offered_put_back_by_choice_and_gone_once_saved() {
    let mut e = editor(&[1]);
    let effects = open_kept(&mut e, A, "saved\n", "unsaved\n");
    assert!(said(
        &effects,
        A,
        "f has unsaved changes from an earlier run: recover-this-file (C-x M-r) puts them back"
    ));
    assert_eq!(discards(&effects), 0);
    // Nothing has changed yet.
    assert_eq!(text(&e, A), "saved\n");
    assert!(!buffer_of(&e, A).buffer().is_modified());

    // Saving without recovering keeps it for another time.
    typed(&mut e, A, "mine ");
    let (write, _) = write_of(&press(&mut e, A, "C-x C-s"));
    assert_eq!(discards(&written(&mut e, write)), 0);

    act(&mut e, A, Action::Recover);
    assert_eq!(text(&e, A), "unsaved\n");
    assert!(buffer_of(&e, A).buffer().is_modified());
    // It is a change like any other, and can be put back again after an undo.
    press(&mut e, A, "C-/");
    assert_eq!(text(&e, A), "mine saved\n");
    act(&mut e, A, Action::Recover);

    let (write, contents) = write_of(&press(&mut e, A, "C-x C-s"));
    assert_eq!(contents, "unsaved\n");
    // A write that fails leaves it.
    let effects = e.handle(Event::FileWritten {
        request: write,
        result: Err(WriteError::Failed("no space".into())),
    });
    assert_eq!(discards(&effects), 0);
    let (write, _) = write_of(&press(&mut e, A, "C-x C-s"));
    assert_eq!(discards(&written(&mut e, write)), 1);
    assert!(said(
        &act(&mut e, A, Action::Recover),
        A,
        "There is nothing to recover"
    ));
}

#[test]
fn recovered_text_can_be_discarded_and_a_stale_copy_goes_unasked() {
    let mut e = editor(&[1]);
    let effects = open_kept(&mut e, A, "same\n", "same\n");
    assert_eq!(discards(&effects), 1);
    assert!(common::messages(&effects).is_empty());

    let mut e = editor(&[1]);
    open_kept(&mut e, A, "saved\n", "unsaved\n");
    let effects = act(&mut e, A, Action::DiscardRecovery);
    assert_eq!(discards(&effects), 1);
    assert_eq!(text(&e, A), "saved\n");
    for (action, refusal) in [
        (Action::Recover, "There is nothing to recover"),
        (Action::DiscardRecovery, "There is nothing to discard"),
    ] {
        assert!(said(&act(&mut e, A, action), A, refusal));
    }
}

#[test]
fn brackets_come_in_pairs_and_keep_lines_indented() {
    let set = || {
        let mut e = editor(&[1]);
        let setting = |name: &str, value| StyleChange::Setting {
            name: name.into(),
            value,
        };
        e.handle(Event::Restyle {
            changes: vec![
                setting("auto-pairs", Setting::Text("()[]{}\"\"".into())),
                setting("smart-indent", Setting::Bool(true)),
            ],
        });
        e
    };
    let mut e = set();
    // A pair, gone over, and not made again before a word.
    typed(&mut e, A, "f(\"a\")");
    assert_eq!(text(&e, A), "f(\"a\")");
    assert_eq!(cursor(&e, A), 6);
    press(&mut e, A, "C-a");
    typed(&mut e, A, "(");
    assert_eq!(text(&e, A), "(f(\"a\")");
    // Backspace between a pair takes both.
    press(&mut e, A, "C-e");
    typed(&mut e, A, " [");
    press(&mut e, A, "DEL");
    assert_eq!(text(&e, A), "(f(\"a\") ");
    // A line broken between brackets, and a closing one typed further in.
    let mut e = set();
    typed(&mut e, A, "  {");
    // What Return runs in the editor as it is configured.
    let broken = |e: &mut Editor| {
        let command = "newline-and-indent".into();
        e.handle(Event::Invoke {
            session: A,
            command,
        });
    };
    broken(&mut e);
    assert_eq!(text(&e, A), "  {\n      \n  }");
    typed(&mut e, A, "(");
    broken(&mut e);
    typed(&mut e, A, "x");
    assert_eq!(text(&e, A), "  {\n      (\n          x\n      )\n  }");
    // A closing one already further down is gone to.
    press(&mut e, A, "C-e");
    broken(&mut e);
    typed(&mut e, A, ")");
    assert_eq!(text(&e, A), "  {\n      (\n          x\n      )\n  }");
    assert_eq!(cursor(&e, A), 31);
    // With nothing typed in pairs, a closing bracket still goes back to its line.
    let mut e = set();
    e.handle(Event::Restyle {
        changes: vec![StyleChange::Setting {
            name: "auto-pairs".into(),
            value: Setting::Text(String::new()),
        }],
    });
    typed(&mut e, A, "{");
    broken(&mut e);
    typed(&mut e, A, "}");
    assert_eq!(text(&e, A), "{\n}");
}

#[test]
fn a_servers_changes_can_be_seen_before_they_are_made() {
    let mut e = editor(&[1]);
    open(&mut e, A, "/f", "one\ntwo\n");
    e.handle(Event::Restyle {
        changes: vec![StyleChange::Setting {
            name: "preview-server-changes".into(),
            value: Setting::Bool(true),
        }],
    });
    let asked = || Event::ServerEdit {
        session: A,
        token: 7,
        command: "format-buffer".into(),
        edit: Ok(ServerEdit {
            confirm: Vec::new(),
            operations: Vec::new(),
            files: vec![FileEdit {
                path: "/f".into(),
                version: None,
                edits: vec![TextEdit {
                    start: (1, 0),
                    end: (1, 3),
                    text: "2".into(),
                }],
            }],
            utf8: true,
        }),
    };
    let invoke = |e: &mut Editor, command: &str| {
        e.handle(Event::Invoke {
            session: A,
            command: command.into(),
        })
    };
    e.handle(asked());
    let shown = "▾ lines 1–2\n     1    1  one\n┆    2       two\n▎         2  2\n";
    assert!(text(&e, A).ends_with(shown));
    invoke(&mut e, "discard-server-changes");
    assert_eq!(text(&e, A), "one\ntwo\n");
    e.handle(asked());
    invoke(&mut e, "apply-server-changes");
    let named = |open: &&OpenBuffer| open.name() == "f";
    let shown = e.buffers().map(|(_, open)| open).find(named).unwrap();
    assert_eq!(shown.buffer().text().to_string(), "one\n2\n");
}

#[test]
fn changes_a_server_says_to_agree_to_are_shown_first() {
    let mut e = editor(&[1]);
    open(&mut e, A, "/f", "one\n");
    e.handle(Event::ServerEdit {
        session: A,
        token: 7,
        command: "rename-symbol".into(),
        edit: Ok(ServerEdit {
            confirm: vec!["Also in comments".into()],
            operations: Vec::new(),
            files: vec![FileEdit {
                path: "/f".into(),
                version: None,
                edits: vec![TextEdit {
                    start: (0, 0),
                    end: (0, 3),
                    text: "1".into(),
                }],
            }],
            utf8: true,
        }),
    });
    // With no setting asking for it.
    assert!(text(&e, A).starts_with("To agree to: Also in comments\n"));
}
