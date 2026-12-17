//! Peek (M55): a headless screen for each agent run that is asked about, in the engine's
//! process. It attaches to the run's host like a terminal does, without sending a size (the
//! agent's own terminal keeps its size), and feeds what the host replays and streams to an
//! emulator of its own. Its last rows, as text, are what the board shows of a run without
//! opening it, and what the master's `worker_output` reads. It ends when the host hangs up.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use vyne_core::terminal::{Basic, Emulator};

/// The size of the screen a peek keeps when no window has said its own.
const COLS: u16 = 120;
const ROWS: u16 = 40;
/// How long a first look waits for the host's replay.
const FIRST_LOOK: Duration = Duration::from_millis(500);

/// What a watched run's screen holds: its rows, its size, and a size the emulator is yet to take.
struct Screen {
    rows: Vec<String>,
    size: (u16, u16),
    resize: Option<(u16, u16)>,
    /// The host's socket, to tell it the new size.
    host: UnixStream,
}

/// Each watched run's screen, by its run directory.
type Screens = Mutex<BTreeMap<PathBuf, Arc<Mutex<Screen>>>>;

fn screens() -> &'static Screens {
    static SCREENS: OnceLock<Screens> = OnceLock::new();
    SCREENS.get_or_init(Screens::default)
}

/// The size of each run's terminal while the agent's own terminal is open in the editor, by
/// its run directory, with how many are open (M58): that terminal owns the size, and a peek
/// follows it; with none open the peek owns it.
type Owned = Mutex<BTreeMap<PathBuf, (usize, (u16, u16))>>;

fn owned() -> &'static Owned {
    static OWNED: OnceLock<Owned> = OnceLock::new();
    OWNED.get_or_init(Owned::default)
}

fn owned_size(dir: &Path) -> Option<(u16, u16)> {
    owned()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(dir)
        .map(|(_, size)| *size)
}

/// A peek's screen takes the size the agent's terminal gave its host, without telling it.
fn follow(dir: &Path, size: (u16, u16)) {
    let found = screens()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(dir)
        .cloned();
    if let Some(screen) = found {
        let mut held = screen.lock().unwrap_or_else(PoisonError::into_inner);
        if held.size != size {
            held.size = size;
            held.resize = Some(size);
        }
    }
}

/// The agent's own terminal, open on a run: while it is, it owns the size of the agent's
/// terminal (it tells the host), and a peek follows it.
pub struct Owner(PathBuf);

impl Owner {
    pub fn new(dir: &Path, size: (u16, u16)) -> Self {
        owned()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(dir.to_path_buf())
            .and_modify(|(open, held)| {
                *open += 1;
                *held = size;
            })
            .or_insert((1, size));
        follow(dir, size);
        Self(dir.to_path_buf())
    }

    pub fn resize(&self, size: (u16, u16)) {
        if let Some((_, held)) = owned()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&self.0)
        {
            *held = size;
        }
        follow(&self.0, size);
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let mut all = owned().lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((open, _)) = all.get_mut(&self.0) {
            *open -= 1;
            if *open == 0 {
                all.remove(&self.0);
            }
        }
    }
}

/// The size a window asked for, kept to what a terminal can be.
fn clamped((cols, rows): (u16, u16)) -> (u16, u16) {
    (cols.clamp(20, 500), rows.clamp(5, 200))
}

fn send(stream: &mut UnixStream, request: &board_host::Request) -> Option<()> {
    let mut line = serde_json::to_vec(request).ok()?;
    line.push(b'\n');
    stream.write_all(&line).ok()
}

/// The last `lines` rows of the run's screen that hold anything, or `None` when its host
/// cannot be reached or nothing is on the screen yet. `size` is the window it is shown in: the
/// screen, and the agent's terminal with it, take that size (120 by 40 when it is `None`).
pub fn peek(dir: &Path, lines: usize, size: Option<(u16, u16)>) -> Option<String> {
    // The agent's own terminal, when open, has the say.
    if let Some(theirs) = owned_size(dir) {
        let screen = match screens()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(dir)
            .cloned()
        {
            Some(screen) => screen,
            None => watch(dir, None)?,
        };
        follow(dir, theirs);
        return text(&screen, lines);
    }
    let size = size.map(clamped);
    let found = screens()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(dir)
        .cloned();
    let screen = match found {
        Some(screen) => {
            if let Some(size) = size {
                let mut held = screen.lock().unwrap_or_else(PoisonError::into_inner);
                if held.size != size {
                    held.size = size;
                    held.resize = Some(size);
                    let request = board_host::Request::Resize {
                        cols: size.0,
                        rows: size.1,
                    };
                    send(&mut held.host, &request);
                }
            }
            screen
        }
        None => {
            let screen = watch(dir, size)?;
            let deadline = Instant::now() + FIRST_LOOK;
            while Instant::now() < deadline && text(&screen, lines).is_none() {
                thread::sleep(Duration::from_millis(20));
            }
            screen
        }
    };
    text(&screen, lines)
}

