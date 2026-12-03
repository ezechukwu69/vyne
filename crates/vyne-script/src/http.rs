//! An HTTP client for scripts (H1): `http-request`, which a task calls so that typing
//! never waits on a network. Only HTTPS, or HTTP to this machine; limits on time, size
//! and redirects; no cookies, proxy or credentials of its own. See
//! `docs/features/http.md`.

use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use steel::rvals::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use ureq::Agent;
use ureq::http::{Request, Uri};

const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];
const LOCAL: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];
const REDIRECTS: usize = 5;
const DEFAULT_SECONDS: u64 = 30;
const MOST_SECONDS: u64 = 120;
const DEFAULT_BYTES: usize = 8 << 20;
const MOST_BYTES: usize = 64 << 20;
/// Headers whose values are redacted whole, however short.
const PRIVATE: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];
/// The only headers that follow a redirect to another host: any other may be a key
/// (GitLab's Private-Token, an X-Api-Key), so it stays with the host it was meant for.
const CARRIED: [&str; 3] = ["accept", "accept-language", "content-type"];

#[derive(Debug)]
pub(crate) struct Response {
    pub status: u16,
    /// Lowercased names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Options {
    pub timeout: Duration,
    pub max_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(DEFAULT_SECONDS),
            max_bytes: DEFAULT_BYTES,
        }
    }
}

/// The scheme and authority of a URL that may be asked for, or why not.
fn check_url(url: &str) -> Result<(String, String), String> {
    let uri: Uri = url.parse().map_err(|_| "that is not a URL".to_owned())?;
    let scheme = uri.scheme_str().unwrap_or("");
    let authority = uri.authority().ok_or("that URL has no host")?;
    if authority.as_str().contains('@') {
        return Err("a URL with a user name or password is refused".to_owned());
    }
    let host = authority.host();
    match scheme {
        "https" => {}
        "http" if LOCAL.contains(&host) => {}
        "http" => return Err(format!("plain http is only for this machine, not {host}")),
        other => {
            return Err(format!(
                "the scheme {other:?} is refused: only https is allowed"
            ));
        }
    }
    Ok((scheme.to_owned(), authority.as_str().to_owned()))
}

/// The URL a Location header means, from the URL it was said for.
fn resolve(base: &str, location: &str) -> Result<String, String> {
    if location.contains("://") {
        return Ok(location.to_owned());
    }
    let uri: Uri = base.parse().map_err(|_| "that is not a URL".to_owned())?;
    let origin = format!(
        "{}://{}",
        uri.scheme_str().unwrap_or(""),
        uri.authority().map_or("", |a| a.as_str())
    );
    if location.starts_with('/') {
        return Ok(format!("{origin}{location}"));
    }
    let path = uri.path();
    let dir = &path[..=path.rfind('/').unwrap_or(0)];
    Ok(format!("{origin}{dir}{location}"))
}

/// Text with what must not be said taken out: the URL but for its scheme and host, and
/// every value of the request's headers (the secret ones whole, the rest from four
/// characters on, so that a short word is not cut out of every sentence).
fn redact(text: &str, headers: &[(String, String)], url: &str) -> String {
    let mut text = text.to_owned();
    if let Ok((scheme, authority)) = check_url(url) {
        text = text.replace(url, &format!("{scheme}://{authority}"));
    }
    for (name, value) in headers {
        let secret = PRIVATE.contains(&name.to_ascii_lowercase().as_str());
        if !value.is_empty() && (secret || value.len() >= 4) {
            text = text.replace(value.as_str(), "[redacted]");
        }
    }
    text
}

fn same_host(a: &str, b: &str) -> bool {
    check_url(a).ok().map(|(_, host)| host) == check_url(b).ok().map(|(_, host)| host)
}

