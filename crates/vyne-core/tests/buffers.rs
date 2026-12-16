//! Killing buffers and saving ones a command was not run in, with scripts answered
//! by hand.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use common::*;
use vyne_core::*;

/// Two sessions, with the search commands under keys and `C-t` running a script.
fn two() -> Editor {
    let mut e = editor(&[1, 2]);
    let definitions = vec![Definition {
        name: "act".to_owned(),
        description: "A command of the tests.".to_owned(),
        category: "test".to_owned(),
        example: "(act cx)".to_owned(),
        interactive: true,
        runs: Runs::Script,
    }];
    let bindings = [("C-t", "act"), ("C-s", "isearch-forward")]
        .map(|(keys, command)| Binding {
            keymap: None,
            keys: keys.to_owned(),
            command: command.to_owned(),
        })
        .to_vec();
    assert!(e.handle(Event::Define { definitions }).is_empty());
    assert!(e.handle(Event::Bind { bindings }).is_empty());
    e
}

/// The one script asked for among the effects.
fn call_of(effects: &[Effect]) -> ScriptCall {
    let calls: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::RunScript(call) => Some(call.as_ref().clone()),
            _ => None,
        })
        .collect();
    assert_eq!(calls.len(), 1, "{effects:?}");
    calls[0].clone()
}

fn done(e: &mut Editor, call: &ScriptCall, actions: Vec<Action>) -> Vec<Effect> {
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(ScriptOutcome {
            actions,
            ..ScriptOutcome::default()
        }),
    })
}

/// Runs the script command for a session and has it ask for these.
fn act(e: &mut Editor, session: SessionId, actions: Vec<Action>) -> Vec<Effect> {
    let call = call_of(&press(e, session, "C-t"));
    done(e, &call, actions)
}

fn kill(e: &mut Editor, session: SessionId, buffer: BufferId) -> Vec<Effect> {
    let discard = None;
    act(e, session, vec![Action::KillBuffer { buffer, discard }])
}

fn shown(e: &Editor, session: SessionId) -> BufferId {
    e.session(session).unwrap().window().buffer
}

fn named(e: &Editor, name: &str) -> Option<BufferId> {
    let mut buffers = e.buffers();
    buffers
        .find(|(_, open)| open.name() == name)
        .map(|(id, _)| id)
}

fn name(e: &Editor, session: SessionId) -> &str {
    buffer_of(e, session).name()
}

fn version(e: &Editor, id: BufferId) -> u64 {
    e.buffer(id).unwrap().buffer().version().number()
}

fn heard(effects: &[Effect], session: SessionId) -> Vec<String> {
    messages(effects)
        .into_iter()
        .filter(|(to, _)| *to == session)
        .map(|(_, text)| text)
        .collect()
}

fn closed(effects: &[Effect]) -> Vec<BufferId> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Closed { buffer } => Some(*buffer),
            _ => None,
        })
        .collect()
}

/// The request to write a file among the effects.
fn write_of(effects: &[Effect]) -> RequestId {
    let writes: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::WriteFile { request, .. } => Some(*request),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1, "{effects:?}");
    writes[0]
}

/// The copy requests among the effects: each path with the text to keep, if any.
fn copies(effects: &[Effect]) -> Vec<(RequestId, PathBuf, Option<String>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AutoSave {
                request,
                path,
                contents,
            } => {
                let text = contents.as_ref().map(|(s, _)| s.text.to_string());
                Some((*request, path.clone(), text))
            }
            _ => None,
        })
        .collect()
}

fn written(e: &mut Editor, request: RequestId) -> Vec<Effect> {
    let result = Ok(FileStamp::of(b"x"));
    e.handle(Event::FileWritten { request, result })
}

#[test]
fn every_window_showing_a_killed_buffer_goes_back_to_what_it_showed_before() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    open(&mut e, B, "/two", "2");
    open(&mut e, A, "/three", "3");
    open(&mut e, B, "/three", "3");
    let three = shown(&e, A);

    let effects = kill(&mut e, A, three);
    assert_eq!(closed(&effects), [three]);
    assert!(e.buffer(three).is_none());
    assert_eq!((name(&e, A), name(&e, B)), ("one", "two"));
    // Only the other session is told.
    assert!(heard(&effects, A).is_empty());
    assert_eq!(
        heard(&effects, B),
        ["three was killed, so this window shows two"]
    );
    // Both go on working.
    typed(&mut e, A, "a");
    typed(&mut e, B, "b");
    assert_eq!((text(&e, A), text(&e, B)), ("a1".into(), "b2".into()));
}

#[test]
fn a_window_that_showed_nothing_else_goes_to_the_newest_file_or_scratch() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    open(&mut e, A, "/two", "2");
    // B has only ever shown scratch.
    let scratch = shown(&e, B);
    kill(&mut e, A, scratch);
    assert_eq!(name(&e, B), "two");
    // With nothing but the special buffers left, both come to the scratch buffer.
    for file in ["one", "two"] {
        let id = named(&e, file).unwrap();
        kill(&mut e, A, id);
    }
    assert_eq!((name(&e, A), name(&e, B)), ("*scratch*", "*scratch*"));
}

