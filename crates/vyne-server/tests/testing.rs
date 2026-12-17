//! The test runner: a fake runner prints what cargo prints, and the panel shows it.

use crate::common;

use std::fs;

use common::{Directory, TestClient};
use vyne_protocol::{Attach, Capabilities};
use vyne_server::Options;

const FAKE: &str = "echo run >> runs\necho \"args: $@\" >> runs\n\
    echo 'running 2 tests'\necho 'test tests::a ... ok'\necho 'test tests::b ... FAILED'\n\
    echo\necho 'failures:'\necho\necho '---- tests::b stdout ----'\n\
    echo \"thread 'tests::b' panicked at src/lib.rs:3:5:\"\necho 'assertion failed'\necho\n\
    echo 'failures:'\necho '    tests::b'\necho\n\
    echo 'test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured'\nexit 101\n";

const SCHEME: &str = r#"
(define-test-runner! "fake"
  'markers (list "Fake.toml")
  'project (lambda (root) "sh fake.sh")
  'failed (lambda (root names) (string-append "sh fake.sh " (string-join names " ")))
  'parse %test-cargo-parse)
(define-command "show-point" "user" "Show the test at point." "C-c y p"
  (lambda (cx)
    (message! cx (or (%test-cargo-point (project-directory cx) (buffer-path cx) cx) "none"))))
(bind-key "C-c y p" "show-point")
(define-command "show-quoted" "user" "Show a quoted name." "M-x s h o w - q u o t e d RET"
  (lambda (cx) (message! cx (%test-quote "it's a b; touch x"))))
(bind-key "C-c y u" "show-quoted")
(define-command "show-parsed" "user" "Show what is parsed." "M-x s h o w - p a r s e d RET"
  (lambda (cx)
    (message! cx (to-string (%test-cargo-parse "test a::b ... ok\ntest c ... ignored\n")))))
(bind-key "C-c y q" "show-parsed")
"#;

fn client(d: &Directory) -> TestClient {
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    d.file("Fake.toml", "");
    d.file("fake.sh", FAKE);
    let server = common::isolated(Options {
        scheme: Some(SCHEME.to_owned()),
        ..Options::default()
    })
    .unwrap();
    let surfaces = Capabilities {
        elements: vec!["surface".to_owned(), vyne_protocol::SPLIT.to_owned()],
        ..Capabilities::default()
    };
    // The server outlives the client in these tests, as it does in debug's.
    TestClient::declaring(Box::leak(Box::new(server)), Attach::New, surfaces).unwrap()
}

/// The text of the rows of the results tree, and which the cursor is on.
fn rows(client: &TestClient) -> Vec<String> {
    fn tree(node: &vyne_protocol::Node) -> Option<u64> {
        let named = matches!(
            node.attributes.get("label"),
            Some(vyne_protocol::Value::Text(found)) if found == "Tests"
        );
        if let (true, Some(vyne_protocol::Value::Integer(id))) = (named, node.attributes.get("id"))
        {
            return u64::try_from(*id).ok();
        }
        node.children.iter().find_map(|child| match child {
            vyne_protocol::Element::Node(node) => tree(node),
            vyne_protocol::Element::Window(_) => None,
        })
    }
    client
        .surfaces
        .values()
        .find_map(|surface| {
            let id = tree(&surface.root)?;
            let page = surface.pages.iter().find(|page| page.element == id)?;
            Some(
                page.rows
                    .iter()
                    .map(|row| row.cells[0].text.clone())
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// The window that shows the buffer of a name, whether or not it has the keyboard.
fn window_of<'a>(client: &'a TestClient, name: &str) -> Option<&'a vyne_protocol::TextWindow> {
    fn find<'a>(
        element: &'a vyne_protocol::Element,
        name: &str,
    ) -> Option<&'a vyne_protocol::TextWindow> {
        match element {
            vyne_protocol::Element::Window(window) => (window.name == name).then_some(window),
            vyne_protocol::Element::Node(node) => {
                node.children.iter().find_map(|child| find(child, name))
            }
        }
    }
    find(&client.view.as_ref()?.root, name)
}

#[test]
fn a_run_is_parsed_shown_jumped_from_and_rerun() {
    let d = Directory::new();
    fs::create_dir(d.0.join("src")).unwrap();
    d.file("src/lib.rs", "one\ntwo\nthree\nfour\n");
    let notes = d.file("notes", "");
    let mut a = client(&d);
    a.show(&notes);

    a.run("C-c t p");
    a.hear("Tests failed: ✓ 1 passed   ✗ 1 failed   ○ 0 ignored");
    a.run("C-c t v");
    a.until(|client| {
        rows(client)
            .iter()
            .any(|row| row.contains("✗ tests::b  src/lib.rs:3"))
    });
    assert!(rows(&a).iter().any(|row| row.starts_with("✓ tests::a")));

    // n goes to the failure and RET to its place, which is opened beside the panel.
    a.run("n RET");
    a.until(|client| window_of(client, "lib.rs").is_some_and(|code| code.cursor.line == 2));
    assert_eq!(
        fs::read_to_string(d.0.join("runs"))
            .unwrap()
            .matches("run\n")
            .count(),
        1
    );

    // r in the panel runs it again; R runs what failed alone.
    a.run("C-c t r");
    a.hear("Tests failed");
    a.run("C-c t R");
    a.hear("Tests failed");
    let runs = fs::read_to_string(d.0.join("runs")).unwrap();
    assert_eq!(runs.matches("run\n").count(), 3, "{runs}");
    assert!(runs.ends_with("args: tests::b\n"), "{runs}");
}

#[test]
fn the_test_at_the_cursor_is_found_from_the_syntax_and_its_modules() {
    let d = Directory::new();
    d.file("Cargo.toml", "[package]\nname = \"app\"\n");
    fs::create_dir(d.0.join("src")).unwrap();
    let file = d.file(
        "src/lib.rs",
        "fn helper() {}\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn adds() {\n        assert_eq!(1, 1);\n    }\n\n    fn not_a_test() {}\n}\n",
    );
    let mut a = client(&d);
    a.show(&file);
    a.run("C-c y q");
    a.hear("(\"a::b\" \"pass\"");
    // Inside the test, the command is the cargo run of that test alone.
    a.run(&"C-n ".repeat(7));
    // The syntax is parsed beside typing: ask until it has been.
    let mut found = false;
    for _ in 0..100 {
        a.run("C-c y p");
        found = a
            .said
            .iter()
            .any(|said| said.contains("-- --exact 'tests::adds'"));
        if found {
            break;
        }
        a.said.clear();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(found, "{:?}", a.said);
    // Not in a test, and in a function that is none.
    a.run(&"C-n ".repeat(3));
    a.run("C-c y p");
    a.hear("none");
}

#[test]
fn names_reach_the_shell_as_one_word_each() {
    let d = Directory::new();
    let file = d.file("notes", "");
    let mut a = client(&d);
    a.show(&file);
    a.run("C-c y u");
    a.hear(r"'it'\''s a b; touch x'");
}
