//! Whatever is done to windows, in whatever order, they stay sound.

mod common;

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
    let mut laid_out = state.layout().windows();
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
    let mut server = Server::new();
    let mut crowded = false;
    for seed in 1..=200 {
        let mut rng = Rng(u64::wrapping_mul(seed, 0x9E37_79B9_7F4A_7C15));
        // A server of its own now and then, so that buffers do not pile up.
        if seed % 10 == 1 {
            server = Server::new();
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
                    s.open(session, &format!("/f{file}"), "one\ntwo\nthree\n");
                    format!("open /f{file}")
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