#[test]
fn a_killed_scratch_buffer_is_replaced_by_an_empty_one() {
    let mut e = two();
    typed(&mut e, A, "notes");
    let old = shown(&e, A);
    // It has unsaved text but no file, so there is nothing to ask.
    let effects = kill(&mut e, A, old);
    assert_eq!(closed(&effects), [old]);
    let new = shown(&e, A);
    assert_ne!(new, old);
    assert_eq!((name(&e, A), text(&e, A)), ("*scratch*", String::new()));
    assert_eq!(shown(&e, B), new);
    let opened = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Opened { buffer, .. } if *buffer == new));
    assert!(opened, "{effects:?}");
    // A session that begins later starts there.
    let c = SessionId(3);
    e.handle(Event::SessionStarted {
        session: c,
        user: 3,
    });
    assert_eq!(shown(&e, c), new);
}

#[test]
fn the_messages_buffer_and_a_buffer_already_gone_are_not_killed() {
    let mut e = two();
    let log = named(&e, MESSAGES).unwrap();
    let effects = kill(&mut e, A, log);
    assert_eq!(heard(&effects, A), ["*messages* cannot be killed"]);
    assert!(e.buffer(log).is_some());

    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    kill(&mut e, A, one);
    for actions in [
        Action::KillBuffer {
            buffer: one,
            discard: None,
        },
        Action::SaveBuffer(one),
    ] {
        let effects = act(&mut e, B, vec![actions]);
        assert_eq!(heard(&effects, B), ["That buffer has already been killed"]);
    }
}

#[test]
fn unsaved_changes_to_a_file_are_lost_only_at_the_version_agreed_to() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    open(&mut e, B, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let effects = kill(&mut e, A, one);
    assert_eq!(
        heard(&effects, A),
        ["one has unsaved changes, so it was not killed"]
    );
    let asked = version(&e, one);
    // The other session types while the question is open.
    typed(&mut e, B, "y");
    let discard = |version| {
        vec![Action::KillBuffer {
            buffer: one,
            discard: Some(version),
        }]
    };
    let effects = act(&mut e, A, discard(asked));
    assert_eq!(
        heard(&effects, A),
        ["one has changed since you were asked, so it was not killed"]
    );
    assert_eq!(text(&e, B), "yx1");
    let now = version(&e, one);
    let effects = act(&mut e, A, discard(now));
    assert_eq!(closed(&effects), [one]);
}

#[test]
fn a_search_on_a_killed_buffer_ends_and_what_waited_for_it_is_taken_up() {
    let mut e = two();
    open(&mut e, A, "/one", "abc");
    open(&mut e, B, "/one", "abc");
    let one = shown(&e, A);
    press(&mut e, B, "C-s");
    // The find is not answered, so the next key waits for it.
    let effects = e.handle(Event::Text {
        session: B,
        text: "b".to_owned(),
    });
    let job = effects.iter().find_map(|effect| match effect {
        Effect::Search(job) => Some(job.clone()),
        _ => None,
    });
    let job = job.expect("a search looks");
    press(&mut e, B, "RET");
    assert!(e.session(B).unwrap().waiting() > 0);

    let effects = kill(&mut e, A, one);
    let cancelled = effects.iter().any(
        |effect| matches!(effect, Effect::CancelSearch { request } if *request == job.request),
    );
    assert!(cancelled, "{effects:?}");
    assert!(e.search(B).is_none());
    assert_eq!(e.session(B).unwrap().waiting(), 0);
    // The key that waited went to the buffer shown now.
    assert_eq!(text(&e, B), "\n");
    // A late answer is ignored.
    let report = job.run(|| false).unwrap();
    let effects = e.handle(Event::Searched {
        session: B,
        request: job.request,
        report,
    });
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn a_script_given_a_killed_buffer_does_nothing_and_says_so() {
    let mut e = two();
    open(&mut e, A, "/one", "abc");
    open(&mut e, B, "/one", "abc");
    let one = shown(&e, A);
    let slow = call_of(&press(&mut e, B, "C-t"));
    // Typed after the command, so it waits.
    typed(&mut e, B, "z");
    kill(&mut e, A, one);
    assert_eq!(e.session(B).unwrap().running_command(), Some("act"));
    let effects = e.handle(Event::ScriptDone {
        ticket: slow.ticket,
        result: Ok(ScriptOutcome {
            changes: ChangeSet::insert(0, "!"),
            actions: vec![Action::Save, Action::Disconnect(Leave::Asking)],
            ..ScriptOutcome::default()
        }),
    });
    assert_eq!(
        heard(&effects, B),
        ["act did nothing: its buffer was killed"]
    );
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::WriteFile { .. } | Effect::Disconnect { .. }))
    );
    assert_eq!(text(&e, B), "z");
}

