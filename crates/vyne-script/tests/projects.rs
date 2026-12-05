//! Projects: their prompts, commands and settings, in temporary directories.

use crate::common;

use std::fs;
use std::time::{Duration, Instant};

use common::*;
use vyne_core::*;

/// A project of these files, each holding its name.
fn project(test: &str, files: &[&str]) -> Directory {
    let mut files = files.to_vec();
    files.push(".git/HEAD");
    Directory::with(test, &files)
}

/// A server that keeps what it knows of projects in this directory.
fn server(state: &Directory) -> Server {
    let mut s = Server::new();
    let state = state.0.display();
    s.eval(&format!(
        "(set-setting! 'project-state-directory \"{state}\")
         (add-hook! \"file-opened-hook\" \"projects\" %project-file-opened)"
    ))
    .unwrap();
    s.command(
        "known",
        "C-c k",
        r#"(message! cx (to-string (known-projects)))"#,
    );
    s.command(
        "numbers",
        "C-c n",
        r#"(message! cx (to-string (buffer-setting cx 'line-numbers)))"#,
    );
    s.command(
        "names",
        "C-c 8",
        r#"(message! cx (string-join (buffer-names cx) " "))"#,
    );
    s.heard();
    s
}

fn path(directory: &Directory, file: &str) -> String {
    format!("{}/{file}", directory.0.display())
}

fn open_in(s: &mut Server, directory: &Directory, file: &str) {
    visit(s, &path(directory, file), "");
    s.settle();
}

fn offered(s: &mut Server) -> Vec<String> {
    let found = found(s);
    let texts = found.iter().filter_map(|found| found.split(' ').next());
    texts.map(str::to_owned).collect()
}

fn label(s: &Server) -> Option<String> {
    let prompt = s.editor.session(A).unwrap().prompt()?;
    Some(prompt.label().to_owned())
}

/// What a command says.
fn told(s: &mut Server, keys: &str) -> String {
    s.heard();
    s.run(keys);
    s.heard().pop().unwrap_or_default()
}

#[test]
fn files_and_buffers_are_found_within_the_project() {
    let state = Directory::with("project-find-state", &[]);
    let d = project(
        "project-find",
        &["src/main.rs", "src/lib.rs", "target/built", "notes.txt"],
    );
    fs::write(d.0.join(".gitignore"), "target/\n").unwrap();
    let outside = Directory::with("project-find-outside", &["other.txt"]);
    let mut s = server(&state);
    open_in(&mut s, &d, "src/main.rs");
    assert_eq!(told(&mut s, "C-c k"), format!("(\"{}\")", d.0.display()));

    s.run("C-x p f");
    assert_eq!(
        offered(&mut s),
        [".gitignore", "notes.txt", "src/lib.rs", "src/main.rs"]
    );
    s.enter(A, "lib");
    assert_eq!(offered(&mut s), ["src/lib.rs"]);
    s.asked.clear();
    s.run("RET");
    let wanted = path(&d, "src/lib.rs");
    let read = s.asked.iter().any(
        |effect| matches!(effect, Effect::ReadFile { path, .. } if path.to_str() == Some(&wanted)),
    );
    assert!(read, "{:?}", s.asked);

    s.run("C-x p d");
    assert_eq!(offered(&mut s), ["./", "src/"]);
    s.run("C-g");

    open_in(&mut s, &outside, "other.txt");
    let heard = told(&mut s, "C-x p b");
    assert!(heard.contains("is in no project"), "{heard}");
    assert_eq!(label(&s), None);

    open_in(&mut s, &d, "notes.txt");
    open_in(&mut s, &d, "src/main.rs");
    s.run("C-x p b");
    assert_eq!(offered(&mut s), ["notes.txt", "main.rs"]);
    s.run("RET");
    // Typed text makes it unsaved, and so kept.
    s.enter(A, "x");
    s.settle();
    // Refusing comes first.
    s.run("C-x p k RET");
    assert!(told(&mut s, "C-c 8").contains("main.rs"));
    s.run("C-x p k");
    s.enter(A, "yes");
    assert_eq!(told(&mut s, "RET"), "Kept 1 with unsaved changes");
    let left = told(&mut s, "C-c 8");
    assert!(left.contains("notes.txt"), "{left}");
    assert!(!left.contains("main.rs"), "{left}");
    assert!(left.contains("other.txt"), "{left}");

    // From anywhere, a project is chosen and then what to do in it.
    open_in(&mut s, &outside, "other.txt");
    s.run("C-x p p");
    assert_eq!(offered(&mut s)[0], d.0.to_str().unwrap());
    s.run("RET");
    assert_eq!(offered(&mut s)[0], "find-file");
    s.run("RET");
    assert!(offered(&mut s).contains(&"notes.txt".to_owned()));
    s.run("C-g");

    // A script finds projects of its own kind, and adds to what is done in one.
    s.eval(&format!(
        r#"(add-project-finder! 'outside
             (lambda (path) (if (starts-with? path "{0}") "{0}/" #f)))
           (define-project-command! 'say "Say its root."
             (lambda (cx root) (message! cx (string-append "in " root))))"#,
        outside.0.display()
    ))
    .unwrap();
    s.run("C-x p p");
    s.enter(A, "another");
    s.run("RET");
    assert_eq!(label(&s).as_deref(), Some("Project of: "));
    s.run("M-RET");
    s.enter(A, "say");
    assert_eq!(told(&mut s, "RET"), format!("in {}", outside.0.display()));
    s.run("M-x p r o j e c t - f o r g e t - p r o j e c t RET RET");

    s.run("M-x p r o j e c t - f o r g e t - p r o j e c t RET RET");
    assert_eq!(told(&mut s, "C-c k"), "()");
}

#[test]
fn the_project_api_gives_roots_open_projects_data_and_state() {
    let state = Directory::with("project-api-state", &[]);
    let a = project("project-api-a", &["src/a.rs"]);
    let b = project("project-api-b", &["b.rs"]);
    let outside = Directory::with("project-api-outside", &["o.txt"]);
    let mut s = server(&state);
    open_in(&mut s, &a, "src/a.rs");
    open_in(&mut s, &b, "b.rs");
    open_in(&mut s, &outside, "o.txt");
    let (ra, rb) = (a.0.display().to_string(), b.0.display().to_string());
    s.command(
        "open",
        "C-c o",
        r#"(message! cx (string-join (open-projects cx) " "))"#,
    );
    assert_eq!(told(&mut s, "C-c o"), format!("{ra} {rb}"));
    s.command("where", "C-c w", r#"(message! cx (project-directory cx))"#);
    // Outside any project, the buffer's own directory.
    assert!(told(&mut s, "C-c w").starts_with(&outside.0.display().to_string()));

    // Data is kept for the project, from one run to the next, and goes with it.
    // What an expression is, said by a command.
    let ask = |s: &mut Server, code: &str| {
        s.command("ask", "C-c 9", &format!("(message! cx (to-string {code}))"));
        told(s, "C-c 9")
    };
    let got = |s: &mut Server, root: &str, name: &str| {
        ask(s, &format!("(project-data \"{root}\" \"{name}\")"))
    };
    s.eval(&format!(r#"(project-data-set! "{ra}/" "debug" "run it")"#))
        .unwrap();
    s.eval(&format!(r#"(project-data-set! "{rb}" "debug" "b")"#))
        .unwrap();
    assert_eq!(got(&mut s, &ra, "debug"), "run it");
    assert_eq!(got(&mut s, &ra, "none"), "#false");
    let keys = format!(r#"(project-data-keys "{ra}")"#);
    assert_eq!(ask(&mut s, &keys), "(\"debug\")");
    assert!(
        s.eval(&format!(r#"(project-data-set! "{ra}" "" "x")"#))
            .is_err()
    );
    let mut again = server(&state);
    assert_eq!(got(&mut again, &ra, "debug"), "run it");
    again
        .eval(&format!(r#"(project-data-remove! "{ra}" "debug")"#))
        .unwrap();
    assert_eq!(got(&mut again, &ra, "debug"), "#false");
    assert_eq!(got(&mut again, &rb, "debug"), "b");

    // State lasts while the server does, and forgetting the project clears both.
    s.eval(&format!(r#"(project-state-set! "{rb}" 'adapter 7)"#))
        .unwrap();
    let held = format!(r#"(project-state "{rb}/" 'adapter)"#);
    assert_eq!(ask(&mut s, &held), "7");
    s.eval(&format!(r#"(forget-project! "{rb}")"#)).unwrap();
    assert_eq!(ask(&mut s, &held), "#false");
    assert_eq!(got(&mut s, &rb, "debug"), "#false");
}

#[test]
fn a_project_s_settings_change_nothing_until_agreed_to() {
    let state = Directory::with("project-trust-state", &[]);
    let d = project("project-trust", &["a.rs", "b.rs", "c.rs", "d.rs"]);
    let settings = d.0.join(".vyne-settings");
    fs::write(&settings, "# ours\nline-numbers off\n").unwrap();

    let mut s = server(&state);
    open_in(&mut s, &d, "a.rs");
    assert!(label(&s).is_some_and(|label| label.starts_with("Apply the settings of ")));
    assert_eq!(offered(&mut s), ["no", "show", "yes"]);
    s.run("RET");
    assert_eq!(told(&mut s, "C-c n"), "absolute");
    // Asked about once.
    open_in(&mut s, &d, "b.rs");
    assert_eq!(label(&s), None);

    s.run("M-x p r o j e c t - r e l o a d - s e t t i n g s RET");
    s.enter(A, "yes");
    s.run("RET");
    assert_eq!(told(&mut s, "C-c n"), "off");

    // The next run knows it was agreed to.
    let mut s = server(&state);
    open_in(&mut s, &d, "a.rs");
    assert_eq!(label(&s), None);
    assert_eq!(told(&mut s, "C-c n"), "off");

    // What has changed is asked about again, and until then nothing holds.
    fs::write(&settings, "line-numbers relative\n").unwrap();
    open_in(&mut s, &d, "c.rs");
    assert_eq!(offered(&mut s), ["no", "show", "yes"]);
    s.run("C-g");
    assert_eq!(told(&mut s, "C-c n"), "absolute");

    // A setting that cannot differ by directory is said so, and the rest hold.
    fs::write(&settings, "font-size 40\nline-numbers relative\n").unwrap();
    open_in(&mut s, &d, "d.rs");
    s.enter(A, "yes");
    let heard = told(&mut s, "RET");
    assert!(
        heard.contains("font-size is the same in every buffer"),
        "{heard}"
    );
    assert_eq!(told(&mut s, "C-c n"), "relative");
}

#[test]
fn a_project_s_settings_cannot_choose_what_runs() {
    let state = Directory::with("project-runs-state", &[]);
    let d = project("project-runs", &["a.rs"]);
    let settings = "compile-shell /tmp/theirs\nlanguage-servers true\n";
    fs::write(d.0.join(".vyne-settings"), settings).unwrap();
    let mut s = server(&state);
    s.command(
        "shell",
        "C-c s",
        r#"(message! cx (string-append (buffer-setting cx 'compile-shell) " "
                                      (to-string (buffer-setting cx 'language-servers))))"#,
    );
    s.eval("(set-setting! 'language-servers #f)").unwrap();
    open_in(&mut s, &d, "a.rs");
    s.enter(A, "yes");
    // Agreed to: still no program of its choosing, and no servers brought back.
    let heard = told(&mut s, "RET");
    assert!(
        heard.contains("compile-shell is the same in every buffer"),
        "{heard}"
    );
    assert_eq!(told(&mut s, "C-c s"), "/bin/sh #false");
}

/// The measure of the milestone: typing in the prompt of a large project.
#[test]
#[ignore = "makes 50,000 files; run by hand"]
fn keys_do_not_wait_while_a_large_project_is_listed() {
    let state = Directory::with("project-large-state", &[]);
    let d = project("project-large", &["start"]);
    for folder in 0..500 {
        let folder = d.0.join(format!("folder-{folder}"));
        fs::create_dir(&folder).unwrap();
        for file in 0..100 {
            fs::write(folder.join(format!("file-{file}.rs")), "").unwrap();
        }
    }
    let mut s = server(&state);
    open_in(&mut s, &d, "start");
    let asked = Instant::now();
    s.run("C-x p f");
    println!("prompt open after {:?}", asked.elapsed());
    let mut longest = Duration::ZERO;
    for key in ["f", "i", "l", "e", "-", "9", "9"] {
        let pressed = Instant::now();
        s.enter(A, key);
        longest = longest.max(pressed.elapsed());
    }
    println!("longest key while listing {longest:?}");
    // And a command written in Scheme, which changes something of Scheme's.
    s.eval("(define probe 0)").unwrap();
    s.command("probe", "C-c p", "(set! probe (+ probe 1))");
    s.run("C-g");
    s.run("C-x p f");
    // Long enough for the listing to be under way.
    std::thread::sleep(Duration::from_millis(30));
    let pressed = Instant::now();
    s.run("C-c p");
    println!("a command run while listing took {:?}", pressed.elapsed());
    let first = found(&mut s);
    println!(
        "candidates after {:?}: {:?}",
        asked.elapsed(),
        first.first()
    );
    s.enter(A, "x");
    let again = Instant::now();
    found(&mut s);
    println!("matched again in {:?}", again.elapsed());
}

#[test]
fn project_search_from_a_buffer_of_no_file_uses_the_project_opened_last() {
    let state = Directory::with("search-root-state", &[]);
    let mut s = server(&state);
    s.eval(include_str!("../packages/search/search.scm"))
        .unwrap();
    s.command(
        "root",
        "C-c r",
        "(message! cx (to-string (search-root cx)))",
    );
    s.heard();
    // Nothing is known: no root, and the search says so and opens no prompt.
    s.run("C-c r");
    assert_eq!(s.heard(), ["#false"]);
    s.run("C-x p g");
    assert_eq!(s.heard(), ["No project to search: open a file first"]);
    s.eval("(remember-project! \"/work/vyne\")").unwrap();
    s.run("C-c r");
    assert_eq!(s.heard(), ["/work/vyne"]);
}

#[test]
fn a_directory_added_by_hand_is_a_project_until_forgotten() {
    let state = Directory::with("project-add-state", &[]);
    let plain = Directory::with("project-add-plain", &["notes/a.txt"]);
    let root = plain.0.display().to_string();
    let mut s = server(&state);
    let root_of = format!(r#"(message! cx (to-string (project-root "{root}/notes/a.txt")))"#);
    s.command("root", "C-c r", &root_of);
    assert_eq!(told(&mut s, "C-c r"), "#false");

    // The prompt begins in the buffer's directory, and M-RET answers with it.
    open_in(&mut s, &plain, "a-new-file");
    s.run("C-x p a");
    assert_eq!(label(&s).as_deref(), Some("Add project: "));
    assert_eq!(told(&mut s, "M-RET"), format!("Added project {root}"));
    assert_eq!(told(&mut s, "C-c r"), root);
    assert_eq!(told(&mut s, "C-c k"), format!("({root:?})"));

    // It lasts from one run to the next, until forgotten.
    let mut again = server(&state);
    again.command("root", "C-c r", &root_of);
    assert_eq!(told(&mut again, "C-c r"), root);
    again
        .eval(&format!(r#"(forget-project! "{root}")"#))
        .unwrap();
    assert_eq!(told(&mut again, "C-c r"), "#false");
    assert_eq!(told(&mut again, "C-c k"), "()");
    assert!(again.eval(r#"(add-project! "relative/dir")"#).is_err());
}
