//! The HTTP client of `.http` and `.rest` files: reading the requests, filling in their
//! variables, sending one, and what is kept of it. What is drawn and asked is
//! `http-client.scm`'s. The sending is `http.rs`'s, so its limits hold (https, or http to
//! this machine). See `docs/site/http-client.md`.

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, Hasher};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::http::{self, Options};

mod auth;

const METHODS: [&str; 8] = [
    "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "TRACE",
];
/// Headers whose values are never shown, kept, or written to the history.
const PRIVATE: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
];
/// The shortest value of an environment that is masked wherever it appears: a shorter one
/// would hide a letter in every sentence.
const MASKED_FROM: usize = 4;
const HISTORY_LINES: usize = 500;
const MASK: &str = "••••";

/// What `http-environment-file` writes when there is no `http-client.env.json`: values that
/// may be kept in Git. Secrets go in `.env` files, which most projects leave out of it.
const ENVIRONMENT_SAMPLE: &str = r#"{
  "$shared": {
    "apiVersion": "v1"
  },
  "dev": {
    "host": "http://127.0.0.1:8080"
  },
  "prod": {
    "host": "https://api.example.com"
  }
}
"#;

/// The bytes of the last response, for `w`.
static LAST: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// One request of a file, as it is written.
#[derive(Debug, PartialEq)]
struct Request {
    name: String,
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
    /// The lines the request's block covers, and the one with its request line (from 0).
    first: usize,
    last: usize,
    at: usize,
}

fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('#') || line.starts_with("//")
}

/// `@name = value`, as the name and the value.
fn variable(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start().strip_prefix('@')?;
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| (name, value.trim()))
}

/// The name a `# @name req` comment gives.
fn name_comment(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let line = line
        .strip_prefix('#')
        .or_else(|| line.strip_prefix("//"))?
        .trim_start();
    line.strip_prefix("@name")?.split_whitespace().next()
}

/// The requests of a text, and its file variables.
fn read(text: &str) -> (Vec<Request>, BTreeMap<String, String>) {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks: Vec<(usize, usize, String)> = Vec::new();
    let mut begin = 0;
    let mut title = String::new();
    for (at, line) in lines.iter().enumerate() {
        if line.starts_with("###") {
            blocks.push((begin, at, std::mem::take(&mut title)));
            begin = at + 1;
            title = line.trim_start_matches('#').trim().to_owned();
        }
    }
    blocks.push((begin, lines.len(), title));
    let mut found = Vec::new();
    let mut variables = BTreeMap::new();
    for (first, end, title) in blocks {
        let mut name = title;
        let mut cursor = first;
        let mut start = None;
        while cursor < end {
            let line = lines[cursor];
            if let Some(named) = name_comment(line) {
                name = named.to_owned();
            } else if let Some((key, value)) = variable(line) {
                variables.insert(key.to_owned(), value.to_owned());
            } else if !line.trim().is_empty() && !is_comment(line) {
                start = Some(cursor);
                break;
            }
            cursor += 1;
        }
        let Some(at) = start else { continue };
        // The URL is the rest of the line but for an `HTTP/1.1` at its end, so that a
        // `{{$processEnv NAME}}` or `{{$randomInt 1 9}}` in it keeps its space.
        let line = lines[at].trim();
        let first_word = line.split_whitespace().next().unwrap_or("");
        let (method, rest) = if METHODS.contains(&first_word) {
            (first_word.to_owned(), line[first_word.len()..].trim_start())
        } else {
            ("GET".to_owned(), line)
        };
        let rest = match rest.rsplit_once(char::is_whitespace) {
            Some((url, version)) if version.starts_with("HTTP/") => url.trim_end(),
            _ => rest,
        };
        let mut url = rest.to_owned();
        let mut cursor = at + 1;
        // A query carried over on lines that begin with a space and a ? or &.
        while cursor < end {
            let line = lines[cursor];
            let trimmed = line.trim();
            if line.starts_with([' ', '\t'])
                && (trimmed.starts_with('?') || trimmed.starts_with('&'))
            {
                url.push_str(trimmed);
                cursor += 1;
            } else {
                break;
            }
        }
        let mut headers = Vec::new();
        while cursor < end && !lines[cursor].trim().is_empty() {
            let line = lines[cursor];
            if !is_comment(line)
                && let Some((key, value)) = line.split_once(':')
            {
                headers.push((key.trim().to_owned(), value.trim().to_owned()));
            }
            cursor += 1;
        }
        let body = lines[(cursor + 1).min(end)..end].join("\n");
        found.push(Request {
            name,
            method,
            url,
            headers,
            body: body.trim_end().to_owned(),
            first,
            last: end.saturating_sub(1).max(first),
            at,
        });
    }
    (found, variables)
}

/// The variables of a dotenv file: `NAME=value` lines, perhaps after `export`, with `#`
/// comments; a value in quotes keeps what is inside them, one without ends at ` #`.
fn dotenv(text: &str) -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.starts_with('#') || name.contains(char::is_whitespace) {
            continue;
        }
        let value = value.trim();
        let quoted = ['"', '\''].into_iter().find_map(|quote| {
            let inner = value.strip_prefix(quote)?;
            Some(&inner[..inner.find(quote)?])
        });
        let value = quoted.unwrap_or_else(|| value.split(" #").next().unwrap_or("").trim_end());
        variables.insert(name.to_owned(), value.to_owned());
    }
    variables
}

/// The `.env` files beside the JSON file of a path: `.env`, which every environment has,
/// and `.env.NAME`, the environment `NAME`.
fn dotenv_path(path: &str, name: &str) -> Option<std::path::PathBuf> {
    let directory = Path::new(path).parent()?;
    Some(directory.join(if name.is_empty() {
        ".env".to_owned()
    } else {
        format!(".env.{name}")
    }))
}

/// Templates of a project's `.env`, which hold no values to send.
const DOTENV_TEMPLATES: [&str; 4] = ["example", "sample", "template", "dist"];

