//! How buffers behave, by example.

use vyne_core::*;

const ME: ViewId = ViewId(1);
const OTHER: ViewId = ViewId(2);
const ME_AUTHOR: Author = Author::User(1);

fn buffer(text: &str) -> Buffer {
    let mut buffer = Buffer::new(Text::from(text), FileFormat::default());
    buffer.attach_view(ME);
    buffer.attach_view(OTHER);
    buffer
}

fn typing(buffer: &Buffer, at: usize, text: &str, group: Option<u64>) -> Transaction {
    Transaction {
        view: Some(ME),
        group,
        ..Transaction::new(
            buffer.version(),
            ChangeSet::insert(at, text),
            Origin::user(1),
        )
    }
}

/// A change made by user `who` against the current text, without a view.
fn apply_as(buffer: &mut Buffer, who: u64, changes: ChangeSet) {
    let transaction = Transaction::new(buffer.version(), changes, Origin::user(who));
    buffer.apply(transaction).unwrap();
}

fn insert(buffer: &mut Buffer, who: u64, at: usize, text: &str) {
    apply_as(buffer, who, ChangeSet::insert(at, text));
}

fn delete(buffer: &mut Buffer, who: u64, range: std::ops::Range<usize>) {
    apply_as(buffer, who, ChangeSet::replace(range, "").unwrap());
}

/// The change, limited to a text of `len` bytes.
fn clip(changes: &ChangeSet, len: usize) -> ChangeSet {
    let edits = changes
        .edits()
        .iter()
        .map(|edit| Edit::new(edit.start.min(len)..edit.end.min(len), edit.text.clone()));
    ChangeSet::new(edits).unwrap()
}

fn text(buffer: &Buffer) -> String {
    buffer.text().to_string()
}

fn cursor(buffer: &Buffer, view: ViewId) -> usize {
    buffer.selection(view).unwrap().primary().head
}

#[test]
fn the_authors_cursor_follows_typing_and_others_stay() {
    let mut b = buffer("");
    b.apply(typing(&b, 0, "hello", None)).unwrap();
    assert_eq!(cursor(&b, ME), 5);
    assert_eq!(cursor(&b, OTHER), 0);
}

#[test]
fn a_stale_transaction_is_moved_past_newer_changes() {
    let mut b = buffer("one two");
    let base = b.version();
    b.apply(typing(&b, 0, "zero ", None)).unwrap();

    let late = Transaction {
        view: Some(OTHER),
        selection: Some(Selection::cursor(8)),
        ..Transaction::new(
            base,
            ChangeSet::insert(7, "!"),
            Author::Agent("helper".into()).into(),
        )
    };
    b.apply(late).unwrap();
    assert_eq!(text(&b), "zero one two!");
    assert_eq!(cursor(&b, OTHER), 13);
}

#[test]
fn a_conflicting_transaction_changes_nothing() {
    let mut b = buffer("abcdef");
    let base = b.version();
    let first = Transaction::new(
        base,
        ChangeSet::replace(1..4, "X").unwrap(),
        Origin::user(1),
    );
    let made = b.apply(first).unwrap();

    let second = Transaction::new(
        base,
        ChangeSet::replace(3..5, "Y").unwrap(),
        Origin::user(2),
    );
    assert_eq!(
        b.apply(second),
        Err(ApplyError::Conflict { with: made.version })
    );
    assert_eq!(text(&b), "aXef");
    assert_eq!(b.version(), made.version);
}

#[test]
fn requests_that_do_not_fit_are_refused() {
    let mut b = buffer("é");
    let now = b.version();
    let splits = Transaction::new(now, ChangeSet::insert(1, "x"), Origin::user(1));
    assert_eq!(
        b.apply(splits),
        Err(ApplyError::Invalid(ChangeError::SplitsCharacter {
            offset: 1
        }))
    );
    let beyond = Transaction::new(now, ChangeSet::insert(9, "x"), Origin::user(1));
    assert!(matches!(
        b.apply(beyond),
        Err(ApplyError::Invalid(ChangeError::OutOfBounds { .. }))
    ));
    assert_eq!(
        b.set_selection(ME, now, Selection::cursor(1)),
        Err(ApplyError::InvalidSelection)
    );
    assert_eq!(
        b.set_selection(ViewId(9), now, Selection::cursor(0)),
        Err(ApplyError::UnknownView)
    );
    assert_eq!(
        b.undo(&ME_AUTHOR, Some(ViewId(9))),
        Err(ApplyError::UnknownView)
    );

    let mut ahead = buffer("");
    ahead.apply(typing(&ahead, 0, "x", None)).unwrap();
    let future = Transaction::new(ahead.version(), ChangeSet::default(), Origin::user(1));
    assert_eq!(b.apply(future), Err(ApplyError::FutureVersion));
    assert_eq!(text(&b), "é");
}

