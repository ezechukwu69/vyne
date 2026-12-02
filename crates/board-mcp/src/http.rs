//! The MCP server over Streamable HTTP, for clients that take only a URL. It is off: nothing
//! in Vyne starts it. `vyne mcp --http` does, and only for as long as that process runs.
//!
//! # What was checked (2026-12-02)
//!
//! Against modelcontextprotocol.io (transports, and the security warning of the Streamable
//! HTTP section): the server has one endpoint that takes `POST` of one JSON-RPC message;
//! it answers `application/json` (or an event stream, which this one never uses), `202`
//! with no body for a notification; a server that offers no event stream answers `GET` with
//! `405`. A local server must bind to localhost only, check `Origin` (DNS rebinding) and
//! authenticate. Not read in full: the per-revision details of session headers; this
//! endpoint sets no `Mcp-Session-Id`, which a stateless server may leave out.
//!
//! # What this does
//!
//! - Binds `127.0.0.1` only ([`bind`]); there is no way to name another address.
//! - Needs `Authorization: Bearer <token>` on every request, compared in constant time.
//!   The token is 32 random bytes in hex, kept in a file of mode `0600` ([`token_at`]);
//!   [`token_at`] with `rotate` writes a new one, and the old one stops working at once
//!   for a server that reads the file again (a running server keeps the one it started
//!   with, so rotating means restarting it).
//! - Refuses a `Host` that is not `127.0.0.1`, `localhost` or `[::1]`, and an `Origin` that
//!   is not one of those either.
//! - All clients share the one [`Server`] behind a lock, so they are one agent session to
//!   the engine; the relay's session is per `vyne mcp --http` process, not per client.
//!   One request per connection (`Connection: close`).
//! - Only `POST /mcp` works; a batch (a JSON array, from older revisions) is answered
//!   with an array.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::{Backend, Server};

/// The path of the endpoint.
pub const PATH: &str = "/mcp";

const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_HEADER: usize = 16 * 1024;
const PATIENCE: Duration = Duration::from_secs(30);

/// A listener on `127.0.0.1`; port 0 lets the system pick one.
pub fn bind(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
}

/// The token kept at `path`, made if there is none, or made anew if `rotate`.
pub fn token_at(path: &Path, rotate: bool) -> io::Result<String> {
    if !rotate {
        if let Ok(text) = fs::read_to_string(path) {
            let token = text.trim();
            if token.len() >= 32 {
                return Ok(token.to_owned());
            }
        }
    }
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    write_private(path, &token)?;
    Ok(token)
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    // A temporary beside it, so that a reader never sees half a token.
    let temporary = path.with_extension("tmp");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)?;
    file.write_all(text.as_bytes())?;
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
    fs::rename(&temporary, path)
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    fs::write(path, text)
}

/// One request, as far as the endpoint reads it.
#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Lower-cased names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    fn plain(status: u16, why: &str) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", "text/plain".to_owned())],
            body: why.to_owned(),
        }
    }
}

fn local_host(value: &str) -> bool {
    // `host:port`, `[::1]:port`, or a URL's `scheme://host:port`.
    let rest = value.split_once("://").map_or(value, |(_, r)| r);
    let host = rest.split('/').next().unwrap_or_default();
    let host = if let Some(v6) = host.strip_prefix('[') {
        v6.split(']')
            .next()
            .map(|h| format!("[{h}]"))
            .unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default().to_owned()
    };
    matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Answers one request.
pub fn respond<B: Backend>(server: &mut Server<B>, token: &str, request: &Request) -> Response {
    if !request.header("host").is_some_and(local_host) {
        return Response::plain(403, "the Host is not a local one");
    }
    if request.header("origin").is_some_and(|o| !local_host(o)) {
        return Response::plain(403, "the Origin is not a local one");
    }
    let given = request
        .header("authorization")
        .and_then(|v| v.strip_prefix("Bearer "));
    if !given.is_some_and(|given| same(given, token)) {
        let mut answer = Response::plain(401, "a bearer token is needed");
        answer
            .headers
            .push(("WWW-Authenticate", "Bearer".to_owned()));
        return answer;
    }
    if request.path != PATH {
        return Response::plain(404, "the endpoint is /mcp");
    }
    if request.method != "POST" {
        let mut answer = Response::plain(405, "POST only: there is no event stream");
        answer.headers.push(("Allow", "POST".to_owned()));
        return answer;
    }
    let Ok(text) = std::str::from_utf8(&request.body) else {
        return Response::plain(400, "the body is not UTF-8");
    };
    let json = |body: String| Response {
        status: 200,
        headers: vec![("Content-Type", "application/json".to_owned())],
        body,
    };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(batch)) => {
            let replies: Vec<Value> = batch
                .iter()
                .filter_map(|message| server.handle_line(&message.to_string()))
                .filter_map(|reply| serde_json::from_str(&reply).ok())
                .collect();
            if replies.is_empty() {
                Response {
                    status: 202,
                    headers: Vec::new(),
                    body: String::new(),
                }
            } else {
                json(Value::Array(replies).to_string())
            }
        }
        // Invalid JSON gets the server's own parse error.
        _ => match server.handle_line(text.trim()) {
            Some(reply) => json(reply),
            None => Response {
                status: 202,
                headers: Vec::new(),
                body: String::new(),
            },
        },
    }
}