/// Asks for a URL, following up to five redirects by hand, so that each is judged by the
/// same rules as the first. Blocking: [`request`] runs it on a thread of its own.
fn fetch(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    options: Options,
    cancelled: &AtomicBool,
) -> Result<Response, String> {
    let mut method = method.to_ascii_uppercase();
    if !METHODS.contains(&method.as_str()) {
        return Err(format!(
            "{method} is not a method: use one of {}",
            METHODS.join(", ")
        ));
    }
    let deadline = Instant::now() + options.timeout;
    let mut url = url.to_owned();
    let mut headers = headers.to_vec();
    let mut body = body.to_vec();
    for hop in 0..=REDIRECTS {
        let (scheme, _) = check_url(&url)?;
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or("the time limit passed")?;
        let config = Agent::config_builder()
            .timeout_global(Some(left))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            // Never the environment's proxy: a request goes where its URL says.
            .proxy(None)
            .user_agent("vyne")
            .build();
        let agent: Agent = config.into();
        let mut request = Request::builder().method(method.as_str()).uri(url.as_str());
        for (name, value) in &headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let request = request
            .body(body.as_slice())
            .map_err(|_| "a header's name or value is not valid".to_owned())?;
        // A hop's URL may carry a token of its own (a signed redirect), so it is redacted too.
        let mut response = agent
            .run(request)
            .map_err(|error| redact(&error.to_string(), &[], &url))?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if let (301 | 302 | 303 | 307 | 308, Some(location)) = (status, location) {
            if hop == REDIRECTS {
                return Err(format!("more than {REDIRECTS} redirects"));
            }
            let next = resolve(&url, &location)?;
            let (next_scheme, _) = check_url(&next)?;
            if scheme == "https" && next_scheme == "http" {
                return Err("a redirect from https to http is refused".to_owned());
            }
            if !same_host(&url, &next) {
                headers.retain(|(name, _)| CARRIED.contains(&name.to_ascii_lowercase().as_str()));
            }
            if status == 303 || (matches!(status, 301 | 302) && method == "POST") {
                if method != "HEAD" {
                    method = "GET".to_owned();
                }
                body.clear();
            }
            url = next;
            continue;
        }
        if response
            .body()
            .content_length()
            .is_some_and(|length| length > options.max_bytes as u64)
        {
            return Err(format!("the response is over {} bytes", options.max_bytes));
        }
        let mut reader = response
            .body_mut()
            .with_config()
            .limit(options.max_bytes as u64 + 1)
            .reader();
        let mut kept = Vec::new();
        let mut chunk = [0; 16 * 1024];
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err("cancelled".to_owned());
            }
            let read = reader
                .read(&mut chunk)
                .map_err(|error| redact(&error.to_string(), &[], &url))?;
            if read == 0 {
                break;
            }
            kept.extend_from_slice(&chunk[..read]);
            if kept.len() > options.max_bytes {
                return Err(format!("the response is over {} bytes", options.max_bytes));
            }
        }
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_ascii_lowercase(), value)
            })
            .collect();
        return Ok(Response {
            status,
            headers,
            body: kept,
        });
    }
    Err(format!("more than {REDIRECTS} redirects"))
}

/// Asks for a URL and waits for the answer, for at most the time limit. It stops early,
/// as far as the network allows, when the task that asked is dropped. Errors never hold
/// the request's header values, or a URL's path and query.
pub(crate) fn request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    options: Options,
) -> Result<Response, String> {
    // Refused before anything is listed or started.
    let (_, host) = check_url(url)?;
    let _listed = crate::monitor::list_request(&method.to_ascii_uppercase(), &host);
    let cancelled = Arc::new(AtomicBool::new(false));
    let (done, answer) = mpsc::channel();
    let (method, asked, sent, body) = (
        method.to_owned(),
        url.to_owned(),
        headers.to_vec(),
        body.to_vec(),
    );
    let theirs = Arc::clone(&cancelled);
    // A thread of its own, so that a connection that never answers cannot hold the task.
    thread::spawn(move || {
        let _ = done.send(fetch(&method, &asked, &sent, &body, options, &theirs));
    });
    // The extra second lets the request's own limit speak first.
    let end = Instant::now() + options.timeout + Duration::from_secs(1);
    let result = loop {
        match answer.recv_timeout(Duration::from_millis(50)) {
            Ok(result) => break result,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("the request failed".to_owned()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !crate::tasks::wanted() {
                    cancelled.store(true, Ordering::Relaxed);
                    return Err("cancelled".to_owned());
                }
                if Instant::now() > end {
                    cancelled.store(true, Ordering::Relaxed);
                    break Err("the time limit passed".to_owned());
                }
            }
        }
    };
    result.map_err(|error| redact(&error, headers, url))
}

