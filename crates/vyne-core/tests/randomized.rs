//! Randomized tests against simple, independent models. Failures name their seed.

use std::collections::{BTreeMap, HashMap, HashSet};

use unicode_segmentation::UnicodeSegmentation;
use vyne_core::*;

/// Deterministic pseudo-random numbers (xorshift).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

const PIECES: [&str; 14] = [
    "a",
    "xyz ",
    "\n",
    "\r\n",
    "\r",
    "é",
    "漢字",
    "🦀",
    "e\u{301}",
    "\u{2028}",
    "\t",
    "👨\u{200d}👩\u{200d}👧",
    "🇳🇬",
    "",
];

fn piece(rng: &mut Rng) -> &'static str {
    PIECES[rng.below(PIECES.len())]
}

fn random_text(rng: &mut Rng, max_pieces: usize) -> String {
    (0..rng.below(max_pieces + 1)).map(|_| piece(rng)).collect()
}

fn boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn random_changes(rng: &mut Rng, text: &str, max_edits: usize) -> ChangeSet {
    let mut edits = Vec::new();
    let mut from = 0;
    for _ in 0..1 + rng.below(max_edits) {
        let reach = if rng.one_in(3) { text.len() } else { 12 };
        let start = boundary(text, from + rng.below(reach + 1)).max(from);
        let end = if rng.one_in(2) {
            start
        } else {
            boundary(text, start + rng.below(10)).max(start)
        };
        let inserted = if rng.one_in(4) {
            String::new()
        } else {
            random_text(rng, 3)
        };
        edits.push(Edit::new(start..end, inserted));
        from = end;
    }
    ChangeSet::new(edits).expect("generated in order")
}

/// Edits are separated by unchanged text and each one changes something.
fn assert_canonical(changes: &ChangeSet) {
    for pair in changes.edits().windows(2) {
        assert!(pair[0].end < pair[1].start, "{changes:?}");
    }
    for edit in changes.edits() {
        assert!(
            edit.start < edit.end || !edit.text.is_empty(),
            "{changes:?}"
        );
    }
}

/// Applies `changes` to a `String`, from the end so that offsets stay valid.
fn model_apply(text: &str, changes: &ChangeSet) -> String {
    let mut result = text.to_owned();
    for edit in changes.edits().iter().rev() {
        result.replace_range(edit.start..edit.end, &edit.text);
    }
    result
}

/// What two changes to `base` should give together, worked out directly: all edits
/// in order of position, insertions of `b` before insertions of `a`. `None` if any
/// two overlap.
fn model_merge(base: &str, a: &ChangeSet, b: &ChangeSet) -> Option<String> {
    let mut edits: Vec<(usize, usize, u8, &str)> = Vec::new();
    for (priority, changes) in [(0, b), (1, a)] {
        for e in changes.edits() {
            edits.push((e.start, e.end, priority, &e.text));
        }
    }
    // At one position an insertion comes before a replacement.
    edits.sort_by_key(|&(start, end, priority, _)| (start, end > start, priority));
    let mut result = String::new();
    let mut copied = 0;
    for (start, end, _, text) in edits {
        if start < copied {
            return None;
        }
        result.push_str(&base[copied..start]);
        result.push_str(text);
        copied = end;
    }
    result.push_str(&base[copied..]);
    Some(result)
}

