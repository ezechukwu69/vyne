//! The API for programs outside the editor (M10): who is calling, what they may do,
//! how often, and a log of what they did. What they may do is in
//! [`vyne_core::outside`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use vyne_core::outside::{Scope, grants};
use vyne_core::state_directory;
use vyne_protocol::{Call, Outside};

/// Calls a caller may make at once, and how many more it is given each second.
const BURST: f64 = 50.0;
const A_SECOND: f64 = 10.0;
/// The most text a call reads or is answered with.
const LARGEST: usize = 1024 * 1024;
/// The log is started over, keeping one older, when it passes this.
const LOG: u64 = 1024 * 1024;

/// Who is calling and what they may do.
pub(crate) struct Caller {
    pub name: String,
    pub scopes: BTreeSet<Scope>,
}

/// What is kept between calls: how many more each caller may make now.
#[derive(Default)]
pub(crate) struct Rates(BTreeMap<String, (f64, Instant)>);

impl Rates {
    /// Whether the caller named `name` may make one more call at `now`.
    pub(crate) fn allow(&mut self, name: &str, now: Instant) -> bool {
        let (left, last) = self.0.entry(name.to_owned()).or_insert((BURST, now));
        let passed = now.saturating_duration_since(*last).as_secs_f64();
        *left = (*left + passed * A_SECOND).min(BURST);
        *last = now;
        let allowed = *left >= 1.0;
        if allowed {
            *left -= 1.0;
        }
        allowed
    }
}

/// The caller a token names. Without a token it may read; a token nobody was given is
/// refused rather than taken as none.
pub(crate) fn caller(token: Option<&str>) -> Result<Caller, String> {
    let Some(token) = token else {
        return Ok(Caller {
            name: "anonymous".to_owned(),
            scopes: BTreeSet::from([Scope::Read]),
        });
    };
    let found = grants().into_iter().find(|grant| grant.token == token);
    let grant = found.ok_or("the token is not one the user granted, or was revoked")?;
    Ok(Caller {
        name: grant.name,
        scopes: grant.scopes,
    })
}

/// The permission a call needs. Everything not listed as less needs `eval`.
pub(crate) fn needs(call: &Call) -> Scope {
    match call {
        Call::Commands | Call::Buffers | Call::Read { .. } => Scope::Read,
        Call::Open { .. } | Call::Edit { .. } | Call::Undo => Scope::Edit,
        Call::Process { .. } => Scope::Run,
        Call::Command { .. } | Call::Eval { .. } => Scope::Eval,
    }
}

/// Whether a file holds what callers without `eval` may neither see nor change: Vyne's
/// state, with the grants in it, and its settings, which are code it runs.
pub(crate) fn guarded(path: &Path) -> bool {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    [
        state_directory(),
        vyne_core::data_directory(),
        crate::launch::config_directory(),
    ]
    .into_iter()
    .flatten()
    .any(|kept| {
        let kept = fs::canonicalize(&kept).unwrap_or(kept);
        real.starts_with(kept)
    })
}

/// Writes down a call and what came of it: never the text of buffers or of code, only
/// what kind of call it was and what it named.
pub(crate) fn record(caller: &str, request: &Outside, outcome: &str) {
    let Some(state) = state_directory() else {
        return;
    };
    let path = state.join("outside.log");
    if fs::metadata(&path).is_ok_and(|found| found.len() > LOG) {
        let _ = fs::rename(&path, state.join("outside.log.old"));
    }
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    let call = match &request.call {
        Call::Commands => json!("commands"),
        Call::Buffers => json!("buffers"),
        Call::Read { buffer } => json!({ "read": buffer }),
        Call::Open { path } => json!({ "open": path }),
        Call::Edit { buffer, .. } => json!({ "edit": buffer }),
        Call::Undo => json!("undo"),
        Call::Process { line } => json!({ "process": line }),
        Call::Command { name, .. } => json!({ "command": name }),
        Call::Eval { code } => json!({ "eval-bytes": code.len() }),
    };
    let line = json!({
        "time": time.map_or(0, |since| since.as_secs()),
        "caller": caller,
        "call": call,
        "outcome": outcome,
    });
    let _ = fs::create_dir_all(&state);
    let written = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| writeln!(file, "{line}"));
    if let Err(error) = written {
        eprintln!("vyne: cannot write the log of outside calls: {error}");
    }
}

pub(crate) fn answer(value: &Value) -> Result<String, String> {
    sized(value.to_string())
}

/// An answer, if it is not too large to give.
pub(crate) fn sized(text: String) -> Result<String, String> {
    if text.len() > LARGEST {
        return Err("the answer is more than a megabyte".to_owned());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_caller_that_asks_too_fast_waits() {
        let mut rates = Rates::default();
        let start = Instant::now();
        assert!((0..50).all(|_| rates.allow("a", start)));
        assert!(!rates.allow("a", start));
        assert!(rates.allow("b", start));
        assert!(rates.allow("a", start + Duration::from_secs(1)));
    }
}
