//! The `DirectApi` backend (M48): one HTTPS call to a provider's chat-completions endpoint,
//! asking for structured JSON output, with the API key from the OS keychain.
//!
//! - **The wire.** An OpenAI-compatible `POST <endpoint>` with `Authorization: Bearer <key>`,
//!   `response_format: json_schema` and the prompt as the one user message. The answer is
//!   `choices[0].message.content` (JSON text) and `usage` (token counts). Which provider
//!   and which model are the user's: `api_endpoint` and `model` in the orchestrator's
//!   settings. No model name is built in.
//! - **HTTP is `curl`.** The workspace has no TLS client, and a new one is a dependency the
//!   owner did not allow, so the request goes to the system's `curl`. The key and the body
//!   go in on its standard input as a config (`-K -`), never in an argument list that
//!   another process could read. An `http` endpoint is accepted by the settings only for
//!   this machine, so a key never crosses a network in the clear.
//! - **The key** is in the keychain (`keyring`: Keychain, Credential Manager, the kernel
//!   keyring), under [`KEY_SERVICE`] and [`KEY_ACCOUNT`]. It is not a setting and is never
//!   logged or returned. [`KeyStore`] lets tests use no keychain.
//! - **Cost** is the tokens the API reports, priced by the settings; 0 when unpriced.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use board_core::{AcpModel, BackendKind, Cancel};
use serde_json::{Value, json};

use crate::{Answer, Ask, Backend, Error, Result, snippet};

pub const KEY_SERVICE: &str = "dev.vyne.board";
pub const KEY_ACCOUNT: &str = "orchestrator-api-key";

#[derive(Debug, thiserror::Error)]
#[error("the keychain: {0}")]
pub struct KeyError(pub String);

/// Where the API key is kept.
pub trait KeyStore: Send + Sync {
    fn get(&self) -> Option<String>;
    fn set(&self, key: &str) -> std::result::Result<(), KeyError>;
    /// Removing a key that is not there is fine.
    fn clear(&self) -> std::result::Result<(), KeyError>;
}

/// The OS keychain.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeychainKeys;

impl KeychainKeys {
    fn entry() -> std::result::Result<keyring::Entry, KeyError> {
        keyring::Entry::new(KEY_SERVICE, KEY_ACCOUNT).map_err(|e| KeyError(e.to_string()))
    }
}

impl KeyStore for KeychainKeys {
    fn get(&self) -> Option<String> {
        Self::entry()
            .ok()?
            .get_password()
            .ok()
            .filter(|k| !k.is_empty())
    }

    fn set(&self, key: &str) -> std::result::Result<(), KeyError> {
        if key.trim().is_empty() {
            return Err(KeyError("the key is empty".to_owned()));
        }
        Self::entry()?
            .set_password(key.trim())
            .map_err(|e| KeyError(e.to_string()))
    }

    fn clear(&self) -> std::result::Result<(), KeyError> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(KeyError(e.to_string())),
        }
    }
}

pub struct DirectApiBackend<K> {
    keys: K,
    curl: String,
}

impl<K: KeyStore> DirectApiBackend<K> {
    pub fn new(keys: K) -> Self {
        Self {
            keys,
            curl: "curl".to_owned(),
        }
    }
}