fn text(screen: &Mutex<Screen>, lines: usize) -> Option<String> {
    let held = screen.lock().unwrap_or_else(PoisonError::into_inner);
    let rows = &held.rows;
    let end = rows.iter().rposition(|row| !row.trim().is_empty())? + 1;
    let start = end.saturating_sub(lines);
    Some(
        rows[start..end]
            .iter()
            .map(|row| row.trim_end())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Attaches to the run's host and keeps its screen until the host hangs up.
fn watch(dir: &Path, size: Option<(u16, u16)>) -> Option<Arc<Mutex<Screen>>> {
    let mut stream = UnixStream::connect(dir.join(board_host::SOCKET)).ok()?;
    send(&mut stream, &board_host::Request::Attach)?;
    let (cols, rows) = size.unwrap_or((COLS, ROWS));
    if size.is_some() {
        send(&mut stream, &board_host::Request::Resize { cols, rows })?;
    }
    let screen = Arc::new(Mutex::new(Screen {
        rows: Vec::new(),
        size: (cols, rows),
        resize: None,
        host: stream.try_clone().ok()?,
    }));
    screens()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(dir.to_path_buf(), screen.clone());
    let (kept, owned) = (screen.clone(), dir.to_path_buf());
    let started = thread::Builder::new()
        .name("vyne-agent-peek".to_owned())
        .spawn(move || {
            let mut emulator = Basic::new(cols.into(), rows.into());
            let mut ignored = Vec::new();
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if let Ok(board_host::Reply::Output { data }) = serde_json::from_str(&line) {
                    let mut held = kept.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some((cols, rows)) = held.resize.take() {
                        emulator.resize(cols.into(), rows.into());
                    }
                    emulator.feed(&board_host::decode(&data), &mut ignored);
                    ignored.clear();
                    held.rows = emulator.screen().text();
                }
            }
            screens()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&owned);
        });
    if started.is_err() {
        screens()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(dir);
        return None;
    }
    Some(screen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(rows: &[&str]) -> Mutex<Screen> {
        Mutex::new(Screen {
            rows: rows.iter().map(|row| (*row).to_owned()).collect(),
            size: (COLS, ROWS),
            resize: None,
            host: UnixStream::pair().unwrap().0,
        })
    }

    #[test]
    fn a_peek_is_the_last_rows_that_hold_anything() {
        let screen = screen(&["one", "two  ", "three", "", "  "]);
        assert_eq!(text(&screen, 2).as_deref(), Some("two\nthree"));
        assert_eq!(text(&screen, 9).as_deref(), Some("one\ntwo\nthree"));
        assert_eq!(text(&self::screen(&[""]), 3), None);
    }

    #[test]
    fn a_window_asks_for_a_size_a_terminal_can_be() {
        assert_eq!(clamped((80, 24)), (80, 24));
        assert_eq!(clamped((0, 0)), (20, 5));
        assert_eq!(clamped((9999, 9999)), (500, 200));
    }

    #[test]
    fn a_new_window_size_is_sent_to_the_host_and_taken_by_the_screen() {
        use std::io::Read;
        let (host, mut far) = UnixStream::pair().unwrap();
        let dir = PathBuf::from("/peek-size-test");
        let held = Arc::new(Mutex::new(Screen {
            host,
            ..screen(&["x"]).into_inner().unwrap()
        }));
        screens().lock().unwrap().insert(dir.clone(), held.clone());
        assert_eq!(peek(&dir, 1, Some((80, 24))).as_deref(), Some("x"));
        assert_eq!(held.lock().unwrap().resize, Some((80, 24)));
        // The same size again says nothing more.
        peek(&dir, 1, Some((80, 24)));
        peek(&dir, 1, None);
        drop(held);
        screens().lock().unwrap().remove(&dir);
        let mut said = [0; 64];
        far.set_nonblocking(true).unwrap();
        let n = far.read(&mut said).unwrap();
        assert_eq!(
            &said[..n],
            b"{\"type\":\"resize\",\"cols\":80,\"rows\":24}\n"
        );
    }

    #[test]
    fn the_agents_own_terminal_owns_its_size_and_a_peek_follows_until_it_closes() {
        use std::io::Read;
        let (host, mut far) = UnixStream::pair().unwrap();
        far.set_nonblocking(true).unwrap();
        let dir = PathBuf::from("/peek-owner-test");
        let held = Arc::new(Mutex::new(Screen {
            host,
            ..screen(&["x"]).into_inner().unwrap()
        }));
        screens().lock().unwrap().insert(dir.clone(), held.clone());
        let said = |far: &mut UnixStream| {
            let mut bytes = [0; 256];
            let n = far.read(&mut bytes).unwrap_or(0);
            String::from_utf8_lossy(&bytes[..n]).into_owned()
        };
        let terminal = Owner::new(&dir, (100, 30));
        // The peek's window says nothing to the host, and the screen takes the terminal's size.
        assert_eq!(peek(&dir, 1, Some((60, 20))).as_deref(), Some("x"));
        assert_eq!(held.lock().unwrap().size, (100, 30));
        terminal.resize((90, 25));
        assert_eq!(held.lock().unwrap().size, (90, 25));
        assert_eq!(said(&mut far), "");
        // Closed, the peek owns the size again.
        drop(terminal);
        peek(&dir, 1, Some((60, 20)));
        assert_eq!(held.lock().unwrap().size, (60, 20));
        assert_eq!(
            said(&mut far),
            "{\"type\":\"resize\",\"cols\":60,\"rows\":20}\n"
        );
        drop(held);
        screens().lock().unwrap().remove(&dir);
    }
}
