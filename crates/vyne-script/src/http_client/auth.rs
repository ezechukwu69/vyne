//! OAuth 2.0 for `.http` files, in the format of JetBrains' HTTP client: an environment of
//! `http-client.env.json` (or `$shared`) has `Security.Auth.<id>`, and a request uses
//! `{{$auth.token("id")}}` or `{{$auth.idToken("id")}}`. Tokens live in memory only, so a
//! new Vyne signs in again; they are masked as secrets. What needs the network runs in a
//! task: `http-client.scm` signs in first and then sends the request again.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::Value;

use super::{Scope, environment, read};
use crate::http::{self, Options};

/// How a request that needs a token it does not have yet fails, followed by the auth's id.
pub(super) const NEEDS_SIGN_IN: &str = "needs sign-in: ";
/// How long before its end a token is taken as ended, so that it does not end on the way;
/// at most half of how long it lasts, so that a short one is still used.
const EARLY: Duration = Duration::from_secs(30);

struct Token {
    access: String,
    id: String,
    refresh: String,
    ends: Option<Instant>,
    /// Half of how long it lasted, or `EARLY`, whichever is less.
    early: Duration,
    /// `Use ID Token`: `$auth.token` gives the ID token.
    use_id: bool,
}

static TOKENS: Mutex<BTreeMap<String, Token>> = Mutex::new(BTreeMap::new());

/// The key of an auth: the environment file, the environment and the id.
pub(super) fn key(environment_path: &str, environment_name: &str, id: &str) -> String {
    format!("{environment_path}\0{environment_name}\0{id}")
}

/// The id and whether the ID token is asked for, of `$auth.token("id")` or
/// `$auth.idToken("id")`.
pub(super) fn reference(words: &str) -> Option<(&str, bool)> {
    let (rest, id_token) = match words.strip_prefix("$auth.token(") {
        Some(rest) => (rest, false),
        None => (words.strip_prefix("$auth.idToken(")?, true),
    };
    let id = rest.strip_suffix(')')?.trim();
    let id = id
        .strip_prefix('"')
        .and_then(|id| id.strip_suffix('"'))
        .or_else(|| id.strip_prefix('\'').and_then(|id| id.strip_suffix('\'')))?;
    (!id.is_empty()).then_some((id, id_token))
}

/// The token kept for an auth while it is good, or nothing.
pub(super) fn cached(key: &str, id_token: bool) -> Option<String> {
    let tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let token = tokens.get(key)?;
    if token
        .ends
        .is_some_and(|ends| ends <= Instant::now() + token.early)
    {
        return None;
    }
    let value = if id_token || token.use_id {
        &token.id
    } else {
        &token.access
    };
    (!value.is_empty()).then(|| value.clone())
}

/// Text percent-encoded but for RFC 3986's unreserved characters, as a client's id and
/// secret, a password or an address must be in a form: nothing in them is kept as it is.
pub(super) fn strict_encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The settings of an auth, from `$shared` and then the environment, by their names in
/// lower case, their variables filled.
fn config(
    text: &str,
    environment_path: &str,
    environment_name: &str,
    id: &str,
) -> Result<BTreeMap<String, String>, String> {
    let json: Value = std::fs::read_to_string(environment_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    let mut settings = BTreeMap::new();
    for section in ["$shared", environment_name] {
        let auth = json
            .get(section)
            .and_then(|section| section.get("Security"))
            .and_then(|security| security.get("Auth"))
            .and_then(|auth| auth.get(id));
        if let Some(Value::Object(auth)) = auth {
            for (name, value) in auth {
                let value = match value {
                    Value::String(text) => text.clone(),
                    Value::Null => continue,
                    other => other.to_string(),
                };
                settings.insert(name.to_ascii_lowercase(), value);
            }
        }
    }
    if settings.is_empty() {
        return Err(format!(
            "there is no {id} in Security.Auth of http-client.env.json, in $shared or the environment"
        ));
    }
    if !settings
        .get("type")
        .is_some_and(|kind| kind.eq_ignore_ascii_case("oauth2"))
    {
        return Err(format!("{id} in Security.Auth is not of Type OAuth2"));
    }
    let (_, file) = read(text);
    let variables = environment(environment_path, environment_name)?;
    let scope = Scope {
        file: &file,
        environment: &variables,
        auth: None,
    };
    let mut secrets = BTreeSet::new();
    for value in settings.values_mut() {
        *value = scope.fill(value, &mut secrets, 0)?;
    }
    Ok(settings)
}

fn get<'a>(settings: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    settings.get(name).map_or("", String::as_str)
}

