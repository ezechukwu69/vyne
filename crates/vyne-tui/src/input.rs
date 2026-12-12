//! What the user does at the terminal, as the client's events: a thread reads what
//! crossterm reports and sends them where the connection's go.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use crossterm::event::{
    self, Event as Raw, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use vyne_client::Event;

use crate::mouse::{Mouse, Pointer, Shared};
use crate::terminal;

/// A key as the client names it (see `vyne_client::keys`), or none for one that
/// Vyne has no name for: function keys, Insert, Super. Shift+Tab is `backtab`, which
/// only a terminal's program hears of.
///
/// Without the kitty keyboard protocol the terminal sends the control bytes 0x1C to
/// 0x1F, which crossterm reports as Control with `4` to `7`: these are `C-\`, `C-]`,
/// `C-^` and `C-_` (undo), which are what Vyne binds. With it they are the keys
/// they say.
pub fn key(pressed: KeyEvent, kitty: bool) -> Option<Event> {
    if pressed.modifiers.contains(KeyModifiers::SUPER) {
        return None;
    }
    if pressed.kind == KeyEventKind::Release {
        let down = KeyEvent {
            kind: KeyEventKind::Press,
            ..pressed
        };
        // Text goes by the character it typed, which is what comes up.
        return match key(down, kitty)? {
            Event::Key { key, .. } | Event::Text(key) => Some(Event::KeyUp { key }),
            _ => None,
        };
    }
    let control = pressed.modifiers.contains(KeyModifiers::CONTROL);
    let meta = pressed.modifiers.contains(KeyModifiers::ALT);
    let named = |name: &str| Event::Key {
        key: name.to_owned(),
        typed: None,
        control,
        meta,
        shift: pressed.modifiers.contains(KeyModifiers::SHIFT),
        repeat: pressed.kind == KeyEventKind::Repeat,
    };
    Some(match pressed.code {
        KeyCode::Char(c) if !control && !meta => Event::Text(c.to_string()),
        KeyCode::Char(' ') => named("space"),
        KeyCode::Char(c) => {
            let c = match c {
                '4' if control && !kitty => '\\',
                '5' if control && !kitty => ']',
                '6' if control && !kitty => '^',
                '7' if control && !kitty => '_',
                // A shifted letter counts as the letter, as in the window.
                c => c.to_ascii_lowercase(),
            };
            named(&c.to_string())
        }
        KeyCode::Enter => named("enter"),
        KeyCode::Tab => named("tab"),
        KeyCode::BackTab => named("backtab"),
        KeyCode::Backspace => named("backspace"),
        KeyCode::Esc => named("escape"),
        KeyCode::Delete => named("delete"),
        KeyCode::Left => named("left"),
        KeyCode::Right => named("right"),
        KeyCode::Up => named("up"),
        KeyCode::Down => named("down"),
        KeyCode::Home => named("home"),
        KeyCode::End => named("end"),
        KeyCode::PageUp => named("pageup"),
        KeyCode::PageDown => named("pagedown"),
        _ => return None,
    })
}

/// `ESC` before a key that arrived with it is that key with Meta, as Emacs reads
/// it: a terminal sends Meta+x as `ESC x`, and a slow link may split the two.
fn with_meta(next: &KeyEvent) -> Option<KeyEvent> {
    let is_key = next.kind != KeyEventKind::Release && next.code != KeyCode::Esc;
    is_key.then(|| KeyEvent {
        modifiers: next.modifiers | KeyModifiers::ALT,
        ..*next
    })
}

fn pointer(mouse: &MouseEvent) -> Option<Pointer> {
    Some(match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => Pointer::Press,
        MouseEventKind::Drag(MouseButton::Left) => Pointer::Drag,
        MouseEventKind::Up(MouseButton::Left) => Pointer::Release,
        MouseEventKind::Down(MouseButton::Right) => Pointer::Menu,
        MouseEventKind::ScrollUp => Pointer::Wheel(true),
        MouseEventKind::ScrollDown => Pointer::Wheel(false),
        _ => return None,
    })
}

/// Starts the thread that reads the terminal. It must start after
/// [`terminal::Terminal::enter`] has asked what the terminal supports. If the
/// terminal cannot be read any more, as when it is closed, the terminal is given
/// back and Vyne ends: the server keeps the session.
pub fn spawn(events: Sender<Event>, shared: Arc<Shared>, kitty: bool) -> io::Result<()> {
    std::thread::Builder::new()
        .name("vyne-input".to_owned())
        .spawn(move || {
            if read(&events, &shared, kitty).is_err() {
                terminal::restore();
                std::process::exit(1);
            }
        })
        .map(drop)
}

