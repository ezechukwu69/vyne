//! Whatever is done to windows, in whatever order, they stay sound.

use crate::common;

use common::*;
use vyne_core::*;

/// Deterministic pseudo-random numbers (xorshift).
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

#[track_caller]
fn sound(s: &Server, session: SessionId, after: &str) {
    let Some(state) = s.editor.session(session) else {
        return;
    };
    // As laid out, and one that floats over them.
    let mut laid_out = state.order();
    let mut kept: Vec<WindowId> = state.windows().map(|window| window.id).collect();
    assert!(laid_out.contains(&state.window().id), "{after}");
    laid_out.sort_unstable();
    kept.sort_unstable();
    assert_eq!(laid_out, kept, "{after}");
    assert!(kept.windows(2).all(|pair| pair[0] != pair[1]), "{after}");
    assert!(kept.len() <= WINDOWS, "{after}");
    for window in state.windows() {
        let open = s.editor.buffer(window.buffer);
        let open = open.unwrap_or_else(|| panic!("a killed buffer is shown {after}"));
        assert!(open.buffer().selection(window.view).is_some(), "{after}");
        assert!(s.editor.first_line_of(window).is_some(), "{after}");
        assert!(window.rows >= 1, "{after}");
    }
}

/// A window of a session, or sometimes a number no window of it has.
fn some_window(s: &Server, session: SessionId, rng: &mut Rng) -> WindowId {
    let state = s.editor.session(session).expect("it goes on");
    let windows = state.layout().windows();
    match rng.below(windows.len() + 1) {
        at if at < windows.len() => windows[at],
        _ => WindowId(rng.below(2000) as u64),
    }
}

#[test]
fn windows_stay_sound_whatever_is_done_to_them() {
    const KEYS: &[&str] = &[
        "C-x 2",
        "C-x 3",
        "C-x o",
        "C-u - 1 C-x o",
        "C-x 0",
        "C-x 1",
        "C-x +",
        "C-c m",
        "C-c y",
        "C-x w u",
        "C-x w d",
        "C-x w p",
        "C-x w J",
        "C-x w L",
        "C-x b RET",
        "C-x k RET",
        "C-x 4 b RET",
        "C-x <left>",
        "C-x <right>",
        "C-h e",
        "C-h b",
        "C-n",
        "M->",
        "C-v",
        "C-l",
        "C-SPC",
        "C-w",
        "x",
        "RET",
        "C-s x",
        "M-x",
        "C-g",
    ];
    let wrapping = || {
        let mut server = Server::new();
        server.eval("(set-setting! 'wrap #t)").unwrap();
        let keys = "(bind-key \"C-c m\" maximize-window) (bind-key \"C-c y\" minimize-window)";
        server.eval(keys).unwrap();
        server
    };
    let mut server = wrapping();
    let mut crowded = false;
    for seed in 1..=200 {
        let mut rng = Rng(u64::wrapping_mul(seed, 0x9E37_79B9_7F4A_7C15));
        // A server of its own now and then, so that buffers do not pile up.
        if seed % 10 == 1 {
            server = wrapping();
        }
        let s = &mut server;
        for session in [A, B] {
            s.send(Event::SessionStarted {
                session,
                user: session.0,
            });
            s.send(Event::Viewport { session, rows: 200 });
        }
        let mut done = format!("(seed {seed})");
        for step in 0..120 {
            let session = if rng.below(4) == 0 { B } else { A };
            if s.editor.session(session).is_none() {
                continue;
            }
            let what = match rng.below(20) {
                0 => {
                    let rows = [0, 1, 4, 5, 24, 200, 100_000][rng.below(7)];
                    s.send(Event::Viewport { session, rows });
                    format!("rows {rows}")
                }
                1 => {
                    let window = some_window(s, session, &mut rng);
                    s.send(Event::Focus { session, window });
                    format!("focus {window:?}")
                }
                2 => {
                    let window = Some(some_window(s, session, &mut rng));
                    let lines = rng.below(9) as i64 - 4;
                    s.send(Event::Scroll {
                        session,
                        window,
                        lines,
                        offset: 7,
                    });
                    format!("scroll {window:?} {lines}")
                }
                3 => {
                    let file = rng.below(4);
                    let text = "one\ntwo two two two two\n\t日本語日本語\n";
                    s.open(session, &format!("/f{file}"), text);
                    format!("open /f{file}")
                }
                19 => {
                    let window = some_window(s, session, &mut rng);
                    let columns = [0, 1, 2, 7, 80, 100_000][rng.below(6)];
                    s.send(Event::Columns {
                        session,
                        window,
                        columns,
                        margin: 0,
                    });
                    format!("columns {columns} of {window:?}")
                }
                4 if step > 60 && rng.below(4) == 0 => {
                    s.send(Event::SessionEnded { session: B });
                    "end B".to_owned()
                }
                // Splitting far more often than closing fills the room at times.
                5..=14 if seed % 5 == 0 => {
                    s.press(session, "C-x 3");
                    "C-x 3".to_owned()
                }
                _ => {
                    let keys = KEYS[rng.below(KEYS.len())];
                    s.press(session, keys);
                    keys.to_owned()
                }
            };
            s.settle();
            done = format!("after {what} at step {step} (seed {seed})");
            for session in [A, B] {
                sound(s, session, &done);
            }
        }
        crowded |= s
            .heard()
            .iter()
            .any(|said| said == "There are too many windows");
        for session in [A, B] {
            s.send(Event::SessionEnded { session });
        }
        s.settle();
        assert!(s.editor.session(A).is_none(), "{done}");
    }
    assert!(crowded, "the limit on windows was never reached");
}

