//! Writing a buffer to another file, which it then visits.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use common::*;
use vyne_core::*;

/// An editor with sessions A and B and the script commands `write` and `ask`.
fn writing() -> Editor {
    let mut e = editor(&[1, 2]);
    let definitions = ["write", "ask"].map(|name| Definition {
        name: name.to_owned(),
        description: format!("The command {name}."),
        category: "test".to_owned(),
        example: "(example cx)".to_owned(),
        interactive: true,
        runs: Runs::Script,
    });
    let definitions = definitions.into();
    assert!(e.handle(Event::Define { definitions }).is_empty());
    e
}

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

fn invoke(e: &mut Editor, session: SessionId, command: &str) -> Vec<Effect> {
    let command = command.to_owned();
    e.handle(Event::Invoke { session, command })
}

/// Runs `write`, which asks for these actions, and returns what they led to.
fn act(e: &mut Editor, session: SessionId, actions: Vec<Action>) -> Vec<Effect> {
    let call = call_of(&invoke(e, session, "write"));
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(ScriptOutcome {
            actions,
            ..ScriptOutcome::default()
        }),
    })
}

fn to(path: &str, ask: bool) -> Action {
    Action::WriteTo {
        path: path.to_owned(),
        ask: ask.then(|| "ask".to_owned()),
    }
}

fn finding(effects: &[Effect]) -> (RequestId, String) {
    let found: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::FindFile { request, path } => {
                Some((*request, path.to_str().unwrap().to_owned()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{effects:?}");
    found[0].clone()
}

fn found(e: &mut Editor, request: RequestId, path: &str, exists: bool) -> Vec<Effect> {
    let path = PathBuf::from(path);
    let result = Ok(Found { path, exists });
    e.handle(Event::FileFound { request, result })
}

/// Asks to write the session's buffer to `path`, where nothing is, and returns the
/// write.
fn start(e: &mut Editor, session: SessionId, path: &str) -> (RequestId, Vec<Effect>) {
    let (request, _) = finding(&act(e, session, vec![to(path, true)]));
    let effects = found(e, request, path, false);
    (write_of(&effects).0, effects)
}

fn target(effects: &[Effect]) -> (PathBuf, Expect) {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::WriteFile { path, expect, .. } => Some((path.clone(), *expect)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{effects:?}"))
}

fn writes(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::WriteFile { .. }))
}

/// The requests for recovery copies: the file and the text its copy is to hold.
fn copies(effects: &[Effect]) -> Vec<(RequestId, String, Option<String>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AutoSave {
                request,
                path,
                contents,
            } => Some((
                *request,
                path.to_str().unwrap().to_owned(),
                contents.as_ref().map(|(kept, _)| kept.text.to_string()),
            )),
            _ => None,
        })
        .collect()
}

fn copied(e: &mut Editor, request: RequestId) -> Vec<Effect> {
    e.handle(Event::AutoSaved {
        request,
        result: Ok(()),
    })
}

fn named(e: &Editor, session: SessionId) -> (&str, Option<&str>, bool) {
    let open = buffer_of(e, session);
    let path = open.path().map(|path| path.to_str().unwrap());
    (open.name(), path, open.buffer().is_modified())
}

#[test]
fn the_buffer_visits_the_new_file_once_it_is_written() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "text");
    open(&mut e, B, "/d/old", "text");
    typed(&mut e, A, "A");

    let effects = act(&mut e, A, vec![to("/d/spelled", true)]);
    let (request, path) = finding(&effects);
    assert_eq!(path, "/d/spelled");
    assert!(!writes(&effects));
    assert_eq!(e.session(A).unwrap().running_command(), Some("write"));

    // The write is to the file's true path, and nothing may be there.
    let effects = found(&mut e, request, "/d/new", false);
    assert_eq!(target(&effects), (PathBuf::from("/d/new"), Expect::Absent));
    assert_eq!(e.session(A).unwrap().running_command(), None);
    let (write, contents) = write_of(&effects);
    assert_eq!(contents, "Atext");
    // Until then nothing changes.
    assert_eq!(named(&e, A), ("old", Some("/d/old"), true));
    typed(&mut e, B, "B");

    let effects = written(&mut e, write);
    assert!(said(&effects, A, "Wrote /d/new"), "{effects:?}");
    // B shows the same buffer, which has B's change made during the write.
    assert_eq!(named(&e, A), ("new", Some("/d/new"), true));
    assert_eq!(named(&e, B), ("new", Some("/d/new"), true));

    // Saving writes the new file, expecting what was written to it.
    let effects = press(&mut e, B, "C-x C-s");
    let (path, expect) = target(&effects);
    assert_eq!(path, PathBuf::from("/d/new"));
    assert_eq!(expect, Expect::Same(FileStamp::of(b"written")));
    written(&mut e, write_of(&effects).0);
    assert!(!buffer_of(&e, A).buffer().is_modified());

    // The old path is free: opening it reads it again.
    let effects = e.handle(Event::OpenFile {
        session: B,
        path: "/d/old".into(),
    });
    assert!(
        matches!(effects[..], [Effect::ReadFile { .. }]),
        "{effects:?}"
    );
}