#[test]
fn text_matches_a_string() {
    for seed in 1..=60 {
        let mut rng = Rng::new(seed);
        let mut model = String::new();
        let mut text = Text::new();
        for step in 0..300 {
            let at = boundary(&model, rng.below(model.len() + 1));
            let changes = if rng.one_in(3) {
                let end = boundary(&model, at + rng.below(40)).max(at);
                ChangeSet::replace(at..end, "").unwrap()
            } else {
                let repeats = 1 + rng.below(if step % 97 == 0 { 800 } else { 4 });
                ChangeSet::insert(at, piece(&mut rng).repeat(repeats))
            };
            model = model_apply(&model, &changes);
            changes.apply(&mut text).unwrap();

            let probe = boundary(&model, rng.below(model.len() + 1));
            let line = model[..probe].matches('\n').count();
            let context = format!("seed {seed} step {step} offset {probe}");
            assert_eq!(text.len(), model.len(), "{context}");
            assert_eq!(text.line_of(probe), line, "{context}");
            assert_eq!(text.line_count(), model.split('\n').count(), "{context}");
            let expected = model.split('\n').nth(line).unwrap();
            assert_eq!(
                text.slice(text.line_range(line)).as_deref(),
                Some(expected),
                "{context}"
            );
            assert_eq!(
                text.utf16_of(probe),
                model[..probe].encode_utf16().count(),
                "{context}"
            );
            if step % 50 == 0 {
                assert_eq!(text.to_string(), model, "{context}");
            }
        }
        assert_eq!(text.to_string(), model, "seed {seed}");
    }
}

#[test]
fn grapheme_boundaries_match_segmentation() {
    for seed in 1..=12 {
        let mut rng = Rng::new(seed);
        let mut model = random_text(&mut rng, 600);
        // One cluster longer than a rope chunk, and a long run of flags, which can
        // only be split correctly by looking back.
        let at = boundary(&model, rng.below(model.len() + 1));
        model.insert_str(at, &format!("e{}", "\u{301}".repeat(1500)));
        let at = boundary(&model, rng.below(model.len() + 1));
        model.insert_str(at, &"🇳🇬".repeat(300));

        let text = Text::from(model.as_str());
        let mut boundaries: Vec<usize> = model.grapheme_indices(true).map(|(i, _)| i).collect();
        boundaries.push(model.len());
        for offset in (0..=model.len()).filter(|&i| model.is_char_boundary(i)) {
            let next = boundaries.iter().copied().find(|&b| b > offset);
            let prev = boundaries.iter().copied().rev().find(|&b| b < offset);
            assert_eq!(
                text.next_grapheme_boundary(offset),
                next.unwrap_or(model.len()),
                "next, seed {seed} offset {offset}"
            );
            assert_eq!(
                text.prev_grapheme_boundary(offset),
                prev.unwrap_or(0),
                "previous, seed {seed} offset {offset}"
            );
        }
    }
}

#[test]
fn files_are_written_back_unchanged() {
    let mut seen = [0; 4];
    for seed in 1..=3000 {
        let mut rng = Rng::new(seed);
        let mut file = Vec::new();
        if rng.one_in(5) {
            file.extend_from_slice("\u{feff}".as_bytes());
        }
        // Some files use one style of line ending throughout.
        let style = rng.below(3);
        for _ in 0..rng.below(if seed % 100 == 0 { 3000 } else { 30 }) {
            let next = match piece(&mut rng) {
                "\n" | "\r\n" if style == 0 => "\n",
                "\n" | "\r\n" if style == 1 => "\r\n",
                other => other,
            };
            file.extend_from_slice(next.as_bytes());
        }
        let (text, format) = decode(&file).unwrap();
        let mut written = Vec::new();
        encode(&text, format, &mut written).unwrap();
        assert_eq!(written, file, "seed {seed} {format:?}");
        seen[format.line_ending as usize] += 1;
    }
    // CR alone is only asked for by `.editorconfig`; reading never finds it.
    let read = [LineEnding::Lf, LineEnding::CrLf, LineEnding::Mixed];
    assert!(
        read.iter().all(|&ending| seen[ending as usize] > 100),
        "styles seen: {seen:?}"
    );
}