/// The environments of a file next to the text: its names, and the variables of one. The
/// more particular wins: `$shared` of `http-client.env.json`, then `.env`, then the
/// environment in the JSON, then `.env.NAME`.
fn environment(path: &str, name: &str) -> Result<BTreeMap<String, String>, String> {
    let mut variables = BTreeMap::new();
    if path.is_empty() {
        return Ok(variables);
    }
    if !name.is_empty() && !environment_names(path).iter().any(|known| known == name) {
        return Err(format!(
            "the environment {name} is not in http-client.env.json or a .env.{name} beside it"
        ));
    }
    let mut object = serde_json::Map::new();
    if Path::new(path).exists() {
        let text = std::fs::read_to_string(path).map_err(|_| format!("{path} cannot be read"))?;
        let value: Value =
            serde_json::from_str(&text).map_err(|error| format!("{path} is not JSON: {error}"))?;
        let Value::Object(read) = value else {
            return Err("the environment file is not an object".to_owned());
        };
        object = read;
    }
    let json = |key: &str, variables: &mut BTreeMap<String, String>| {
        let Some(Value::Object(chosen)) = object.get(key) else {
            return;
        };
        for (variable, value) in chosen {
            match value {
                Value::String(text) => variables.insert(variable.clone(), text.clone()),
                Value::Number(number) => variables.insert(variable.clone(), number.to_string()),
                Value::Bool(flag) => variables.insert(variable.clone(), flag.to_string()),
                _ => None,
            };
        }
    };
    let file = |name: &str, variables: &mut BTreeMap<String, String>| {
        if let Some(text) =
            dotenv_path(path, name).and_then(|file| std::fs::read_to_string(file).ok())
        {
            variables.extend(dotenv(&text));
        }
    };
    json("$shared", &mut variables);
    file("", &mut variables);
    if !name.is_empty() {
        json(name, &mut variables);
        file(name, &mut variables);
    }
    Ok(variables)
}

/// The environments that can be chosen: those of `http-client.env.json` and of each
/// `.env.NAME` beside it, but for templates such as `.env.example`.
fn environment_names(path: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    if let Ok(Value::Object(object)) = std::fs::read_to_string(path)
        .map_err(|_| ())
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|_| ()))
    {
        names.extend(
            object
                .keys()
                .filter(|key| key.as_str() != "$shared")
                .cloned(),
        );
    }
    if let Some(entries) = Path::new(path)
        .parent()
        .and_then(|directory| std::fs::read_dir(directory).ok())
    {
        for entry in entries.flatten() {
            let file = entry.file_name();
            if let Some(name) = file.to_str().and_then(|file| file.strip_prefix(".env."))
                && !name.is_empty()
                && !DOTENV_TEMPLATES.contains(&name)
            {
                names.insert(name.to_owned());
            }
        }
    }
    names.into_iter().collect()
}

fn random() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos()),
    );
    hasher.finish()
}

fn uuid() -> String {
    let (a, b) = (random(), random());
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_be_bytes());
    bytes[8..].copy_from_slice(&b.to_be_bytes());
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn dynamic(words: &str) -> Option<String> {
    let mut parts = words.split_whitespace();
    match parts.next()? {
        "$timestamp" => Some(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs())
                .to_string(),
        ),
        "$uuid" | "$guid" => Some(uuid()),
        "$randomInt" => {
            let low: u64 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let high: u64 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1000);
            let span = high.saturating_sub(low).max(1);
            Some((low + random() % span).to_string())
        }
        _ => None,
    }
}

/// The name of a variable of Vyne's own environment that `{{$processEnv NAME}}` (VS Code)
/// or `{{$env.NAME}}` (JetBrains) asks for.
fn process_variable(words: &str) -> Option<&str> {
    let name = match words.strip_prefix("$env.") {
        Some(name) => name,
        None => words.strip_prefix("$processEnv")?.trim(),
    };
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

struct Scope<'a> {
    file: &'a BTreeMap<String, String>,
    environment: &'a BTreeMap<String, String>,
    /// The environment file and name whose `Security.Auth` a `$auth.token` names; none
    /// where a token cannot be used, as in the settings of an auth.
    auth: Option<(&'a str, &'a str)>,
}

