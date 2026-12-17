//! The start screen: it opens as a surface, lists the known projects, and its tiles and
//! keys ask for the Board window.

use crate::common;

use common::*;

/// A server that keeps its projects in this directory, with the directories of these
/// names in it known as projects, since the screen leaves out a project that is gone.
fn server(state: &Directory, names: &[&str]) -> Server {
    let mut s = Server::new();
    let roots: Vec<String> = names.iter().map(|name| root(state, name)).collect();
    for root in &roots {
        std::fs::create_dir_all(root).unwrap();
    }
    let state = state.0.display();
    s.eval(&format!(
        "(set-setting! 'project-state-directory \"{state}\")"
    ))
    .unwrap();
    for root in &roots {
        s.eval(&format!("(remember-project! \"{root}\")")).unwrap();
    }
    s.command(
        "known-start",
        "C-c 9",
        r#"(message! cx (to-string (%start-recent)))"#,
    );
    s
}

/// The name of the buffer the window shows.
#[cfg(feature = "board")]
fn showing(s: &Server) -> String {
    let window = s.editor.session(A).unwrap().window();
    s.editor.buffer(window.buffer).unwrap().name().to_owned()
}

fn root(state: &Directory, name: &str) -> String {
    state.0.join(name).display().to_string()
}

// Needs the Board: `cargo test -p vyne-script --features board`.
#[cfg(feature = "board")]
#[test]
fn the_screen_lists_known_projects_and_the_tile_and_keys_show_the_goals() {
    let state = Directory::with("start-state", &[]);
    let mut s = server(&state, &["alpha", "beta"]);
    s.run("C-c s");
    let surface = s.editor.surfaces().by_name("*start*").expect("it is open");
    assert_eq!(surface.tree.kind, "column");
    let text = format!("{:?}", surface.tree);
    for wanted in [
        "Open Board",
        "Open file",
        "Open project",
        "Start an agent",
        "alpha",
        "beta",
    ] {
        assert!(text.contains(wanted), "{wanted}");
    }
    // The tile's key shows the board's goals, as the key of a recent project does (the last
    // known is first); a number with none says so.
    s.run("C-c v");
    assert_eq!(showing(&s), "*board: goals*");
    s.run("C-c s");
    s.run("b 2");
    assert_eq!(showing(&s), "*board: goals*");
    s.run("C-c s");
    s.run("b 9");
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("No such project"))
    );
}

// Needs the Board: `cargo test -p vyne-script --features board`.
#[cfg(feature = "board")]
#[test]
fn return_on_the_first_button_and_on_a_boards_button_show_the_goals() {
    let state = Directory::with("start-activate", &[]);
    let mut s = server(&state, &["alpha"]);
    s.run("C-c s");
    // The first button, Open Board, has the keyboard.
    s.run("RET");
    assert_eq!(showing(&s), "*board: goals*");
    s.run("C-c s");
    // Four tiles, the project's link, then its board button.
    for _ in 0..5 {
        s.run("TAB");
    }
    s.run("RET");
    assert_eq!(showing(&s), "*board: goals*");
    s.run("C-c s");
    s.run("q");
    assert!(s.editor.surfaces().by_name("*start*").is_none());
}

#[test]
fn the_toggle_sets_the_setting_that_a_new_session_reads() {
    let state = Directory::with("start-toggle", &[]);
    let mut s = server(&state, &[]);
    s.command(
        "shown",
        "C-c 8",
        r#"(message! cx (to-string (setting 'start-screen)))"#,
    );
    s.run("C-c 8");
    assert_eq!(s.heard(), vec!["#true".to_owned()]);
    s.run("C-c s");
    // The tiles (the Board's too, when it is on), then the toggle, which RET flips.
    for _ in 0..if cfg!(feature = "board") { 4 } else { 3 } {
        s.run("TAB");
    }
    s.run("RET");
    s.run("C-c 8");
    assert_eq!(s.heard().last().map(String::as_str), Some("#false"));
}

#[test]
fn it_shows_at_start_unless_the_setting_is_off() {
    let state = Directory::with("start-at-start", &[]);
    let mut s = server(&state, &[]);
    assert!(s.editor.surfaces().by_name("*start*").is_none());
    s.command(
        "greet",
        "C-c 6",
        r#"(run-command! cx "start-screen-at-start")"#,
    );
    s.eval("(set-setting! 'start-screen #f)").unwrap();
    s.run("C-c 6");
    assert!(s.editor.surfaces().by_name("*start*").is_none());
    s.eval("(set-setting! 'start-screen #t)").unwrap();
    s.run("C-c 6");
    assert!(s.editor.surfaces().by_name("*start*").is_some());
}

#[test]
fn a_long_path_is_cut_at_the_left_to_fit_the_card() {
    let state = Directory::with("start-long", &[]);
    let deep = "a-rather-long-directory/with/more/levels/than/the/card/has/room/for/proj";
    let mut s = server(&state, &[deep]);
    s.run("C-c s");
    let surface = s.editor.surfaces().by_name("*start*").expect("it is open");
    let text = format!("{:?}", surface.tree);
    // With the Board the row also holds the control that opens it.
    let cut = if cfg!(feature = "board") {
        "\"…has/room/for/proj\""
    } else {
        "\"…s/than/the/card/has/room/for/proj\""
    };
    assert!(text.contains(cut), "{text}");
}

#[test]
fn starting_an_agent_offers_the_project_opened_last_when_there_is_no_other() {
    let state = Directory::with("start-agent", &[]);
    let mut s = server(&state, &["alpha", "beta"]);
    s.run("C-c a s");
    let surface = s
        .editor
        .surfaces()
        .by_name("*agent-start*")
        .expect("it is open");
    let text = format!("{:?}", surface.tree);
    // The last known project comes first; the picker is a card titled as the screen.
    assert!(text.contains(&root(&state, "beta")), "{text}");
    assert!(text.contains("Start an agent"));
}

#[cfg(not(feature = "board"))]
#[test]
fn without_the_board_the_screen_has_no_board_tile_or_command() {
    let state = Directory::with("start-no-board", &[]);
    let mut s = server(&state, &["alpha"]);
    s.run("C-c s");
    let text = format!(
        "{:?}",
        s.editor
            .surfaces()
            .by_name("*start*")
            .expect("it is open")
            .tree
    );
    assert!(
        !text.contains("Open Board") && !text.contains("Board of"),
        "{text}"
    );
    s.command(
        "avail",
        "C-c 5",
        "(message! cx (to-string (board-available?)))",
    );
    s.run("C-c 5");
    assert_eq!(s.heard().last().map(String::as_str), Some("#false"));
}