#[test]
fn a_prompt_stays_open_when_the_buffer_beneath_it_is_killed() {
    let mut e = two();
    open(&mut e, B, "/one", "abc");
    let one = shown(&e, B);
    let request = PromptRequest {
        label: "Which: ".to_owned(),
        command: "act".to_owned(),
        initial: String::new(),
        candidates: Candidates::Listed(vec![Candidate {
            text: "this".to_owned(),
            note: String::new(),
            ..Default::default()
        }]),
    };
    let data = Action::PromptData(vec!["kept".to_owned()]);
    act(&mut e, B, vec![Action::Prompt(Box::new(request)), data]);
    kill(&mut e, A, one);
    assert_eq!(e.session(B).unwrap().prompt().unwrap().input(), "");
    let call = call_of(&press(&mut e, B, "RET"));
    assert_eq!(call.answer.as_deref(), Some("this"));
    assert_eq!(call.data, ["kept"]);
    assert_eq!(call.name, "*scratch*");
    // Nothing is handed on to a later command.
    done(&mut e, &call, Vec::new());
    assert!(call_of(&press(&mut e, B, "C-t")).data.is_empty());
}

#[test]
fn a_script_is_told_what_each_buffer_is() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    typed(&mut e, A, "x");
    let call = call_of(&press(&mut e, B, "C-t"));
    assert_eq!(call.buffers, ["*scratch*", "*messages*", "one"]);
    let one = &call.states[2];
    assert_eq!(one.id, shown(&e, A));
    assert_eq!(one.path.as_deref(), Some(Path::new("/one")));
    assert!(one.modified);
    assert_eq!(one.version, version(&e, one.id));
    assert!(!call.states[0].modified && call.states[0].path.is_none());
}

#[test]
fn a_buffer_saved_and_then_killed_goes_once_it_is_written() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let save_and_kill = vec![
        Action::SaveBuffer(one),
        Action::KillBuffer {
            buffer: one,
            discard: None,
        },
    ];
    // Asked from a window that shows another buffer.
    let effects = act(&mut e, B, save_and_kill.clone());
    let request = write_of(&effects);
    assert_eq!(
        heard(&effects, B),
        ["one will be killed once it has been written"]
    );
    assert!(closed(&effects).is_empty());
    let effects = written(&mut e, request);
    assert_eq!(closed(&effects), [one]);
    assert_eq!(heard(&effects, B), ["Wrote /one"]);
    assert_eq!(name(&e, A), "*scratch*");

    // Typing while it is written keeps it.
    open(&mut e, A, "/two", "2");
    let two = shown(&e, A);
    typed(&mut e, A, "x");
    let request = write_of(&act(
        &mut e,
        B,
        vec![
            Action::SaveBuffer(two),
            Action::KillBuffer {
                buffer: two,
                discard: None,
            },
        ],
    ));
    typed(&mut e, A, "y");
    let effects = written(&mut e, request);
    assert_eq!(
        heard(&effects, B),
        [
            "Wrote /two",
            "two has unsaved changes, so it was not killed"
        ]
    );
    assert!(closed(&effects).is_empty());
    // The kill does not wait for any later save.
    let request = write_of(&press(&mut e, A, "C-x C-s"));
    assert!(closed(&written(&mut e, request)).is_empty());
}

#[test]
fn a_write_that_fails_keeps_the_buffer_and_shows_why() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let request = write_of(&press(&mut e, A, "C-x C-s"));
    let discard = Some(version(&e, one));
    let effects = act(
        &mut e,
        A,
        vec![Action::KillBuffer {
            buffer: one,
            discard,
        }],
    );
    assert!(closed(&effects).is_empty());
    let result = Err(WriteError::Failed("no space".to_owned()));
    let effects = e.handle(Event::FileWritten { request, result });
    assert_eq!(
        heard(&effects, A),
        ["one was not killed", "cannot write /one: no space"]
    );
    assert_eq!(
        e.session(A).unwrap().echo(),
        Some("cannot write /one: no space")
    );
    // The next save does not kill it after all.
    let request = write_of(&press(&mut e, A, "C-x C-s"));
    assert!(closed(&written(&mut e, request)).is_empty());
}

#[test]
fn a_save_asked_again_during_the_write_is_done_before_the_kill() {
    let mut e = two();
    open(&mut e, A, "/one", "1");
    let one = shown(&e, A);
    typed(&mut e, A, "x");
    let first = write_of(&press(&mut e, A, "C-x C-s"));
    typed(&mut e, A, "y");
    act(
        &mut e,
        B,
        vec![
            Action::SaveBuffer(one),
            Action::KillBuffer {
                buffer: one,
                discard: None,
            },
        ],
    );
    let effects = written(&mut e, first);
    assert!(closed(&effects).is_empty(), "{effects:?}");
    let effects = written(&mut e, write_of(&effects));
    assert_eq!(closed(&effects), [one]);
}