impl Scope<'_> {
    fn fill(
        &self,
        text: &str,
        secrets: &mut BTreeSet<String>,
        depth: usize,
    ) -> Result<String, String> {
        if depth > 8 {
            return Err("the variables refer to each other in a circle".to_owned());
        }
        let mut out = String::new();
        let mut rest = text;
        while let Some(open) = rest.find("{{") {
            let Some(length) = rest[open + 2..].find("}}") else {
                break;
            };
            out.push_str(&rest[..open]);
            let name = rest[open + 2..open + 2 + length].trim();
            let value = if let Some((id, id_token)) = auth::reference(name) {
                let (path, environment) = self
                    .auth
                    .ok_or_else(|| format!("{{{{{name}}}}} cannot be used here"))?;
                let token = auth::cached(&auth::key(path, environment, id), id_token)
                    .ok_or_else(|| format!("{}{id}", auth::NEEDS_SIGN_IN))?;
                secrets.insert(token.clone());
                token
            } else if let Some(variable) = process_variable(name) {
                // shortcut: no `$processEnv %name` indirection; add it if someone asks.
                let value = std::env::var(variable)
                    .map_err(|_| format!("the environment variable {variable} is not set"))?;
                if value.chars().count() >= MASKED_FROM {
                    secrets.insert(value.clone());
                }
                value
            } else if let Some(made) = dynamic(name) {
                made
            } else if let Some(value) = self.file.get(name) {
                self.fill(value, secrets, depth + 1)?
            } else if let Some(value) = self.environment.get(name) {
                let value = self.fill(value, secrets, depth + 1)?;
                if value.chars().count() >= MASKED_FROM {
                    secrets.insert(value.clone());
                }
                value
            } else {
                return Err(format!("the variable {{{{{name}}}}} has no value"));
            };
            out.push_str(&value);
            rest = &rest[open + 2 + length + 2..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

/// The request whose block holds a line, filled in. Rows: the name, method, URL, body and
/// URL as written; the headers' names and values one after another; the secrets.
fn resolve(
    text: &str,
    line: i64,
    environment_path: &str,
    environment_name: &str,
) -> Result<Vec<Vec<String>>, String> {
    let (requests, file) = read(text);
    let line = usize::try_from(line).unwrap_or(0);
    let request = requests
        .iter()
        .find(|request| request.first <= line && line <= request.last)
        .ok_or("No request here")?;
    let environment = environment(environment_path, environment_name)?;
    let scope = Scope {
        file: &file,
        environment: &environment,
        auth: Some((environment_path, environment_name)),
    };
    let mut secrets = BTreeSet::new();
    let url = scope.fill(&request.url, &mut secrets, 0)?;
    let body = scope.fill(&request.body, &mut secrets, 0)?;
    let mut headers = Vec::new();
    for (name, value) in &request.headers {
        let value = scope.fill(value, &mut secrets, 0)?;
        if PRIVATE.contains(&name.to_ascii_lowercase().as_str()) {
            secrets.insert(value.clone());
            if let Some(token) = value.split_whitespace().last() {
                secrets.insert(token.to_owned());
            }
        }
        headers.push(name.clone());
        headers.push(value);
    }
    secrets.retain(|secret| secret.chars().count() >= MASKED_FROM);
    Ok(vec![
        vec![
            request.name.clone(),
            request.method.clone(),
            url,
            body,
            request.url.clone(),
        ],
        headers,
        secrets.into_iter().collect(),
    ])
}

/// Text with every secret replaced by dots, the longest first.
fn mask(text: &str, secrets: &[String]) -> String {
    let mut ordered: Vec<&String> = secrets.iter().filter(|secret| !secret.is_empty()).collect();
    ordered.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    let mut text = text.to_owned();
    for secret in ordered {
        text = text.replace(secret.as_str(), MASK);
    }
    text
}

/// A JSON text laid out two spaces to a level, its keys in the order they came in; any
/// other text as it is.
fn pretty(text: &str) -> String {
    if serde_json::from_str::<Value>(text).is_err() {
        return text.to_owned();
    }
    let mut out = String::new();
    let (mut depth, mut inside, mut escaped) = (0usize, false, false);
    let mut chars = text.trim().chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    while let Some(c) = chars.next() {
        if inside {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                inside = false;
            }
            continue;
        }
        match c {
            '"' => {
                inside = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                let close = if c == '{' { '}' } else { ']' };
                if chars.peek().is_some_and(|next| next.is_whitespace()) {
                    while chars.peek().is_some_and(|next| next.is_whitespace()) {
                        chars.next();
                    }
                }
                if chars.peek() == Some(&close) {
                    out.push(chars.next().unwrap_or(close));
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn curl(method: &str, url: &str, headers: &[String], body: &str) -> String {
    let mut parts = vec!["curl".to_owned()];
    if method != "GET" {
        parts.push(format!("-X {method}"));
    }
    parts.push(quote(url));
    for pair in headers.chunks(2) {
        if let [name, value] = pair {
            parts.push(format!("-H {}", quote(&format!("{name}: {value}"))));
        }
    }
    if !body.is_empty() {
        parts.push(format!("--data-raw {}", quote(body)));
    }
    parts.join(" \\\n  ")
}

fn is_private(name: &str) -> bool {
    PRIVATE.contains(&name.to_ascii_lowercase().as_str())
}

/// Sends a request, in a task. The answer, as strings: "ok", the status, the milliseconds,
/// the size in bytes, "json", "text" or "binary", the body as it is shown, and then each
/// header's name and value.
fn send(
    method: String,
    url: String,
    headers: Vec<String>,
    body: String,
    timeout: i64,
    base: String,
) -> Result<Vec<String>, String> {
    if !crate::tasks::on_task() {
        return Err("%http-send waits for the network: call it in a task".to_owned());
    }
    let pairs: Vec<(String, String)> = headers
        .chunks(2)
        .filter_map(|pair| match pair {
            [name, value] => Some((name.clone(), value.clone())),
            _ => None,
        })
        .collect();
    let options = Options {
        timeout: Duration::from_secs(timeout.clamp(1, 120) as u64),
        ..Options::default()
    };
    let bytes = match body_bytes(&pairs, &body, Path::new(&base)) {
        Ok(bytes) => bytes,
        Err(reason) => return Ok(vec!["error".to_owned(), reason]),
    };
    let began = Instant::now();
    let reply = match http::request(&method, &url, &pairs, &bytes, options) {
        Ok(reply) => reply,
        // Said in words, whatever the library calls it.
        Err(reason) if reason.contains("timeout") || reason.contains("time limit") => {
            let seconds = options.timeout.as_secs();
            let unit = if seconds == 1 { "second" } else { "seconds" };
            return Ok(vec![
                "error".to_owned(),
                format!("the request took longer than {seconds} {unit}"),
            ]);
        }
        Err(reason) => return Ok(vec!["error".to_owned(), reason]),
    };
    let milliseconds = began.elapsed().as_millis();
    let size = reply.body.len();
    let (kind, shown) = match std::str::from_utf8(&reply.body) {
        Ok(text) if serde_json::from_str::<Value>(text).is_ok() => ("json", pretty(text)),
        Ok(text) => ("text", text.replace("\r\n", "\n")),
        Err(_) => ("binary", String::new()),
    };
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = reply.body;
    let mut out = vec![
        "ok".to_owned(),
        reply.status.to_string(),
        milliseconds.to_string(),
        size.to_string(),
        kind.to_owned(),
        shown,
    ];
    for (name, value) in reply.headers {
        out.push(name);
        out.push(value);
    }
    Ok(out)
}

/// Writes the sample environment file at a path unless one is there: "created", "exists",
/// or why it could not be written.
fn create_environment(path: String) -> Result<String, String> {
    let target = Path::new(&path);
    if target.exists() {
        return Ok("exists".to_owned());
    }
    std::fs::write(target, ENVIRONMENT_SAMPLE).map_or_else(
        |error| Ok(format!("{path} was not written: {error}")),
        |()| Ok("created".to_owned()),
    )
}

/// Where a variable can be added beside a file of requests, as rows: what the prompt shows,
/// the file, and the environment of the JSON file ("" for a `.env` file).
fn variable_targets(path: &str) -> Vec<Vec<String>> {
    let Some(directory) = Path::new(path).parent() else {
        return Vec::new();
    };
    let row = |label: String, file: &Path, section: &str| {
        vec![label, file.display().to_string(), section.to_owned()]
    };
    let mut rows = vec![row(
        ".env, in every environment".to_owned(),
        &directory.join(".env"),
        "",
    )];
    let names = environment_names(path);
    for name in &names {
        rows.push(row(
            format!(".env.{name}"),
            &directory.join(format!(".env.{name}")),
            "",
        ));
    }
    let json = Path::new(path);
    rows.push(row(
        "$shared of http-client.env.json".to_owned(),
        json,
        "$shared",
    ));
    let mut in_json: Vec<String> = Vec::new();
    if let Ok(Value::Object(object)) = std::fs::read_to_string(json)
        .map_err(|_| ())
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|_| ()))
    {
        in_json.extend(
            object
                .keys()
                .filter(|key| key.as_str() != "$shared")
                .cloned(),
        );
    }
    for name in in_json {
        rows.push(row(format!("{name} of http-client.env.json"), json, &name));
    }
    rows
}

/// The entries of the JSON object whose `{` is at `open`: each key, and where its value begins
/// and ends (from after the `:` to before the `,` or `}`); and where its `}` is. The text is
/// JSON already, checked before, so it is only walked.
fn json_entries(text: &str, open: usize) -> (Vec<(String, usize, usize)>, usize) {
    let bytes = text.as_bytes();
    let mut entries = Vec::new();
    let (mut depth, mut at) = (0usize, open);
    let mut key: Option<String> = None;
    let mut value_start = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                let mut end = at + 1;
                while end < bytes.len() && bytes[end] != b'"' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                let end = end.min(bytes.len() - 1);
                if depth == 1 && key.is_none() && value_start <= at {
                    key = serde_json::from_str(&text[at..=end]).ok();
                }
                at = end;
            }
            b':' if depth == 1 => value_start = at + 1,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(key) = key.take() {
                        entries.push((key, value_start, at));
                    }
                    return (entries, at);
                }
            }
            b',' if depth == 1 => {
                if let Some(key) = key.take() {
                    entries.push((key, value_start, at));
                }
            }
            _ => {}
        }
        at += 1;
    }
    (entries, bytes.len())
}