/// Posts a form to an endpoint of the server, the client named as `Client Credentials`
/// says (`basic` at first, `in body` or `none`), and returns the JSON it answers. A failure
/// begins with the server's error code, if it gave one.
fn post_form(
    settings: &BTreeMap<String, String>,
    url: &str,
    mut fields: Vec<(&str, String)>,
) -> Result<Value, String> {
    if url.is_empty() {
        return Err("the auth names no URL for this step".to_owned());
    }
    let client = get(settings, "client id");
    let secret = get(settings, "client secret");
    let mut headers = vec![
        (
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        ),
        ("Accept".to_owned(), "application/json".to_owned()),
    ];
    match get(settings, "client credentials")
        .to_ascii_lowercase()
        .as_str()
    {
        "none" => fields.push(("client_id", client.to_owned())),
        "in body" => {
            fields.push(("client_id", client.to_owned()));
            fields.push(("client_secret", secret.to_owned()));
        }
        _ => {
            let pair = format!("{}:{}", strict_encoded(client), strict_encoded(secret));
            let basic = base64::engine::general_purpose::STANDARD.encode(pair);
            headers.push(("Authorization".to_owned(), format!("Basic {basic}")));
        }
    }
    let scope = get(settings, "scope");
    if !scope.is_empty() {
        fields.push(("scope", scope.to_owned()));
    }
    let body: Vec<String> = fields
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}={}", strict_encoded(value)))
        .collect();
    let options = Options {
        timeout: Duration::from_secs(30),
        ..Options::default()
    };
    let reply = http::request("POST", url, &headers, body.join("&").as_bytes(), options)?;
    let json: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
    if (200..300).contains(&reply.status) {
        return Ok(json);
    }
    let error = json["error"].as_str().unwrap_or("");
    let about = json["error_description"].as_str().unwrap_or("");
    Err(match (error, about) {
        ("", _) => format!("the server answered {}", reply.status),
        (error, "") => error.to_owned(),
        (error, about) => format!("{error}: {about}"),
    })
}

/// Asks for a token with these fields and keeps it.
fn obtain(
    key: &str,
    settings: &BTreeMap<String, String>,
    fields: Vec<(&str, String)>,
) -> Result<(), String> {
    let json = post_form(settings, get(settings, "token url"), fields)?;
    let access = json["access_token"].as_str().unwrap_or("").to_owned();
    if access.is_empty() {
        return Err("the server gave no access_token".to_owned());
    }
    let lasts = json["expires_in"]
        .as_u64()
        .or_else(|| json["expires_in"].as_str().and_then(|n| n.parse().ok()))
        .map(Duration::from_secs);
    let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let kept_refresh = tokens.get(key).map(|old| old.refresh.clone());
    let token = Token {
        access,
        id: json["id_token"].as_str().unwrap_or("").to_owned(),
        refresh: json["refresh_token"]
            .as_str()
            .map(str::to_owned)
            .or(kept_refresh)
            .unwrap_or_default(),
        ends: lasts.map(|lasts| Instant::now() + lasts),
        early: lasts.map_or(EARLY, |lasts| EARLY.min(lasts / 2)),
        use_id: get(settings, "use id token") == "true",
    };
    tokens.insert(key.to_owned(), token);
    Ok(())
}

fn failed(id: &str, reason: String) -> Vec<String> {
    vec![
        "error".to_owned(),
        format!("signing in to {id} failed: {reason}"),
    ]
}

/// Asks for a token, in a task: by the refresh token kept if there is one, else by the
/// grant. "ok"; "again" if a refresh token was refused (it is dropped, so asking again
/// signs in afresh); or "error" and why.
pub(super) fn fetch(
    text: String,
    environment_path: String,
    environment_name: String,
    id: String,
) -> Vec<String> {
    if !crate::tasks::on_task() {
        return vec![
            "error".to_owned(),
            "%http-auth-fetch waits for the network: call it in a task".to_owned(),
        ];
    }
    let settings = match config(&text, &environment_path, &environment_name, &id) {
        Ok(settings) => settings,
        Err(reason) => return failed(&id, reason),
    };
    let key = key(&environment_path, &environment_name, &id);
    let refresh = TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .map(|token| token.refresh.clone())
        .unwrap_or_default();
    if !refresh.is_empty() {
        let fields = vec![
            ("grant_type", "refresh_token".to_owned()),
            ("refresh_token", refresh),
        ];
        return match obtain(&key, &settings, fields) {
            Ok(()) => vec!["ok".to_owned()],
            Err(_) => {
                TOKENS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&key);
                vec!["again".to_owned()]
            }
        };
    }
    let fields = match get(&settings, "grant type").to_ascii_lowercase().as_str() {
        "client credentials" => vec![("grant_type", "client_credentials".to_owned())],
        "password" => vec![
            ("grant_type", "password".to_owned()),
            ("username", get(&settings, "username").to_owned()),
            ("password", get(&settings, "password").to_owned()),
        ],
        "" => return failed(&id, "it has no Grant Type".to_owned()),
        "authorization code" | "device authorization" => {
            return failed(&id, "its sign-in begins with %http-auth-begin".to_owned());
        }
        other => return failed(&id, format!("the Grant Type {other} is not known")),
    };
    match obtain(&key, &settings, fields) {
        Ok(()) => vec!["ok".to_owned()],
        Err(reason) => failed(&id, reason),
    }
}