#[test]
fn killing_a_buffer_removes_this_runs_copy_of_it() {
    // With the copy made, and with it still being made.
    for answered in [true, false] {
        let mut e = two();
        open(&mut e, A, "/one", "1");
        let one = shown(&e, A);
        typed(&mut e, A, "x");
        let asked = copies(&e.handle(Event::AutoSave));
        let (request, _, Some(_)) = asked[0].clone() else {
            panic!("{asked:?}");
        };
        if answered {
            let result = Ok(());
            e.handle(Event::AutoSaved { request, result });
        }
        let discard = Some(version(&e, one));
        let effects = act(
            &mut e,
            A,
            vec![Action::KillBuffer {
                buffer: one,
                discard,
            }],
        );
        let removal = copies(&effects);
        assert_eq!(removal.len(), 1, "{effects:?}");
        assert_eq!((&removal[0].1, &removal[0].2), (&"/one".into(), &None));
        for request in [request, removal[0].0] {
            let result = Ok(());
            assert!(e.handle(Event::AutoSaved { request, result }).is_empty());
        }
        assert!(!e.is_writing());
    }
    // With no copy there is nothing to remove, and an earlier run's is left.
    let mut e = two();
    let effects = e.handle(Event::OpenFile {
        session: A,
        path: "/one".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let mut event = read(request, "/one", "1");
    if let Event::FileRead {
        result: Ok(loaded), ..
    } = &mut event
    {
        loaded.recovery = Some(Text::from("kept"));
    }
    e.handle(event);
    let one = shown(&e, A);
    let effects = kill(&mut e, A, one);
    assert_eq!(closed(&effects), [one]);
    assert!(copies(&effects).is_empty());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::DiscardRecovery { .. }))
    );
}

