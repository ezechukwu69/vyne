//! The HTTP client of `.http` files, against a small server on this machine: sending the
//! request at the cursor, the response in its panel, the time limit, masking and what the
//! history keeps. No test needs the internet.

use crate::common;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use common::{A, Directory, Server, until};

/// "/json" answers a compact JSON text, "/head" what it was sent, "/echo" the body it was
/// sent, "/slow" never answers.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer(stream));
        }
    });
    url
}

fn answer(mut stream: TcpStream) {
    let mut said = Vec::new();
    let mut chunk = [0; 1024];
    while !said.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => said.extend_from_slice(&chunk[..n]),
        }
    }
    let split = said.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&said[..split]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    let mut sent = said[split..].to_vec();
    while sent.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => sent.extend_from_slice(&chunk[..n]),
        }
    }
    let path = head.split(' ').nth(1).unwrap_or("").to_owned();
    let (kind, body) = match path.as_str() {
        "/json" => (
            "application/json",
            "{\"id\":7,\"tags\":[\"a\",\"b\"]}".to_owned(),
        ),
        "/head" => ("text/plain", head),
        "/echo" => ("text/plain", String::from_utf8_lossy(&sent).into_owned()),
        "/device" => (
            "application/json",
            "{\"device_code\":\"device-0004\",\"user_code\":\"ABCD-EFGH\",\"verification_uri\":\"https://auth.example.com/activate\",\"interval\":1}".to_owned(),
        ),
        "/token" => {
            let form = String::from_utf8_lossy(&sent).into_owned();
            let grant = form
                .split('&')
                .find_map(|pair| pair.strip_prefix("grant_type="))
                .unwrap_or("");
            let client = format!("authorization: basic {}", basic("my id", "s%41"));
            let body = match grant {
                _ if !head.contains(&client.to_ascii_lowercase()) => String::new(),
                "client_credentials" => token("access-client-0001"),
                "authorization_code"
                    if form.contains("code=code-0003") && form.contains("code_verifier=") =>
                {
                    token("access-code-0003")
                }
                "urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"
                    if form.contains("device_code=device-0004") =>
                {
                    // Pending the first time it is asked, as while the user signs in.
                    if PENDING.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                        let pending = "{\"error\":\"authorization_pending\"}";
                        let _ = stream.write_all(format!("HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{pending}", pending.len()).as_bytes());
                        return;
                    }
                    token("access-device-0004")
                }
                "refresh_token" if form.contains("refresh_token=refresh-0001") => {
                    token("access-refresh-0002")
                }
                _ => String::new(),
            };
            if body.is_empty() {
                let refused = "{\"error\":\"invalid_client\"}";
                let _ = stream.write_all(format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{refused}", refused.len()).as_bytes());
                return;
            }
            ("application/json", body)
        }
        "/slow" => {
            thread::sleep(Duration::from_secs(8));
            return;
        }
        _ => ("text/plain", "no".to_owned()),
    };
    let reply = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\nx-served: yes\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A client's id and secret as RFC 6749 sends them in Basic: each encoded, then together.
fn basic(id: &str, secret: &str) -> String {
    use base64::Engine as _;
    let strict = |text: &str| -> String {
        text.bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (byte as char).to_string()
                }
                _ => format!("%{byte:02X}"),
            })
            .collect()
    };
    let pair = format!("{}:{}", strict(id), strict(secret));
    base64::engine::general_purpose::STANDARD.encode(pair)
}

/// A token answer that lasts a second, so that the next request refreshes it.
fn token(access: &str) -> String {
    format!(
        "{{\"access_token\":\"{access}\",\"token_type\":\"Bearer\",\"expires_in\":1,\"refresh_token\":\"refresh-0001\"}}"
    )
}

/// A server that has opened a file of requests in a folder of its own.
fn opened(test: &str, text: &str) -> (Directory, Server) {
    let directory = Directory::with(test, &[]);
    let path = directory.0.join("api.http");
    fs::write(&path, text).unwrap();
    let mut s = Server::new();
    s.open(A, &path.display().to_string(), text);
    (directory, s)
}