#[test]
fn each_window_returns_to_what_it_showed_before_a_killed_buffer() {
    let mut s = Server::new();
    s.eval(r#"(remove-display-rule! "messages")"#).unwrap();
    s.run("C-x 4 b * m e s s a g e s * M-RET");
    s.open(A, "/f", "text\n");
    s.run("C-x o C-x b f M-RET");
    let shown = |s: &Server| -> Vec<(String, bool)> {
        let state = s.editor.session(A).unwrap();
        let focused = state.window().id;
        let named = |id: WindowId| {
            let window = state.windows().find(|window| window.id == id).unwrap();
            let open = s.editor.buffer(window.buffer).unwrap();
            (open.name().to_owned(), id == focused)
        };
        state.layout().windows().into_iter().map(named).collect()
    };
    let named = |name: &str, focused| (name.to_owned(), focused);
    assert_eq!(shown(&s), [named("f", true), named("f", false)]);
    s.run("C-x k RET");
    assert_eq!(
        shown(&s),
        [named("*scratch*", true), named("*messages*", false)]
    );
}

#[test]
fn a_negative_argument_moves_the_keyboard_back_a_window() {
    let mut s = Server::new();
    s.run("C-x 3 C-x 3");
    let focused = |s: &Server| {
        let state = s.editor.session(A).unwrap();
        let order = state.layout().windows();
        order.iter().position(|&id| id == state.window().id)
    };
    assert_eq!(focused(&s), Some(0));
    s.run("C-u - 1 C-x o");
    assert_eq!(focused(&s), Some(2));
    s.run("C-u 2 C-x o");
    assert_eq!(focused(&s), Some(1));
}

#[test]
fn a_script_lists_chooses_and_resizes_windows() {
    let mut s = Server::new();
    s.command(
        "tell",
        "C-t",
        "(message! cx (string-append
           (number->string (length (window-ids cx))) \" \"
           (window-buffer cx (current-window cx)) \" \"
           (number->string (window-height cx (current-window cx)))))",
    );
    s.command("first", "C-o", "(select-window! cx (car (window-ids cx)))");
    s.run("C-x 2");
    s.run("C-t");
    let before = s.heard().pop().unwrap();
    s.run("C-x ^");
    s.run("C-t");
    let after = s.heard().pop().unwrap();
    let lines = |said: &str| said.rsplit(' ').next().unwrap().parse::<usize>().unwrap();
    assert!(before.starts_with("2 *scratch* "), "{before}");
    assert_eq!(lines(&after), lines(&before) + 1);
    s.run("C-x o");
    s.run("C-t");
    let other = s.heard().pop().unwrap();
    s.run("C-o");
    s.run("C-t");
    assert_ne!(s.heard().pop().unwrap(), other);
}