#[test]
fn a_file_read_while_its_buffer_was_killed_is_read_again() {
    let mut e = two();
    open(&mut e, A, "/one", "old");
    let one = shown(&e, A);
    // Another name for the same file, asked for and not yet answered.
    let effects = e.handle(Event::OpenFile {
        session: B,
        path: "/link".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    kill(&mut e, A, one);
    let effects = e.handle(read(request, "/one", "old"));
    let [Effect::ReadFile { request, ref path }] = effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(path, Path::new("/link"));
    assert_eq!(e.opening(B), Some(Path::new("/link")));
    assert!(named(&e, "one").is_none());
    e.handle(read(request, "/one", "new"));
    assert_eq!(text(&e, B), "new");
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

/// The paths the random test opens and writes to. `/link` is another name for `/a`.
const PATHS: [&str; 5] = ["/a", "/b", "/c", "/d", "/link"];

/// The one name of the file at a path.
fn true_path(path: &Path) -> PathBuf {
    if path == Path::new("/link") {
        "/a".into()
    } else {
        path.to_owned()
    }
}

/// What a script might ask for, whatever it was told.
fn anything(e: &Editor, call: &ScriptCall, rng: &mut Rng) -> ScriptOutcome {
    // Asked whether to replace a file: mostly yes.
    if call.command == "ask" && !call.data.is_empty() {
        let write = Action::WriteTo {
            path: call.data[0].clone(),
            ask: None,
        };
        return ScriptOutcome {
            actions: if rng.below(4) == 0 {
                Vec::new()
            } else {
                vec![write]
            },
            ..ScriptOutcome::default()
        };
    }
    // One of the buffers it knew of, which may be gone by now. Half the time its
    // own, so that kills meet its writes.
    let own = call.states.iter().find(|state| state.id == call.buffer);
    let state = match own {
        Some(own) if rng.below(2) == 0 => own,
        _ => &call.states[rng.below(call.states.len())],
    };
    let discard = match rng.below(3) {
        0 => None,
        1 => Some(state.version),
        _ => Some(
            e.buffer(state.id)
                .map_or(0, |open| open.buffer().version().number()),
        ),
    };
    let buffer = state.id;
    let kill = Action::KillBuffer { buffer, discard };
    let write = Action::WriteTo {
        path: PATHS[rng.below(PATHS.len())].to_owned(),
        ask: (rng.below(2) == 0).then(|| "ask".to_owned()),
    };
    let mut actions = match rng.below(14) {
        0..=2 => vec![kill],
        3 => vec![Action::SaveBuffer(buffer)],
        4 => vec![Action::SaveBuffer(buffer), kill],
        5 => vec![Action::Prompt(Box::new(PromptRequest {
            label: "Which: ".to_owned(),
            command: "act".to_owned(),
            initial: String::new(),
            candidates: Candidates::Listed(vec![Candidate::default()]),
        }))],
        6 => vec![Action::Show(
            call.buffers[rng.below(call.buffers.len())].clone(),
        )],
        7..=11 => vec![write],
        // The others are done first, so the buffer may be gone or being written
        // when the path is to be looked at.
        12 => vec![write, kill],
        _ => vec![Action::SaveBuffer(buffer), write],
    };
    if rng.below(6) == 0 {
        actions.push(Action::Undo);
    }
    let changes = if rng.below(4) == 0 {
        ChangeSet::insert(0, "s")
    } else {
        ChangeSet::default()
    };
    ScriptOutcome {
        changes,
        actions,
        ..ScriptOutcome::default()
    }
}

/// Something asked of the outside world that has not been answered.
enum Wanted {
    Script(Box<ScriptCall>),
    Search(Box<SearchJob>),
    Read(RequestId, PathBuf),
    Find {
        request: RequestId,
        path: PathBuf,
        buffer: BufferId,
    },
    Write {
        request: RequestId,
        path: PathBuf,
        text: String,
        expect: Expect,
        /// Whether the buffer is to move to the file, and which that is.
        moving: Option<BufferId>,
    },
    /// A request about a recovery copy. It has been carried out, or not, already.
    Copy(RequestId, Result<(), String>),
}

/// How often the things the random test is after have happened.
#[derive(Debug, Default)]
struct Seen {
    killed: usize,
    searched_away: usize,
    dropped: usize,
    moved: usize,
    /// A kill asked for while its buffer was being written to another file.
    kill_waited_for_move: usize,
    /// A buffer closed while another was being written to another file.
    killed_beside_move: usize,
    /// A buffer closed while it, or the file it visited, was being looked at.
    killed_while_found: usize,
    /// A file asked to be opened while a buffer was being written to it.
    opened_while_written: usize,
    /// What such a read found arriving before the write was done.
    read_while_written: usize,
    copies_made: usize,
    removals_failed: usize,
    /// Copies left at the end because their removal failed as their buffer went.
    excused: usize,
}

/// Says which seed was running if the test fails, panics in the editor included.
struct Seeded(u64);

impl Drop for Seeded {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("failed with seed {}", self.0);
        }
    }
}

/// The editor, and a model of everything outside it.
struct World {
    e: Editor,
    rng: Rng,
    seen: Seen,
    wanted: Vec<Wanted>,
    /// The files, by their true paths.
    disk: BTreeMap<PathBuf, String>,
    /// The recovery copies. Requests about them are carried out in the order made.
    kept: BTreeMap<PathBuf, String>,
    /// Copies of the buffers, built only from what the effects report.
    mirrors: BTreeMap<BufferId, Text>,
    /// For each file, the buffer that last put a copy of it there.
    made_by: BTreeMap<PathBuf, BufferId>,
    /// For each file, the buffer that is to see to its copy: the one that last put
    /// it there, or has since been written to the file.
    owner: BTreeMap<PathBuf, BufferId>,
    /// Files with a copy that was to be removed and was not, each with the buffer
    /// that was to see to it then.
    unremoved: BTreeMap<PathBuf, BufferId>,
    /// Whether removing a copy can fail, as well as making one.
    removals_fail: bool,
    /// Whether the run is ending, when nothing new is asked and copies succeed.
    ending: bool,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut e = two();
        let definitions = vec![Definition {
            name: "ask".to_owned(),
            description: "Asks whether to replace a file.".to_owned(),
            category: "test".to_owned(),
            example: "(ask cx)".to_owned(),
            interactive: true,
            runs: Runs::Script,
        }];
        assert!(e.handle(Event::Define { definitions }).is_empty());
        let mirrors = e
            .buffers()
            .map(|(id, open)| (id, open.buffer().text().clone()))
            .collect();
        let disk = ["/a", "/b"]
            .map(|path| (PathBuf::from(path), "ab\nab\n".to_owned()))
            .into();
        Self {
            e,
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            seen: Seen::default(),
            wanted: Vec::new(),
            disk,
            kept: BTreeMap::new(),
            mirrors,
            made_by: BTreeMap::new(),
            owner: BTreeMap::new(),
            unremoved: BTreeMap::new(),
            removals_fail: seed.is_multiple_of(2),
            ending: false,
        }
    }

    /// Whether a buffer is being written to this file, which it does not visit.
    fn moving_to(&self, file: &Path) -> bool {
        self.wanted.iter().any(
            |wanted| matches!(wanted, Wanted::Write { path, moving: Some(_), .. } if path == file),
        )
    }

    /// Takes one of the unanswered requests, any of them, and answers it.
    fn answer(&mut self, context: &str) {
        let at = self.rng.below(self.wanted.len());
        match self.wanted.remove(at) {
            Wanted::Script(call) => {
                let outcome = if self.ending {
                    ScriptOutcome::default()
                } else {
                    anything(&self.e, &call, &mut self.rng)
                };
                let event = Event::ScriptDone {
                    ticket: call.ticket,
                    result: Ok(outcome),
                };
                self.handle(event, Some(call.buffer), context);
            }
            Wanted::Search(job) => {
                let (session, request) = (job.session, job.request);
                let report = job.run(|| false).expect("not cancelled");
                let event = Event::Searched {
                    session,
                    request,
                    report,
                };
                self.handle(event, None, context);
            }
            Wanted::Read(request, path) => {
                let file = true_path(&path);
                let event = if self.rng.below(8) == 0 {
                    let result = Err("unreadable".to_owned());
                    Event::FileRead { request, result }
                } else {
                    self.seen.read_while_written += usize::from(self.moving_to(&file));
                    match self.disk.get(&file) {
                        Some(contents) => read(request, file, contents),
                        None => missing(request, file),
                    }
                };
                self.handle(event, None, context);
            }
            Wanted::Find {
                request,
                path,
                buffer,
            } => {
                let result = if self.rng.below(8) == 0 {
                    Err("unreadable".to_owned())
                } else {
                    let path = true_path(&path);
                    let exists = self.disk.contains_key(&path);
                    Ok(Found { path, exists })
                };
                self.handle(Event::FileFound { request, result }, Some(buffer), context);
            }
            Wanted::Write {
                request,
                path,
                text,
                expect,
                moving,
            } => {
                let there = self.disk.get(&path);
                let changed = match expect {
                    Expect::Absent => there.is_some(),
                    Expect::Same(stamp) => {
                        there.is_some_and(|text| FileStamp::of(text.as_bytes()) != stamp)
                    }
                    Expect::Anything => false,
                };
                let result = match self.rng.below(6) {
                    0 => Err(WriteError::Failed("no space".to_owned())),
                    1 => Err(WriteError::Changed),
                    _ if changed => Err(WriteError::Changed),
                    _ => {
                        let stamp = FileStamp::of(text.as_bytes());
                        // A buffer coming to a file takes over the copy kept of it.
                        if let Some(buffer) = moving
                            && self.kept.contains_key(&path)
                        {
                            self.owner.insert(path.clone(), buffer);
                        }
                        self.disk.insert(path, text);
                        Ok(stamp)
                    }
                };
                self.handle(Event::FileWritten { request, result }, None, context);
            }
            Wanted::Copy(request, result) => {
                self.handle(Event::AutoSaved { request, result }, None, context);
            }
        }
    }

    /// Gives the editor an event, carries out what it asks, and checks its state.
    /// `about` is the buffer of the script or the look that the event answers.
    fn handle(&mut self, event: Event, about: Option<BufferId>, context: &str) {
        let searching = |e: &Editor| {
            let sessions = (1..=3).map(SessionId);
            sessions.filter(|&s| e.search(s).is_some()).count()
        };
        let searching_before = searching(&self.e);
        let before: BTreeMap<BufferId, Option<PathBuf>> = self
            .e
            .buffers()
            .map(|(id, open)| (id, open.path().map(Path::to_owned)))
            .collect();
        if let Event::OpenFile { session, path } = &event {
            // Input that waits asks for nothing yet.
            let state = self.e.session(*session);
            if state.is_some_and(|s| s.running_command().is_none() && s.waiting() == 0) {
                self.seen.opened_while_written += usize::from(self.moving_to(&true_path(path)));
            }
        }
        let found = matches!(event, Event::FileFound { .. });

        let effects = self.e.handle(event);

        if !closed(&effects).is_empty() && searching(&self.e) < searching_before {
            self.seen.searched_away += 1;
        }
        for (_, text) in messages(&effects) {
            self.seen.dropped += usize::from(text.ends_with("its buffer was killed"));
            if let Some(name) = text.strip_suffix(" will be killed once it has been written") {
                let id = named(&self.e, name).expect(context);
                let moving = self.wanted.iter().any(|wanted| {
                    matches!(wanted, Wanted::Write { moving: Some(buffer), .. } if *buffer == id)
                });
                self.seen.kill_waited_for_move += usize::from(moving);
            }
        }
        for effect in effects {
            match effect {
                Effect::RunScript(call) => self.wanted.push(Wanted::Script(call)),
                Effect::InterruptScript { ticket } => self.wanted.retain(
                    |wanted| !matches!(wanted, Wanted::Script(call) if call.ticket == ticket),
                ),
                Effect::Search(job) => self.wanted.push(Wanted::Search(job)),
                Effect::CancelSearch { request } => self.wanted.retain(
                    |wanted| !matches!(wanted, Wanted::Search(job) if job.request == request),
                ),
                Effect::ReadFile { request, path } => {
                    self.wanted.push(Wanted::Read(request, path));
                }
                Effect::FindFile { request, path } => {
                    let buffer = about.expect("only a script asks to write");
                    self.wanted.push(Wanted::Find {
                        request,
                        path,
                        buffer,
                    });
                }
                Effect::CancelRead { request: cancelled } => {
                    let wanted = self.wanted.len();
                    self.wanted.retain(|wanted| {
                        !matches!(
                            wanted,
                            Wanted::Read(request, _) | Wanted::Find { request, .. }
                                if *request == cancelled
                        )
                    });
                    assert_eq!(self.wanted.len() + 1, wanted, "{context}");
                }
                Effect::WriteFile {
                    request,
                    path,
                    snapshot,
                    format,
                    expect,
                } => {
                    // Never two at once for one file, killed buffers or not.
                    let twice = self.wanted.iter().any(
                        |wanted| matches!(wanted, Wanted::Write { path: other, .. } if *other == path),
                    );
                    assert!(!twice, "{context}: two writes of {path:?}");
                    // A write to a file no buffer visits is to move one there, which
                    // only the answer to a look begins.
                    let mut buffers = self.e.buffers();
                    let visited = buffers.any(|(_, open)| open.path() == Some(&path));
                    let moving = (!visited).then(|| {
                        assert!(found, "{context}: an unasked write to {path:?}");
                        about.expect("a look is for a buffer")
                    });
                    let mut bytes = Vec::new();
                    encode(&snapshot.text, format, &mut bytes).unwrap();
                    let text = String::from_utf8(bytes).unwrap();
                    self.wanted.push(Wanted::Write {
                        request,
                        path,
                        text,
                        expect,
                        moving,
                    });
                }
                Effect::AutoSave {
                    request,
                    path,
                    contents,
                } => {
                    let removal = contents.is_none();
                    let mut buffers = self.e.buffers();
                    let visiting = buffers.find(|(_, open)| open.path() == Some(&path));
                    // The copy of unsaved text is not removed from under its buffer,
                    // whatever other buffer is killed or leaves the file.
                    if let Some((id, open)) = visiting
                        && removal
                        && self.made_by.get(&path) == Some(&id)
                    {
                        let modified = open.buffer().is_modified();
                        assert!(!modified, "{context}: the copy of {path:?} is removed");
                    }
                    let visiting = visiting.map(|(id, _)| id);
                    let fails =
                        !self.ending && (!removal || self.removals_fail) && self.rng.below(6) == 0;
                    let result = if fails {
                        if removal && self.kept.contains_key(&path) {
                            self.seen.removals_failed += 1;
                            let asked = self.owner[&path];
                            self.unremoved.insert(path, asked);
                        }
                        Err("no space".to_owned())
                    } else {
                        self.unremoved.remove(&path);
                        match contents {
                            Some((snapshot, _)) => {
                                self.seen.copies_made += 1;
                                let by = visiting.expect(context);
                                self.made_by.insert(path.clone(), by);
                                self.owner.insert(path.clone(), by);
                                self.kept.insert(path, snapshot.text.to_string())
                            }
                            None => {
                                self.made_by.remove(&path);
                                self.owner.remove(&path);
                                self.kept.remove(&path)
                            }
                        };
                        Ok(())
                    };
                    self.wanted.push(Wanted::Copy(request, result));
                }
                Effect::Opened { buffer, snapshot } => {
                    let new = self.mirrors.insert(buffer, snapshot.text).is_none();
                    assert!(new, "{context}");
                }
                Effect::Changed { buffer, applied } => {
                    let text = self.mirrors.get_mut(&buffer).expect(context);
                    applied.changes.apply(text).expect(context);
                }
                Effect::Closed { buffer } => {
                    assert!(self.mirrors.remove(&buffer).is_some(), "{context}");
                    self.seen.killed += 1;
                    let path = before.get(&buffer).and_then(Option::as_ref);
                    let (mut beside, mut looked_at) = (false, false);
                    for wanted in &self.wanted {
                        match wanted {
                            Wanted::Write {
                                moving: Some(other),
                                ..
                            } => beside |= *other != buffer,
                            Wanted::Find {
                                buffer: of,
                                path: at,
                                ..
                            } => looked_at |= *of == buffer || path == Some(&true_path(at)),
                            _ => {}
                        }
                    }
                    self.seen.killed_beside_move += usize::from(beside);
                    self.seen.killed_while_found += usize::from(looked_at);
                }
                _ => {}
            }
        }
        self.check(&before, context);
    }

    /// What holds after every event.
    fn check(&mut self, before: &BTreeMap<BufferId, Option<PathBuf>>, context: &str) {
        let e = &self.e;
        assert_eq!(self.mirrors.len(), e.buffers().count(), "{context}");
        let mut paths = BTreeSet::new();
        for (id, open) in e.buffers() {
            assert_eq!(&self.mirrors[&id], open.buffer().text(), "{context}");
            let Some(path) = open.path() else {
                continue;
            };
            assert!(paths.insert(path), "{context}: two buffers visit {path:?}");
            let moved = before
                .get(&id)
                .is_some_and(|before| before.as_deref() != Some(path));
            self.seen.moved += usize::from(moved);
        }
        assert!(named(e, "*scratch*").is_some(), "{context}");
        for session in (1..=3).map(SessionId) {
            if let Some(state) = e.session(session) {
                let window = state.window();
                let buffer = e.buffer(window.buffer).expect(context).buffer();
                let selection = buffer.selection(window.view).expect(context);
                assert!(selection.fits(buffer.text()), "{context}");
                assert!(e.first_line(session).is_some(), "{context}");
                // Looks into the search's buffer, which must be open.
                e.search(session);
            }
        }
    }

    /// Answers everything outstanding, and sees that nothing is left over.
    fn end(&mut self, context: &str) {
        self.ending = true;
        // Once nothing is outstanding, another round of copies, until one asks nothing.
        let mut answers = 0;
        loop {
            while !self.wanted.is_empty() {
                answers += 1;
                assert!(answers < 10_000, "{context}: the requests never end");
                self.answer(context);
            }
            self.handle(Event::AutoSave, None, context);
            if self.wanted.is_empty() {
                break;
            }
        }
        assert!(!self.e.is_writing(), "{context}");
        for session in (1..=3).map(SessionId) {
            if let Some(state) = self.e.session(session) {
                assert_eq!(self.e.opening(session), None, "{context}");
                assert_eq!(state.running_command(), None, "{context}");
                assert_eq!(state.waiting(), 0, "{context}");
            }
        }
        // A copy that could not be removed is not tried again once the buffer that
        // was to see to it has been killed, even if another has come to the file and
        // gone since. Any other copy of a file that was killed or left must be gone.
        let unsaved: BTreeMap<PathBuf, String> = self
            .e
            .buffers()
            .filter(|(_, open)| open.buffer().is_modified())
            .filter_map(|(_, open)| {
                Some((open.path()?.to_owned(), open.buffer().text().to_string()))
            })
            .collect();
        let e = &self.e;
        let (unremoved, owner) = (&self.unremoved, &self.owner);
        let held = self.kept.len();
        self.kept.retain(|path, _| {
            let dead = |id: BufferId| e.buffer(id).is_none();
            let given_up = unremoved
                .get(path)
                .is_some_and(|&asked| dead(asked) || dead(owner[path]));
            unsaved.contains_key(path) || !given_up
        });
        self.seen.excused += held - self.kept.len();
        // Left to catch up, the copies are exactly the files with unsaved changes.
        assert_eq!(self.kept, unsaved, "{context}");
    }
}