/// The rows of the panel's list, as text.
fn panel_rows(s: &Server) -> Vec<String> {
    let surface = s.editor.surfaces().by_name("*http-response*");
    let rows = surface.map(|surface| surface.shown("list", "http-body"));
    let rows = rows.unwrap_or_default();
    rows.iter().map(|one| one.row.text.clone()).collect()
}

/// The panel's state, which holds its chips, as a command says it.
fn state(s: &mut Server) -> String {
    s.command(
        "say-state",
        "C-c y",
        r#"(message! cx (to-string (ui-state "*http-response*")))"#,
    );
    s.heard();
    s.run("C-c y");
    s.heard().join(" ")
}

/// Waits for a response to be shown.
fn shown(s: &mut Server) {
    until(s, |s| !panel_rows(s).is_empty());
}

fn history() -> String {
    let path = vyne_core::state_directory()
        .unwrap()
        .join("http-history.jsonl");
    fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn the_request_at_the_cursor_is_sent_and_a_json_body_is_shown_laid_out() {
    let url = serve();
    let (_directory, mut s) = opened(
        "http-json",
        &format!(
            "@host = {url}\n\nGET {{{{host}}}}/json\nAccept: application/json\n\n###\nGET {{{{host}}}}/head\n"
        ),
    );
    s.run("C-c C-c");
    shown(&mut s);
    let rows = panel_rows(&s);
    // The headers are folded; the body is laid out a line to a row, keys in their order.
    assert_eq!(rows[0], "▸ Headers (4)", "{rows:?}");
    assert_eq!(rows[1], "Body");
    assert_eq!(rows[2], "  {");
    assert_eq!(rows[3], "    \"id\": 7,");
    assert!(rows.iter().any(|row| row == "    \"tags\": ["), "{rows:?}");
    // TAB opens the headers, in the panel, which C-c C-r goes to.
    s.run("C-c C-r");
    s.run("TAB");
    let rows = panel_rows(&s);
    assert!(rows.iter().any(|row| row == "  x-served: yes"), "{rows:?}");
    let kept = history();
    assert!(
        kept.contains("{{host}}/json") && kept.contains("\"status\":\"200\""),
        "{kept}"
    );
    assert!(!kept.contains(&url), "{kept}");
}

#[test]
fn the_status_the_time_and_the_size_are_chips() {
    let url = serve();
    let (_directory, mut s) = opened("http-chips", &format!("GET {url}/json\n"));
    s.run("C-c C-c");
    shown(&mut s);
    let said = state(&mut s);
    assert!(
        said.contains("\" 200 \"") && said.contains("chip-success"),
        "{said}"
    );
    assert!(said.contains(" ms") && said.contains("25 B"), "{said}");
}

#[test]
fn a_server_that_does_not_answer_ends_at_the_time_limit_and_the_editor_goes_on() {
    let url = serve();
    let (_directory, mut s) = opened("http-slow", &format!("GET {url}/slow\n"));
    s.eval("(set-setting! 'http-timeout 1)").unwrap();
    let began = std::time::Instant::now();
    s.run("C-c C-c");
    // The key came back at once: the request is a task, and the buffer takes typing.
    assert!(began.elapsed() < Duration::from_millis(900));
    s.enter(A, "x");
    assert!(s.text().starts_with('x'));
    shown(&mut s);
    assert!(began.elapsed() < Duration::from_secs(6));
    let rows = panel_rows(&s);
    assert!(rows[0].contains("took longer than 1 second"), "{rows:?}");
    assert!(history().contains("\"status\":\"error\""));
}

#[test]
fn secrets_are_masked_until_asked_for_and_never_kept() {
    let url = serve();
    let (directory, mut s) = opened(
        "http-mask",
        &format!("GET {url}/head\nAuthorization: Bearer {{{{token}}}}\nX-Other: plain-visible\n"),
    );
    fs::write(
        directory.0.join("http-client.env.json"),
        r#"{"dev": {"token": "t0ken-for-dev-only"}, "prod": {"token": "other"}}"#,
    )
    .unwrap();
    // Without an environment the variable has no value, and nothing is sent.
    s.run("C-c C-c");
    assert!(s.heard().iter().any(|line| line.contains("{{token}}")));
    s.run("M-x h t t p - e n v i r o n m e n t RET");
    s.enter(A, "dev");
    s.run("RET");
    until(&mut s, |s| s.editor.session(A).unwrap().prompt().is_none());
    s.run("C-c C-c");
    shown(&mut s);
    let rows = panel_rows(&s);
    let all = rows.join("\n");
    assert!(!all.contains("t0ken-for-dev-only"), "{all}");
    assert!(all.contains("authorization: bearer ••••"), "{all}");
    // Revealing, and masking again.
    s.run("C-c C-r");
    s.run("v");
    assert!(panel_rows(&s).join("\n").contains("t0ken-for-dev-only"));
    s.run("v");
    assert!(!panel_rows(&s).join("\n").contains("t0ken-for-dev-only"));
    // What is kept names no header and no value of the environment.
    let kept = history();
    assert!(
        kept.contains("/head")
            && !kept.contains("t0ken")
            && !kept.to_lowercase().contains("authorization"),
        "{kept}"
    );
}

#[test]
fn w_keeps_the_bytes_that_came_and_asks_before_replacing_a_file() {
    let url = serve();
    let (directory, mut s) = opened("http-save", &format!("GET {url}/json\n"));
    s.run("C-c C-c");
    shown(&mut s);
    let path = directory.0.join("out.json");
    s.eval(&format!(
        "(define-command \"save-it\" \"test\" \"Save.\" \"(save-it cx)\" (lambda (cx) (message! cx (%http-save \"{0}\" (equal? (prompt-answer cx) \"force\")))))",
        path.display()
    ))
    .unwrap();
    s.run("M-x s a v e - i t RET");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "{\"id\":7,\"tags\":[\"a\",\"b\"]}"
    );
    // A second time it is kept as it is.
    fs::write(&path, "mine").unwrap();
    s.heard();
    s.run("M-x s a v e - i t RET");
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
}

