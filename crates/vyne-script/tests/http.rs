//! `http-request` and `http-request!` (H1), against a small server on this machine.
//! No test needs the internet.

use crate::common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use common::*;

/// A server that answers by path, on a port of its own: "/hello" says hi, "/echo" says
/// what it was sent, "/big" sends 100 KB, "/slow" never answers, "/redirect" sends the
/// client to a plain http URL elsewhere.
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
    let end = loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => said.extend_from_slice(&chunk[..n]),
        }
        if let Some(at) = said.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&said[..end]).to_ascii_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .and_then(|n| n.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while said.len() < end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => said.extend_from_slice(&chunk[..n]),
        }
    }
    let body = &said[end..end + length];
    let path = head.split(' ').nth(1).unwrap_or("").to_owned();
    let mut reply = |status: &str, extra: &str, body: &[u8]| {
        let head = format!(
            "HTTP/1.1 {status}\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
    };
    match path.as_str() {
        "/hello" => reply("200 OK", "X-Test: yes\r\n", b"hi"),
        "/echo" => reply("200 OK", "", body),
        "/big" => reply("200 OK", "", &[b'a'; 100_000]),
        "/slow" => thread::sleep(Duration::from_secs(8)),
        "/redirect" => reply("302 Found", "Location: http://example.com/\r\n", b""),
        "/head" => reply("200 OK", "", head.as_bytes()),
        // "/away/PORT" sends the client to the same server by another host name.
        away if away.starts_with("/away/") => {
            let to = format!("Location: http://localhost:{}/head\r\n", &away[6..]);
            reply("302 Found", &to, b"")
        }
        _ => reply("404 Not Found", "", b"no"),
    }
}

fn server() -> Server {
    let mut s = Server::new();
    s.define("got", r#"(message! cx (to-string (command-data cx)))"#);
    s
}

/// Runs code as a command's, which has a context.
fn now(s: &mut Server, code: &str) {
    s.command("now", "C-c y", code);
    s.run("C-c y");
}

/// Asks in a task, and returns what the command `got` said of what came to it.
#[track_caller]
fn ask(s: &mut Server, request: &str) -> String {
    s.heard();
    now(
        s,
        &format!(
            r#"(start-task! cx "ask" "got" (lambda ()
                 (with-handler (lambda (e) (list "error" (to-string e)))
                   (let ([r {request}]) (list "ok" (number->string (car r)) (caddr r) (to-string (cadr r)))))))"#
        ),
    );
    let mut heard = s.heard();
    while !heard
        .iter()
        .any(|said: &String| said.contains("\"ok\"") || said.contains("\"error\""))
    {
        let report = s
            .reports
            .recv_timeout(LIMIT)
            .unwrap_or_else(|_| panic!("the task never ends: {request} {heard:?}"));
        s.send(report);
        s.settle();
        heard.extend(s.heard());
    }
    // The task's end may come after what it said; the next waits for the session.
    while s
        .eval("(unless (null? (running-tasks)) (error \"still running\"))")
        .is_err()
    {
        thread::yield_now();
    }
    s.take_reports();
    s.settle();
    heard.join(" ")
}