/// One random run of three sessions.
fn random_run(seed: u64) -> Seen {
    let keys = [
        "C-t", "C-t", "C-t", "C-t", "C-t", "C-s", "C-s", "a", "b", "DEL", "RET", "C-g", "C-/",
        "C-x C-s", "M-<", "C-v",
    ];
    let _seeded = Seeded(seed);
    let mut world = World::new(seed);
    for step in 0..400 {
        let context = format!("seed {seed} step {step}");
        let session = SessionId(1 + world.rng.below(3) as u64);
        let events = match world.rng.below(20) {
            0 => vec![Event::SessionStarted {
                session,
                user: session.0,
            }],
            1 if world.rng.below(8) == 0 => vec![Event::SessionEnded { session }],
            2 | 3 => vec![Event::OpenFile {
                session,
                path: PATHS[world.rng.below(PATHS.len())].into(),
            }],
            4 => vec![Event::AutoSave],
            5..=12 if !world.wanted.is_empty() => {
                world.answer(&context);
                continue;
            }
            _ => Key::sequence(keys[world.rng.below(keys.len())])
                .unwrap()
                .into_iter()
                .map(|key| Event::Key { session, key })
                .collect(),
        };
        for event in events {
            world.handle(event, None, &context);
        }
    }
    world.end(&format!("seed {seed} at the end"));
    world.seen
}

