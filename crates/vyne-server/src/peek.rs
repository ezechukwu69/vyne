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

/// The size of the screen a peek keeps.
const COLS: usize = 120;
const ROWS: usize = 40;
/// How long a first look waits for the host's replay.
const FIRST_LOOK: Duration = Duration::from_millis(500);

/// The rows of each watched run's screen, by its run directory.
type Screens = Mutex<BTreeMap<PathBuf, Arc<Mutex<Vec<String>>>>>;

fn screens() -> &'static Screens {
    static SCREENS: OnceLock<Screens> = OnceLock::new();
    SCREENS.get_or_init(Screens::default)
}

/// The last `lines` rows of the run's screen that hold anything, or `None` when its host
/// cannot be reached or nothing is on the screen yet.
pub fn peek(dir: &Path, lines: usize) -> Option<String> {
    let found = screens()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(dir)
        .cloned();
    let screen = match found {
        Some(screen) => screen,
        None => {
            let screen = watch(dir)?;
            let deadline = Instant::now() + FIRST_LOOK;
            while Instant::now() < deadline && text(&screen, lines).is_none() {
                thread::sleep(Duration::from_millis(20));
            }
            screen
        }
    };
    text(&screen, lines)
}

fn text(screen: &Mutex<Vec<String>>, lines: usize) -> Option<String> {
    let rows = screen.lock().unwrap_or_else(PoisonError::into_inner);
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
fn watch(dir: &Path) -> Option<Arc<Mutex<Vec<String>>>> {
    let mut stream = UnixStream::connect(dir.join(board_host::SOCKET)).ok()?;
    let mut line = serde_json::to_vec(&board_host::Request::Attach).ok()?;
    line.push(b'\n');
    stream.write_all(&line).ok()?;
    let screen = Arc::new(Mutex::new(Vec::new()));
    screens()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(dir.to_path_buf(), screen.clone());
    let (kept, owned) = (screen.clone(), dir.to_path_buf());
    let started = thread::Builder::new()
        .name("vyne-agent-peek".to_owned())
        .spawn(move || {
            let mut emulator = Basic::new(COLS, ROWS);
            let mut ignored = Vec::new();
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if let Ok(board_host::Reply::Output { data }) = serde_json::from_str(&line) {
                    emulator.feed(&board_host::decode(&data), &mut ignored);
                    ignored.clear();
                    *kept.lock().unwrap_or_else(PoisonError::into_inner) = emulator.screen().text();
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

    #[test]
    fn a_peek_is_the_last_rows_that_hold_anything() {
        let screen = Mutex::new(
            ["one", "two  ", "three", "", "  "]
                .map(str::to_owned)
                .to_vec(),
        );
        assert_eq!(text(&screen, 2).as_deref(), Some("two\nthree"));
        assert_eq!(text(&screen, 9).as_deref(), Some("one\ntwo\nthree"));
        assert_eq!(text(&Mutex::new(vec![String::new()]), 3), None);
    }
}