/// Text with an entry added at the end of the object from `open` to `close`, on a line of its
/// own with that indent.
fn insert_entry(text: &str, open: usize, close: usize, entry: &str, indent: &str) -> String {
    let before = text[..close].trim_end();
    let empty = before.len() == open + 1;
    let comma = if empty { "" } else { "," };
    let tail = if empty {
        format!("\n{}", &indent[2..])
    } else {
        text[before.len()..close].to_owned()
    };
    format!("{before}{comma}\n{indent}{entry}{tail}{}", &text[close..])
}

/// The value a line of a file of requests offers to be made a variable, with no selection: a
/// header's (a token's alone after `Bearer` or `Basic`) or an `@name = value`'s. Its start and
/// end in the line's bytes, and a name to suggest; or nothing.
fn value_on_line(line: &str) -> Vec<String> {
    let found =
        |start: usize, end: usize, name: String| vec![start.to_string(), end.to_string(), name];
    let trimmed = line.trim_end();
    if let Some((name, value)) = variable(trimmed) {
        let start = trimmed.len() - value.len();
        return found(start, trimmed.len(), name.to_owned());
    }
    let Some((name, value)) = trimmed.split_once(':') else {
        return Vec::new();
    };
    let first = name.split_whitespace().next().unwrap_or("");
    if name.trim().is_empty() || name.contains(char::is_whitespace) || METHODS.contains(&first) {
        return Vec::new();
    }
    let mut start = name.len() + 1 + (value.len() - value.trim_start().len());
    let mut suggested = name.trim().to_ascii_lowercase().replace('-', "_");
    for scheme in ["Bearer ", "Basic "] {
        if trimmed[start..].starts_with(scheme) {
            start += scheme.len();
            suggested = "token".to_owned();
        }
    }
    if start >= trimmed.len() || trimmed[start..].starts_with("{{") {
        return Vec::new();
    }
    found(start, trimmed.len(), suggested)
}

/// A `.env` value as it is written: in quotes when it has a space, a `#` or a quote.
fn dotenv_value(value: &str) -> String {
    if value.contains([' ', '#', '"', '\'', '\t']) {
        let quote = if value.contains('"') { '\'' } else { '"' };
        format!("{quote}{value}{quote}")
    } else {
        value.to_owned()
    }
}

/// Sets a variable in a `.env` file (section "") or an environment of the JSON file, making
/// either if it is not there: "done", "exists" if it has a value and `force` is false, or
/// why it could not be written. A JSON file is written again laid out, its keys in order.
fn set_variable(file: String, section: String, name: String, value: String, force: bool) -> String {
    let path = Path::new(&file);
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let written = if section.is_empty() {
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let at = lines.iter().position(|line| {
            let line = line.trim_start();
            let line = line.strip_prefix("export ").unwrap_or(line);
            line.split_once('=')
                .is_some_and(|(key, _)| key.trim() == name)
        });
        let line = format!("{name}={}", dotenv_value(&value));
        match at {
            Some(_) if !force => return "exists".to_owned(),
            Some(at) => lines[at] = line,
            None => lines.push(line),
        }
        lines.join("\n") + "\n"
    } else {
        if !text.trim().is_empty()
            && !matches!(serde_json::from_str::<Value>(&text), Ok(Value::Object(_)))
        {
            return format!("{file} is not a JSON object, so nothing was added");
        }
        let text = if text.trim().is_empty() {
            "{\n}\n".to_owned()
        } else {
            text
        };
        let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
        let top = text.find('{').unwrap_or(0);
        let (entries, close) = json_entries(&text, top);
        match entries.iter().find(|entry| entry.0 == section) {
            None => insert_entry(
                &text,
                top,
                close,
                &format!(
                    "{}: {{\n    {}: {}\n  }}",
                    quoted(&section),
                    quoted(&name),
                    quoted(&value)
                ),
                "  ",
            ),
            Some(&(_, start, end)) => {
                if !text[start..end].trim_start().starts_with('{') {
                    return format!("{section} in {file} is not an object, so nothing was added");
                }
                let open = start + text[start..].find('{').unwrap_or(0);
                let (variables, inner) = json_entries(&text, open);
                match variables.iter().find(|entry| entry.0 == name) {
                    Some(_) if !force => return "exists".to_owned(),
                    Some(&(_, value_start, value_end)) => {
                        let old = &text[value_start..value_end];
                        let lead = old.len() - old.trim_start().len();
                        let trail = old.len() - old.trim_end().len();
                        format!(
                            "{}{}{}",
                            &text[..value_start + lead],
                            quoted(&value),
                            &text[value_end - trail..]
                        )
                    }
                    None => insert_entry(
                        &text,
                        open,
                        inner,
                        &format!("{}: {}", quoted(&name), quoted(&value)),
                        "    ",
                    ),
                }
            }
        }
    };
    match std::fs::write(path, written) {
        Ok(()) => "done".to_owned(),
        Err(error) => format!("{file} was not written: {error}"),
    }
}

