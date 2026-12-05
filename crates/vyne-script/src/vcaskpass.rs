//! The askpass of Vyne's own Git and Jujutsu remote commands (M9, G8): a password or an SSH
//! passphrase is asked for in the editor, in a prompt that shows dots, and handed to the
//! program that wanted it through `vyne askpass`, which Git (`GIT_ASKPASS`) and ssh
//! (`SSH_ASKPASS` with `SSH_ASKPASS_REQUIRE=force`) run. See `docs/site/vc.md`.
//!
//! What is kept of a secret: it lives in this table from the moment the user's answer
//! reaches it until the next poll of `vyne askpass` takes it, and is overwritten as it is
//! handed over. It is never written to a file, a buffer, a message, a log or an argument
//! list, and the prompt's answer is not kept in the history. Limit: the answer is also a
//! Scheme string while the answering command runs, and the protocol's frame holds it
//! while it is sent: neither can be overwritten from here.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

/// How long a question may wait for an answer before it is dropped.
const PATIENCE: Duration = Duration::from_secs(600);
/// How long a question's prompt may be gone before the user is taken to have cancelled it:
/// a prompt closes as its answer is accepted, a moment before the answering command has
/// handed the secret over.
const GRACE: Duration = Duration::from_millis(1500);
/// The longest prompt text that is shown.
const SHOWN: usize = 200;

enum State {
    /// Not yet in a prompt.
    Waiting,
    /// In a prompt; `gone` is since when that prompt has not been there.
    Shown {
        gone: Option<Instant>,
    },
    Answered(String),
}

struct Ask {
    ticket: u64,
    prompt: String,
    session: u64,
    since: Instant,
    state: State,
}

static ASKS: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// What became of a question, as `vyne askpass` asks.
#[derive(Debug, PartialEq, Eq)]
pub enum AskpassPoll {
    Pending,
    /// Nothing has asked the user yet and no prompt is open: ask again, in this session.
    Again(u64),
    /// The secret, handed over once.
    Answer(String),
    /// Cancelled, expired or never asked.
    Cancelled,
}

/// Overwrites a secret before it is dropped.
pub fn scrub(secret: String) {
    let mut bytes = secret.into_bytes();
    bytes.iter_mut().for_each(|byte| *byte = 0);
    std::hint::black_box(&bytes);
}

/// What Git or ssh asked, as text to show: no control characters (the text of a remote's
/// own prompt may hold escapes) and at most a line's worth.
pub(crate) fn clean(prompt: &str) -> String {
    let text: String = prompt
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

/// Queues a question, to be asked in `session`, and returns its number.
pub fn askpass_request(prompt: &str, session: u64) -> u64 {
    let ticket = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut asks) = ASKS.lock() {
        asks.push(Ask {
            ticket,
            prompt: clean(prompt),
            session,
            since: Instant::now(),
            state: State::Waiting,
        });
    }
    ticket
}

/// What became of a question. `asking` says, for a session, whether its prompt is an
/// askpass one (`Some(true)`), another (`Some(false)`) or none (`None`).
pub fn askpass_poll(ticket: u64, asking: &dyn Fn(u64) -> Option<bool>) -> AskpassPoll {
    let Ok(mut asks) = ASKS.lock() else {
        return AskpassPoll::Cancelled;
    };
    let Some(at) = asks.iter().position(|ask| ask.ticket == ticket) else {
        return AskpassPoll::Cancelled;
    };
    let ask = &mut asks[at];
    let outcome = if ask.since.elapsed() > PATIENCE {
        Some(AskpassPoll::Cancelled)
    } else {
        match &mut ask.state {
            State::Answered(secret) => Some(AskpassPoll::Answer(std::mem::take(secret))),
            State::Waiting => {
                return if asking(ask.session).is_none() {
                    AskpassPoll::Again(ask.session)
                } else {
                    AskpassPoll::Pending
                };
            }
            State::Shown { gone } => {
                if asking(ask.session) == Some(true) {
                    *gone = None;
                    None
                } else if gone.get_or_insert_with(Instant::now).elapsed() > GRACE {
                    Some(AskpassPoll::Cancelled)
                } else {
                    None
                }
            }
        }
    };
    match outcome {
        Some(done) => {
            asks.remove(at);
            done
        }
        None => AskpassPoll::Pending,
    }
}

/// The next question that has not been put to the user: its number and its text.
fn next() -> Vec<String> {
    let Ok(mut asks) = ASKS.lock() else {
        return Vec::new();
    };
    match asks
        .iter_mut()
        .find(|ask| matches!(ask.state, State::Waiting))
    {
        Some(ask) => {
            ask.state = State::Shown { gone: None };
            vec![ask.ticket.to_string(), ask.prompt.clone()]
        }
        None => Vec::new(),
    }
}

/// Gives a question its answer. False if there is no such question waiting for one.
fn answer(ticket: &str, secret: String) -> bool {
    let Ok(ticket) = ticket.parse::<u64>() else {
        scrub(secret);
        return false;
    };
    let Ok(mut asks) = ASKS.lock() else {
        scrub(secret);
        return false;
    };
    match asks
        .iter_mut()
        .find(|ask| ask.ticket == ticket && matches!(ask.state, State::Shown { .. }))
    {
        Some(ask) => {
            ask.state = State::Answered(secret);
            true
        }
        None => {
            scrub(secret);
            false
        }
    }
}

