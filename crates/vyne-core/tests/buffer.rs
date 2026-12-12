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

/// What each of the author's states holds, by its number.
fn all_states(b: &Buffer) -> Vec<(u64, String)> {
    let states = b.undo_states(&ME_AUTHOR).into_iter();
    states
        .map(|state| {
            let [_, text] = b.undo_texts(&ME_AUTHOR, state.id).unwrap().unwrap();
            (state.id, text.to_string())
        })
        .collect()
}

#[test]
fn text_typed_over_after_an_undo_can_be_gone_back_to() {
    let mut b = buffer("");
    let go = |b: &mut Buffer, steps| {
        let target = UndoTarget::Steps(steps);
        let applied = b.undo_to(&ME_AUTHOR, Some(ME), target);
        (applied.unwrap().is_some(), b.text().to_string())
    };
    insert(&mut b, 1, 0, "one");
    insert(&mut b, 1, 3, " two");
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    insert(&mut b, 1, 3, " three");
    // Plain undo and redo keep to the branch.
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    b.redo(&ME_AUTHOR, Some(ME)).unwrap();
    assert_eq!(b.text().to_string(), "one three");
    assert_eq!(b.redo(&ME_AUTHOR, Some(ME)), Ok(None));

    let states = b.undo_states(&ME_AUTHOR);
    let told: Vec<_> = states
        .iter()
        .map(|state| (state.reach, state.inserted.as_str(), state.saved))
        .collect();
    assert_eq!(
        told,
        [
            (UndoReach::Undo(2), "", true),
            (UndoReach::Undo(1), "one", false),
            (UndoReach::Branch, " two", false),
            (UndoReach::Undo(0), " three", false),
        ]
    );
    assert_eq!(go(&mut b, -1), (true, "one two".to_owned()));
    assert_eq!(go(&mut b, -1), (true, "one".to_owned()));
    assert_eq!(go(&mut b, -1), (true, String::new()));
    assert!(!b.is_modified());
    assert_eq!(go(&mut b, -1), (false, String::new()));
    assert_eq!(go(&mut b, 2), (true, "one two".to_owned()));
    // Undo goes on from there, and redo back along the same branch.
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    assert_eq!(b.text().to_string(), "one");
    b.redo(&ME_AUTHOR, Some(ME)).unwrap();
    assert_eq!(b.text().to_string(), "one two");
    assert_eq!(go(&mut b, 9), (true, "one three".to_owned()));
    assert_eq!(
        b.undo_to(&ME_AUTHOR, Some(ME), UndoTarget::State(99)),
        Ok(None)
    );
}

#[test]
fn each_branch_knows_whether_it_is_what_was_saved() {
    let mut b = buffer("");
    insert(&mut b, 1, 0, "one");
    insert(&mut b, 1, 3, " two");
    b.mark_saved(&b.snapshot());
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    insert(&mut b, 1, 3, " three");
    assert!(b.is_modified());
    // What another does to the text is on every branch, and is no state of this author's.
    let version = b.version();
    let other = Origin::from(Author::User(9));
    b.apply(Transaction::new(version, ChangeSet::insert(0, "> "), other))
        .unwrap();
    assert!(b.undo_states(&ME_AUTHOR).iter().all(|state| !state.saved));
    b.undo(&Author::User(9), None).unwrap();
    let saved: Vec<bool> = b
        .undo_states(&ME_AUTHOR)
        .iter()
        .map(|state| state.saved)
        .collect();
    assert_eq!(saved, [false, false, true, false]);
    b.undo_to(&ME_AUTHOR, Some(ME), UndoTarget::Steps(-1))
        .unwrap();
    assert_eq!(b.text().to_string(), "one two");
    assert!(!b.is_modified());
}

#[test]
fn going_to_a_state_stops_whole_at_another_authors_change() {
    let mut b = buffer("");
    insert(&mut b, 1, 0, "one");
    b.undo(&ME_AUTHOR, Some(ME)).unwrap();
    insert(&mut b, 1, 0, "four five");
    insert(&mut b, 1, 9, " six");
    let (version, other) = (b.version(), Author::User(9));
    let inside = ChangeSet::insert(2, "!");
    b.apply(Transaction::new(version, inside, other.clone().into()))
        .unwrap();
    let before = b.text().to_string();
    let blocked = Err(ApplyError::Blocked { by: other.clone() });
    assert_eq!(
        b.undo_to(&ME_AUTHOR, Some(ME), UndoTarget::Steps(-2)),
        blocked
    );
    assert_eq!(b.text().to_string(), before);
    assert_eq!(
        b.undo_states(&ME_AUTHOR).last().unwrap().reach,
        UndoReach::Undo(0)
    );
    b.undo(&other, None).unwrap();
    b.undo_to(&ME_AUTHOR, Some(ME), UndoTarget::Steps(-2))
        .unwrap()
        .unwrap();
    assert_eq!(b.text().to_string(), "one");
}

/// Whatever is typed, undone, redone and gone back to, every state listed holds the text
/// it held when it was made.
#[test]
fn every_state_keeps_its_text() {
    for seed in 0..60_u64 {
        let mut b = buffer("start");
        let mut held = std::collections::BTreeMap::from([(0, "start".to_owned())]);
        let mut x = seed * 7919 + 1;
        let mut random = |below: usize| {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from((x >> 33) % below.max(1) as u64).unwrap()
        };
        for step in 0..120 {
            let len = b.text().len();
            match random(10) {
                0..=3 => insert(&mut b, 1, random(len + 1), &format!("<{step}>")),
                4 if len > 0 => {
                    let at = random(len);
                    let changes = ChangeSet::replace(at..len.min(at + 4), "").unwrap();
                    let mut t = Transaction::new(b.version(), changes, ME_AUTHOR.into());
                    t.view = Some(ME);
                    b.apply(t).unwrap();
                }
                5 | 6 => drop(b.undo(&ME_AUTHOR, Some(ME)).unwrap()),
                7 => drop(b.redo(&ME_AUTHOR, Some(ME)).unwrap()),
                _ => {
                    let states = b.undo_states(&ME_AUTHOR);
                    let target = UndoTarget::State(states[random(states.len())].id);
                    b.undo_to(&ME_AUTHOR, Some(ME), target).unwrap();
                }
            }
            let states = b.undo_states(&ME_AUTHOR);
            let now = states
                .iter()
                .find(|state| state.reach == UndoReach::Undo(0))
                .unwrap();
            let text = b.text().to_string();
            assert_eq!(
                held.entry(now.id).or_insert(text.clone()),
                &text,
                "seed {seed} step {step}"
            );
            assert_eq!(b.is_modified(), !now.saved, "seed {seed} step {step}");
        }
        for (id, text) in all_states(&b) {
            assert_eq!(held[&id], text, "seed {seed} state {id}");
        }
    }
}