/// A value for curl's config file: quoted, with its escapes.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl<K: KeyStore> DirectApiBackend<K> {
    fn post(
        &self,
        endpoint: &str,
        key: &str,
        body: &str,
        ask: &Ask,
        cancel: &Cancel,
    ) -> Result<Value> {
        let config = format!(
            "silent\nshow-error\nrequest = \"POST\"\nurl = {}\nmax-time = {}\n\
             header = \"Content-Type: application/json\"\nheader = {}\n\
             write-out = \"\\n%{{http_code}}\"\ndata-binary = {}\n",
            quoted(endpoint),
            ask.timeout.as_secs().max(1),
            quoted(&format!("Authorization: Bearer {key}")),
            quoted(body),
        );
        let mut child = Command::new(&self.curl)
            .args(["-K", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Unavailable(format!("curl cannot run: {e}")))?;
        // Both pipes are served by threads, so a large body or answer cannot block the wait.
        let mut stdin = child.stdin.take().expect("piped");
        std::thread::spawn(move || {
            let _ = stdin.write_all(config.as_bytes());
        });
        let (out_tx, out_rx) = mpsc::channel();
        let mut stdout = child.stdout.take().expect("piped");
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stdout.read_to_string(&mut text);
            let _ = out_tx.send(text);
        });
        let mut stderr = child.stderr.take().expect("piped");
        let (err_tx, err_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            let _ = err_tx.send(text);
        });
        let end = Instant::now() + ask.timeout + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child
                .try_wait()
                .map_err(|e| Error::Unavailable(e.to_string()))?
            {
                break status;
            }
            if cancel.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Backend(board_core::AcpError::Cancelled));
            }
            if Instant::now() > end {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Backend(board_core::AcpError::TimedOut));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let out = out_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_default();
        let err = err_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap_or_default();
        if !status.success() {
            let why = err.trim();
            // Whatever curl says, never the key it was given.
            return Err(Error::Stopped(format!(
                "curl failed: {}",
                snippet(&why.replace(key, "***"))
            )));
        }
        let (body, code) = out.rsplit_once('\n').unwrap_or(("", &out));
        let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        if !code.trim().starts_with('2') {
            let said = snippet(
                &parsed["error"]["message"]
                    .as_str()
                    .unwrap_or(body)
                    .replace(key, "***"),
            );
            return Err(Error::Stopped(format!(
                "the API answered {}: {said}",
                code.trim()
            )));
        }
        Ok(parsed)
    }
}

impl<K: KeyStore> Backend for DirectApiBackend<K> {
    fn kind(&self) -> BackendKind {
        BackendKind::DirectApi
    }

    fn available(&self) -> bool {
        self.keys.get().is_some()
    }

    fn models(&self) -> Vec<AcpModel> {
        // A provider API is one "agent" the user chose the model of: the catalogue lists none.
        Vec::new()
    }

    fn ask(&self, ask: &Ask, cancel: &Cancel) -> Result<Answer> {
        let settings = &ask.settings;
        let endpoint = settings.api_endpoint.as_deref().ok_or_else(|| {
            Error::Unavailable("set the API endpoint in the orchestrator's settings".to_owned())
        })?;
        let model = ask.model.as_deref().ok_or_else(|| {
            Error::Unavailable("set the model in the orchestrator's settings".to_owned())
        })?;
        let key = self
            .keys
            .get()
            .ok_or_else(|| Error::Unavailable("no API key is set in the keychain".to_owned()))?;
        let body = json!({
            "model": model,
            "messages": [{ "role": "user", "content": ask.prompt }],
            "response_format": { "type": "json_schema",
                "json_schema": { "name": "answer", "schema": ask.schema } },
        })
        .to_string();
        let said = self.post(endpoint, &key, &body, ask, cancel)?;
        let choice = &said["choices"][0];
        let finish = choice["finish_reason"].as_str().unwrap_or("stop");
        if !matches!(finish, "stop" | "end_turn") {
            return Err(Error::Stopped(finish.to_owned()));
        }
        let text = choice["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let json = serde_json::from_str(text.trim()).map_err(|_| Error::NoJson(snippet(&text)))?;
        let tokens = match (
            said["usage"]["prompt_tokens"].as_u64(),
            said["usage"]["completion_tokens"].as_u64(),
        ) {
            (Some(i), Some(o)) => Some((i, o)),
            _ => None,
        };
        let cost_micros = tokens.map_or(0, |(i, o)| {
            (i * settings.price_in_micros_per_mtok + o * settings.price_out_micros_per_mtok)
                / 1_000_000
        });
        Ok(Answer {
            json,
            text,
            agent: said["model"].as_str().unwrap_or(model).to_owned(),
            cost_micros,
            tokens,
        })
    }
}