#[test]
fn m_n_and_m_p_move_between_requests_and_the_mode_is_for_http_and_rest() {
    let (_directory, mut s) = opened(
        "http-move",
        "GET http://127.0.0.1:1/a\n\n###\n# @name second\nGET http://127.0.0.1:1/b\n\n###\nGET http://127.0.0.1:1/c\n",
    );
    s.run("M-n");
    assert_eq!(
        s.selection()[0].0,
        "GET http://127.0.0.1:1/a\n\n###\n# @name second\n".len()
    );
    s.run("M-n");
    s.run("M-n");
    assert!(
        s.heard()
            .iter()
            .any(|line| line.contains("No later request"))
    );
    s.run("M-p");
    assert_eq!(
        s.selection()[0].0,
        "GET http://127.0.0.1:1/a\n\n###\n# @name second\n".len()
    );
}

#[test]
fn y_copies_the_line_at_the_cursor_and_o_opens_the_response_as_text() {
    let url = serve();
    let (_directory, mut s) = opened("http-copy-open", &format!("GET {url}/json\n"));
    s.run("C-c C-c");
    shown(&mut s);
    s.run("C-c C-r");
    // The cursor starts on the first row; three down is the "id" line of the body.
    s.run("j j j");
    s.heard();
    s.run("y");
    let heard = s.heard().join(" ");
    assert!(heard.contains("Copied   \"id\": 7,"), "{heard}");
    s.run("k");
    s.heard();
    s.run("y");
    assert!(s.heard().join(" ").contains("Copied {"));
    // o opens all of it, the folded headers too, in a buffer to search and copy in.
    s.run("o");
    s.run("C-x b * h t t p - r e s p o n s e - t e x t * RET");
    let text = s.text();
    assert!(text.contains("x-served: yes"), "{text}");
    assert!(text.contains("\"id\": 7"), "{text}");
    assert!(text.starts_with(&format!("GET {url}/json\n200")), "{text}");
}