/// A request is checked against the text it was computed from, even where newer
/// changes would hide that it never fitted.
#[test]
fn a_stale_request_is_checked_against_its_own_base() {
    let mut b = buffer("éx");
    let base = b.version();
    let replace = Transaction::new(
        base,
        ChangeSet::replace(0..2, "e").unwrap(),
        Origin::user(1),
    );
    b.apply(replace).unwrap();

    assert_eq!(
        b.set_selection(ME, base, Selection::cursor(1)),
        Err(ApplyError::InvalidSelection)
    );
    let splits = Transaction::new(base, ChangeSet::insert(1, "y"), Origin::user(2));
    assert!(matches!(b.apply(splits), Err(ApplyError::Invalid(_))));
}

/// Deleted text comes back where it was, in whichever order two authors who
/// deleted neighbouring letters undo.
#[test]
fn deleted_text_returns_in_its_original_order() {
    for (first, second) in [(2..3, 1..2), (1..2, 1..2)] {
        for undo_order in [[1, 2], [2, 1]] {
            let mut b = buffer("abcd");
            delete(&mut b, 1, first.clone());
            delete(&mut b, 2, second.clone());
            for author in undo_order {
                b.undo(&Author::User(author), None).unwrap().unwrap();
            }
            assert_eq!(text(&b), "abcd", "{first:?} {second:?} {undo_order:?}");
        }
    }
}

#[test]
fn undo_reverses_only_the_authors_own_changes() {
    let mut b = buffer("");
    insert(&mut b, 1, 0, "mine ");
    insert(&mut b, 2, 5, "theirs");
    b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "theirs");
    assert_eq!(b.undo(&ME_AUTHOR, Some(ME)), Ok(None));
}

#[test]
fn others_changes_keep_what_i_can_redo() {
    let mut b = buffer("");
    insert(&mut b, 1, 0, "mine ");
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    insert(&mut b, 2, 0, "theirs");
    b.redo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert!(text(&b).contains("mine "), "{}", text(&b));
    assert!(text(&b).contains("theirs"), "{}", text(&b));

    // My own new change does discard it.
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    insert(&mut b, 1, 0, "new ");
    assert_eq!(b.redo(&ME_AUTHOR, Some(ME)), Ok(None));
}

#[test]
fn undo_waits_while_another_author_has_changed_the_same_text() {
    let agent = Author::Agent("helper".into());
    let blocked = Err(ApplyError::Blocked { by: agent.clone() });

    // The agent deletes some or all of my text, or types inside it.
    for change in [
        ChangeSet::replace(1..3, "").unwrap(),
        ChangeSet::replace(0..2, "").unwrap(),
        ChangeSet::replace(0..5, "").unwrap(),
        ChangeSet::insert(2, "--"),
        ChangeSet::replace(3..6, "XY").unwrap(),
    ] {
        let mut b = buffer("");
        insert(&mut b, 1, 0, "hello");
        insert(&mut b, 1, 5, "!");
        b.undo(&ME_AUTHOR, Some(ME)).unwrap();
        let theirs = Transaction::new(b.version(), clip(&change, 5), agent.clone().into());
        b.apply(theirs).unwrap();
        let before = text(&b);

        assert_eq!(b.undo(&ME_AUTHOR, Some(ME)), blocked, "{change:?}");
        assert_eq!(text(&b), before);
        // Once the agent's change is reverted, mine can be.
        b.undo(&agent, None).unwrap().unwrap();
        b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
        assert_eq!(text(&b), "", "{change:?}");
    }
}

/// Redoing must not put text back in the middle of what someone has since
/// deleted.
#[test]
fn text_does_not_return_inside_another_authors_deletion() {
    let limits = Limits {
        undo: 2,
        ..Limits::default()
    };
    for forgotten in [false, true] {
        let mut b = Buffer::with_limits(Text::from("abcd"), FileFormat::default(), limits);
        insert(&mut b, 1, 2, "--");
        b.undo(&ME_AUTHOR, None).unwrap();
        delete(&mut b, 2, 1..3);
        if forgotten {
            for _ in 0..20 {
                let end = b.text().len();
                insert(&mut b, 2, end, ".");
            }
        }
        assert_eq!(
            b.redo(&ME_AUTHOR, None),
            Err(ApplyError::Blocked {
                by: Author::User(2)
            }),
            "{forgotten}"
        );
    }
}