/// How long a sign-in in the browser, or on another device, is waited for.
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

/// What a sign-in is waiting for, by the auth's key.
enum Waiting {
    Browser {
        listener: TcpListener,
        state: String,
        verifier: String,
        redirect: String,
    },
    Device {
        code: String,
        interval: u64,
    },
}

static WAITING: Mutex<BTreeMap<String, Waiting>> = Mutex::new(BTreeMap::new());

fn random_text() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| "no random bytes for the sign-in".to_owned())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// PKCE's S256 challenge of a verifier (RFC 7636).
fn challenge(verifier: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest.as_ref())
}

/// The verifier and the challenge's method of `PKCE`: `true`, or an object with
/// `Code Challenge Method` (`Plain` or `SHA-256`) and `Code Verifier`; none without it.
fn pkce(setting: &str) -> Result<Option<(String, &'static str)>, String> {
    match setting.trim() {
        "" | "false" => Ok(None),
        "true" => Ok(Some((random_text()?, "S256"))),
        object => {
            let json: Value = serde_json::from_str(object)
                .map_err(|_| "PKCE is true, false or an object".to_owned())?;
            let field = |name: &str| {
                json.as_object()
                    .and_then(|fields| {
                        fields
                            .iter()
                            .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    })
                    .and_then(|(_, value)| value.as_str())
                    .unwrap_or("")
                    .to_owned()
            };
            let verifier = match field("Code Verifier") {
                given if given.is_empty() => random_text()?,
                given => given,
            };
            let plain = field("Code Challenge Method").eq_ignore_ascii_case("plain");
            Ok(Some((verifier, if plain { "plain" } else { "S256" })))
        }
    }
}

/// The first step of signing in, which needs no network: "fetch" to ask for a token in a
/// task (by the grant, or by the refresh token kept); "browser" and the address to open, a
/// listener for the answer having been started; "device" to ask for a device's code in a
/// task; or "error" and why.
pub(super) fn begin(
    text: String,
    environment_path: String,
    environment_name: String,
    id: String,
) -> Vec<String> {
    let settings = match config(&text, &environment_path, &environment_name, &id) {
        Ok(settings) => settings,
        Err(reason) => return failed(&id, reason),
    };
    let key = key(&environment_path, &environment_name, &id);
    let refreshable = TOKENS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .is_some_and(|token| !token.refresh.is_empty());
    match get(&settings, "grant type").to_ascii_lowercase().as_str() {
        _ if refreshable => vec!["fetch".to_owned()],
        "device authorization" => vec!["device".to_owned()],
        "authorization code" => match listen(&settings, &key) {
            Ok(address) => vec!["browser".to_owned(), address],
            Err(reason) => failed(&id, reason),
        },
        "implicit" => failed(
            &id,
            "the Implicit grant is not offered: use Authorization Code".to_owned(),
        ),
        _ => vec!["fetch".to_owned()],
    }
}

const ON_THIS_MACHINE: &str = "the sign-in comes back to Vyne: Redirect URL must be http://127.0.0.1:PORT/... or http://localhost:PORT/...";