/// Characters a program's path may have for Git to run it as `GIT_ASKPASS` through a
/// shell without quoting.
fn plain(path: &str) -> bool {
    !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+@:,%".contains(c))
}

/// Whether a directory is one only this user can enter.
fn private(directory: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(directory).is_ok_and(|meta| {
        meta.is_dir()
            && meta.uid() == rustix::process::getuid().as_raw()
            && meta.mode() & 0o077 == 0
    })
}

/// The settings for `env` that make Git and ssh ask through `vyne askpass`, from the
/// program and the server's socket: empty if either cannot be trusted (the socket not in a
/// directory only the user can enter, or a program path that would need quoting).
pub(crate) fn settings(program: &str, socket: &Path) -> Vec<String> {
    let in_private = socket.parent().is_some_and(private);
    let Some(socket) = socket.to_str().filter(|text| plain(text)) else {
        return Vec::new();
    };
    if !in_private || !plain(program) {
        return Vec::new();
    }
    vec![
        format!("GIT_ASKPASS={program}"),
        format!("SSH_ASKPASS={program}"),
        "SSH_ASKPASS_REQUIRE=force".to_owned(),
        "VYNE_ASKPASS=1".to_owned(),
        format!("VYNE_SOCKET={socket}"),
    ]
}

/// The settings for Vyne's own remote commands, if this server's socket and program allow.
pub(crate) fn environment() -> Vec<String> {
    match (crate::vcjj::vyne_program(), crate::vcjj::noted_socket()) {
        (Ok(program), Some(socket)) => settings(&program, &socket),
        _ => Vec::new(),
    }
}

/// [`environment`] as pairs, for the editor's own logins to other machines (M23).
pub fn ssh_askpass_variables() -> Vec<(String, String)> {
    environment()
        .iter()
        .filter_map(|set| set.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-askpass-next", next);
    engine.register_fn("vc-askpass-answer", |ticket: String, secret: String| {
        answer(&ticket, secret)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is the process's: tests that put questions in it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn none(_: u64) -> Option<bool> {
        None
    }

    #[test]
    fn a_question_is_shown_once_answered_once_and_the_secret_handed_over_once() {
        let _turn = TURN.lock().unwrap_or_else(|held| held.into_inner());
        let ticket = askpass_request("Password for 'https://x@h': ", 7);
        assert_eq!(askpass_poll(ticket, &none), AskpassPoll::Again(7));
        assert_eq!(
            askpass_poll(ticket, &|_| Some(false)),
            AskpassPoll::Pending,
            "another prompt is open: wait"
        );
        let shown = next();
        assert_eq!(
            shown,
            vec![ticket.to_string(), "Password for 'https://x@h':".to_owned()]
        );
        assert!(!answer("zz", "s".to_owned()));
        assert!(answer(&shown[0], "hunter2".to_owned()));
        assert!(!answer(&shown[0], "again".to_owned()), "only once");
        let open = |_| Some(true);
        assert_eq!(
            askpass_poll(ticket, &open),
            AskpassPoll::Answer("hunter2".to_owned())
        );
        assert_eq!(askpass_poll(ticket, &open), AskpassPoll::Cancelled);
    }

    #[test]
    fn a_prompt_that_is_gone_for_good_is_a_cancel() {
        let _turn = TURN.lock().unwrap_or_else(|held| held.into_inner());
        let ticket = askpass_request("Enter passphrase", 1);
        let shown = next();
        assert_eq!(shown[0], ticket.to_string());
        assert_eq!(askpass_poll(ticket, &none), AskpassPoll::Pending);
        std::thread::sleep(GRACE + Duration::from_millis(100));
        assert_eq!(askpass_poll(ticket, &none), AskpassPoll::Cancelled);
    }

    #[test]
    fn a_prompt_text_has_no_escapes_and_is_short() {
        assert_eq!(clean("a\u{1b}[31mb\n\tc"), "a [31mb c");
        assert!(clean(&"x".repeat(1000)).chars().count() < 210);
    }

    #[test]
    fn only_a_private_socket_and_a_plain_program_make_the_settings() {
        use std::os::unix::fs::DirBuilderExt;
        let base = std::env::temp_dir().join(format!("vyne-ask-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&base)
            .unwrap();
        let socket = base.join("s.sock");
        let sets = settings("/usr/bin/vyne", &socket);
        assert!(sets.contains(&"SSH_ASKPASS_REQUIRE=force".to_owned()));
        assert!(sets.contains(&"GIT_ASKPASS=/usr/bin/vyne".to_owned()));
        assert!(sets.contains(&"VYNE_ASKPASS=1".to_owned()));
        assert!(settings("/my apps/vyne", &socket).is_empty());
        assert!(settings("/usr/bin/vyne", Path::new("/private/tmp/x.sock")).is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