/// The value of a header, by its name in any case.
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// A form's key or value as `application/x-www-form-urlencoded` writes it. A `%` is kept,
/// so that what is written encoded already is sent as it is.
fn form_encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'*' | b'%' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The bytes a body is sent as. A line `< ./file` is the file's bytes, read from beside the
/// .http file; a multipart form's lines end in CRLF, as the format wants; a urlencoded
/// form's lines are one, each key and value encoded.
fn body_bytes(headers: &[(String, String)], body: &str, base: &Path) -> Result<Vec<u8>, String> {
    let kind = header(headers, "content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    if kind.starts_with("application/x-www-form-urlencoded") {
        let joined: String = body.lines().map(str::trim).collect();
        let pairs: Vec<String> = joined
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| match pair.split_once('=') {
                Some((key, value)) => format!("{}={}", form_encoded(key), form_encoded(value)),
                None => form_encoded(pair),
            })
            .collect();
        return Ok(pairs.join("&").into_bytes());
    }
    let multipart = kind.starts_with("multipart/");
    if !multipart && !body.lines().any(|line| line.starts_with("< ")) {
        return Ok(body.as_bytes().to_vec());
    }
    let end: &[u8] = if multipart { b"\r\n" } else { b"\n" };
    let mut out = Vec::new();
    for (n, line) in body.lines().enumerate() {
        if n > 0 {
            out.extend_from_slice(end);
        }
        match line.strip_prefix("< ") {
            Some(file) => {
                let path = base.join(file.trim());
                let bytes = std::fs::read(&path)
                    .map_err(|_| format!("{} cannot be read to send", path.display()))?;
                out.extend_from_slice(&bytes);
            }
            None => out.extend_from_slice(line.as_bytes()),
        }
    }
    if multipart {
        out.extend_from_slice(end);
    }
    Ok(out)
}

/// Writes the last response's bytes to a file, and says what was done; a file that is
/// there is kept, and "exists" said, unless `force`.
fn save(path: String, force: bool) -> String {
    let target = Path::new(&path);
    if target.exists() && !force {
        return "exists".to_owned();
    }
    let bytes = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match std::fs::write(target, &bytes) {
        Ok(()) => format!("Saved {} bytes to {path}", bytes.len()),
        Err(error) => format!("{path} was not written: {error}"),
    }
}

/// The folder beside a file of requests where its responses are kept, with a `.gitignore`
/// of its own so that Git leaves it out.
const KEPT_FOLDER: &str = ".http-responses";
/// How many responses a folder keeps, the oldest going first, and how much of a body each.
const KEPT_MOST: usize = 200;
const KEPT_BODY_BYTES: usize = 2_000_000;

/// Keeps a response beside its file, masked: `fields` are the directory, the file, the line,
/// the name, method, URL as written, status, milliseconds, size, kind and body as shown;
/// `headers` names and values one after another. Returns the kept file, or "" if none was
/// written.
fn keep(fields: Vec<String>, headers: Vec<String>, secrets: Vec<String>) -> String {
    let [
        directory,
        file,
        line,
        name,
        method,
        written,
        status,
        ms,
        size,
        kind,
        body,
    ] = <[String; 11]>::try_from(fields).unwrap_or_else(|_| Default::default());
    if directory.is_empty() {
        return String::new();
    }
    let folder = Path::new(&directory).join(KEPT_FOLDER);
    if std::fs::create_dir_all(&folder).is_err() {
        return String::new();
    }
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        let _ = std::fs::write(
            &ignore,
            "# Responses Vyne keeps of the .http files here.\n*\n",
        );
    }
    let headers: Vec<Value> = headers
        .chunks(2)
        .filter_map(|pair| match pair {
            [key, _] if is_private(key) => Some(serde_json::json!([key, MASK])),
            [key, value] => Some(serde_json::json!([key, mask(value, &secrets)])),
            _ => None,
        })
        .collect();
    let mut body = mask(&body, &secrets);
    if body.len() > KEPT_BODY_BYTES {
        let mut end = KEPT_BODY_BYTES;
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        body.truncate(end);
        body.push_str("\n... the rest was not kept\n");
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let slug: String = (if name.is_empty() { &method } else { &name })
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = folder.join(format!(
        "{}-{:03}-{slug}.{status}.json",
        now.as_secs(),
        now.subsec_millis()
    ));
    let entry = serde_json::json!({
        "at": now.as_secs(), "file": file, "line": line, "name": name, "method": method,
        "written": mask(&written, &secrets), "status": status, "ms": ms, "size": size,
        "kind": kind, "headers": headers, "body": body,
    });
    let text = serde_json::to_string_pretty(&entry).unwrap_or_default();
    if std::fs::write(&path, text + "\n").is_err() {
        return String::new();
    }
    prune_kept(&folder);
    path.display().to_string()
}