/// Starts the listener a browser's sign-in comes back to, on this machine, and returns the
/// address to open.
fn listen(settings: &BTreeMap<String, String>, key: &str) -> Result<String, String> {
    let auth_url = get(settings, "auth url");
    if auth_url.is_empty() {
        return Err("it has no Auth URL".to_owned());
    }
    let written = match get(settings, "redirect url") {
        "" => "http://127.0.0.1:0/callback",
        url => url,
    };
    let rest = written.strip_prefix("http://").ok_or(ON_THIS_MACHINE)?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = authority.rsplit_once(':').unwrap_or((authority, "80"));
    if host != "127.0.0.1" && host != "localhost" {
        return Err(ON_THIS_MACHINE.to_owned());
    }
    let port: u16 = port.parse().map_err(|_| ON_THIS_MACHINE.to_owned())?;
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|error| format!("{written} cannot be listened on: {error}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let path = if path.is_empty() { "/" } else { path };
    let redirect = format!("http://{host}:{port}{path}");
    let state = random_text()?;
    let pkce = pkce(get(settings, "pkce"))?;
    let mut query = vec![
        ("response_type", "code".to_owned()),
        ("client_id", get(settings, "client id").to_owned()),
        ("redirect_uri", redirect.clone()),
        ("state", state.clone()),
        ("scope", get(settings, "scope").to_owned()),
    ];
    if let Some((verifier, method)) = &pkce {
        let sent = if *method == "plain" {
            verifier.clone()
        } else {
            challenge(verifier)
        };
        query.push(("code_challenge", sent));
        query.push(("code_challenge_method", (*method).to_owned()));
    }
    let query: Vec<String> = query
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}={}", strict_encoded(value)))
        .collect();
    let joiner = if auth_url.contains('?') { '&' } else { '?' };
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).insert(
        key.to_owned(),
        Waiting::Browser {
            listener,
            state,
            verifier: pkce.map(|(verifier, _)| verifier).unwrap_or_default(),
            redirect,
        },
    );
    Ok(format!("{auth_url}{joiner}{}", query.join("&")))
}

/// In a task, waits for the browser to come back with a code, and trades it for a token:
/// "ok", or "error" and why.
pub(super) fn wait(
    text: String,
    environment_path: String,
    environment_name: String,
    id: String,
) -> Vec<String> {
    if !crate::tasks::on_task() {
        return vec![
            "error".to_owned(),
            "%http-auth-wait waits for the browser: call it in a task".to_owned(),
        ];
    }
    let key = key(&environment_path, &environment_name, &id);
    let waiting = WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key);
    let Some(Waiting::Browser {
        listener,
        state,
        verifier,
        redirect,
    }) = waiting
    else {
        return failed(&id, "no sign-in in the browser was begun".to_owned());
    };
    let code = match receive(&listener, &state) {
        Ok(code) => code,
        Err(reason) => return failed(&id, reason),
    };
    drop(listener);
    let settings = match config(&text, &environment_path, &environment_name, &id) {
        Ok(settings) => settings,
        Err(reason) => return failed(&id, reason),
    };
    let fields = vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code),
        ("redirect_uri", redirect),
        ("code_verifier", verifier),
    ];
    match obtain(&key, &settings, fields) {
        Ok(()) => vec!["ok".to_owned()],
        Err(reason) => failed(&id, reason),
    }
}

/// The code the browser brings back to the listener, its state checked; other requests,
/// such as for an icon, are answered and waited past.
fn receive(listener: &TcpListener, state: &str) -> Result<String, String> {
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let until = Instant::now() + SIGN_IN_WAIT;
    while Instant::now() < until {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut said = Vec::new();
        let mut chunk = [0u8; 2048];
        while !said.windows(4).any(|w| w == b"\r\n\r\n") && said.len() < 16_384 {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => said.extend_from_slice(&chunk[..n]),
            }
        }
        let head = String::from_utf8_lossy(&said).into_owned();
        let target = head.split_whitespace().nth(1).unwrap_or("");
        let query = target.split_once('?').map_or("", |(_, query)| query);
        let field = |name: &str| {
            query.split('&').find_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                (key == name).then(|| percent_decoded(value))
            })
        };
        let (code, error) = (field("code"), field("error"));
        if code.is_none() && error.is_none() {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            continue;
        }
        let page = |words: &str| {
            let body = format!("<!doctype html><title>Vyne</title><p>{words}</p>");
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        if field("state").as_deref() != Some(state) {
            let _ =
                stream.write_all(page("This sign-in is not the one Vyne asked for.").as_bytes());
            return Err("the browser came back with another sign-in's state".to_owned());
        }
        if let Some(error) = error {
            let _ = stream
                .write_all(page("The sign-in was refused. You can close this tab.").as_bytes());
            return Err(error);
        }
        let _ = stream
            .write_all(page("Signed in. You can close this tab and go back to Vyne.").as_bytes());
        return code.ok_or_else(|| "no code came".to_owned());
    }
    Err("no sign-in came back within five minutes".to_owned())
}