#[test]
fn an_unmodified_buffer_is_written_too_and_a_taken_name_is_numbered() {
    let mut e = writing();
    open(&mut e, B, "/a/new", "other");
    open(&mut e, A, "/d/old", "text");
    let (write, _) = start(&mut e, A, "/d/new");
    written(&mut e, write);
    assert_eq!(named(&e, A), ("new<2>", Some("/d/new"), false));
    // Moving to another file of the same name keeps the number it needs.
    let (write, _) = start(&mut e, A, "/e/new");
    written(&mut e, write);
    assert_eq!(named(&e, A).0, "new<2>");
}

#[test]
fn a_file_that_is_there_is_asked_about_before_it_is_replaced() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "text");
    let (request, _) = finding(&act(&mut e, A, vec![to("/d/link", true)]));
    let effects = found(&mut e, request, "/d/there", true);
    assert!(!writes(&effects));
    let call = call_of(&effects);
    assert_eq!(call.command, "ask");
    assert_eq!(call.data, ["/d/there"]);
    assert_eq!(call.answer, None);
    assert_eq!(named(&e, A), ("old", Some("/d/old"), false));

    // The question carries what it is about to whoever gets the answer.
    let prompt = PromptRequest {
        label: "Overwrite? ".to_owned(),
        command: "write".to_owned(),
        initial: String::new(),
        candidates: Candidates::Text,
    };
    let kept = vec!["/d/there".to_owned(), "old".to_owned()];
    e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(ScriptOutcome {
            actions: vec![Action::PromptData(kept), Action::Prompt(Box::new(prompt))],
            ..ScriptOutcome::default()
        }),
    });
    typed(&mut e, A, "yes");
    let call = call_of(&press(&mut e, A, "RET"));
    assert_eq!(call.answer.as_deref(), Some("yes"));
    assert_eq!(call.data, ["/d/there", "old"]);

    // Without a command to ask, the file is overwritten.
    let effects = e.handle(Event::ScriptDone {
        ticket: call.ticket,
        result: Ok(ScriptOutcome {
            actions: vec![to("/d/there", false)],
            ..ScriptOutcome::default()
        }),
    });
    let (request, _) = finding(&effects);
    let effects = found(&mut e, request, "/d/there", true);
    assert_eq!(
        target(&effects),
        (PathBuf::from("/d/there"), Expect::Anything)
    );
    written(&mut e, write_of(&effects).0);
    assert_eq!(named(&e, A), ("there", Some("/d/there"), false));
}

#[test]
fn writing_to_its_own_file_saves_it_even_if_nothing_changed() {
    let mut e = writing();
    open(&mut e, A, "/d/f", "text");
    let (request, _) = finding(&act(&mut e, A, vec![to("/d/f", false)]));
    let effects = found(&mut e, request, "/d/f", true);
    assert_eq!(target(&effects), (PathBuf::from("/d/f"), Expect::Anything));
    written(&mut e, write_of(&effects).0);
    assert_eq!(named(&e, A), ("f", Some("/d/f"), false));
}