#[test]
fn a_window_is_maximized_minimized_and_balanced() {
    let mut s = Server::new();
    s.command(
        "tell",
        "C-t",
        "(message! cx (number->string (window-height cx (current-window cx))))",
    );
    let height = |s: &mut Server, keys: &str| {
        s.run(keys);
        s.run("C-t");
        s.heard().pop().unwrap().parse::<usize>().unwrap()
    };
    s.run("C-x 2");
    s.run("C-x 2");
    let spawned = height(&mut s, "C-l");
    let most = height(&mut s, "M-x m a x i m i z e - w i n d o w RET");
    let least = height(&mut s, "M-x m i n i m i z e - w i n d o w RET");
    assert!(most > spawned && least == 2, "{spawned} {most} {least}");
    assert_eq!(height(&mut s, "C-x +"), spawned);
}

#[test]
fn a_window_that_wraps_lines_scrolls_by_their_rows() {
    let mut s = Server::new();
    s.eval("(set-setting! 'wrap #t)").unwrap();
    s.send(Event::Viewport {
        session: A,
        rows: 4,
    });
    // Three rows of ten columns, then six lines of one.
    s.open(A, "/f", "aaaa bbbb cccc dddd eeee ffff\n1\n2\n3\n4\n5\n6\n");
    let window = s.editor.session(A).unwrap().window().id;
    s.send(Event::Columns {
        session: A,
        window,
        columns: 10,
        margin: 0,
    });
    let seen = |s: &Server| {
        let window = s.editor.session(A).unwrap().window();
        let open = s.editor.buffer(window.buffer).unwrap();
        let selection = open.buffer().selection(window.view).unwrap();
        (s.editor.top_of(window).unwrap(), selection.primary().head)
    };
    s.run("M->");
    assert_eq!(seen(&s), (36, 42));
    s.run("M-<");
    assert_eq!(seen(&s), (0, 0));
    // A page keeps two rows, which may be rows of one line.
    s.run("C-v");
    assert_eq!(seen(&s), (20, 20));
    s.run("M-v");
    assert_eq!(seen(&s), (0, 20));
    // The cursor on a further row of a line brings that row into view.
    s.send(Event::Viewport {
        session: A,
        rows: 2,
    });
    s.run("M-< C-e");
    assert_eq!(seen(&s), (10, 29));
    // The wheel moves by rows.
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: -1,
        offset: 0,
    });
    assert_eq!(seen(&s).0, 0);
    // Without wrapping the window starts at whole lines again.
    s.eval("(set-setting! 'wrap #f)").unwrap();
    s.run("M->");
    assert_eq!(seen(&s), (40, 42));
}

#[test]
fn a_window_keeps_the_lines_asked_for_around_the_cursor() {
    let mut s = Server::new();
    s.eval("(set-setting! 'scroll-margin 3)").unwrap();
    s.send(Event::Viewport {
        session: A,
        rows: 10,
    });
    s.open(A, "/f", &"line\n".repeat(30));
    let first = |s: &Server| {
        let window = s.editor.session(A).unwrap().window();
        s.editor.first_line_of(window).unwrap()
    };
    // Down to line 12: three lines stay below it.
    s.run("C-u 1 2 C-n");
    assert_eq!(first(&s), 6);
    // Up to line 8: three stay above it.
    s.run("C-u 4 C-p");
    assert_eq!(first(&s), 5);
    // At the end there is no text to keep below.
    s.run("M->");
    assert_eq!(first(&s), 21);
    s.run("M-<");
    assert_eq!(first(&s), 0);
    // A page goes as far as it would without a margin, and the wheel where it is told.
    s.run("C-v");
    assert_eq!(first(&s), 8);
    s.run("C-v");
    assert_eq!(first(&s), 16);
    s.run("M-v");
    assert_eq!(first(&s), 8);
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: 2,
        offset: 0,
    });
    assert_eq!(first(&s), 10);
}

#[test]
fn quitting_leads_out_of_two_buffers_that_replaced_each_other() {
    let mut s = Server::new();
    for (name, key) in [("*a*", "C-c A"), ("*b*", "C-c B")] {
        s.command(
            &format!("probe-{key}").replace(' ', "-"),
            key,
            &format!(
                "(begin (refresh-buffer-text-faced-at! cx \"{name}\" \"x\" 0 (list)) (display-buffer cx \"{name}\"))"
            ),
        );
    }
    let shown = |s: &Server| {
        let buffer = s.editor.session(A).unwrap().window().buffer;
        s.editor.buffer(buffer).unwrap().name().to_owned()
    };
    let first = shown(&s);
    for key in ["C-c A", "C-c B", "C-c A"] {
        s.run(key);
    }
    assert_eq!(shown(&s), "*a*");
    s.run("C-x 4 q");
    assert_eq!(shown(&s), "*b*");
    s.run("C-x 4 q");
    assert_eq!(shown(&s), first);
}