/// Kills mixed with typing, searching, prompts, slow scripts, saves, writes to other
/// files, reads and copies in three sessions, answered in any order: nothing panics,
/// windows show open buffers, a file has one buffer and one write, copies of the
/// buffers built from effects match, everything asked is finished with, and the
/// recovery copies end as exactly the unsaved files.
#[test]
fn random_kills_keep_the_state_sound() {
    let mut seen = Seen::default();
    // The last is the first found to remove the copy a buffer had made of a file
    // another had left, as that one was killed.
    for seed in (1..=300).chain([7342]) {
        let run = random_run(seed);
        seen.killed += run.killed;
        seen.searched_away += run.searched_away;
        seen.dropped += run.dropped;
        seen.moved += run.moved;
        seen.kill_waited_for_move += run.kill_waited_for_move;
        seen.killed_beside_move += run.killed_beside_move;
        seen.killed_while_found += run.killed_while_found;
        seen.opened_while_written += run.opened_while_written;
        seen.read_while_written += run.read_while_written;
        seen.copies_made += run.copies_made;
        seen.removals_failed += run.removals_failed;
        seen.excused += run.excused;
    }
    assert!(
        seen.killed > 500 && seen.searched_away > 20 && seen.dropped > 50 && seen.moved > 200,
        "{seen:?}"
    );
    assert!(
        seen.kill_waited_for_move > 20
            && seen.killed_beside_move > 15
            && seen.killed_while_found > 30
            && seen.opened_while_written > 20
            && seen.read_while_written > 20,
        "{seen:?}"
    );
    assert!(
        seen.copies_made > 800 && seen.removals_failed > 40 && seen.excused > 5,
        "{seen:?}"
    );
}