/// Grouping must never leave two authors each waiting for the other.
#[test]
fn a_group_ends_once_another_author_is_in_its_way() {
    let mut b = buffer("");
    b.apply(typing(&b, 0, "abc", Some(7))).unwrap();
    delete(&mut b, 2, 1..2);
    insert(&mut b, 2, 1, "XY");
    // I now change their text, in what would have been the same group.
    let overwrite = Transaction {
        changes: ChangeSet::replace(1..2, "z").unwrap(),
        selection: None,
        ..typing(&b, 0, "", Some(7))
    };
    b.apply(overwrite).unwrap();
    assert_eq!(text(&b), "azYc");

    b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "aXYc");
    b.undo(&Author::User(2), None).unwrap().unwrap();
    b.undo(&Author::User(2), None).unwrap().unwrap();
    b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "");
}

#[test]
fn typing_after_someones_replacement_does_not_block_its_undo() {
    let mut b = buffer("a foo");
    apply_as(&mut b, 1, ChangeSet::replace(2..5, "bar").unwrap());
    insert(&mut b, 2, 5, "!");
    b.undo(&ME_AUTHOR, None).unwrap().unwrap();
    assert_eq!(text(&b), "a foo!");
}

/// What was built on someone's text cannot be redone while that text is gone.
#[test]
fn redo_waits_for_the_text_it_was_built_on() {
    for change in [
        ChangeSet::replace(1..4, "").unwrap(),
        ChangeSet::insert(2, "--"),
    ] {
        let mut b = buffer("");
        insert(&mut b, 2, 0, "hello");
        apply_as(&mut b, 1, change.clone());
        let after = text(&b);
        b.undo(&ME_AUTHOR, None).unwrap().unwrap();
        b.undo(&Author::User(2), None).unwrap().unwrap();

        assert_eq!(
            b.redo(&ME_AUTHOR, None),
            Err(ApplyError::Blocked {
                by: Author::User(2)
            }),
            "{change:?}"
        );
        b.redo(&Author::User(2), None).unwrap().unwrap();
        b.redo(&ME_AUTHOR, None).unwrap().unwrap();
        assert_eq!(text(&b), after);
    }
}

#[test]
fn text_next_to_mine_does_not_block_undo() {
    let mut b = buffer("");
    insert(&mut b, 1, 0, "mine");
    insert(&mut b, 2, 0, "<");
    insert(&mut b, 2, 5, ">");
    b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "<>");
}

#[test]
fn redo_waits_while_another_author_has_changed_the_same_text() {
    let mut b = buffer("one two three");
    delete(&mut b, 1, 4..8);
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    insert(&mut b, 2, 5, "!");
    assert_eq!(
        b.redo(&ME_AUTHOR, Some(ME)),
        Err(ApplyError::Blocked {
            by: Author::User(2)
        })
    );
    assert_eq!(text(&b), "one t!wo three");
    b.undo(&Author::User(2), None).unwrap();
    b.redo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "one three");
}

/// The history forgets old changes, but not that someone else's are in the way.
#[test]
fn a_forgotten_change_by_another_author_still_blocks() {
    let limits = Limits {
        undo: 2,
        ..Limits::default()
    };
    let mut b = Buffer::with_limits(Text::new(), FileFormat::default(), limits);
    insert(&mut b, 1, 0, "hello");
    delete(&mut b, 2, 1..3);
    for _ in 0..20 {
        let end = b.text().len();
        insert(&mut b, 2, end, ".");
    }
    assert_eq!(
        b.undo(&ME_AUTHOR, None),
        Err(ApplyError::Blocked {
            by: Author::User(2)
        })
    );
}

#[test]
fn only_changes_within_the_limit_can_be_undone() {
    let limits = Limits {
        undo: 3,
        ..Limits::default()
    };
    let mut b = Buffer::with_limits(Text::new(), FileFormat::default(), limits);
    for (at, letter) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
        insert(&mut b, 1, at, letter);
    }
    while b.undo(&ME_AUTHOR, None).unwrap().is_some() {}
    assert_eq!(text(&b), "ab");
}

#[test]
fn a_command_a_person_runs_is_theirs_to_undo() {
    let mut b = buffer("x");
    let format = Transaction::new(
        b.version(),
        ChangeSet::insert(1, " formatted"),
        Origin::user(1).via("format-buffer"),
    );
    b.apply(format).unwrap();
    assert_eq!(b.undo_command(&ME_AUTHOR), Some("format-buffer"));
    b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "x");
}