/// Leaves the newest `KEPT_MOST` responses of a folder; their names begin with the time.
fn prune_kept(folder: &Path) {
    let mut kept: Vec<_> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
                .collect()
        })
        .unwrap_or_default();
    kept.sort();
    for old in kept.iter().take(kept.len().saturating_sub(KEPT_MOST)) {
        let _ = std::fs::remove_file(old);
    }
}

/// A kept response: its name, method, URL as written, file and line, then as `%http-send`
/// gives a new one: "ok", the status, milliseconds, size, kind and body, and the headers'
/// names and values. An empty list if it is gone or cannot be read.
fn kept(path: String) -> Vec<String> {
    let Ok(Value::Object(entry)) = std::fs::read_to_string(&path)
        .map_err(|_| ())
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|_| ()))
    else {
        return Vec::new();
    };
    let word = |key: &str| match entry.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    let mut out: Vec<String> = ["name", "method", "written", "file", "line"]
        .into_iter()
        .map(word)
        .collect();
    out.push("ok".to_owned());
    out.extend(
        ["status", "ms", "size", "kind", "body"]
            .into_iter()
            .map(word),
    );
    if let Some(Value::Array(headers)) = entry.get("headers") {
        for pair in headers {
            if let Some([Value::String(key), Value::String(value)]) =
                pair.as_array().map(Vec::as_slice)
            {
                out.push(key.clone());
                out.push(value.clone());
            }
        }
    }
    out
}

fn history_file() -> Option<std::path::PathBuf> {
    vyne_core::state_directory().map(|directory| directory.join("http-history.jsonl"))
}

/// Keeps a request in the history: what it was and what came, never a header, a body, a
/// query, or a variable's value (the URL is as the file wrote it).
#[allow(clippy::too_many_arguments)]
fn remember(
    name: &str,
    method: &str,
    url: &str,
    status: &str,
    ms: &str,
    file: &str,
    line: i64,
    kept: &str,
) {
    let Some(path) = history_file() else { return };
    let url = url.split('?').next().unwrap_or(url);
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let entry = serde_json::json!({
        "at": at, "name": name, "method": method, "url": url,
        "status": status, "ms": ms, "file": file, "line": line, "kept": kept,
    });
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    lines.push(entry.to_string());
    let from = lines.len().saturating_sub(HISTORY_LINES);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, lines[from..].join("\n") + "\n");
}

/// The history, newest first, as rows of how long ago, name, method, URL, status,
/// milliseconds, file, line and the response kept ("" for none).
fn history() -> Vec<Vec<String>> {
    let Some(path) = history_file() else {
        return Vec::new();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|entry| {
            let word = |key: &str| match &entry[key] {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            let at = entry["at"].as_u64().unwrap_or(0);
            vec![
                vyne_core::age_text(Duration::from_secs(now.saturating_sub(at))),
                word("name"),
                word("method"),
                word("url"),
                word("status"),
                word("ms"),
                word("file"),
                word("line"),
                entry["kept"].as_str().unwrap_or("").to_owned(),
            ]
        })
        .collect()
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%http-requests", |text: String| {
        read(&text)
            .0
            .into_iter()
            .map(|request| {
                [
                    request.name,
                    request.method,
                    request.url,
                    request.first.to_string(),
                    request.last.to_string(),
                    request.at.to_string(),
                ]
                .to_vec()
            })
            .collect::<Vec<_>>()
    });
    engine.register_fn("%http-resolve", resolve_for_scheme);
    engine.register_fn("%http-environments", |path: String| {
        environment_names(&path)
    });
    engine.register_fn("%http-send", send);
    engine.register_fn("%http-create-environment", create_environment);
    engine.register_fn("%http-variable-targets", |path: String| {
        variable_targets(&path)
    });
    engine.register_fn("%http-set-variable", set_variable);
    engine.register_fn("%http-value-on-line", |line: String| value_on_line(&line));
    engine.register_fn("%http-variable-name?", |name: String| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    });
    engine.register_fn("%http-mask", |text: String, secrets: Vec<String>| {
        mask(&text, &secrets)
    });
    engine.register_fn("%http-private-header?", |name: String| is_private(&name));
    engine.register_fn(
        "%http-curl",
        |method: String, url: String, headers: Vec<String>, body: String| {
            curl(&method, &url, &headers, &body)
        },
    );
    engine.register_fn("%http-save", save);
    engine.register_fn(
        "%http-remember!",
        |name: String,
         method: String,
         url: String,
         status: String,
         ms: String,
         file: String,
         line: i64,
         kept: String| {
            remember(&name, &method, &url, &status, &ms, &file, line, &kept);
        },
    );
    engine.register_fn("%http-history", history);
    engine.register_fn("%http-keep!", keep);
    engine.register_fn("%http-kept", kept);
    engine.register_fn("%http-auth-begin", auth::begin);
    engine.register_fn("%http-auth-fetch", auth::fetch);
    engine.register_fn("%http-auth-wait", auth::wait);
    engine.register_fn("%http-auth-device-start", auth::device_start);
    engine.register_fn("%http-auth-device-poll", auth::device_poll);
    engine.register_fn("%http-auth-forget", auth::forget);
}