#[test]
fn changes_match_a_string_reverse_and_map_positions() {
    for seed in 1..=5000 {
        let mut rng = Rng::new(seed);
        let before = random_text(&mut rng, 30);
        let changes = random_changes(&mut rng, &before, 4);
        let after = model_apply(&before, &changes);

        let mut text = Text::from(before.as_str());
        let inverse = changes.apply(&mut text).unwrap();
        assert_canonical(&changes);
        assert_canonical(&inverse);
        assert_eq!(text.to_string(), after, "seed {seed}");
        let mut restored = text.clone();
        inverse.apply(&mut restored).unwrap();
        assert_eq!(restored.to_string(), before, "seed {seed}");

        for assoc in [Assoc::Before, Assoc::After] {
            let mut last = 0;
            for offset in (0..=before.len()).filter(|&i| before.is_char_boundary(i)) {
                let mapped = changes.map_offset(offset, assoc);
                assert!(
                    text.is_char_boundary(mapped) && mapped >= last,
                    "seed {seed}: {offset} mapped to {mapped} after {last}, {changes:?}"
                );
                assert!(
                    changes.map_offset(offset, Assoc::Before)
                        <= changes.map_offset(offset, Assoc::After),
                    "seed {seed} offset {offset}"
                );
                last = mapped;
            }
        }
    }
}

#[test]
fn concurrent_changes_converge_or_conflict() {
    let (mut merged, mut conflicts) = (0, 0);
    for seed in 1..=100_000 {
        let mut rng = Rng::new(seed);
        let base = random_text(&mut rng, 20);
        let a = random_changes(&mut rng, &base, 4);
        let b = random_changes(&mut rng, &base, 4);
        let expected = model_merge(&base, &a, &b);
        match transform(&a, &b) {
            Ok((a_after_b, b_after_a)) => {
                assert_canonical(&a_after_b);
                assert_canonical(&b_after_a);
                let one = model_apply(&model_apply(&base, &b), &a_after_b);
                let other = model_apply(&model_apply(&base, &a), &b_after_a);
                let context = format!("seed {seed} base {base:?} a {a:?} b {b:?}");
                assert_eq!(Some(&one), expected.as_ref(), "{context}");
                assert_eq!(Some(&other), expected.as_ref(), "{context}");
                merged += 1;
            }
            Err(_) => {
                assert_eq!(expected, None, "seed {seed} base {base:?} a {a:?} b {b:?}");
                conflicts += 1;
            }
        }
    }
    assert!(
        merged > 10_000 && conflicts > 10_000,
        "{merged} {conflicts}"
    );
}

/// A client that keeps its own copy of the text, updated only from the changes the
/// buffer reports.
struct Client {
    view: ViewId,
    replica: String,
    version: Version,
    /// How many reported changes the replica includes.
    seen: usize,
}

#[derive(Default, Debug)]
struct Outcomes {
    current: usize,
    rebased: usize,
    conflicts: usize,
    expired: usize,
    undone: usize,
    redone: usize,
    blocked: usize,
}

fn random_selection(rng: &mut Rng, text: &str) -> Selection {
    let ranges: Vec<_> = (0..1 + rng.below(3))
        .map(|_| {
            let anchor = boundary(text, rng.below(text.len() + 1));
            let head = if rng.one_in(2) {
                anchor
            } else {
                boundary(text, rng.below(text.len() + 1))
            };
            SelectionRange::new(anchor, head)
        })
        .collect();
    let primary = rng.below(ranges.len());
    Selection::new(ranges, primary).unwrap()
}

fn check_selections(buffer: &Buffer, clients: &[Client], context: &str) {
    for client in clients {
        let selection = buffer.selection(client.view).unwrap();
        assert!(selection.fits(buffer.text()), "{context}: {selection:?}");
        for pair in selection.ranges().windows(2) {
            assert!(pair[0].end() <= pair[1].start(), "{context}: {selection:?}");
            assert!(
                pair[0].start() < pair[1].start(),
                "{context}: {selection:?}"
            );
        }
    }
}

/// Lets three authors take turns to undo until none can go on. Returns who
/// undid, in order.
fn undo_everything(buffer: &mut Buffer) -> Vec<Author> {
    let mut done = Vec::new();
    loop {
        let before = done.len();
        for who in 0..3 {
            let author = Author::User(who);
            match buffer.undo(&author, None) {
                Ok(Some(_)) => done.push(author),
                Ok(None) | Err(ApplyError::Blocked { .. }) => {}
                Err(other) => panic!("{other}"),
            }
        }
        if done.len() == before {
            return done;
        }
    }
}