#[test]
fn grouped_typing_is_undone_together_and_restores_the_cursor() {
    let mut b = buffer("");
    for (at, letter) in ["a", "b", "c"].into_iter().enumerate() {
        b.apply(typing(&b, at, letter, Some(7))).unwrap();
    }
    b.undo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "");
    assert_eq!(cursor(&b, ME), 0);
    b.redo(&ME_AUTHOR, Some(ME)).unwrap().unwrap();
    assert_eq!(text(&b), "abc");
    assert_eq!(cursor(&b, ME), 3);
}

#[test]
fn others_changes_do_not_split_my_group() {
    let mut b = buffer("");
    b.apply(typing(&b, 0, "a", Some(7))).unwrap();
    insert(&mut b, 2, 1, "-");
    b.apply(typing(&b, 2, "b", Some(7))).unwrap();

    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    assert_eq!(text(&b), "-");
}

#[test]
fn a_group_does_not_continue_across_an_undo() {
    let mut b = buffer("");
    b.apply(typing(&b, 0, "a", Some(7))).unwrap();
    b.apply(typing(&b, 1, "b", None)).unwrap();
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    b.apply(typing(&b, 1, "c", Some(7))).unwrap();
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    assert_eq!(text(&b), "a");
}

#[test]
fn a_group_needs_the_same_view_and_command() {
    let mut b = buffer("");
    b.apply(typing(&b, 0, "a", Some(7))).unwrap();
    let command = Transaction {
        origin: Origin::user(1).via("fill"),
        ..typing(&b, 1, "b", Some(7))
    };
    b.apply(command).unwrap();
    let elsewhere = Transaction {
        view: Some(OTHER),
        origin: Origin::user(1).via("fill"),
        ..typing(&b, 2, "c", Some(7))
    };
    b.apply(elsewhere).unwrap();

    b.undo(&ME_AUTHOR, None).unwrap();
    assert_eq!(text(&b), "ab");
    b.undo(&ME_AUTHOR, None).unwrap();
    assert_eq!(text(&b), "a");
}

#[test]
fn edits_that_touch_become_one() {
    let changes = ChangeSet::new([
        Edit::new(1..1, "a"),
        Edit::new(1..2, "b"),
        Edit::new(2..3, ""),
        Edit::new(5..5, ""),
    ])
    .unwrap();
    assert_eq!(changes.edits(), [Edit::new(1..3, "ab")]);
    assert_eq!(
        ChangeSet::new([Edit::new(2..4, ""), Edit::new(3..3, "x")]),
        Err(ChangeError::Unordered { at: 3 })
    );
}

#[test]
fn modified_follows_the_changes_in_effect() {
    let mut b = buffer("a");
    assert!(!b.is_modified());
    insert(&mut b, 1, 1, "b");
    assert!(b.is_modified());

    // Saved from a snapshot while editing continued.
    let snapshot = b.snapshot();
    insert(&mut b, 1, 2, "c");
    b.mark_saved(&snapshot);
    assert!(b.is_modified());

    b.undo(&ME_AUTHOR, None).unwrap();
    assert!(!b.is_modified());
    b.undo(&ME_AUTHOR, None).unwrap();
    assert!(b.is_modified());
    b.redo(&ME_AUTHOR, None).unwrap();
    assert!(!b.is_modified());

    // Someone else's change after saving: undoing mine matches nothing saved.
    insert(&mut b, 2, 0, "z");
    b.undo(&ME_AUTHOR, None).unwrap();
    assert!(b.is_modified());
    // With both back to the saved set of changes, it is unmodified again.
    b.redo(&ME_AUTHOR, None).unwrap();
    b.undo(&Author::User(2), None).unwrap();
    assert!(!b.is_modified());
}

#[test]
fn a_snapshot_stays_as_it_was_on_another_thread() {
    let mut b = buffer("before");
    let snapshot = b.snapshot();
    let reader = std::thread::spawn(move || snapshot.text.to_string());
    b.apply(typing(&b, 0, "after ", None)).unwrap();
    assert_eq!(reader.join().unwrap(), "before");
}

#[test]
fn line_endings_and_the_byte_order_mark_survive_editing() {
    let (text, format) = decode(b"\xEF\xBB\xBFone\r\ntwo\r\n").unwrap();
    assert_eq!(format.line_ending, LineEnding::CrLf);
    let mut b = Buffer::new(text, format);
    let end = b.text().len();
    b.apply(Transaction::new(
        b.version(),
        ChangeSet::insert(end, "three\n"),
        Origin::user(1),
    ))
    .unwrap();
    let mut written = Vec::new();
    encode(b.text(), b.format(), &mut written).unwrap();
    assert_eq!(written, b"\xEF\xBB\xBFone\r\ntwo\r\nthree\r\n");
}

#[test]
fn text_that_is_not_utf8_is_refused() {
    assert_eq!(decode(b"ok\xff").unwrap_err().offset, 2);
}