/// As [`resolve`], with a failure as the one row `error` and the reason, which Scheme says
/// as it is: an error raised there would carry the interpreter's own words too.
fn resolve_for_scheme(
    text: String,
    line: i64,
    environment_path: String,
    environment_name: String,
) -> Vec<Vec<String>> {
    resolve(&text, line, &environment_path, &environment_name)
        .unwrap_or_else(|reason| vec![vec!["error".to_owned(), reason]])
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "@host = http://127.0.0.1:1\n@id = 7\n\n### list\n# @name all\nGET {{host}}/users\n  ?page={{id}}\nAccept: application/json\n\n###\nPOST {{host}}/users HTTP/1.1\nAuthorization: Bearer {{token}}\nContent-Type: application/json\n\n{\"id\": \"{{$uuid}}\"}\n\n";

    #[test]
    fn requests_are_split_at_the_marks_with_names_methods_and_bodies() {
        let (requests, variables) = read(FILE);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].name, "all");
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].url, "{{host}}/users?page={{id}}");
        assert_eq!(
            requests[0].headers,
            vec![("Accept".into(), "application/json".into())]
        );
        assert_eq!(requests[1].method, "POST");
        assert_eq!(requests[1].url, "{{host}}/users");
        assert_eq!(requests[1].body, "{\"id\": \"{{$uuid}}\"}");
        assert_eq!(
            variables.get("host").map(String::as_str),
            Some("http://127.0.0.1:1")
        );
        // The variables sit above the first mark, in a block with no request of its own.
        assert_eq!(requests[0].first, 4);
    }

    #[test]
    fn variables_the_environment_and_generated_values_are_filled_in() {
        let directory = std::env::temp_dir().join(format!("vyne-http-env-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("http-client.env.json");
        std::fs::write(
            &path,
            r#"{"$shared": {"token": "shared-secret"}, "dev": {"token": "dev-secret-1"}, "prod": {"token": "prod-secret"}}"#,
        )
        .unwrap();
        let path = path.to_str().unwrap();
        assert_eq!(environment_names(path), vec!["dev", "prod"]);
        let rows = resolve(FILE, 12, path, "dev").unwrap();
        assert_eq!(rows[0][2], "http://127.0.0.1:1/users");
        assert_eq!(
            rows[1],
            vec![
                "Authorization",
                "Bearer dev-secret-1",
                "Content-Type",
                "application/json"
            ]
        );
        assert!(rows[0][3].starts_with("{\"id\": \"") && rows[0][3].len() == 8 + 36 + 2);
        assert!(rows[2].contains(&"dev-secret-1".to_owned()));
        assert!(rows[2].contains(&"Bearer dev-secret-1".to_owned()));
        // Another environment, another value; and none at all is an error that names it.
        assert_eq!(
            resolve(FILE, 12, path, "prod").unwrap()[1][1],
            "Bearer prod-secret"
        );
        let none = resolve(FILE, 12, "", "").unwrap_err();
        assert!(none.contains("{{token}}"), "{none}");
        assert!(
            resolve(FILE, 12, path, "staging")
                .unwrap_err()
                .contains("staging")
        );
        // File variables fill the first request, and its query.
        assert_eq!(
            resolve(FILE, 5, "", "").unwrap()[0][2],
            "http://127.0.0.1:1/users?page=7"
        );
        assert!(resolve(FILE, 99, "", "").is_err());
    }

    #[test]
    fn dotenv_files_are_environments_and_win_over_the_json() {
        assert_eq!(
            dotenv(
                "# c\nexport A=1\nB = \"two # not a comment\"\nC='x'\nD=four # comment\nbad line\n"
            ),
            BTreeMap::from([
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two # not a comment".to_owned()),
                ("C".to_owned(), "x".to_owned()),
                ("D".to_owned(), "four".to_owned()),
            ])
        );
        let directory =
            std::env::temp_dir().join(format!("vyne-http-dotenv-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join(".env"),
            "token=shared-token\nhost=http://127.0.0.1:1\n",
        )
        .unwrap();
        std::fs::write(directory.join(".env.dev"), "token=dev-token\n").unwrap();
        std::fs::write(directory.join(".env.example"), "token=\n").unwrap();
        // No JSON file at all: the .env files alone are the environments.
        let path = directory.join("http-client.env.json");
        let path = path.to_str().unwrap();
        assert_eq!(environment_names(path), vec!["dev"]);
        let file = "GET {{host}}/\nAuthorization: Bearer {{token}}\n";
        assert_eq!(
            resolve(file, 0, path, "").unwrap()[1][1],
            "Bearer shared-token"
        );
        let rows = resolve(file, 0, path, "dev").unwrap();
        assert_eq!(rows[1][1], "Bearer dev-token");
        assert!(rows[2].contains(&"dev-token".to_owned()));
        assert!(resolve(file, 0, path, "example").is_err());
        // With a JSON file, its environments are offered too, and the more particular wins.
        std::fs::write(
            path,
            r#"{"prod": {"token": "json-prod"}, "dev": {"token": "json-dev"}}"#,
        )
        .unwrap();
        assert_eq!(environment_names(path), vec!["dev", "prod"]);
        assert_eq!(
            resolve(file, 0, path, "dev").unwrap()[1][1],
            "Bearer dev-token"
        );
        assert_eq!(
            resolve(file, 0, path, "prod").unwrap()[1][1],
            "Bearer json-prod"
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn variables_of_the_process_are_filled_in_masked_and_named_when_missing() {
        assert_eq!(process_variable("$processEnv TOKEN"), Some("TOKEN"));
        assert_eq!(process_variable("$env.TOKEN"), Some("TOKEN"));
        assert_eq!(process_variable("$processEnv"), None);
        assert_eq!(process_variable("$uuid"), None);
        let path = std::env::var("PATH").unwrap();
        let file = "GET https://example.com/{{$processEnv PATH}}\nX-Path: {{$env.PATH}}\n";
        let rows = resolve(file, 0, "", "").unwrap();
        assert_eq!(rows[0][2], format!("https://example.com/{path}"));
        assert_eq!(rows[1], vec!["X-Path".to_owned(), path.clone()]);
        assert!(rows[2].contains(&path));
        let missing = "GET https://example.com/{{$env.VYNE_NO_SUCH_VARIABLE}}\n";
        let error = resolve(missing, 0, "", "").unwrap_err();
        assert!(error.contains("VYNE_NO_SUCH_VARIABLE"), "{error}");
    }

    #[test]
    fn forms_and_files_are_sent_as_their_formats_want() {
        let form = [(
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        )];
        assert_eq!(
            body_bytes(
                &form,
                "name=Ada Lovelace\n&note=a+b/c\n&done=50%25",
                Path::new("/")
            )
            .unwrap(),
            b"name=Ada+Lovelace&note=a%2Bb%2Fc&done=50%25".to_vec()
        );
        let directory = std::env::temp_dir().join(format!("vyne-http-body-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("data.bin"), [0u8, 159, 146, 150]).unwrap();
        let multipart = [(
            "content-type".to_owned(),
            "multipart/form-data; boundary=B".to_owned(),
        )];
        let body = "--B\nContent-Disposition: form-data; name=\"a\"\n\none\n--B\nContent-Disposition: form-data; name=\"f\"; filename=\"data.bin\"\n\n< ./data.bin\n--B--";
        let mut wanted = b"--B\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\none\r\n--B\r\nContent-Disposition: form-data; name=\"f\"; filename=\"data.bin\"\r\n\r\n".to_vec();
        wanted.extend_from_slice(&[0, 159, 146, 150]);
        wanted.extend_from_slice(b"\r\n--B--\r\n");
        assert_eq!(body_bytes(&multipart, body, &directory).unwrap(), wanted);
        // A body that is only a file is its bytes; one that names a missing file says so.
        assert_eq!(
            body_bytes(&[], "< data.bin", &directory).unwrap(),
            vec![0, 159, 146, 150]
        );
        assert!(
            body_bytes(&[], "< gone.json", &directory)
                .unwrap_err()
                .contains("gone.json")
        );
        assert_eq!(
            body_bytes(&[], "{\"a\": 1}", &directory).unwrap(),
            b"{\"a\": 1}".to_vec()
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_variable_added_beside_an_auth_goes_in_the_section_and_the_auth_is_no_variable() {
        let directory =
            std::env::temp_dir().join(format!("vyne-http-auth-set-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let json = directory.join("http-client.env.json");
        let auth = "{\n  \"dev\": {\n    \"Security\": {\n      \"Auth\": {\n        \"api\": {\"Type\": \"OAuth2\", \"Grant Type\": \"Client Credentials\"}\n      }\n    }\n  }\n}\n";
        std::fs::write(&json, auth).unwrap();
        let path = json.display().to_string();
        let set = set_variable(path.clone(), "dev".into(), "host".into(), "h".into(), false);
        assert_eq!(set, "done");
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
        assert_eq!(written["dev"]["host"], "h", "{written}");
        assert_eq!(written["dev"]["Security"]["Auth"]["api"]["Type"], "OAuth2");
        let variables = environment(&path, "dev").unwrap();
        assert_eq!(variables.keys().collect::<Vec<_>>(), ["host"]);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn variables_are_added_to_dotenv_and_json_files_and_kept_unless_forced() {
        let directory = std::env::temp_dir().join(format!("vyne-http-set-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let json = directory.join("http-client.env.json");
        let dev = directory.join(".env.dev");
        std::fs::write(&dev, "# mine\nhost=x\n").unwrap();
        let file = |path: &Path| path.display().to_string();
        let set = |path: &Path, section: &str, name: &str, value: &str, force: bool| {
            set_variable(
                file(path),
                section.to_owned(),
                name.to_owned(),
                value.to_owned(),
                force,
            )
        };
        assert_eq!(set(&dev, "", "token", "a b#c", false), "done");
        assert_eq!(set(&dev, "", "host", "y", false), "exists");
        assert_eq!(set(&dev, "", "host", "y", true), "done");
        let text = std::fs::read_to_string(&dev).unwrap();
        assert_eq!(text, "# mine\nhost=y\ntoken=\"a b#c\"\n");
        assert_eq!(dotenv(&text)["token"], "a b#c");
        // The JSON file is made, and its keys keep their order.
        assert_eq!(set(&json, "dev", "z", "1", false), "done");
        assert_eq!(set(&json, "$shared", "a", "2", false), "done");
        assert_eq!(set(&json, "dev", "z", "3", false), "exists");
        let written = std::fs::read_to_string(&json).unwrap();
        assert_eq!(
            written,
            "{\n  \"dev\": {\n    \"z\": \"1\"\n  },\n  \"$shared\": {\n    \"a\": \"2\"\n  }\n}\n"
        );
        assert_eq!(set(&json, "dev", "z", "q\"r", true), "done");
        assert_eq!(set(&json, "dev", "y", "4", false), "done");
        let written = std::fs::read_to_string(&json).unwrap();
        assert_eq!(
            written,
            "{\n  \"dev\": {\n    \"z\": \"q\\\"r\",\n    \"y\": \"4\"\n  },\n  \"$shared\": {\n    \"a\": \"2\"\n  }\n}\n"
        );

        let labels: Vec<String> = variable_targets(&file(&json))
            .into_iter()
            .map(|row| row[0].clone())
            .collect();
        assert_eq!(
            labels,
            vec![
                ".env, in every environment",
                ".env.dev",
                "$shared of http-client.env.json",
                "dev of http-client.env.json"
            ]
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_line_offers_its_header_or_variable_value() {
        assert_eq!(
            value_on_line("Authorization: Bearer abc.def"),
            vec!["22", "29", "token"]
        );
        assert_eq!(
            value_on_line("X-Api-Key: k1"),
            vec!["11", "13", "x_api_key"]
        );
        assert_eq!(value_on_line("@host = http://a:1"), vec!["8", "18", "host"]);
        assert!(value_on_line("GET https://a/b").is_empty());
        assert!(value_on_line("Accept: {{kind}}").is_empty());
        assert!(value_on_line("").is_empty());
    }

    #[test]
    fn generated_values_look_as_they_should() {
        assert!(dynamic("$timestamp").unwrap().parse::<u64>().unwrap() > 1_700_000_000);
        let id = dynamic("$uuid").unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4');
        assert_ne!(id, dynamic("$uuid").unwrap());
        let n: u64 = dynamic("$randomInt 5 8").unwrap().parse().unwrap();
        assert!((5..8).contains(&n));
        assert!(dynamic("$nothing").is_none());
    }

    #[test]
    fn secrets_are_masked_and_json_is_laid_out() {
        let secrets = vec!["abcd1234".to_owned(), "abcd".to_owned()];
        assert_eq!(
            mask("Bearer abcd1234 and abcd", &secrets),
            "Bearer •••• and ••••"
        );
        assert_eq!(
            pretty("{\"b\":1,\"a\":[1,{}],\"s\":\"x, y\"}"),
            "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    {}\n  ],\n  \"s\": \"x, y\"\n}"
        );
        assert_eq!(pretty("not json"), "not json");
        assert!(
            curl("POST", "http://a/b", &["X".into(), "it's".into()], "{}")
                .contains("-H 'X: it'\\''s'")
        );
    }
}
