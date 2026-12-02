//! JSON-RPC 2.0 over a pair of byte streams, one message to a line, as ACP's stdio
//! transport has it. Both versions of ACP use it unchanged (v2 only forbids a null id and
//! batches, neither of which is sent or read here).
//!
//! One thread reads. Answers go to whoever asked; requests and notifications from the
//! other side go to the channel [`Rpc::start`] returns, in the order they came.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

/// Longest line read. A longer one is a broken or hostile peer, and ends the connection.
const LINE: usize = 16 * 1024 * 1024;

/// An error answer, or the connection's end.
#[derive(Clone, Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl RpcError {
    /// No answer will come: the connection ended or the timeout passed.
    pub const GONE: i64 = -1;
    pub const UNSUPPORTED_VERSION: i64 = -32022;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;

    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn from_wire(error: &Value) -> Self {
        Self {
            code: error["code"].as_i64().unwrap_or(-32603),
            message: error["message"].as_str().unwrap_or("no message").to_owned(),
            data: error.get("data").filter(|data| !data.is_null()).cloned(),
        }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

/// What the other side sent that is not an answer.
#[derive(Debug)]
pub enum Inbound {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    /// The stream ended, with why.
    Closed(String),
    /// Answered once everything read before it has been handled (see [`Rpc::flush`]).
    Flush(Sender<()>),
}

type Waiting = Mutex<HashMap<u64, Sender<Result<Value, RpcError>>>>;

pub struct Rpc {
    out: Mutex<Box<dyn Write + Send>>,
    next: AtomicU64,
    waiting: Arc<Waiting>,
    inbound: Sender<Inbound>,
}

impl Rpc {
    /// Starts reading `input` on a thread of its own.
    pub fn start(
        input: impl BufRead + Send + 'static,
        output: impl Write + Send + 'static,
    ) -> (Arc<Rpc>, Receiver<Inbound>) {
        let waiting: Arc<Waiting> = Arc::default();
        let (inbound, receiver) = channel();
        let rpc = Arc::new(Rpc {
            out: Mutex::new(Box::new(output)),
            next: AtomicU64::new(1),
            waiting: Arc::clone(&waiting),
            inbound: inbound.clone(),
        });
        thread::spawn(move || {
            let why = read_all(input, &waiting, &inbound);
            // Nobody left waiting is told nothing.
            let failed = RpcError::new(RpcError::GONE, format!("the connection ended: {why}"));
            for (_, waiter) in waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain()
            {
                let _ = waiter.send(Err(failed.clone()));
            }
            let _ = inbound.send(Inbound::Closed(why));
        });
        (rpc, receiver)
    }

    /// Waits until the dispatcher has handled every notification read so far. A response is
    /// handed to its waiter by the reader, ahead of the dispatcher's work on the updates that
    /// came before it; whoever treats the response as the end of a turn flushes first.
    pub fn flush(&self, limit: Duration) {
        let (done, wait) = channel();
        if self.inbound.send(Inbound::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(limit);
        }
    }

    fn send(&self, message: &Value) -> Result<(), RpcError> {
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        let mut line = message.to_string();
        line.push('\n');
        out.write_all(line.as_bytes())
            .and_then(|()| out.flush())
            .map_err(|error| RpcError::new(RpcError::GONE, format!("cannot write: {error}")))
    }

    /// Sends a request, returning the channel its answer comes on.
    pub fn call(&self, method: &str, params: Value) -> Receiver<Result<Value, RpcError>> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = channel();
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, sender.clone());
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(error) = self.send(&request) {
            self.waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            let _ = sender.send(Err(error));
        }
        receiver
    }

    /// Sends a request and waits for its answer, at most `limit`.
    pub fn request(&self, method: &str, params: Value, limit: Duration) -> Result<Value, RpcError> {
        self.call(method, params)
            .recv_timeout(limit)
            .unwrap_or_else(|_| {
                Err(RpcError::new(
                    RpcError::GONE,
                    format!("{method} was not answered in time"),
                ))
            })
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), RpcError> {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    /// Answers a request of the other side by its id.
    pub fn respond(&self, id: &Value, result: Result<Value, RpcError>) -> Result<(), RpcError> {
        let message = match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => {
                let mut wire = json!({"code": error.code, "message": error.message});
                if let Some(data) = error.data {
                    wire["data"] = data;
                }
                json!({"jsonrpc": "2.0", "id": id, "error": wire})
            }
        };
        self.send(&message)
    }
}

fn read_all(mut input: impl BufRead, waiting: &Waiting, inbound: &Sender<Inbound>) -> String {
    let mut line = String::new();
    loop {
        line.clear();
        match std::io::Read::take(&mut input, LINE as u64 + 1).read_line(&mut line) {
            Ok(0) => return "end of output".to_owned(),
            Ok(n) if n > LINE => return "a line was too long".to_owned(),
            Ok(_) => {}
            Err(error) => return error.to_string(),
        }
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            // An agent may print logs to stdout by mistake; one bad line is not the end.
            continue;
        };
        let method = message["method"].as_str().map(str::to_owned);
        match (method, message.get("id").filter(|id| !id.is_null())) {
            (Some(method), Some(id)) => {
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                if inbound
                    .send(Inbound::Request {
                        id: id.clone(),
                        method,
                        params,
                    })
                    .is_err()
                {
                    return "nobody is listening".to_owned();
                }
            }
            (Some(method), None) => {
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                if inbound
                    .send(Inbound::Notification { method, params })
                    .is_err()
                {
                    return "nobody is listening".to_owned();
                }
            }
            (None, Some(id)) => {
                let waiter = id.as_u64().and_then(|id| {
                    waiting
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&id)
                });
                if let Some(waiter) = waiter {
                    let _ = waiter.send(match message.get("error") {
                        Some(error) => Err(RpcError::from_wire(error)),
                        None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                    });
                }
            }
            (None, None) => {}
        }
    }
}