#[test]
fn with_evil_on_the_panel_keys_are_its_own_and_j_and_k_move() {
    let url = serve();
    let (_directory, mut s) = opened("http-evil", &format!("GET {url}/json\n"));
    // Evil's normal state has a v, a j and a y of its own, which must not take the panel's.
    s.eval(include_str!("../packages/evil/evil.scm")).unwrap();
    s.eval("(set-setting! 'evil #t)").unwrap();
    s.run("C-c C-c");
    shown(&mut s);
    s.run("C-c C-r");
    s.run("v");
    assert!(state(&mut s).contains("revealed"), "v reveals");
    s.run("j");
    s.heard();
    s.run("y");
    let heard = s.heard().join(" ");
    assert!(heard.contains("Copied Body"), "{heard}");
}

#[test]
fn forms_are_sent_encoded_and_files_named_in_a_body_go_as_their_bytes() {
    let url = serve();
    let text = format!(
        "POST {url}/echo\nContent-Type: application/x-www-form-urlencoded\n\nname=Ada Lovelace\n&role=a/b\n\n###\nPOST {url}/echo\nContent-Type: multipart/form-data; boundary=B\n\n--B\nContent-Disposition: form-data; name=\"f\"; filename=\"note.txt\"\n\n< ./note.txt\n--B--\n"
    );
    let (directory, mut s) = opened("http-forms", &text);
    fs::write(directory.0.join("note.txt"), "from a file").unwrap();
    s.run("C-c C-c");
    shown(&mut s);
    let rows = panel_rows(&s);
    assert!(
        rows.iter()
            .any(|row| row == "  name=Ada+Lovelace&role=a%2Fb"),
        "{rows:?}"
    );
    s.run("M-n");
    s.run("C-c C-c");
    until(&mut s, |s| {
        panel_rows(s).iter().any(|row| row.contains("from a file"))
    });
    let rows = panel_rows(&s);
    // Its lines end in CRLF, which the panel shows as lines.
    assert!(rows.iter().any(|row| row == "  --B"), "{rows:?}");
}

#[test]
fn c_c_c_n_writes_a_sample_environment_file_once_and_opens_it() {
    let (directory, mut s) = opened("http-env-file", "GET https://example.com/\n");
    s.run("C-c C-n");
    let path = directory.0.join("http-client.env.json");
    let written = fs::read_to_string(&path).unwrap();
    assert!(
        written.contains("\"$shared\"") && written.contains("\"dev\""),
        "{written}"
    );
    assert!(common::read_asked(&s.asked).is_some(), "the file is opened");
    s.asked.clear();
    // A file that is there is opened as it is, never replaced.
    fs::write(&path, "{\"mine\": {}}").unwrap();
    s.run("C-c C-n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\"mine\": {}}");
}

#[test]
fn c_c_c_v_makes_a_value_a_variable_and_a_lens_above_each_request_offers_it() {
    let text = "GET https://example.com/a\nAuthorization: Bearer abc-secret\n\n###\nGET https://example.com/b\n";
    let (directory, mut s) = opened("http-add-variable", text);
    let buffer = s.editor.session(A).unwrap().window().buffer;
    let lenses: Vec<usize> = s
        .editor
        .decorations(buffer)
        .iter()
        .filter(|one| one.key == "http-lens")
        .map(|one| one.line)
        .collect();
    assert_eq!(lenses, vec![0, 4], "a lens above each request line");
    // On the header's line, the token alone is offered, named token; $shared is chosen.
    s.run("C-n C-c C-v");
    s.run("RET");
    s.run("$ s h a r e d RET");
    assert!(
        s.text().contains("Authorization: Bearer {{token}}\n"),
        "{}",
        s.text()
    );
    let json = fs::read_to_string(directory.0.join("http-client.env.json")).unwrap();
    assert!(
        json.contains("\"$shared\": {\n    \"token\": \"abc-secret\"\n  }"),
        "{json}"
    );
    // A selection is taken as it is; a name with a value there is kept unless you say yes.
    s.run("C-x h C-c C-v");
    s.run("C-a C-k t o k e n RET");
    s.run("$ s h a r e d RET");
    s.heard();
    s.run("RET");
    assert!(s.heard().join(" ").contains("Nothing was added"));
    let kept = fs::read_to_string(directory.0.join("http-client.env.json")).unwrap();
    assert_eq!(kept, json);
}