/// A field of a query as it was before it was encoded.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |byte: u8| (byte as char).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (
            bytes[at],
            bytes.get(at + 1).copied().and_then(hex),
            bytes.get(at + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (b'+', _, _) => {
                out.push(b' ');
                at += 1;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// In a task, asks the server for a device's code: "code", the code to enter and where to
/// enter it; or "error" and why.
pub(super) fn device_start(
    text: String,
    environment_path: String,
    environment_name: String,
    id: String,
) -> Vec<String> {
    if !crate::tasks::on_task() {
        return vec![
            "error".to_owned(),
            "%http-auth-device-start waits for the network: call it in a task".to_owned(),
        ];
    }
    let settings = match config(&text, &environment_path, &environment_name, &id) {
        Ok(settings) => settings,
        Err(reason) => return failed(&id, reason),
    };
    let json = match post_form(&settings, get(&settings, "device auth url"), Vec::new()) {
        Ok(json) => json,
        Err(reason) => return failed(&id, reason),
    };
    let word = |name: &str| json[name].as_str().unwrap_or("").to_owned();
    let (code, user) = (word("device_code"), word("user_code"));
    let place = word("verification_uri");
    if code.is_empty() || user.is_empty() || place.is_empty() {
        return failed(
            &id,
            "the answer has no device_code, user_code or verification_uri".to_owned(),
        );
    }
    let interval = json["interval"].as_u64().unwrap_or(5).max(1);
    let key = key(&environment_path, &environment_name, &id);
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, Waiting::Device { code, interval });
    vec!["code".to_owned(), user, place]
}

/// In a task, asks for the device's token until it is given, refused or waited for too
/// long: "ok", or "error" and why.
pub(super) fn device_poll(
    text: String,
    environment_path: String,
    environment_name: String,
    id: String,
) -> Vec<String> {
    if !crate::tasks::on_task() {
        return vec![
            "error".to_owned(),
            "%http-auth-device-poll waits for the network: call it in a task".to_owned(),
        ];
    }
    let key = key(&environment_path, &environment_name, &id);
    let waiting = WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key);
    let Some(Waiting::Device { code, mut interval }) = waiting else {
        return failed(&id, "no sign-in on a device was begun".to_owned());
    };
    let settings = match config(&text, &environment_path, &environment_name, &id) {
        Ok(settings) => settings,
        Err(reason) => return failed(&id, reason),
    };
    let until = Instant::now() + SIGN_IN_WAIT;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_secs(interval));
        let fields = vec![
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:device_code".to_owned(),
            ),
            ("device_code", code.clone()),
        ];
        match obtain(&key, &settings, fields) {
            Ok(()) => return vec!["ok".to_owned()],
            Err(reason) if reason.starts_with("authorization_pending") => {}
            Err(reason) if reason.starts_with("slow_down") => interval += 5,
            Err(reason) => return failed(&id, reason),
        }
    }
    failed(&id, "no sign-in came within five minutes".to_owned())
}

/// Forgets every token and every sign-in under way, and says how many tokens there were.
pub(super) fn forget() -> i64 {
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let mut tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let count = tokens.len();
    tokens.clear();
    i64::try_from(count).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_name_an_auth_and_secrets_are_encoded_whole() {
        assert_eq!(reference("$auth.token(\"api\")"), Some(("api", false)));
        assert_eq!(reference("$auth.idToken('api')"), Some(("api", true)));
        assert_eq!(reference("$auth.token()"), None);
        assert_eq!(reference("token"), None);
        assert_eq!(strict_encoded("a%41 b+/~"), "a%2541%20b%2B%2F~");
    }

    #[test]
    fn pkce_follows_rfc_7636_and_codes_come_back_decoded() {
        // RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let given = r#"{"Code Challenge Method": "Plain", "Code Verifier": "v"}"#;
        assert_eq!(pkce(given).unwrap(), Some(("v".to_owned(), "plain")));
        assert_eq!(pkce("false").unwrap(), None);
        assert_eq!(pkce("true").unwrap().unwrap().1, "S256");
        assert_eq!(percent_decoded("a%2Fb+c%é%4"), "a/b c%é%4");
    }

    #[test]
    fn a_token_that_lasts_less_than_a_minute_is_still_used() {
        let key = key("/nowhere/http-client.env.json", "dev", "short");
        let lasts = Duration::from_secs(20);
        TOKENS.lock().unwrap().insert(
            key.clone(),
            Token {
                access: "short-token".to_owned(),
                id: String::new(),
                refresh: String::new(),
                ends: Some(Instant::now() + lasts),
                early: EARLY.min(lasts / 2),
                use_id: false,
            },
        );
        assert_eq!(cached(&key, false).as_deref(), Some("short-token"));
        assert_eq!(cached(&key, true), None);
        TOKENS.lock().unwrap().remove(&key);
    }
}