#[test]
fn clients_stay_consistent_under_concurrent_edits() {
    let mut outcomes = Outcomes::default();
    for seed in 1..=400 {
        let mut rng = Rng::new(seed);
        let initial = random_text(&mut rng, 80);
        let limits = Limits {
            versions: 8,
            ..Limits::default()
        };
        let mut buffer =
            Buffer::with_limits(Text::from(initial.as_str()), FileFormat::default(), limits);
        let mut clients: Vec<Client> = (0..3)
            .map(|n| {
                let view = ViewId(n);
                buffer.attach_view(view);
                Client {
                    view,
                    replica: initial.clone(),
                    version: buffer.version(),
                    seen: 0,
                }
            })
            .collect();
        let mut reported: Vec<Applied> = Vec::new();
        let mut history = BTreeMap::from([(buffer.version(), initial.clone())]);
        let mut record = |made: Vec<Applied>, reported: &mut Vec<Applied>, context: &str| {
            for applied in made {
                if applied.changes.is_empty() {
                    continue;
                }
                let previous = history.values().next_back().unwrap();
                let next = model_apply(previous, &applied.changes);
                assert!(history.insert(applied.version, next).is_none(), "{context}");
                reported.push(applied);
            }
        };

        for step in 0..200 {
            let context = format!("seed {seed} step {step}");
            let who = rng.below(clients.len());
            let client = &mut clients[who];
            let before = (buffer.version(), buffer.text().to_string());
            match rng.below(10) {
                // Catch up, possibly only partly.
                0..=2 => {
                    let upto = client.seen + rng.below(reported.len() - client.seen + 1);
                    for applied in &reported[client.seen..upto] {
                        client.replica = model_apply(&client.replica, &applied.changes);
                        client.version = applied.version;
                    }
                    client.seen = upto;
                }
                3 => {
                    let author = Author::User(who as u64);
                    let undo = rng.one_in(2);
                    let result = if undo {
                        buffer.undo(&author, Some(client.view))
                    } else {
                        buffer.redo(&author, Some(client.view))
                    };
                    match result {
                        Ok(Some(applied)) => {
                            *if undo {
                                &mut outcomes.undone
                            } else {
                                &mut outcomes.redone
                            } += 1;
                            record(vec![applied], &mut reported, &context);
                        }
                        Ok(None) => {}
                        Err(ApplyError::Blocked { by }) => {
                            assert_ne!(by, author, "{context}");
                            outcomes.blocked += 1;
                            assert_eq!(buffer.version(), before.0, "{context}");
                            assert_eq!(buffer.text().to_string(), before.1, "{context}");
                        }
                        Err(other) => panic!("{context}: {other}"),
                    }
                }
                4 => {
                    let selection = random_selection(&mut rng, &client.replica);
                    match buffer.set_selection(client.view, client.version, selection) {
                        Ok(()) | Err(ApplyError::Conflict { .. } | ApplyError::Expired) => {}
                        Err(other) => panic!("{context}: {other}"),
                    }
                    assert_eq!(buffer.version(), before.0, "{context}");
                }
                _ => {
                    let changes = random_changes(&mut rng, &client.replica, 3);
                    let result = model_apply(&client.replica, &changes);
                    let transaction = Transaction {
                        view: Some(client.view),
                        selection: rng.one_in(2).then(|| random_selection(&mut rng, &result)),
                        group: rng.one_in(2).then_some(who as u64),
                        ..Transaction::new(client.version, changes, Origin::user(who as u64))
                    };
                    let stale = client.version != buffer.version();
                    match buffer.apply(transaction) {
                        Ok(applied) => {
                            if stale {
                                outcomes.rebased += 1;
                            } else {
                                outcomes.current += 1;
                                assert_eq!(buffer.text().to_string(), result, "{context}");
                            }
                            record(vec![applied], &mut reported, &context);
                        }
                        Err(error) => {
                            match error {
                                ApplyError::Conflict { .. } => outcomes.conflicts += 1,
                                ApplyError::Expired => outcomes.expired += 1,
                                other => panic!("{context}: {other}"),
                            }
                            assert!(stale, "{context}: {error}");
                            assert_eq!(buffer.version(), before.0, "{context}");
                            assert_eq!(buffer.text().to_string(), before.1, "{context}");
                        }
                    }
                }
            }
            check_selections(&buffer, &clients, &context);
        }

        // Every client that catches up has the buffer's text.
        for client in &mut clients {
            for applied in &reported[client.seen..] {
                client.replica = model_apply(&client.replica, &applied.changes);
            }
            assert_eq!(client.replica, buffer.text().to_string(), "seed {seed}");
        }

        // When every author undoes all they can, in turn, nothing stays blocked and
        // the original returns. Redoing in the opposite order brings it all back.
        let last = buffer.text().to_string();
        let was_modified = buffer.is_modified();
        let undone_by = undo_everything(&mut buffer);
        assert_eq!(buffer.text().to_string(), initial, "seed {seed}");
        assert!(!buffer.is_modified(), "seed {seed}");
        for author in undone_by.iter().rev() {
            let redone = buffer.redo(author, None);
            assert!(matches!(redone, Ok(Some(_))), "seed {seed}: {redone:?}");
        }
        assert_eq!(buffer.text().to_string(), last, "seed {seed}");
        assert_eq!(buffer.is_modified(), was_modified, "seed {seed}");
        check_selections(&buffer, &clients, &format!("seed {seed} end"));
    }
    let Outcomes {
        current,
        rebased,
        conflicts,
        expired,
        undone,
        redone,
        blocked,
    } = outcomes;
    assert!(
        [current, rebased, conflicts, expired, undone, redone]
            .iter()
            .all(|&n| n > 500)
            && blocked > 200,
        "too few of some outcome: current {current} rebased {rebased} conflicts \
         {conflicts} expired {expired} undone {undone} redone {redone} blocked {blocked}"
    );
}

