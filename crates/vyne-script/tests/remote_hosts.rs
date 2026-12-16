//! Machines reached by name: remote:NAME, ssh:user@host typed where a place is opened, and
//! the key file asked for when a login wants one (remote.scm).

use crate::common::*;
use vyne_core::*;

/// The path that opening asked the server to read or list, if it did.
fn opened(s: &Server) -> Option<String> {
    s.asked.iter().rev().find_map(|effect| match effect {
        Effect::ReadFile { path, .. } | Effect::ListDirectory { path, .. } => {
            Some(path.to_string_lossy().into_owned())
        }
        _ => None,
    })
}

#[test]
fn a_host_kept_and_ssh_typed_open_the_home_there() {
    let mut s = Server::new();
    s.eval(r#"(remote-host-save! "" "rh-test" "ssh" "root" "192.0.2.44" "2200" "")"#)
        .unwrap();
    s.asked.clear();
    s.run("M-x r e m o t e : r h - t e s t RET");
    assert_eq!(opened(&s).as_deref(), Some("/ssh:root@192.0.2.44#2200:"));

    s.asked.clear();
    s.run("M-x s s h : m e @ 1 9 2 . 0 . 2 . 4 5 : 2 2 2 2 RET");
    let heard = s.heard();
    assert_eq!(
        opened(&s).as_deref(),
        Some("/ssh:me@192.0.2.45#2222:"),
        "{:?} {heard:?}",
        s.asked
    );

    // A file prompt makes /ssh:user@host of ssh: typed: the home there, not a local file.
    s.run("C-x C-f C-a C-k");
    for c in "/ssh:ada@192.0.2.47".chars() {
        s.run(&c.to_string());
    }
    s.asked.clear();
    s.run("M-RET");
    assert_eq!(opened(&s).as_deref(), Some("/ssh:ada@192.0.2.47:"));

    // A host that is not kept is said, and nothing is opened.
    s.asked.clear();
    s.heard();
    s.run("M-x r e m o t e : n o p e RET");
    assert_eq!(opened(&s), None);
    said(&mut s, "no remote host named");

    // M-x remote-connect takes what is typed, a bare host as ssh:host.
    s.asked.clear();
    s.run("M-x r e m o t e - c o n n e c t RET s s h : m e @ 1 9 2 . 0 . 2 . 4 9 : 2 2 0 0 RET");
    assert_eq!(opened(&s).as_deref(), Some("/ssh:me@192.0.2.49#2200:"));
    s.asked.clear();
    s.run("M-x r e m o t e - c o n n e c t RET b o x RET");
    assert_eq!(opened(&s).as_deref(), Some("/ssh:box:"));

    // The project switcher, with a project known, takes a machine typed.
    let root = std::env::temp_dir().join(format!("vyne-rh-project-{}", std::process::id()));
    std::fs::create_dir_all(root.join("state")).unwrap();
    s.eval(&format!(
        "(begin (set-setting! 'project-state-directory \"{}\") (remember-project! \"{}\"))",
        root.join("state").display(),
        root.display()
    ))
    .unwrap();
    s.asked.clear();
    s.run("C-x p p s s h : m e @ 1 9 2 . 0 . 2 . 4 8 RET");
    assert_eq!(opened(&s).as_deref(), Some("/ssh:me@192.0.2.48:"));

    s.eval(r#"(remote-host-remove! "rh-test")"#).unwrap();
}

#[test]
fn a_login_that_wants_a_key_asks_for_it_keeps_it_and_opens_again() {
    let mut s = Server::new();
    let key = std::env::temp_dir().join(format!("vyne-rh-key-{}", std::process::id()));
    std::fs::write(&key, "not a key").unwrap();
    let name = remote::Name::parse("/ssh:ada@192.0.2.46:/srv").unwrap();
    remote::hosts::want_key(&name);
    s.asked.clear();
    s.run("M-x r e m o t e - k e y - a s k RET");
    // The prompt starts in ~/.ssh/; the path typed is taken whole.
    s.run("C-a C-k");
    for c in key.to_string_lossy().chars() {
        s.run(&c.to_string());
    }
    s.run("M-RET");
    said(&mut s, "as the key for /ssh:ada@192.0.2.46:/srv");
    assert_eq!(opened(&s).as_deref(), Some("/ssh:ada@192.0.2.46:/srv"));
    let kept = remote::hosts::hosts();
    assert!(
        kept.iter()
            .any(|h| h.host == "192.0.2.46" && h.identity == key.to_string_lossy()),
        "{kept:?}"
    );
    s.eval(r#"(remote-host-remove! "/ssh:ada@192.0.2.46:")"#)
        .unwrap();
}