#[test]
fn get_gives_the_status_headers_and_body() {
    let url = serve();
    let mut s = server();
    let said = ask(
        &mut s,
        &format!(r#"(http-request "GET" "{url}/hello" (list (list "x-a" "b")) "" (hash))"#),
    );
    assert!(said.contains("\"ok\" \"200\" \"hi\""), "{said}");
    assert!(said.contains("x-test"), "{said}");
}

#[test]
fn post_sends_its_body_and_headers_back() {
    let url = serve();
    let mut s = server();
    let said = ask(
        &mut s,
        &format!(r#"(http-request "POST" "{url}/echo" (list) "some body" (hash))"#),
    );
    assert!(said.contains("\"ok\" \"200\" \"some body\""), "{said}");
}

#[test]
fn a_body_over_the_limit_is_refused_not_cut() {
    let url = serve();
    let mut s = server();
    let said = ask(
        &mut s,
        &format!(r#"(http-request "GET" "{url}/big" (list) "" (hash "max-bytes" 1000))"#),
    );
    assert!(
        said.contains("\"error\"") && said.contains("over 1000 bytes"),
        "{said}"
    );
    let said = ask(
        &mut s,
        &format!(r#"(http-request "GET" "{url}/big" (list) "" (hash))"#),
    );
    assert!(said.contains("\"ok\" \"200\""), "{said}");
}

#[test]
fn a_server_that_never_answers_hits_the_time_limit() {
    let url = serve();
    let mut s = server();
    let began = std::time::Instant::now();
    let said = ask(
        &mut s,
        &format!(r#"(http-request "GET" "{url}/slow" (list) "" (hash "timeout" 1))"#),
    );
    assert!(said.contains("\"error\""), "{said}");
    assert!(began.elapsed() < Duration::from_secs(6), "{said}");
}

#[test]
fn a_redirect_to_plain_http_elsewhere_is_refused_unasked() {
    let url = serve();
    let mut s = server();
    let said = ask(
        &mut s,
        &format!(
            r#"(http-request "GET" "{url}/redirect" (list (list "authorization" "Bearer sekrit")) "" (hash))"#
        ),
    );
    assert!(
        said.contains("plain http is only for this machine"),
        "{said}"
    );
    assert!(!said.contains("sekrit"), "{said}");
}

#[test]
fn a_redirect_to_another_host_carries_no_key() {
    let url = serve();
    let port = url.rsplit(':').next().unwrap();
    let mut s = server();
    let headers = r#"(list (list "accept" "text/plain") (list "private-token" "sekrit") (list "authorization" "Bearer sekrit"))"#;
    let said = ask(
        &mut s,
        &format!(r#"(http-request "GET" "{url}/away/{port}" {headers} "" (hash))"#),
    );
    assert!(
        said.contains("\"ok\" \"200\"") && said.contains("accept: text/plain"),
        "{said}"
    );
    assert!(!said.contains("sekrit"), "{said}");
}

#[test]
fn other_urls_and_options_are_refused() {
    let mut s = server();
    for request in [
        r#"(http-request "GET" "file:///etc/passwd" (list) "" (hash))"#,
        r#"(http-request "GET" "http://example.com/" (list) "" (hash))"#,
        r#"(http-request "TRACE" "http://127.0.0.1:9/" (list) "" (hash))"#,
        r#"(http-request "GET" "http://127.0.0.1:9/" (list) "" (hash "timeout" 500))"#,
    ] {
        assert!(ask(&mut s, request).contains("\"error\""), "{request}");
    }
}

#[test]
fn a_command_may_not_wait_for_the_network() {
    let mut s = server();
    let url = serve();
    let said = s
        .eval(&format!(
            r#"(http-request "GET" "{url}/hello" (list) "" (hash))"#
        ))
        .unwrap_err();
    assert!(said.contains("call it in a task"), "{said}");
}

#[test]
fn http_request_bang_runs_its_command_with_the_reply() {
    let url = serve();
    let mut s = server();
    s.heard();
    now(
        &mut s,
        &format!(r#"(http-request! cx "GET" "{url}/hello" (list) "" "got")"#),
    );
    let mut heard = s.heard();
    while !heard.iter().any(|said: &String| said.contains("\"ok\"")) {
        let report = s
            .reports
            .recv_timeout(LIMIT)
            .unwrap_or_else(|_| panic!("the task never ends: {heard:?}"));
        s.send(report);
        s.settle();
        heard.extend(s.heard());
    }
    let said = heard.join(" ");
    assert!(said.contains("\"ok\" \"200\" \"text\" \"hi\""), "{said}");
    assert!(said.contains("\"x-test\" \"yes\""), "{said}");
}