#[test]
fn a_file_another_buffer_visits_is_never_written() {
    let mut e = writing();
    open(&mut e, B, "/d/taken", "theirs");
    open(&mut e, A, "/d/old", "mine");
    let refusal = "Buffer taken is visiting /d/taken, so nothing was written there";
    for ask in [true, false] {
        let (request, _) = finding(&act(&mut e, A, vec![to("/d/other-spelling", ask)]));
        let effects = found(&mut e, request, "/d/taken", true);
        assert!(said(&effects, A, refusal), "{effects:?}");
        assert!(!writes(&effects));
        assert!(!effects.iter().any(|e| matches!(e, Effect::RunScript(_))));
    }
    assert_eq!(named(&e, A), ("old", Some("/d/old"), false));
}

#[test]
fn two_buffers_cannot_be_written_to_one_file_at_once() {
    let mut e = writing();
    open(&mut e, A, "/d/a", "a");
    open(&mut e, B, "/d/b", "b");
    let (write, _) = start(&mut e, A, "/d/new");
    let (request, _) = finding(&act(&mut e, B, vec![to("/d/new", false)]));
    let effects = found(&mut e, request, "/d/new", false);
    assert!(
        said(&effects, B, "/d/new is already being written"),
        "{effects:?}"
    );
    // Nor may the file A is leaving be taken while A still visits it.
    let (request, _) = finding(&act(&mut e, B, vec![to("/d/a", false)]));
    assert!(!writes(&found(&mut e, request, "/d/a", true)));
    written(&mut e, write);
    let (request, _) = finding(&act(&mut e, B, vec![to("/d/a", false)]));
    assert!(writes(&found(&mut e, request, "/d/a", true)));
}

#[test]
fn a_failed_write_leaves_the_buffer_as_it_was() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "text");
    typed(&mut e, A, "A");
    for (error, told) in [
        (
            WriteError::Failed("no space".to_owned()),
            "cannot write /d/new: no space",
        ),
        (
            WriteError::Changed,
            "/d/new has appeared on disk, so it was not written; write-file again to overwrite it",
        ),
    ] {
        let (request, _) = start(&mut e, A, "/d/new");
        let effects = e.handle(Event::FileWritten {
            request,
            result: Err(error),
        });
        assert!(said(&effects, A, told), "{effects:?}");
        assert_eq!(named(&e, A), ("old", Some("/d/old"), true));
    }
    let effects = press(&mut e, A, "C-x C-s");
    let (path, expect) = target(&effects);
    assert_eq!(path, PathBuf::from("/d/old"));
    assert_eq!(expect, Expect::Same(FileStamp::of(b"text")));

    // Nor does it change anything if the path cannot be looked at.
    written(&mut e, write_of(&effects).0);
    let (request, _) = finding(&act(&mut e, A, vec![to("/d/dir", true)]));
    let effects = e.handle(Event::FileFound {
        request,
        result: Err("it is a directory".to_owned()),
    });
    assert!(said(&effects, A, "cannot write /d/dir: it is a directory"));
    assert!(!writes(&effects));
}

#[test]
fn a_buffer_being_saved_is_not_written_elsewhere() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "text");
    open(&mut e, B, "/d/old", "text");
    typed(&mut e, A, "A");
    let (request, _) = finding(&act(&mut e, B, vec![to("/d/new", true)]));
    let (save, _) = write_of(&press(&mut e, A, "C-x C-s"));
    // The save began while the path was being looked at.
    let busy = "old is still being written; try again once it is done";
    let effects = found(&mut e, request, "/d/new", false);
    assert!(said(&effects, B, busy), "{effects:?}");
    assert!(!writes(&effects));
    // Asking during it is refused at once.
    let effects = act(&mut e, B, vec![to("/d/new", true)]);
    assert!(said(&effects, B, busy), "{effects:?}");
    assert!(!effects.iter().any(|e| matches!(e, Effect::FindFile { .. })));
    written(&mut e, save);
}

#[test]
fn a_save_asked_for_during_the_write_goes_to_the_file_the_buffer_then_visits() {
    for succeeds in [true, false] {
        let mut e = writing();
        open(&mut e, A, "/d/old", "text");
        open(&mut e, B, "/d/old", "text");
        let (request, _) = start(&mut e, A, "/d/new");
        typed(&mut e, B, "B");
        assert!(!writes(&press(&mut e, B, "C-x C-s")));
        let result = if succeeds {
            Ok(FileStamp::of(b"text"))
        } else {
            Err(WriteError::Failed("no space".to_owned()))
        };
        let effects = e.handle(Event::FileWritten { request, result });
        let expected = if succeeds { "/d/new" } else { "/d/old" };
        assert_eq!(target(&effects).0, PathBuf::from(expected));
        assert_eq!(write_of(&effects).1, "Btext");
    }
}

