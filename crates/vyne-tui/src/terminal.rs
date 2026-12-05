//! Puts the terminal into the state Vyne draws in, and gives it back: on leaving, on
//! a panic and on SIGTERM or SIGHUP. This and `input.rs` are the only places that
//! use crossterm.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{
    self, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::{execute, queue};

/// Whether the terminal is in Vyne's state, so that it is given back only once.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether keyboard enhancement flags were pushed, which are then to be popped.
static PUSHED: AtomicBool = AtomicBool::new(false);

/// The terminal while Vyne has it. Dropping it gives the terminal back.
pub struct Terminal {
    kitty: bool,
}

impl Terminal {
    /// Raw mode, the alternate screen, bracketed paste, the mouse, and where the
    /// terminal speaks the kitty keyboard protocol, Escape and the keys that share
    /// bytes told apart. Call before any thread reads input: asking whether the
    /// terminal supports the protocol waits for its answer.
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        // From here on, a failure or a panic gives the terminal back.
        let mut guard = Self { kitty: false };
        let kitty = terminal::supports_keyboard_enhancement().unwrap_or(false);
        let mut out = io::stdout();
        queue!(
            out,
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        )?;
        if kitty {
            // Releases are for programs in Vyne's own terminals that ask for them; text
            // typed alone is sent as text and has none.
            let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                | KeyboardEnhancementFlags::REPORT_EVENT_TYPES;
            queue!(out, PushKeyboardEnhancementFlags(flags))?;
            PUSHED.store(true, Ordering::SeqCst);
        }
        out.flush()?;
        install_restoring();
        guard.kitty = kitty;
        Ok(guard)
    }

    /// Whether Escape and the keys that share bytes arrive told apart.
    pub fn kitty(&self) -> bool {
        self.kitty
    }

    /// The columns and rows there are.
    pub fn size() -> (usize, usize) {
        let (columns, rows) = terminal::size().unwrap_or((80, 24));
        (usize::from(columns), usize::from(rows))
    }

    /// Writes what the grid made, in one go.
    pub fn write(bytes: &str) -> io::Result<()> {
        let mut out = io::stdout().lock();
        out.write_all(bytes.as_bytes())?;
        out.flush()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        restore();
    }
}

/// Gives the terminal back: the cursor as it was, the modes off, the main screen.
/// Safe to call again, and from a panic hook or a signal's thread.
pub fn restore() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = io::stdout();
    if PUSHED.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    // The cursor's shape back to the terminal's own, and shown.
    let _ = write!(out, "\x1b[0 q\x1b[?25h\x1b[?2026l");
    let _ = execute!(
        out,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
}

/// A panic gives the terminal back before it says what went wrong, which would
/// otherwise be lost on the alternate screen; SIGTERM and SIGHUP give it back and
/// leave.
fn install_restoring() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        hook(info);
    }));
    use signal_hook::consts::{SIGHUP, SIGTERM};
    if let Ok(mut signals) = signal_hook::iterator::Signals::new([SIGTERM, SIGHUP]) {
        let spawned = std::thread::Builder::new()
            .name("vyne-signals".to_owned())
            .spawn(move || {
                if let Some(signal) = signals.forever().next() {
                    restore();
                    std::process::exit(128 + signal);
                }
            });
        drop(spawned);
    }
}