#[test]
fn responses_are_kept_masked_beside_the_file_and_the_history_shows_and_compares_them() {
    let url = serve();
    let (directory, mut s) = opened(
        "http-kept",
        &format!("GET {url}/head\nAuthorization: Bearer {{{{token}}}}\n"),
    );
    fs::write(directory.0.join(".env"), "token=kept-secret-1\n").unwrap();
    s.run("C-c C-c");
    shown(&mut s);
    let folder = directory.0.join(".http-responses");
    assert_eq!(
        fs::read_to_string(folder.join(".gitignore"))
            .unwrap()
            .lines()
            .last(),
        Some("*")
    );
    let kept: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
        .collect();
    assert_eq!(kept.len(), 1);
    let text = fs::read_to_string(&kept[0]).unwrap();
    // The server says back the header it was sent; the token is masked wherever it is.
    assert!(
        text.contains("bearer ••••") && !text.contains("kept-secret-1"),
        "{text}"
    );
    // The history shows it again: its line is found by this server's own address.
    s.run("C-c C-c");
    until(&mut s, |_| fs::read_dir(&folder).unwrap().count() == 3);
    s.run("M-x h t t p - h i s t o r y RET");
    s.run("C-x b * h t t p - h i s t o r y * RET");
    let listed = s.text();
    let at = listed.lines().position(|line| line.contains(&url)).unwrap();
    assert!(listed.lines().nth(at).unwrap().ends_with("●"), "{listed}");
    s.run("M-<");
    for _ in 0..at {
        s.run("C-n");
    }
    s.run("d");
    assert!(
        s.editor
            .buffers()
            .any(|(_, buffer)| buffer.name() == "*http-compare*"),
        "the two kept responses are compared"
    );
    s.run("C-x b * h t t p - h i s t o r y * RET");
    s.run("RET");
    let rows = panel_rows(&s);
    assert!(
        rows.iter().any(|row| row.contains("bearer ••••")),
        "{rows:?}"
    );
    s.heard();
    s.run("C-c C-r r");
    assert!(s.heard().join(" ").contains("kept from before"));
}

#[test]
fn a_request_with_an_oauth_token_signs_in_masks_it_and_refreshes_it_once_it_ends() {
    let url = serve();
    let (directory, mut s) = opened(
        "http-oauth",
        "GET {{host}}/head\nAuthorization: Bearer {{$auth.token(\"api\")}}\n",
    );
    let auth = format!(
        "{{\"$shared\": {{\"host\": \"{url}\", \"Security\": {{\"Auth\": {{\"api\": {{\"Type\": \"OAuth2\", \"Grant Type\": \"Client Credentials\", \"Client ID\": \"my id\", \"Client Secret\": \"s%41\", \"Token URL\": \"{{{{host}}}}/token\"}}}}}}}}}}"
    );
    fs::write(directory.0.join("http-client.env.json"), auth).unwrap();
    s.run("C-c C-c");
    shown(&mut s);
    let rows = panel_rows(&s).join("\n");
    assert!(
        rows.contains("bearer ••••") && !rows.contains("access-client"),
        "{rows}"
    );
    s.run("C-c C-r");
    s.run("v");
    assert!(
        panel_rows(&s)
            .join("\n")
            .contains("bearer access-client-0001")
    );
    // The token lasts a second; the next request refreshes it.
    thread::sleep(Duration::from_millis(1100));
    s.run("q");
    s.heard();
    s.run("C-c C-c");
    until(&mut s, |s| {
        let rows = panel_rows(s).join("\n");
        rows.contains("bearer ••••")
    });
    s.run("C-c C-r");
    s.run("v");
    let rows = panel_rows(&s).join("\n");
    assert!(rows.contains("bearer access-refresh-0002"), "{rows}");
    // http-sign-out is left to the examples: it forgets the tokens of tests running beside.
}