fn read(events: &Sender<Event>, shared: &Shared, kitty: bool) -> io::Result<()> {
    let (mut mouse, mut waiting) = (Mouse::default(), None);
    let send = |event: Event| {
        // The loop has ended, and so soon will this.
        let _ = events.send(event);
    };
    loop {
        let raw = match waiting.take() {
            Some(raw) => raw,
            None => event::read()?,
        };
        match raw {
            Raw::Key(pressed) => {
                let alone = pressed.code == KeyCode::Esc && pressed.modifiers.is_empty();
                // Only what has come already is Meta's: nothing is waited for.
                if alone && !kitty && event::poll(Duration::ZERO)? {
                    let next = event::read()?;
                    match &next {
                        Raw::Key(after) if with_meta(after).is_some() => {
                            if let Some(event) = with_meta(after).and_then(|meta| key(meta, kitty))
                            {
                                send(event);
                            }
                            continue;
                        }
                        _ => waiting = Some(next),
                    }
                }
                if let Some(event) = key(pressed, kitty) {
                    send(event);
                }
            }
            Raw::Paste(text) => send(Event::Paste(text)),
            Raw::Mouse(moved) => {
                if let Some(pointer) = pointer(&moved) {
                    let at = (usize::from(moved.column), usize::from(moved.row));
                    for mut event in mouse.handle(shared, pointer, at.0, at.1) {
                        if let Event::Click { add, .. } = &mut event {
                            *add = moved.modifiers.contains(KeyModifiers::ALT);
                        }
                        send(event);
                    }
                }
            }
            Raw::Resize(columns, rows) => {
                shared.resize(usize::from(columns), usize::from(rows));
                send(Event::Resize(shared.rows()));
            }
            Raw::FocusGained | Raw::FocusLost => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    /// The name the editor would read the event as.
    fn named(event: Option<Event>) -> String {
        use vyne_client::keys::{Pressed, name};
        match event.expect("a key") {
            Event::Text(text) => name(Pressed {
                key: if text == " " { "space" } else { "" },
                typed: Some(&text),
                ..Pressed::default()
            })
            .expect("a name"),
            Event::Key {
                key,
                typed,
                control,
                meta,
                ..
            } => name(Pressed {
                key: &key,
                typed: typed.as_deref(),
                control,
                meta,
                command: false,
                shift: false,
            })
            .expect("a name"),
            other => panic!("{other:?}"),
        }
    }

    fn key_of(code: KeyCode, modifiers: KeyModifiers, kitty: bool) -> String {
        named(key(press(code, modifiers), kitty))
    }

    #[test]
    fn keys_are_named_as_the_editor_binds_them() {
        let (none, ctrl, alt) = (KeyModifiers::NONE, KeyModifiers::CONTROL, KeyModifiers::ALT);
        let at = |code, modifiers| key_of(code, modifiers, false);
        assert_eq!(at(KeyCode::Char('a'), none), "a");
        assert_eq!(at(KeyCode::Char('A'), KeyModifiers::SHIFT), "A");
        assert_eq!(at(KeyCode::Char(' '), none), "SPC");
        assert_eq!(at(KeyCode::Char('x'), ctrl), "C-x");
        assert_eq!(at(KeyCode::Char('x'), alt), "M-x");
        assert_eq!(at(KeyCode::Char('f'), ctrl | alt), "C-M-f");
        assert_eq!(at(KeyCode::Char(' '), ctrl), "C-SPC");
        assert_eq!(at(KeyCode::Char('<'), alt), "M-<");
        // A shifted letter with Control is the letter.
        assert_eq!(at(KeyCode::Char('X'), ctrl | KeyModifiers::SHIFT), "C-x");
        assert_eq!(at(KeyCode::Enter, none), "RET");
        assert_eq!(at(KeyCode::Tab, none), "TAB");
        assert_eq!(at(KeyCode::Esc, none), "ESC");
        assert_eq!(at(KeyCode::Backspace, none), "DEL");
        assert_eq!(at(KeyCode::Backspace, alt), "M-DEL");
        assert_eq!(at(KeyCode::Left, ctrl), "C-<left>");
        assert_eq!(at(KeyCode::PageUp, none), "<prior>");
        assert_eq!(at(KeyCode::PageDown, none), "<next>");
        assert_eq!(at(KeyCode::Delete, none), "<delete>");
    }

    #[test]
    fn the_control_bytes_without_names_are_the_keys_vyne_binds() {
        // 0x1F: crossterm says Control with 7; undo is bound to C-_.
        let ctrl = KeyModifiers::CONTROL;
        assert_eq!(key_of(KeyCode::Char('7'), ctrl, false), "C-_");
        assert_eq!(key_of(KeyCode::Char('4'), ctrl, false), "C-\\");
        assert_eq!(key_of(KeyCode::Char('5'), ctrl, false), "C-]");
        assert_eq!(key_of(KeyCode::Char('6'), ctrl, false), "C-^");
        // With the kitty protocol they are the keys they say they are.
        assert_eq!(key_of(KeyCode::Char('7'), ctrl, true), "C-7");
        assert_eq!(key_of(KeyCode::Char('_'), ctrl, true), "C-_");
        assert_eq!(key_of(KeyCode::Char('/'), ctrl, true), "C-/");
    }

    #[test]
    fn what_vyne_has_no_name_for_is_dropped() {
        let none = KeyModifiers::NONE;
        for code in [KeyCode::F(5), KeyCode::Insert, KeyCode::CapsLock] {
            assert!(key(press(code, none), false).is_none(), "{code:?}");
        }
        assert!(key(press(KeyCode::Char('q'), KeyModifiers::SUPER), true).is_none());
        let mut released = press(KeyCode::Char('q'), none);
        released.kind = KeyEventKind::Release;
        assert!(matches!(key(released, true), Some(Event::KeyUp { key }) if key == "q"));
    }

    #[test]
    fn escape_before_a_key_makes_it_meta_but_not_before_escape() {
        let x = press(KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!(
            named(with_meta(&x).and_then(|meta| key(meta, false))),
            "M-x"
        );
        let esc = press(KeyCode::Esc, KeyModifiers::NONE);
        assert!(with_meta(&esc).is_none());
        let enter = press(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            named(with_meta(&enter).and_then(|meta| key(meta, false))),
            "M-RET"
        );
    }
}
