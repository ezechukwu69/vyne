//! OAuth 2.0 for `.http` files, in the format of JetBrains' HTTP client: an environment of
//! `http-client.env.json` (or `$shared`) has `Security.Auth.<id>`, and a request uses
//! `{{$auth.token("id")}}` or `{{$auth.idToken("id")}}`. Tokens live in memory only, so a
//! new Vyne signs in again; they are masked as secrets. What needs the network runs in a
//! task: `http-client.scm` signs in first and then sends the request again.

use std::collections::{BTreeMap, BTreeSet};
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
        // shortcut: Authorization Code and Device Authorization come in the next change.
        other => return failed(&id, format!("the Grant Type {other} is not offered yet")),
    };
    match obtain(&key, &settings, fields) {
        Ok(()) => vec!["ok".to_owned()],
        Err(reason) => failed(&id, reason),
    }
}

/// Forgets every token, and says how many there were.
pub(super) fn forget() -> i64 {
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