/// A zone of the buffer that only one author edits, with that author's history
/// modelled as plain saved strings.
#[derive(Default)]
struct Zone {
    text: String,
    undo: Vec<ZoneGroup>,
    redo: Vec<ZoneGroup>,
}

struct ZoneGroup {
    /// The zone's text before undo, or after redo.
    other: String,
    changes: usize,
    key: Option<u64>,
}

/// Text between zones that nobody edits.
const GUARD: &str = "\u{1}";

fn joined(zones: &[Zone]) -> String {
    let mut text = GUARD.to_owned();
    for zone in zones {
        text += &zone.text;
        text += GUARD;
    }
    text
}

/// Authors working in separate places never get in each other's way: each one's
/// undo and redo act as if the others did not exist.
#[test]
fn authors_working_apart_have_independent_histories() {
    let (mut undone, mut redone, mut forgotten) = (0, 0, 0);
    for seed in 1..=400 {
        let mut rng = Rng::new(seed);
        let limit = if rng.one_in(2) {
            1 + rng.below(12)
        } else {
            1000
        };
        let mut zones: Vec<Zone> = (0..3)
            .map(|_| Zone {
                text: random_text(&mut rng, 12),
                ..Zone::default()
            })
            .collect();
        let limits = Limits {
            undo: limit,
            ..Limits::default()
        };
        let initial = Text::from(joined(&zones).as_str());
        let mut buffer = Buffer::with_limits(initial, FileFormat::default(), limits);

        for step in 0..300 {
            let context = format!("seed {seed} step {step}");
            let who = rng.below(3);
            let author = Author::User(who as u64);
            let start = GUARD.len()
                + zones[..who]
                    .iter()
                    .map(|zone| zone.text.len() + GUARD.len())
                    .sum::<usize>();
            let zone = &mut zones[who];
            match rng.below(6) {
                action @ (0 | 1) => {
                    let undo = action == 0;
                    let result = if undo {
                        buffer.undo(&author, None)
                    } else {
                        buffer.redo(&author, None)
                    };
                    let result = result.unwrap_or_else(|error| panic!("{context}: {error}"));
                    let from = if undo { &mut zone.undo } else { &mut zone.redo };
                    let expected = from.pop();
                    assert_eq!(result.is_some(), expected.is_some(), "{context}");
                    if let Some(mut group) = expected {
                        std::mem::swap(&mut zone.text, &mut group.other);
                        group.key = None;
                        if undo {
                            if let Some(previous) = zone.undo.last_mut() {
                                previous.key = None;
                            }
                            zone.redo.push(group);
                            undone += 1;
                        } else {
                            zone.undo.push(group);
                            redone += 1;
                        }
                    }
                }
                _ => {
                    let changes = random_changes(&mut rng, &zone.text, 3);
                    if changes.is_empty() {
                        continue;
                    }
                    let shifted = ChangeSet::new(changes.edits().iter().map(|edit| {
                        Edit::new(start + edit.start..start + edit.end, edit.text.clone())
                    }))
                    .unwrap();
                    let key = rng.one_in(2).then_some(1);
                    let transaction = Transaction {
                        group: key,
                        ..Transaction::new(buffer.version(), shifted, author.into())
                    };
                    buffer.apply(transaction).unwrap();

                    let before = zone.text.clone();
                    zone.text = model_apply(&before, &changes);
                    zone.redo.clear();
                    match zone.undo.last_mut() {
                        Some(group) if key.is_some() && group.key == key => group.changes += 1,
                        _ => zone.undo.push(ZoneGroup {
                            other: before,
                            changes: 1,
                            key,
                        }),
                    }
                    while zone.undo.len() > 1
                        && zone.undo.iter().map(|group| group.changes).sum::<usize>() > limit
                    {
                        zone.undo.remove(0);
                        forgotten += 1;
                    }
                }
            }
            assert_eq!(buffer.text().to_string(), joined(&zones), "{context}");
        }
    }
    assert!(
        undone > 1000 && redone > 500 && forgotten > 1000,
        "{undone} {redone} {forgotten}"
    );
}