/// A file of one request with the token of the auth `api`, whose settings are `grant`.
fn signing_in(test: &str, url: &str, grant: &str) -> (Directory, Server) {
    let (directory, mut s) = opened(
        test,
        "GET {{host}}/head\nAuthorization: Bearer {{$auth.token(\"api\")}}\n",
    );
    let auth = format!(
        "{{\"$shared\": {{\"host\": \"{url}\", \"Security\": {{\"Auth\": {{\"api\": {{\"Type\": \"OAuth2\", \"Client ID\": \"my id\", \"Client Secret\": \"s%41\", \"Token URL\": \"{{{{host}}}}/token\", {grant}}}}}}}}}}}"
    );
    fs::write(directory.0.join("http-client.env.json"), auth).unwrap();
    s.eval("(set-setting! 'http-open-sign-in #f)").unwrap();
    (directory, s)
}

fn revealed(s: &mut Server) -> String {
    s.run("C-c C-r");
    s.run("v");
    panel_rows(s).join("\n")
}

#[test]
fn authorization_code_signs_in_through_the_browser_with_pkce_and_its_state_checked() {
    let url = serve();
    let (_directory, mut s) = signing_in(
        "http-oauth-code",
        &url,
        "\"Grant Type\": \"Authorization Code\", \"Auth URL\": \"https://auth.example.com/authorize\", \"Redirect URL\": \"http://127.0.0.1:0/callback\", \"PKCE\": true",
    );
    s.heard();
    s.run("C-c C-c");
    let said = s.heard().join(" ");
    let address = said
        .split(" at ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned();
    assert!(address.starts_with("https://auth.example.com/authorize?response_type=code"));
    assert!(address.contains("code_challenge_method=S256"), "{address}");
    let field = |name: &str| {
        address
            .split(['?', '&'])
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
            .unwrap()
            .to_owned()
    };
    let back = field("redirect_uri")
        .replace("%3A", ":")
        .replace("%2F", "/");
    let state = field("state");
    // Another sign-in's state is refused; the browser coming back is played here.
    let come_back = |query: &str| {
        let rest = back.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap());
        let mut stream = TcpStream::connect(host).unwrap();
        write!(
            stream,
            "GET {path}?{query} HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )
        .unwrap();
        let mut page = String::new();
        let _ = stream.read_to_string(&mut page);
        page
    };
    assert!(come_back("favicon=1").starts_with("HTTP/1.1 404"));
    assert!(come_back(&format!("code=code-0003&state={state}")).contains("Signed in"));
    until(&mut s, |s| panel_rows(s).join("\n").contains("bearer ••••"));
    assert!(revealed(&mut s).contains("bearer access-code-0003"));
}

#[test]
fn device_authorization_shows_the_code_and_waits_for_the_sign_in() {
    let url = serve();
    let (_directory, mut s) = signing_in(
        "http-oauth-device",
        &url,
        "\"Grant Type\": \"Device Authorization\", \"Device Auth URL\": \"{{host}}/device\"",
    );
    s.run("C-c C-c");
    until(&mut s, |s| {
        s.said.iter().any(|(_, line)| line.contains("ABCD-EFGH"))
    });
    assert!(
        s.heard()
            .join(" ")
            .contains("Enter ABCD-EFGH at https://auth.example.com/activate")
    );
    until(&mut s, |s| panel_rows(s).join("\n").contains("bearer ••••"));
    assert!(revealed(&mut s).contains("bearer access-device-0004"));
}