#[test]
fn a_log_not_followed_keeps_its_cursor_through_a_line_written_over() {
    let mut e = two();
    let program = Program {
        buffer: "*log*".to_owned(),
        command: vec!["run".to_owned()],
        directory: PathBuf::from("/"),
        then: String::new(),
        follow: false,
        input: false,
        terminal: false,
    };
    let effects = act(&mut e, A, vec![Action::StartProcess(program)]);
    let started = effects.iter().find_map(|effect| match effect {
        Effect::Process(ProcessJob::Start {
            buffer, process, ..
        }) => Some((*buffer, *process)),
        _ => None,
    });
    let (buffer, process) = started.unwrap();
    act(&mut e, A, vec![Action::Show("*log*".to_owned())]);
    let print = |e: &mut Editor, text: &str, rewind| {
        let printed = Printed {
            text: text.to_owned(),
            faces: Vec::new(),
            rewind,
        };
        e.handle(Event::ProcessOutput {
            buffer,
            process,
            printed,
        });
    };
    print(&mut e, "1234", false);
    // On, then off: the cursor is at the end, and stays where it is.
    for _ in 0..2 {
        act(&mut e, A, vec![Action::ToggleFollow("*log*".to_owned())]);
    }
    let at = |e: &Editor| cursor(e, A);
    assert_eq!((shown(&e, A), at(&e)), (buffer, 4));
    // Written over by a shorter line, then by one in which that place is within a letter.
    print(&mut e, "12", true);
    assert_eq!(at(&e), 2);
    print(&mut e, "1é", true);
    assert_eq!(at(&e), 1);
}