#[test]
fn scratch_takes_a_file_and_another_scratch_appears() {
    let mut e = writing();
    typed(&mut e, A, "notes");
    let old = e.session(A).unwrap().window().buffer;
    let effects = press(&mut e, A, "C-x C-s");
    assert!(said(&effects, A, "*scratch* has no file to save to"));
    let (write, effects) = start(&mut e, A, "/d/notes");
    assert_eq!(target(&effects).1, Expect::Absent);
    let effects = written(&mut e, write);
    assert_eq!(named(&e, A), ("notes", Some("/d/notes"), false));
    assert_eq!(e.session(A).unwrap().window().buffer, old);
    // B was showing it too, and goes on doing so.
    assert_eq!(e.session(B).unwrap().window().buffer, old);

    let opened: Vec<BufferId> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Opened { buffer, .. } => Some(*buffer),
            _ => None,
        })
        .collect();
    assert_eq!(opened.len(), 1, "{effects:?}");
    let scratch = e.buffer(opened[0]).unwrap();
    assert_eq!(scratch.name(), "*scratch*");
    assert_eq!(scratch.buffer().text().len(), 0);
    let c = SessionId(3);
    e.handle(Event::SessionStarted {
        session: c,
        user: 3,
    });
    assert_eq!(e.session(c).unwrap().window().buffer, opened[0]);
}

#[test]
fn a_read_only_buffer_and_a_prompt_are_not_written() {
    let mut e = writing();
    act(&mut e, A, vec![Action::Show(MESSAGES.to_owned())]);
    let effects = act(&mut e, A, vec![to("/d/log", false)]);
    let refusal = "*messages* is read-only and cannot be made to visit a file";
    assert!(said(&effects, A, refusal), "{effects:?}");

    let effects = act(&mut e, B, vec![to("relative", false)]);
    assert!(said(&effects, B, "relative is not an absolute path"));

    let prompt = PromptRequest {
        label: "Say: ".to_owned(),
        command: "write".to_owned(),
        initial: String::new(),
        candidates: Candidates::Text,
    };
    act(&mut e, B, vec![Action::Prompt(Box::new(prompt))]);
    let effects = act(&mut e, B, vec![to("/d/input", false)]);
    let refusal = "A prompt's input cannot be written to a file";
    assert!(said(&effects, B, refusal), "{effects:?}");
}

#[test]
fn input_waits_for_the_path_and_quitting_gives_it_up() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "");
    // What is run next waits too.
    let next = Action::Run("end-of-buffer".to_owned());
    let (request, _) = finding(&act(&mut e, A, vec![to("/d/new", true), next]));
    typed(&mut e, A, "x");
    assert_eq!(text(&e, A), "");
    assert_eq!(e.session(A).unwrap().waiting(), 2);
    let effects = found(&mut e, request, "/d/new", false);
    assert_eq!(write_of(&effects).1, "");
    assert_eq!(text(&e, A), "x");
    written(&mut e, write_of(&effects).0);

    let (request, _) = finding(&act(&mut e, A, vec![to("/d/third", true)]));
    typed(&mut e, A, "lost");
    let effects = press(&mut e, A, "C-g");
    assert!(said(&effects, A, "Quit"), "{effects:?}");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::CancelRead { request: r } if *r == request))
    );
    assert!(found(&mut e, request, "/d/third", false).is_empty());
    typed(&mut e, A, "y");
    assert_eq!(text(&e, A), "xy");

    let (request, _) = finding(&act(&mut e, A, vec![to("/d/third", true)]));
    let effects = e.handle(Event::SessionEnded { session: A });
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::CancelRead { request: r } if *r == request))
    );
}