fn focus(s: &Server) -> Option<usize> {
    let state = s.editor.session(A).unwrap();
    state
        .layout()
        .windows()
        .iter()
        .position(|&id| id == state.window().id)
}

#[test]
fn c_x_capital_o_goes_back_a_window() {
    let mut s = Server::new();
    s.run("C-x 3 C-x 3 C-x O");
    assert_eq!(focus(&s), Some(2));
    s.run("C-x O");
    assert_eq!(focus(&s), Some(1));
}

#[test]
fn after_c_x_o_the_o_keys_repeat_until_another_key_ends_the_map() {
    let mut s = Server::new();
    s.run("C-x 3 C-x 3 C-x o");
    assert_eq!(focus(&s), Some(1));
    assert_eq!(
        s.editor.session(A).unwrap().echo(),
        Some("Repeat with O, o")
    );
    s.run("o");
    assert_eq!(focus(&s), Some(2));
    s.run("O O");
    assert_eq!(focus(&s), Some(0));
    // Any other key ends the map and does what it always does: it is typed.
    s.run("x");
    assert!(s.text().contains('x'));
    assert_eq!(focus(&s), Some(0));
    s.run("o");
    assert!(s.text().contains("xo"));
    assert_eq!(focus(&s), Some(0));
}

#[test]
fn a_repeat_map_stays_out_of_the_way_when_off_and_in_a_prompt() {
    let mut s = Server::new();
    s.run("C-x 3 C-x o");
    s.run("C-g o");
    assert!(s.text().contains('o'), "C-g ends the map");
    let mut s = Server::new();
    s.eval("(set-setting! 'repeat-mode #f)").unwrap();
    s.run("C-x 3 C-x o");
    assert_eq!(s.editor.session(A).unwrap().echo(), None);
    s.run("o");
    assert!(s.text().contains('o'));
    // A key that is in no map and a prompt that opens in between end it too.
    let mut s = Server::new();
    s.run("C-x 3 C-x o M-x");
    s.run("o");
    assert!(!s.text().contains('o'), "the prompt took it");
}

#[test]
fn undo_repeats_with_u_and_redo_with_r() {
    let mut s = Server::new();
    s.run("a b C-x u");
    let undone = s.text();
    s.run("r");
    assert_ne!(s.text(), undone, "r redid it");
    s.run("u");
    assert_eq!(s.text(), undone);
}

fn recent(s: &Server) -> String {
    let id = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*Recent keys*")
        .map(|(id, _)| id);
    let open = s.editor.buffer(id.expect("the buffer is there")).unwrap();
    open.buffer().text().to_string()
}

#[test]
fn recent_keys_lists_keys_and_commands_and_follows_new_ones() {
    let mut s = Server::new();
    s.run("a C-x 3");
    s.run("C-h l");
    s.settle();
    let shown = recent(&s);
    assert!(
        shown.contains("a  ") && shown.contains("self-insert-command"),
        "{shown}"
    );
    assert!(
        shown.contains("C-x 3") && shown.contains("split-window-right"),
        "{shown}"
    );
    assert!(shown.trim_end().ends_with("view-recent-keys"), "{shown}");
    // It follows keys as they are pressed, in the window of the list too.
    s.run("C-n");
    until(&mut s, |s| recent(s).trim_end().ends_with("next-line"));
}

#[test]
fn keys_typed_into_a_password_prompt_are_not_kept() {
    let mut s = Server::new();
    s.command(
        "ask-secret",
        "C-c q",
        "(prompt-secret! cx \"Password: \" \"noop\")",
    );
    s.run("C-c q");
    s.run("Z Z Z");
    s.run("C-g");
    s.run("Y C-h l");
    let shown = recent(&s);
    assert!(shown.contains("C-c q") && shown.contains("Y "), "{shown}");
    assert!(!shown.contains('Z'), "{shown}");
}
