//! Workspaces: sets of windows and buffers for separate tasks.

use crate::common;

use common::*;
use vyne_core::*;

/// The workspaces' names, the one a session is on in brackets.
fn bar(s: &Server, session: SessionId) -> Vec<String> {
    let here = s.editor.workspace_of(session);
    let spaces = s.editor.workspaces().iter();
    spaces
        .map(|space| match here == Some(space.id) {
            true => format!("[{}]", space.name),
            false => space.name.clone(),
        })
        .collect()
}

/// The buffers of a session's ordinary windows in order, the one with the keyboard in
/// brackets.
fn windows(editor: &Editor, session: SessionId) -> Vec<String> {
    let state = editor.session(session).unwrap();
    let focused = state.window().id;
    let shown = state.layout().windows().into_iter();
    shown
        .map(|id| {
            let window = state.windows().find(|window| window.id == id).unwrap();
            let name = editor.buffer(window.buffer).unwrap().name();
            match id == focused {
                true => format!("[{name}]"),
                false => name.to_owned(),
            }
        })
        .collect()
}

/// Runs a command that asks for a name, and answers it.
fn answer(s: &mut Server, keys: &str, text: &str) {
    s.run(keys);
    s.enter(A, text);
    s.run("RET");
}

#[test]
fn a_workspace_comes_back_as_it_was_left() {
    let mut s = Server::new();
    s.open(A, "/t/a", "alpha");
    s.run("C-x 3 C-x o");
    s.open(A, "/t/b", "beta");
    s.run("C-f C-f");
    answer(&mut s, "C-x t 2", "notes");
    assert_eq!(bar(&s, A), ["main", "[notes]"]);
    // It begins with what the window showed.
    assert_eq!(windows(&s.editor, A), ["[b]"]);
    s.open(A, "/t/c", "gamma");
    s.run("C-x t o");
    assert_eq!(bar(&s, A), ["[main]", "notes"]);
    assert_eq!(windows(&s.editor, A), ["a", "[b]"]);
    assert_eq!(s.selection(), [(2, 2)]);
    s.run("C-x t O");
    assert_eq!(windows(&s.editor, A), ["[c]"]);
    // Each lists its own buffers.
    let names = |s: &Server, at: usize| {
        let id = s.editor.workspaces()[at].id;
        let open = s.editor.workspace_buffers(id).into_iter();
        open.map(|id| s.editor.buffer(id).unwrap().name().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&s, 0), ["*scratch*", "a", "b"]);
    assert_eq!(names(&s, 1), ["b", "c"]);
    // Switching to a buffer offers those of this workspace first.
    s.run("C-x b");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    let offered: Vec<String> = prompt
        .candidates_from(0)
        .map(|candidate| format!("{} {}", candidate.group, candidate.text))
        .collect();
    assert_eq!(offered[..2], ["notes b", "notes c"]);
    assert!(
        offered[2..]
            .iter()
            .all(|one| one.starts_with("Other buffers "))
    );
}

#[test]
fn a_buffer_moves_and_a_workspace_is_renamed_moved_and_closed() {
    let mut s = Server::new();
    s.open(A, "/t/a", "alpha");
    s.open(A, "/t/b", "beta");
    answer(&mut s, "C-x t M", "(new workspace)");
    s.enter(A, "other");
    s.run("RET");
    assert_eq!(bar(&s, A), ["[main]", "other"]);
    assert_eq!(windows(&s.editor, A), ["[a]"]);
    s.run("C-x t o");
    assert_eq!(windows(&s.editor, A), ["[*scratch*]"]);
    s.run("C-x t r");
    s.run("C-a C-k");
    s.enter(A, "main");
    s.run("RET");
    // A name that is taken gets a number.
    assert_eq!(bar(&s, A), ["main", "[main<2>]"]);
    s.run("C-u - 1 C-x t m");
    assert_eq!(bar(&s, A), ["[main<2>]", "main"]);
    s.run("C-x t 0");
    assert_eq!(bar(&s, A), ["[main]"]);
    assert!(s.editor.buffers().any(|(_, open)| open.name() == "b"));
    s.heard();
    s.run("C-x t 0");
    assert_eq!(s.heard(), ["This is the only workspace"]);
}