#[test]
fn the_question_is_asked_over_the_buffer_it_is_about() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "mine");
    let effects = e.handle(Event::OpenFile {
        session: A,
        path: "/d/slow".into(),
    });
    let [Effect::ReadFile { request: slow, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let (request, _) = finding(&act(&mut e, A, vec![to("/d/there", true)]));
    // The file arrives and takes the window meanwhile.
    e.handle(read(slow, "/d/slow", "other"));
    assert_eq!(named(&e, A).0, "slow");
    let call = call_of(&found(&mut e, request, "/d/there", true));
    assert_eq!(call.name, "old");
    assert_eq!(named(&e, A).0, "old");
}

#[test]
fn a_file_opened_while_it_is_being_written_is_shown_once_it_is() {
    for succeeds in [true, false] {
        let mut e = writing();
        open(&mut e, A, "/d/old", "mine");
        let (request, _) = start(&mut e, A, "/d/new");
        let effects = e.handle(Event::OpenFile {
            session: B,
            path: "/d/new".into(),
        });
        let [
            Effect::ReadFile {
                request: opening, ..
            },
        ] = effects[..]
        else {
            panic!("{effects:?}");
        };
        // The file may be read before the write is reported.
        let effects = e.handle(missing(opening, "/d/new"));
        assert!(effects.is_empty(), "{effects:?}");
        assert_eq!(e.opening(B), Some("/d/new".as_ref()));
        let result = if succeeds {
            Ok(FileStamp::of(b"mine"))
        } else {
            Err(WriteError::Failed("no space".to_owned()))
        };
        e.handle(Event::FileWritten { request, result });
        assert_eq!(e.opening(B), None);
        let visiting = e
            .buffers()
            .filter(|(_, open)| open.path() == Some("/d/new".as_ref()))
            .count();
        assert_eq!(visiting, 1);
        let shown = if succeeds { "mine" } else { "" };
        assert_eq!(text(&e, B), shown);
    }
    // Giving up on it leaves nothing to stop: the read was answered.
    let mut e = writing();
    let (request, _) = start(&mut e, A, "/d/new");
    let effects = e.handle(Event::OpenFile {
        session: B,
        path: "/d/new".into(),
    });
    let [
        Effect::ReadFile {
            request: opening, ..
        },
    ] = effects[..]
    else {
        panic!("{effects:?}");
    };
    e.handle(missing(opening, "/d/new"));
    let effects = press(&mut e, B, "C-g");
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::CancelRead { .. }))
    );
    written(&mut e, request);
    // B showed the scratch buffer, which is now the file's.
    assert_eq!(named(&e, B).0, "new");
}

#[test]
fn the_recovery_copy_moves_with_the_buffer() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "");
    typed(&mut e, A, "a");
    let asked = copies(&e.handle(Event::AutoSave));
    assert_eq!(asked[0].1, "/d/old");
    copied(&mut e, asked[0].0);

    let (write, _) = start(&mut e, A, "/d/new");
    // A failure leaves the old copy alone.
    let effects = e.handle(Event::FileWritten {
        request: write,
        result: Err(WriteError::Failed("no space".to_owned())),
    });
    assert!(copies(&effects).is_empty(), "{effects:?}");

    let (write, _) = start(&mut e, A, "/d/new");
    typed(&mut e, A, "b");
    // The old file's copy goes first, then one is made for the new file.
    let asked = copies(&written(&mut e, write));
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!((asked[0].1.as_str(), &asked[0].2), ("/d/old", &None));
    let asked = copies(&copied(&mut e, asked[0].0));
    assert_eq!(asked[0].1, "/d/new");
    assert_eq!(asked[0].2.as_deref(), Some("ab"));
}

#[test]
fn a_copy_being_made_as_the_buffer_leaves_is_removed_after_it() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "");
    typed(&mut e, A, "a");
    let (making, ..) = copies(&e.handle(Event::AutoSave))[0];
    let (write, _) = start(&mut e, A, "/d/new");
    assert!(copies(&written(&mut e, write)).is_empty());
    // The old file is opened again before its copy has gone: nothing else is asked
    // about that file until the request under way is answered.
    open(&mut e, B, "/d/old", "");
    typed(&mut e, B, "b");
    assert!(copies(&e.handle(Event::AutoSave)).is_empty());
    let asked = copies(&copied(&mut e, making));
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!((asked[0].1.as_str(), &asked[0].2), ("/d/old", &None));
    // A failure to remove it is told, and tried again.
    let effects = e.handle(Event::AutoSaved {
        request: asked[0].0,
        result: Err("no space".to_owned()),
    });
    let told = "cannot keep a recovery copy of new: no space";
    assert!(said(&effects, A, told), "{effects:?}");
    let asked = copies(&e.handle(Event::AutoSave));
    let old: Vec<_> = asked.iter().filter(|copy| copy.1 == "/d/old").collect();
    assert_eq!(old.len(), 1, "{asked:?}");
    copied(&mut e, old[0].0);
    // B's copy is made once the file is free.
    let asked = copies(&e.handle(Event::AutoSave));
    assert!(
        asked.iter().any(|copy| copy.2.as_deref() == Some("b")),
        "{asked:?}"
    );
}