fn read_request(stream: &TcpStream) -> io::Result<Request> {
    let mut reader = BufReader::new(stream.take((MAX_HEADER + MAX_BODY) as u64));
    let mut line = String::new();
    reader
        .by_ref()
        .take(MAX_HEADER as u64)
        .read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, path) = (
        parts.next().unwrap_or_default().to_owned(),
        parts.next().unwrap_or_default().to_owned(),
    );
    let mut request = Request {
        method,
        path,
        ..Request::default()
    };
    let mut seen = 0;
    loop {
        let mut header = String::new();
        let n = reader
            .by_ref()
            .take(MAX_HEADER as u64)
            .read_line(&mut header)?;
        seen += n;
        if n == 0 || seen > MAX_HEADER {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "headers too long",
            ));
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            request
                .headers
                .push((name.to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let length: usize = request
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if length > MAX_BODY {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "body too long"));
    }
    request.body = vec![0; length];
    reader.read_exact(&mut request.body)?;
    Ok(request)
}

fn write_response(mut stream: &TcpStream, response: &Response) -> io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let mut head = format!("HTTP/1.1 {} {reason}\r\n", response.status);
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        response.body.len()
    ));
    stream.write_all(head.as_bytes())?;
    stream.write_all(response.body.as_bytes())?;
    stream.flush()
}

/// Reads one request from `stream`, answers it and closes.
pub fn serve_connection<B: Backend>(
    server: &Mutex<Server<B>>,
    token: &str,
    stream: &TcpStream,
) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let response = match read_request(stream) {
        Ok(request) => {
            let mut server = server.lock().unwrap_or_else(PoisonError::into_inner);
            respond(&mut server, token, &request)
        }
        Err(error) => Response::plain(400, &error.to_string()),
    };
    write_response(stream, &response)
}

/// Serves `listener` until the process ends.
pub fn serve<B: Backend + Send + 'static>(
    listener: &TcpListener,
    token: &str,
    server: Server<B>,
) -> io::Result<()> {
    let server = Arc::new(Mutex::new(server));
    let token: Arc<str> = Arc::from(token);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let (server, token) = (Arc::clone(&server), Arc::clone(&token));
        thread::spawn(move || {
            let _ = serve_connection(&server, &token, &stream);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fake;
    impl Backend for Fake {
        fn call(&mut self, _: &str, _: Value) -> Result<Value, String> {
            Ok(json!({ "ok": true }))
        }
    }

    const TOKEN: &str = "t0ken-t0ken-t0ken-t0ken-t0ken-t0ken-t0ken";

    fn post(body: &str, headers: &[(&str, &str)]) -> Request {
        let mut request = Request {
            method: "POST".into(),
            path: "/mcp".into(),
            body: body.as_bytes().to_vec(),
            ..Request::default()
        };
        let mut all = vec![
            ("host", "127.0.0.1:9"),
            (
                "authorization",
                "Bearer t0ken-t0ken-t0ken-t0ken-t0ken-t0ken-t0ken",
            ),
        ];
        all.retain(|(n, _)| !headers.iter().any(|(m, _)| m == n));
        for (n, v) in all.into_iter().chain(headers.iter().copied()) {
            request.headers.push((n.into(), v.into()));
        }
        request
    }

    const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    #[test]
    fn a_good_request_is_answered_and_a_notification_accepted() {
        let mut server = Server::new(Fake);
        let ok = respond(&mut server, TOKEN, &post(PING, &[]));
        assert_eq!(ok.status, 200);
        assert_eq!(serde_json::from_str::<Value>(&ok.body).unwrap()["id"], 1);
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert_eq!(respond(&mut server, TOKEN, &post(note, &[])).status, 202);
        let batch = format!("[{PING},{PING}]");
        let answer = respond(&mut server, TOKEN, &post(&batch, &[]));
        assert_eq!(
            serde_json::from_str::<Value>(&answer.body)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn the_wrong_token_host_origin_method_or_path_is_refused() {
        let mut server = Server::new(Fake);
        let mut status = |request: Request| respond(&mut server, TOKEN, &request).status;
        assert_eq!(status(post(PING, &[("authorization", "Bearer nope")])), 401);
        assert_eq!(status(post(PING, &[("authorization", "t0ken")])), 401);
        assert_eq!(status(post(PING, &[("host", "evil.example:80")])), 403);
        assert_eq!(
            status(post(PING, &[("origin", "https://evil.example")])),
            403
        );
        assert_eq!(
            status(post(PING, &[("origin", "http://localhost:3000")])),
            200
        );
        let mut get = post(PING, &[]);
        get.method = "GET".into();
        assert_eq!(status(get), 405);
        let mut other = post(PING, &[]);
        other.path = "/other".into();
        assert_eq!(status(other), 404);
    }

    #[test]
    fn over_a_real_socket_on_loopback_only() {
        let listener = bind(0).unwrap();
        let addr = listener.local_addr().unwrap();
        assert!(addr.ip().is_loopback());
        let server = Mutex::new(Server::new(Fake));
        let handle = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_connection(&server, TOKEN, &stream).unwrap();
        });
        let mut client = TcpStream::connect(addr).unwrap();
        write!(
            client,
            "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {}\r\n\r\n{PING}",
            PING.len()
        )
        .unwrap();
        let mut text = String::new();
        client.read_to_string(&mut text).unwrap();
        handle.join().unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(
            text.ends_with(r#""result":{}}"#) || text.contains(r#""result""#),
            "{text}"
        );
    }

    #[test]
    fn the_token_is_kept_private_and_rotates() {
        let dir = std::env::temp_dir().join(format!("board-http-token-{}", std::process::id()));
        let path = dir.join("board/http-token");
        let first = token_at(&path, false).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(token_at(&path, false).unwrap(), first);
        let second = token_at(&path, true).unwrap();
        assert_ne!(second, first);
        assert_eq!(token_at(&path, false).unwrap(), second);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