#[test]
fn two_sessions_on_a_workspace_each_have_their_own_windows() {
    let mut s = Server::new();
    s.open(A, "/t/a", "alpha");
    answer(&mut s, "C-x t 2", "notes");
    // B stays where it was, and sees nothing of what A does.
    assert_eq!(bar(&s, B), ["[main]", "notes"]);
    s.run("C-x 2");
    assert_eq!(windows(&s.editor, B), ["[*scratch*]"]);
    // Coming to one that only others have been on gives their windows.
    let notes = s.editor.workspaces()[1].id;
    s.send(Event::SwitchWorkspace {
        session: B,
        workspace: notes,
    });
    assert_eq!(windows(&s.editor, B), ["[a]", "a"]);
    s.press(B, "C-x 1");
    s.settle();
    assert_eq!(windows(&s.editor, A), ["[a]", "a"]);
    assert_eq!(windows(&s.editor, B), ["[a]"]);
}

#[test]
fn a_display_rule_shows_a_buffer_in_its_workspace() {
    let mut s = Server::new();
    s.eval("(display-rule! 'logs (list 'name \"log\") (list \"workspace:logs\") #f #t)")
        .unwrap();
    s.open(A, "/t/a", "alpha");
    s.open(A, "/t/log", "line");
    assert_eq!(bar(&s, A), ["main", "[logs]"]);
    assert_eq!(windows(&s.editor, A), ["[log]"]);
    s.run("C-x t o");
    assert_eq!(windows(&s.editor, A), ["[a]"]);
    assert!(
        s.eval("(display-rule! 'bad (list 'any) (list \"workspace:\") #f #t)")
            .is_err()
    );
}

#[test]
fn workspaces_are_there_again_after_a_restart() {
    let mut s = Server::new();
    // A alone, as one who is on a workspace says how it is kept.
    s.send(Event::SessionEnded { session: B });
    s.open(A, "/t/a", "one\ntwo");
    s.run("C-n C-x 2");
    answer(&mut s, "C-x t 2", "notes");
    s.open(A, "/t/b", "beta");
    let stored = s.editor.stored_workspaces().expect("they are kept");

    let mut editor = Editor::new();
    let asked = editor.handle(Event::RestoreWorkspaces {
        stored: stored.clone(),
    });
    // A session that begins before the files have been read gets them as they are.
    editor.handle(Event::SessionStarted {
        session: A,
        user: 1,
    });
    assert_eq!(editor.stored_workspaces(), Some(stored.clone()));
    for effect in asked {
        if let Effect::ReadFile { request, path } = effect {
            let path = path.to_str().unwrap();
            let contents = if path == "/t/a" { "one\ntwo" } else { "beta" };
            editor.handle(common::loaded(request, path, contents, None));
        }
    }
    assert_eq!(windows(&editor, A), ["[b]"]);
    let main = editor.workspaces()[0].id;
    editor.handle(Event::SwitchWorkspace {
        session: A,
        workspace: main,
    });
    assert_eq!(windows(&editor, A), ["[a]", "a"]);
    let window = editor.session(A).unwrap().window();
    let buffer = editor.buffer(window.buffer).unwrap().buffer();
    assert_eq!(buffer.selection(window.view).unwrap().primary().head, 4);
}

#[test]
fn a_project_gets_a_workspace_the_first_time_and_keeps_it() {
    let directory = Directory::with("ws-project", &[".project", "main.txt"]);
    let root = directory.0.display().to_string();
    let name = directory
        .0
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let mut s = Server::new();
    s.open(A, &format!("{root}/main.txt"), "main.txt");
    // C-g is not held back for the command, so it comes after.
    s.run("C-x t P");
    assert!(s.editor.session(A).unwrap().prompt().is_some());
    s.run("C-g");
    assert_eq!(bar(&s, A), ["main".to_owned(), format!("[{name}]")]);
    s.run("C-x t o");
    s.run("C-x t P");
    assert_eq!(bar(&s, A), ["main".to_owned(), format!("[{name}]")]);
}
