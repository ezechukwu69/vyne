//! The `vc` package's status buffer, over a throwaway Git repository.

mod common;

use std::process::Command;

use common::*;

fn git(directory: &Directory, arguments: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
        .args(arguments)
        .current_dir(&directory.0)
        .status()
        .unwrap();
    assert!(done.success(), "git {arguments:?}");
}

#[test]
fn vc_status_lists_the_changes_and_folds_a_files_hunks() {
    let repository = Directory::with("vc-status", &["a.txt", "b.txt"]);
    git(&repository, &["init", "-q", "-b", "main"]);
    git(&repository, &["add", "."]);
    git(&repository, &["commit", "-q", "-m", "first"]);
    std::fs::write(repository.0.join("a.txt"), "changed\n").unwrap();
    std::fs::write(repository.0.join("b.txt"), "staged\n").unwrap();
    git(&repository, &["add", "b.txt"]);
    std::fs::write(repository.0.join("loose file"), "x").unwrap();

    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    let name = repository.0.file_name().unwrap().to_str().unwrap().to_owned();
    visit(&mut s, &format!("{}/a.txt", repository.0.display()), "a.txt");
    s.settle();
    s.run("C-x g");
    s.heard();
    let text = s.text();
    let first = text.lines().next().unwrap();
    assert_eq!(first, "Head: main");
    assert_eq!(
        text.lines().skip(1).collect::<Vec<_>>(),
        [
            "",
            "▾ Untracked files (1)",
            "  loose file",
            "",
            "▾ Unstaged changes (1)",
            "  modified   a.txt",
            "",
            "▾ Staged changes (1)",
            "  modified   b.txt",
        ]
    );
    s.command(
        "probe",
        "C-c p",
        "(message! cx (string-append (major-mode cx) \" \" (buffer-name cx) \" \" (to-string (buffer-read-only? cx (buffer-id cx (buffer-name cx))))))",
    );
    s.run("C-c p");
    assert_eq!(s.heard(), [format!("vc-status-mode *vc: {name}* #true")]);

    // n goes between sections and files; TAB shows the file's hunk, drawn in its signs.
    s.run("n n n n");
    s.run("TAB");
    let text = s.text();
    let shown: Vec<&str> = text.lines().skip(6).take(7).collect();
    assert_eq!(
        shown,
        [
            "  modified   a.txt",
            "    @@ -1 +1 @@",
            "    -a.txt",
            "    \\ No newline at end of file",
            "    +changed",
            "",
            "▾ Staged changes (1)",
        ]
    );
    // Folding the section hides the file and its hunk.
    s.run("p");
    s.run("TAB");
    assert!(!s.text().contains("changed"), "{}", s.text());
    s.run("TAB");

    // g reads Git again and keeps the file's changes open.
    std::fs::write(repository.0.join("second"), "x").unwrap();
    s.run("g");
    let text = s.text();
    assert!(text.contains("▾ Untracked files (2)\n  loose file\n  second\n"), "{text}");
    assert!(text.contains("    +changed"), "{text}");

    // RET goes to the file.
    s.run("n n");
    s.run("RET");
    s.run("C-c p");
    assert!(s.heard()[0].contains("a.txt"), "visited");
}