/// With every character unique, it is visible exactly whose text an undo or redo
/// touches, and whether text ever changes order.
#[test]
fn undo_touches_only_the_authors_text_and_keeps_its_order() {
    let (mut undone, mut redone, mut blocked) = (0, 0, 0);
    for seed in 1..=600 {
        let mut rng = Rng::new(seed);
        let mut unused = (0x4E00..).filter_map(char::from_u32);
        let initial: String = unused.by_ref().take(rng.below(20)).collect();
        let limits = Limits {
            versions: 6,
            undo: if rng.one_in(3) {
                1 + rng.below(6)
            } else {
                1000
            },
        };
        let text = Text::from(initial.as_str());
        let mut buffer = Buffer::with_limits(text, FileFormat::default(), limits);
        // Who wrote each character, and who has ever deleted it.
        let mut writer: HashMap<char, usize> = HashMap::new();
        let mut deleters: HashMap<char, HashSet<usize>> = HashMap::new();
        // Every character ever seen, in document order.
        let mut order: Vec<char> = initial.chars().collect();
        let mut old_snapshot = buffer.snapshot();

        for step in 0..150 {
            if step % 25 == 24 && limits.undo == 1000 {
                // Whatever has happened, everyone can still undo everything, so
                // long as no change in the way has been forgotten.
                let mut trial = buffer.clone();
                undo_everything(&mut trial);
                for author in (0..3).map(Author::User) {
                    assert_eq!(
                        trial.undo(&author, None),
                        Ok(None),
                        "seed {seed} step {step}"
                    );
                }
            }
            let context = format!("seed {seed} step {step}");
            let who = rng.below(3);
            let author = Author::User(who as u64);
            let before = buffer.text().to_string();
            let action = rng.below(8);
            match action {
                0 | 1 | 7 => {
                    let result = if action == 7 {
                        // Any other state of theirs, on whichever branch.
                        let states = buffer.undo_states(&author);
                        let to = UndoTarget::State(states[rng.below(states.len())].id);
                        buffer.undo_to(&author, None, to)
                    } else if action == 0 {
                        buffer.undo(&author, None)
                    } else {
                        buffer.redo(&author, None)
                    };
                    match result {
                        Ok(Some(_)) => {
                            *if action == 0 {
                                &mut undone
                            } else {
                                &mut redone
                            } += 1
                        }
                        Ok(None) => {}
                        Err(ApplyError::Blocked { .. }) => blocked += 1,
                        Err(other) => panic!("{context}: {other}"),
                    }
                }
                2 => old_snapshot = buffer.snapshot(),
                _ => {
                    // Sometimes from an older version, to be rebased.
                    let snapshot = if rng.one_in(3) {
                        old_snapshot.clone()
                    } else {
                        buffer.snapshot()
                    };
                    let base = snapshot.text.to_string();
                    let chars: Vec<usize> = base
                        .char_indices()
                        .map(|(i, _)| i)
                        .chain([base.len()])
                        .collect();
                    let from = rng.below(chars.len());
                    let to =
                        (from + if rng.one_in(2) { 0 } else { rng.below(6) }).min(chars.len() - 1);
                    let inserted: String = unused.by_ref().take(rng.below(4)).collect();
                    for c in inserted.chars() {
                        writer.insert(c, who);
                    }
                    let changes = ChangeSet::replace(chars[from]..chars[to], inserted).unwrap();
                    let transaction = Transaction::new(snapshot.version, changes, author.into());
                    match buffer.apply(transaction) {
                        Ok(_) | Err(ApplyError::Conflict { .. } | ApplyError::Expired) => {}
                        Err(other) => panic!("{context}: {other}"),
                    }
                }
            }

            let after = buffer.text().to_string();
            let was: HashSet<char> = before.chars().collect();
            let is: HashSet<char> = after.chars().collect();
            assert_eq!(after.chars().count(), is.len(), "repeated text, {context}");
            let touched = deleters.clone();
            let own = |c: char| {
                writer.get(&c) == Some(&who) || touched.get(&c).is_some_and(|by| by.contains(&who))
            };
            for &gone in was.difference(&is) {
                match action {
                    0 => assert_eq!(writer.get(&gone), Some(&who), "undo removed, {context}"),
                    1 => assert!(deleters[&gone].contains(&who), "redo removed, {context}"),
                    7 => assert!(own(gone), "going to a state removed, {context}"),
                    _ => {
                        deleters.entry(gone).or_default().insert(who);
                    }
                }
            }
            for &back in is.difference(&was) {
                match action {
                    0 => assert!(deleters[&back].contains(&who), "undo restored, {context}"),
                    1 => assert_eq!(writer.get(&back), Some(&who), "redo restored, {context}"),
                    7 => assert!(own(back), "going to a state restored, {context}"),
                    _ => assert_eq!(writer.get(&back), Some(&who), "edit added, {context}"),
                }
            }

            // New characters take their place just before what followed them or
            // was replaced by them, and from then on the order never changes.
            let current: Vec<char> = after.chars().collect();
            let previous: Vec<char> = before.chars().collect();
            let added: Vec<char> = current
                .iter()
                .copied()
                .filter(|c| !order.contains(c))
                .collect();
            if let Some(first) = added.first() {
                let at = current.iter().position(|c| c == first).unwrap();
                let from = at.checked_sub(1).map_or(0, |left| {
                    let left = current[left];
                    previous.iter().position(|&c| c == left).unwrap() + 1
                });
                let into = previous.get(from).map_or(order.len(), |next| {
                    order.iter().position(|c| c == next).unwrap()
                });
                order.splice(into..into, added);
            }
            let mut known = order.iter();
            assert!(
                current.iter().all(|c| known.any(|k| k == c)),
                "order changed, {context}: {before:?} then {after:?}"
            );
        }
    }
    assert!(
        undone > 1000 && redone > 300 && blocked > 500,
        "{undone} {redone} {blocked}"
    );
}