fn encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for part in bytes.chunks(3) {
        let n = part
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
        for i in 0..4 {
            if i <= part.len() {
                text.push(DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

fn number(value: Option<&SteelVal>, name: &str, most: u64) -> Result<Option<u64>, String> {
    match value {
        None => Ok(None),
        Some(SteelVal::IntV(n)) if *n > 0 && *n as u64 <= most => Ok(Some(*n as u64)),
        Some(_) => Err(format!("{name} is a whole number from 1 to {most}")),
    }
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn(
        "http-request",
        |method: String,
         url: String,
         headers: Vec<Vec<String>>,
         body: String,
         options: HashMap<String, SteelVal>| {
            if !crate::tasks::on_task() {
                return Err(
                    "http-request waits for the network: call it in a task (see \
                            start-task! and http-request!), never in a command"
                        .to_owned(),
                );
            }
            let pairs: Result<Vec<_>, _> = headers
                .into_iter()
                .map(|pair| match <[String; 2]>::try_from(pair) {
                    Ok([name, value]) => Ok((name, value)),
                    Err(_) => Err("a header is a list of a name and a value".to_owned()),
                })
                .collect();
            let mut chosen = Options::default();
            if let Some(seconds) = number(options.get("timeout"), "timeout", MOST_SECONDS)? {
                chosen.timeout = Duration::from_secs(seconds);
            }
            if let Some(bytes) = number(options.get("max-bytes"), "max-bytes", MOST_BYTES as u64)? {
                chosen.max_bytes = bytes as usize;
            }
            let response = request(&method, &url, &pairs?, body.as_bytes(), chosen)?;
            let (body, kind) = match String::from_utf8(response.body) {
                Ok(body) => (body, "text"),
                Err(failed) => (encode(failed.as_bytes()), "base64"),
            };
            let word = |text: String| SteelVal::StringV(text.into());
            let headers = response
                .headers
                .into_iter()
                .map(|(name, value)| SteelVal::ListV(vec![word(name), word(value)].into()))
                .collect::<Vec<_>>();
            Ok(SteelVal::ListV(
                vec![
                    SteelVal::IntV(isize::from(response.status as i16)),
                    SteelVal::ListV(headers.into()),
                    word(body),
                    word(kind.to_owned()),
                ]
                .into(),
            ))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn https_is_allowed_and_http_only_to_this_machine() {
        for url in [
            "https://example.com/a?b=c",
            "http://localhost:8080/x",
            "http://127.0.0.1:1/",
            "http://[::1]:9/",
        ] {
            assert!(check_url(url).is_ok(), "{url}");
        }
        for url in [
            "http://example.com/",
            "http://localhost.evil.com/",
            "http://127.0.0.2/",
            "file:///etc/passwd",
            "ftp://example.com/",
            "gopher://localhost/",
            "https://user:pass@example.com/",
            "example.com",
            "/just/a/path",
        ] {
            assert!(check_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn only_the_listed_methods_are_asked() {
        let cancelled = AtomicBool::new(false);
        for method in ["TRACE", "CONNECT", "FETCH", ""] {
            let said = fetch(
                method,
                "https://example.com/",
                &[],
                b"",
                Options::default(),
                &cancelled,
            );
            assert!(said.unwrap_err().contains("not a method"), "{method}");
        }
    }

    #[test]
    fn errors_hold_no_header_value_and_no_query() {
        let headers = [pair("Authorization", "ab"), pair("x-key", "hunter2-token")];
        let text = "failed for https://example.com/a?token=1 with ab and hunter2-token";
        let said = redact(text, &headers, "https://example.com/a?token=1");
        assert!(!said.contains("hunter2") && !said.contains("token=1") && !said.contains(" ab "));
        assert!(said.contains("https://example.com"));
        // A refused URL's error is built before any header is looked at.
        let refused = request(
            "GET",
            "http://example.com/",
            &headers,
            b"",
            Options::default(),
        );
        assert!(!refused.unwrap_err().contains("hunter2"));
    }

    #[test]
    fn a_body_over_the_limit_is_refused_and_one_within_it_kept() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/",
            listener.local_addr().unwrap().port()
        );
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut sink = [0; 1024];
                let _ = std::io::Read::read(&mut stream, &mut sink);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 20\r\nconnection: close\r\n\r\n01234567890123456789");
            }
        });
        let options = |max_bytes| Options {
            max_bytes,
            ..Options::default()
        };
        let said = request("GET", &url, &[], b"", options(10)).unwrap_err();
        assert!(said.contains("over 10 bytes"), "{said}");
        let kept = request("GET", &url, &[], b"", options(20)).unwrap();
        assert_eq!((kept.status, kept.body.len()), (200, 20));
    }

    #[test]
    fn a_redirect_is_resolved_against_its_url() {
        assert_eq!(
            resolve("http://localhost:1/a/b", "/c").unwrap(),
            "http://localhost:1/c"
        );
        assert_eq!(
            resolve("http://localhost:1/a/b", "c").unwrap(),
            "http://localhost:1/a/c"
        );
        assert_eq!(
            resolve("http://localhost:1/a", "https://x.org/").unwrap(),
            "https://x.org/"
        );
    }

    #[test]
    fn bytes_are_written_in_base64() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg==");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(&[0xff, 0xfe]), "//4=");
    }
}