#[test]
fn recovered_text_of_the_file_left_stays_kept() {
    let mut e = writing();
    let effects = e.handle(Event::OpenFile {
        session: A,
        path: "/d/old".into(),
    });
    let [Effect::ReadFile { request, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    let mut answer = read(request, "/d/old", "old");
    if let Event::FileRead {
        result: Ok(loaded), ..
    } = &mut answer
    {
        loaded.recovery = Some(decode(b"kept").unwrap().0);
    }
    e.handle(answer);
    act(&mut e, A, vec![Action::Recover]);
    assert_eq!(text(&e, A), "kept");
    let (write, _) = start(&mut e, A, "/d/new");
    let effects = written(&mut e, write);
    let discards = |effects: &[Effect]| {
        effects
            .iter()
            .any(|e| matches!(e, Effect::DiscardRecovery { .. }))
    };
    assert!(!discards(&effects), "{effects:?}");
    let effects = act(&mut e, A, vec![Action::Recover]);
    assert!(said(&effects, A, "There is nothing to recover"));
    typed(&mut e, A, "!");
    let (save, _) = write_of(&press(&mut e, A, "C-x C-s"));
    assert!(!discards(&written(&mut e, save)));
}

fn shown(e: &Editor, session: SessionId) -> BufferId {
    e.session(session).unwrap().window().buffer
}

fn killed(buffer: BufferId, version: Option<u64>) -> Action {
    Action::KillBuffer {
        buffer,
        discard: version,
    }
}

#[test]
fn a_buffer_killed_while_its_path_is_looked_at_is_not_written() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "mine");
    let old = shown(&e, A);
    let (request, _) = finding(&act(&mut e, A, vec![to("/d/new", true)]));
    act(&mut e, B, vec![killed(old, None)]);
    let effects = found(&mut e, request, "/d/new", false);
    assert!(!writes(&effects), "{effects:?}");
    assert!(said(
        &effects,
        A,
        "The buffer is gone, so nothing was written"
    ));

    // Nor is anything looked at for a command that kills the buffer itself.
    open(&mut e, A, "/d/old", "mine");
    let old = shown(&e, A);
    let effects = act(&mut e, A, vec![killed(old, None), to("/d/new", true)]);
    assert!(e.buffer(old).is_none());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::FindFile { .. })),
        "{effects:?}"
    );
    assert!(said(
        &effects,
        A,
        "The buffer is gone, so nothing was written"
    ));
}

#[test]
fn a_buffer_killed_while_written_elsewhere_goes_and_its_new_file_is_read_again() {
    let mut e = writing();
    open(&mut e, A, "/d/old", "mine");
    let old = shown(&e, A);
    typed(&mut e, A, "x");
    let (copy, ..) = copies(&e.handle(Event::AutoSave))[0].clone();
    copied(&mut e, copy);
    let (request, _) = start(&mut e, A, "/d/new");
    // The write under way will leave it saved, so there is nothing to agree to.
    let version = None;
    act(&mut e, A, vec![killed(old, version)]);
    assert!(e.buffer(old).is_some(), "the kill waits for the write");
    let effects = e.handle(Event::OpenFile {
        session: B,
        path: "/d/new".into(),
    });
    let [Effect::ReadFile { request: early, .. }] = effects[..] else {
        panic!("{effects:?}");
    };
    assert!(e.handle(missing(early, "/d/new")).is_empty());

    let effects = written(&mut e, request);
    assert!(e.buffer(old).is_none());
    // What was read may be from before the write, so it is not shown.
    let again: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ReadFile { request, .. } => Some(*request),
            _ => None,
        })
        .collect();
    assert_eq!(again.len(), 1, "{effects:?}");
    assert_eq!(e.opening(B), Some("/d/new".as_ref()));
    // Neither file is left with a copy from this run.
    let mut removed: Vec<_> = copies(&effects)
        .into_iter()
        .map(|(_, path, contents)| (path, contents))
        .collect();
    removed.sort();
    assert_eq!(
        removed,
        [("/d/new".to_owned(), None), ("/d/old".to_owned(), None)]
    );
    e.handle(read(again[0], "/d/new", "xmine"));
    assert_eq!(text(&e, B), "xmine");
    assert_eq!(named(&e, B).0, "new");
}

