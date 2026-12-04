//! Scheme files that the init file loads, and packages: fetched from local
//! repositories, so no network is used. Those tests pass without doing anything where
//! there is no `git`.

use crate::common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::*;
use vyne_script::Packages;
use vyne_server::*;

#[test]
fn a_path_an_init_file_requires_is_looked_for_beside_it() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("packages")).unwrap();
    // A package that requires a file of its own, and one of Steel's.
    directory.file(
        "packages/words.scm",
        "(define (word) \"beside\") (provide word)",
    );
    directory.file(
        "packages/say.scm",
        "(require \"words.scm\")
         (require \"steel/result\")
         (define-command 'say 'user \"Say a word.\" \"(say cx)\"
           (lambda (cx) (message! cx (word))))
         (bind-key \"C-c s\" 'say)",
    );
    directory.file(
        "packages/other.scm",
        "(define (other) \"dotted\") (provide other)",
    );
    let init = directory.file(
        "init.scm",
        "(require \"packages/say.scm\")
         (require \"./packages/other.scm\")
         (define-command 'tell 'user \"Say another.\" \"(tell cx)\"
           (lambda (cx) (message! cx (other))))
         (bind-key \"C-c t\" 'tell)",
    );
    let options = Options {
        init: Some(init.into()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut a = TestClient::new(&server);
    a.run("C-c s");
    a.hear("beside");
    a.run("C-c t");
    a.hear("dotted");
}

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(["-c", "user.name=Tester", "-c", "commit.gpgsign=false"])
        .args(["-c", "user.email=tester@example.invalid"])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A command of a package that says a word, bound to a key.
fn says(name: &str, key: &str, word: &str) -> String {
    format!(
        "(define-command \"{name}-say\" \"user\" \"Say a word.\" \"{key}\"
           (lambda (cx) (message! cx {word})))
         (bind-key \"{key}\" '{name}-say)"
    )
}

/// Commits files to the repository of a package, made if there is none, and returns
/// its address and the commit.
fn publish(d: &Directory, name: &str, files: &[(&str, &str)]) -> (String, String) {
    let repo = d.0.join(format!("repo-{name}"));
    if !repo.exists() {
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "--quiet", "--initial-branch=main"]);
    }
    for (file, text) in files {
        fs::write(repo.join(file), text).unwrap();
    }
    git(&repo, &["add", "--all"]);
    git(&repo, &["commit", "--quiet", "-m", "next"]);
    let id = git(&repo, &["rev-parse", "HEAD"]);
    (format!("file://{}", repo.display()), id)
}

/// A package whose one file is `main.scm`.
fn package(d: &Directory, name: &str, requires: &str, code: &str) -> (String, String) {
    let manifest = format!("name {name}\napi 1\nload main.scm\n{requires}");
    publish(d, name, &[("vyne-package", &manifest), ("main.scm", code)])
}

fn kept(d: &Directory, store: &str) -> Packages {
    Packages {
        lock: PathBuf::from(d.path("packages.lock")),
        store: PathBuf::from(d.path(store)),
        safe: false,
    }
}

fn with(packages: Packages) -> Server {
    common::isolated(Options {
        packages: Some(packages),
        ..Options::default()
    })
    .unwrap()
}

/// Presses the keys that type a text.
fn typed(client: &mut TestClient, text: &str) {
    for character in text.chars() {
        match character {
            ' ' => client.press("SPC"),
            other => client.press(&other.to_string()),
        }
    }
}

/// Runs a package command, answering what it asks.
fn command(client: &mut TestClient, name: &str, answers: &[&str]) {
    client.run("M-x");
    typed(client, name);
    client.run("RET");
    for answer in answers {
        typed(client, answer);
        client.run("RET");
    }
}

/// What the message area shows, which is where what a server starts with is said.
fn message(client: &TestClient) -> &str {
    let view = client.view.as_ref();
    view.and_then(|view| view.message.as_deref()).unwrap_or("")
}

fn has_git() -> bool {
    let found = Command::new("git").arg("--version").output().is_ok();
    if !found {
        eprintln!("no git, so nothing is tested");
    }
    found
}

#[test]
fn a_lockfile_gives_another_machine_the_same_packages() {
    if !has_git() {
        return;
    }
    let d = Directory::new();
    let (words, first) = package(&d, "words", "", &says("words", "C-c w", "\"first\""));
    let user = format!("requires words {words}\n");
    let (user, _) = package(&d, "user", &user, &says("user", "C-c u", "(words-word)"));
    // What `user` says is a function of the package it requires.
    let word = format!(
        "(define (words-word) \"needed\") {}",
        says("words", "C-c w", "\"first\"")
    );
    let (_, second) = package(&d, "words", "", &word);
    assert_ne!(first, second);

    let a = with(kept(&d, "store-a"));
    let mut client = TestClient::new(&a);
    command(
        &mut client,
        "package-install",
        &[&format!("user {user}"), "yes"],
    );
    // What it requires is named, and nothing is written until agreed to.
    client.hear("also needed is words");
    assert!(!Path::new(&d.path("packages.lock")).exists());
    command(&mut client, "package-continue", &["yes"]);
    client.hear("Installed ");
    let lock = fs::read_to_string(d.path("packages.lock")).unwrap();
    assert!(lock.contains(&second), "{lock}");
    drop(client);
    drop(a);

    // The repository moves on; the lockfile does not.
    package(&d, "words", "", "(define (words-word) \"later\")");

    let b = with(kept(&d, "store-b"));
    let mut client = TestClient::new(&b);
    client.until(|client| message(client).contains("not installed here: user, words"));
    command(&mut client, "package-sync", &["yes"]);
    client.hear("Fetched ");
    assert_eq!(fs::read_to_string(d.path("packages.lock")).unwrap(), lock);
    drop(client);
    drop(b);

    let c = with(kept(&d, "store-b"));
    let mut client = TestClient::new(&c);
    client.run("C-c u");
    client.hear("needed");
}

#[test]
fn a_broken_package_keeps_to_itself_and_is_turned_off_in_safe_start() {
    if !has_git() {
        return;
    }
    let d = Directory::new();
    // Each requires a file of its own, both defining the same name.
    let own = |name: &str, key: &str| {
        let manifest = format!("name {name}\napi 1\nload main.scm\n");
        let util = format!("(define (helper) \"own {name}\") (provide helper)");
        let main = format!("(require \"util.scm\") {}", says(name, key, "(helper)"));
        let files = [
            ("vyne-package", manifest.as_str()),
            ("util.scm", util.as_str()),
            ("main.scm", main.as_str()),
        ];
        publish(&d, name, &files)
    };
    let found = [
        ("bad", package(&d, "bad", "", "(error \"on purpose\")")),
        ("good", own("good", "C-c g")),
        ("needy", package(&d, "needy", "requires bad\n", "")),
        ("other", own("other", "C-c o")),
        (
            "rude",
            package(&d, "rude", "", "(define (message! a b) #f)"),
        ),
    ];
    // Lines added by hand, which sync pins.
    let lines: String = found
        .iter()
        .map(|(name, (url, _))| format!("{name} on - {url} -\n"))
        .collect();
    d.file("packages.lock", &lines);
    let a = with(kept(&d, "store"));
    let mut client = TestClient::new(&a);
    command(&mut client, "package-sync", &["yes"]);
    client.hear("Installed ");
    drop(client);
    drop(a);

    let b = with(kept(&d, "store"));
    let mut client = TestClient::new(&b);
    client.until(|client| {
        let said = message(client);
        said.contains("bad failed to load")
            && said.contains("needy was not loaded: it needs bad, which failed")
            && said.contains("rude failed to load")
    });
    client.run("C-c g");
    client.hear("own good");
    client.run("C-c o");
    client.hear("own other");
    drop(client);
    drop(b);

    let safe = Packages {
        safe: true,
        ..kept(&d, "store")
    };
    // Safe start leaves the init file unread too.
    let init = d.file("init.scm", "(error \"init ran\")");
    let c = common::isolated(Options {
        init: Some(init.into()),
        packages: Some(safe),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&c);
    client.until(|client| message(client).contains("safe start"));
    for name in ["bad", "rude"] {
        command(&mut client, "package-disable", &[name]);
        client.hear(&format!("{name} is off"));
    }
    drop(client);
    drop(c);

    let e = with(kept(&d, "store"));
    let mut client = TestClient::new(&e);
    client.until(|client| {
        message(client).contains("needy was not loaded: it needs bad, which is off")
    });
    assert!(!message(&client).contains("failed"));
    client.run("C-c g");
    client.hear("own good");
}

#[test]
fn the_lockfile_and_safe_start_leave_out_evil() {
    let d = Directory::new();
    let init = d.file(
        "init.scm",
        "(set-setting! 'evil #t)
         (define-command 'which 'user \"Say what is loaded.\" \"(which cx)\"
           (lambda (cx)
             (message! cx (to-string \"API\" (vyne-api-version) \"loaded\" (loaded-packages)))))
         (bind-key \"C-c l\" 'which)",
    );
    let said = |lock: &str| {
        d.file("packages.lock", lock);
        let server = common::isolated(Options {
            init: Some(init.clone().into()),
            packages: Some(kept(&d, "store")),
            ..Options::default()
        })
        .unwrap();
        let mut client = TestClient::new(&server);
        let started = message(&client).to_owned();
        assert!(!started.contains("failed"), "{started}");
        client.run("C-c l");
        client.until(|client| client.said.iter().any(|said| said.contains("API")));
        client.said.join(" ")
    };
    let with_it = said("");
    assert!(with_it.contains("evil"), "{with_it}");
    assert!(with_it.contains(&vyne_script::API_VERSION.to_string()));
    let without = said("evil off - - -\n");
    assert!(
        !without.contains("evil") && !without.contains("failed"),
        "{without}"
    );
}

/// Presses a key and waits for what it is answered with, alone.
fn answers(client: &mut TestClient, keys: &str, with: &str) {
    client.said.clear();
    client.run(keys);
    client.hear(with);
}

#[test]
fn what_changes_packages_takes_effect_at_once() {
    if !has_git() {
        return;
    }
    let d = Directory::new();
    let base = |word: &str| says("base", "C-c 8", &format!("\"{word}\""));
    let (url, first) = package(&d, "base", "", &base("first"));
    let top = format!("requires base {url}\n");
    // A command and a key of Vyne's that a package replaces, and gives back.
    let code = format!(
        "{} (bind-key \"C-f\" 'top-say)
         (define-command \"backward-char\" \"user\" \"Say so.\" \"C-b\"
           (lambda (cx) (message! cx \"replaced\")))
         (add-hook! 'asked-hook \"top\" (lambda (cx) (message! cx \"hooked\")))",
        says("top", "C-c t", "\"top here\"")
    );
    let (top, _) = package(&d, "top", &top, &code);
    let init = d.file(
        "init.scm",
        "(define-command 'ask 'user \"Run a hook.\" \"(ask cx)\"
           (lambda (cx) (message! cx \"asked\") (run-hooks! cx 'asked-hook)))
         (bind-key \"C-c 9\" 'ask)",
    );
    let server = common::isolated(Options {
        init: Some(init.into()),
        packages: Some(kept(&d, "store")),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    let lock = || fs::read_to_string(d.path("packages.lock")).unwrap();
    command(
        &mut client,
        "package-install",
        &[&format!("top {top}"), "yes"],
    );
    client.hear("also needed is base");
    command(&mut client, "package-continue", &["yes"]);
    client.hear("Installed ");
    answers(&mut client, "C-c 8", "first");
    answers(&mut client, "C-c t", "top here");
    answers(&mut client, "C-f", "top here");
    answers(&mut client, "C-b", "replaced");
    answers(&mut client, "C-c 9", "hooked");

    let (_, second) = package(&d, "base", "", &base("second"));
    command(&mut client, "package-update", &["base", "yes"]);
    client.hear("Installed base");
    assert!(lock().contains(&second));
    answers(&mut client, "C-c 8", "second");
    command(&mut client, "package-rollback", &[]);
    client.hear("as it was before");
    assert!(lock().contains(&first) && !lock().contains(&second));
    answers(&mut client, "C-c 8", "first");

    // Refusing fetches and changes nothing.
    command(&mut client, "package-update", &["all", "no"]);
    client.hear("Nothing fetched");
    command(&mut client, "package-remove", &["base"]);
    client.hear("base is needed by top");
    command(&mut client, "package-disable", &["base"]);
    client.hear("base is needed by top");
    command(&mut client, "package-disable", &["top"]);
    client.hear("top is off");
    answers(&mut client, "C-c t", "undefined");
    answers(&mut client, "C-c 9", "asked");
    // What it replaced is as it was.
    client.said.clear();
    client.run("C-f C-b");
    command(&mut client, "package-list", &[]);
    client.until(|client| {
        let view = client.view.as_ref();
        view.is_some_and(|view| format!("{view:?}").contains("comes with Vyne"))
    });
    let said = client.said.join(" ");
    assert!(
        !said.contains("top here") && !said.contains("replaced"),
        "{said}"
    );
    command(&mut client, "package-enable", &["top"]);
    client.hear("top is on");
    answers(&mut client, "C-c t", "top here");
    answers(&mut client, "C-c 9", "hooked");
    command(&mut client, "package-remove", &["top"]);
    client.hear("Removed top");
    assert!(!lock().contains("top ") && lock().contains("base "));
    answers(&mut client, "C-c t", "undefined");
    answers(&mut client, "C-c 8", "first");
}

#[test]
fn a_package_of_themes_adds_them() {
    if !has_git() {
        return;
    }
    let d = Directory::new();
    // Calls alone: a theme's name need not begin with the package's.
    let code = "(define-theme 'plum-night 'dark\n
                  (list (list 'bg 'background \"#101010\")))\n
                (derive-theme 'plum-day 'vyne-day\n
                  (list (list 'bg 'background \"#fefefe\")))";
    let (url, _) = package(&d, "plum", "", code);
    d.file(
        "midnight.scm",
        "(derive-theme 'midnight 'vyne-night (list))",
    );
    let init = d.file(
        "init.scm",
        "(require \"midnight.scm\")
         (define-command 'say-themes 'user \"Say the themes.\" \"(say-themes cx)\"
           (lambda (cx) (message! cx (string-join (theme-names) \" \"))))
         (bind-key \"C-c t\" 'say-themes)",
    );
    let server = common::isolated(Options {
        init: Some(init.into()),
        packages: Some(kept(&d, "store")),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    command(
        &mut client,
        "package-install",
        &[&format!("plum {url}"), "yes"],
    );
    client.hear("Installed ");
    // The built-in themes are there too, so look for these among them.
    client.said.clear();
    client.run("C-c t");
    client.until(|client| client.said.iter().any(|said| said.contains("vyne-night")));
    let said = client.said.join(" ");
    for name in [
        "midnight",
        "plum-day",
        "plum-night",
        "vyne-day",
        "catppuccin-mocha",
    ] {
        assert!(said.split(' ').any(|word| word == name), "{name}: {said}");
    }
}

#[test]
fn evil_is_turned_on_and_off_while_vyne_runs() {
    let d = Directory::new();
    d.file("packages.lock", "evil off - - -\n");
    let init = d.file("init.scm", "(set-setting! 'evil #t)");
    let server = common::isolated(Options {
        init: Some(init.into()),
        packages: Some(kept(&d, "store")),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    let normal = |client: &TestClient| format!("{:?}", client.view).contains("NORMAL");
    assert!(!normal(&client));
    for _ in 0..2 {
        command(&mut client, "package-enable", &["evil"]);
        client.hear("evil is on");
        client.until(|client| normal(client));
        command(&mut client, "evil-mode", &[]);
        client.hear("Evil off");
        client.until(|client| !normal(client));
        command(&mut client, "evil-mode", &[]);
        client.hear("Evil on");
        client.until(|client| normal(client));
        command(&mut client, "package-disable", &["evil"]);
        client.hear("evil is off");
        client.until(|client| !normal(client));
        client.said.clear();
    }
}