#[test]
fn killing_a_buffer_leaves_the_copy_another_has_made_of_a_file_it_left() {
    // With the other's copy made, and with it still being made.
    for answered in [true, false] {
        let mut e = writing();
        open(&mut e, B, "/d/other", "other");
        open(&mut e, A, "/d/old", "text");
        typed(&mut e, A, "x");
        let asked = copies(&e.handle(Event::AutoSave));
        copied(&mut e, asked[0].0);
        let left = shown(&e, A);
        let (write, _) = start(&mut e, A, "/d/new");
        let removal = copies(&written(&mut e, write));
        let result = Err("no space".to_owned());
        e.handle(Event::AutoSaved {
            request: removal[0].0,
            result,
        });

        // The other buffer comes to the file left, with changes made on the way.
        let (write, _) = start(&mut e, B, "/d/old");
        typed(&mut e, B, "y");
        let made = copies(&written(&mut e, write));
        assert_eq!(
            (made[0].1.as_str(), made[0].2.as_deref()),
            ("/d/old", Some("yother"))
        );
        if answered {
            copied(&mut e, made[0].0);
        }

        let effects = act(&mut e, A, vec![killed(left, None)]);
        let removed: Vec<_> = copies(&effects).into_iter().map(|copy| copy.1).collect();
        assert_eq!(removed, ["/d/new"]);
    }
}

#[test]
fn a_copy_left_behind_is_not_forgotten_by_a_buffer_still_leaving_another() {
    /// Does what the requests about copies ask, in the order made, to a model of
    /// the copies, and returns them to be answered.
    fn keep(
        kept: &mut BTreeMap<String, String>,
        effects: &[Effect],
    ) -> Vec<(RequestId, String, Option<String>)> {
        let asked = copies(effects);
        for (_, path, text) in &asked {
            match text {
                Some(text) => kept.insert(path.clone(), text.clone()),
                None => kept.remove(path),
            };
        }
        asked
    }

    let mut e = writing();
    let mut kept = BTreeMap::new();
    open(&mut e, A, "/d/a", "a");
    open(&mut e, B, "/d/c", "c");
    typed(&mut e, A, "x");
    typed(&mut e, B, "y");
    for (request, ..) in keep(&mut kept, &e.handle(Event::AutoSave)) {
        copied(&mut e, request);
    }
    // A leaves /d/a, whose copy cannot be removed the first time.
    let (write, _) = start(&mut e, A, "/d/b");
    let removal = copies(&written(&mut e, write));
    assert_eq!((removal[0].1.as_str(), &removal[0].2), ("/d/a", &None));
    let result = Err("no space".to_owned());
    e.handle(Event::AutoSaved {
        request: removal[0].0,
        result,
    });
    // B comes to /d/a while the copy of the file it left is still being removed, and
    // leaves again before that is done.
    let (write, _) = start(&mut e, B, "/d/a");
    let mut asked = keep(&mut kept, &written(&mut e, write));
    asked.extend(keep(&mut kept, &e.handle(Event::AutoSave)));
    let (write, _) = start(&mut e, B, "/d/d");
    asked.extend(keep(&mut kept, &written(&mut e, write)));

    // Everything is answered, and rounds go on until one asks for nothing.
    loop {
        while let Some((request, ..)) = asked.pop() {
            asked.extend(keep(&mut kept, &copied(&mut e, request)));
        }
        asked = keep(&mut kept, &e.handle(Event::AutoSave));
        if asked.is_empty() {
            break;
        }
    }
    assert!(!e.is_writing());
    assert_eq!(kept, BTreeMap::new());
}
