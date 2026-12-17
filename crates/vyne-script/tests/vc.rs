//! The `vc` package's status buffer, over a throwaway Git repository.

use crate::common;

use std::process::Command;

use common::*;

fn git(directory: &Directory, arguments: &[&str]) {
    let done = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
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
    let name = repository
        .0
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    visit(
        &mut s,
        &format!("{}/a.txt", repository.0.display()),
        "a.txt",
    );
    s.settle();
    s.run("C-x g");
    s.heard();
    let text = s.text();
    assert_eq!(text.lines().next().unwrap(), "Head:     main  first");
    assert_eq!(
        text.lines().skip(1).collect::<Vec<_>>(),
        [
            "",
            "▾ Untracked files (1)",
            "▸ new        loose file",
            "",
            "▾ Unstaged changes (1)",
            "▸ modified   a.txt  +1 −1",
            "",
            "▾ Staged changes (1)",
            "▸ modified   b.txt  +1 −1",
            "",
            "▸ Recent commits (1)",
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
            "▾ modified   a.txt  +1 −1",
            "  @@ -1 +1 @@",
            "  − a.txt",
            "  \\ No newline at end of file",
            "  + changed",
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
    assert!(
        text.contains("▾ Untracked files (2)\n▸ new        loose file\n▸ new        second\n"),
        "{text}"
    );
    assert!(text.contains("  + changed"), "{text}");

    // RET goes to the file.
    s.run("n n");
    s.run("RET");
    s.run("C-c p");
    let heard = s.heard();
    assert!(heard[0].contains("a.txt"), "visited {heard:?}");
}

// G2: staging, unstaging and discarding.

fn out(directory: &Directory, arguments: &[&str]) -> Vec<u8> {
    let done = Command::new("git")
        .args(arguments)
        .current_dir(&directory.0)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {arguments:?}");
    done.stdout
}

fn repository(test: &str, files: &[(&str, &[u8])]) -> Directory {
    let directory = Directory::with(test, &[]);
    git(&directory, &["init", "-q", "-b", "main"]);
    for (name, contents) in files {
        std::fs::write(directory.0.join(name), contents).unwrap();
    }
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-q", "-m", "first"]);
    directory
}

/// A server with the package loaded, in a file of the repository.
fn server_in(repository: &Directory, file: &str) -> Server {
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    visit(&mut s, &format!("{}/{file}", repository.0.display()), "x");
    s.settle();
    s
}

/// What the Scheme code comes to, or the reason it failed, as a string.
fn call(s: &mut Server, code: &str) -> String {
    s.command(
        "probe-call",
        "C-c y",
        &format!("(message! cx (to-string (with-handler (lambda (e) (to-string e)) (begin {code} \"ok\"))))"),
    );
    s.run("C-c y");
    s.heard().pop().unwrap_or_default()
}

fn hunk_call(root: &Directory, file: &str, staged: bool, at: usize, action: &str) -> String {
    let (root, flag) = (root.0.display(), if staged { "#t" } else { "#f" });
    format!(
        "(vc-git-apply-hunk \"{root}\" \"{file}\" {flag} {at} \"{action}\" \
         (list-ref (vc-git-file-hunks \"{root}\" \"{file}\" {flag}) {at}))"
    )
}

fn twenty(change: &[(usize, &str)], ending: &str, last_newline: bool) -> Vec<u8> {
    let mut text = String::new();
    for number in 1..=20 {
        let line = change
            .iter()
            .find(|(at, _)| *at == number)
            .map_or(format!("line {number}"), |(_, text)| (*text).to_owned());
        text.push_str(&line);
        if number < 20 || last_newline {
            text.push_str(ending);
        }
    }
    text.into_bytes()
}

#[test]
fn one_of_two_hunks_is_staged_unstaged_and_discarded() {
    let before = twenty(&[], "\n", true);
    let r = repository("vc-hunks", &[("f.txt", &before)]);
    std::fs::write(
        r.0.join("f.txt"),
        twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true),
    )
    .unwrap();
    let mut s = server_in(&r, "f.txt");

    assert_eq!(
        call(&mut s, &hunk_call(&r, "f.txt", false, 0, "stage")),
        "ok"
    );
    let staged = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(
        staged.contains("+TWO") && !staged.contains("EIGHTEEN"),
        "{staged}"
    );
    // What is left unstaged is the other hunk, which is now the first.
    let rest = String::from_utf8(out(&r, &["diff"])).unwrap();
    assert!(
        rest.contains("+EIGHTEEN") && !rest.contains("TWO"),
        "{rest}"
    );

    assert_eq!(
        call(&mut s, &hunk_call(&r, "f.txt", true, 0, "unstage")),
        "ok"
    );
    assert!(out(&r, &["diff", "--cached"]).is_empty());

    // Discarding puts one hunk back in the working file and leaves the other.
    assert_eq!(
        call(&mut s, &hunk_call(&r, "f.txt", false, 0, "discard")),
        "ok"
    );
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        twenty(&[(18, "EIGHTEEN")], "\n", true)
    );
    // Staging and unstaging name the side they act on.
    let wrong = call(&mut s, &hunk_call(&r, "f.txt", false, 0, "unstage"));
    assert!(wrong.contains("not staged"), "{wrong}");
}

#[test]
fn a_hunk_of_a_file_with_crlf_or_no_final_newline_stages_as_git_add_would() {
    // (name, line ending, final newline, hunk to stage, the change that hunk makes)
    for (name, ending, last_newline, hunk, partial) in [
        ("crlf", "\r\n", true, 0, vec![(2, "TWO")]),
        ("nonl", "\n", false, 1, vec![(20, "END")]),
        ("nonl-first", "\n", false, 0, vec![(2, "TWO")]),
    ] {
        let before = twenty(&[], ending, last_newline);
        let changes = [(2, "TWO"), (20, "END")];
        let r = repository(&format!("vc-{name}"), &[("f.txt", &before)]);
        std::fs::write(r.0.join("f.txt"), twenty(&changes, ending, last_newline)).unwrap();
        // What a plain `git add` of a file with only that hunk's change gives.
        let alone = repository(&format!("vc-{name}-alone"), &[("f.txt", &before)]);
        std::fs::write(
            alone.0.join("f.txt"),
            twenty(&partial, ending, last_newline),
        )
        .unwrap();
        git(&alone, &["add", "f.txt"]);

        let mut s = server_in(&r, "f.txt");
        assert_eq!(
            call(&mut s, &hunk_call(&r, "f.txt", false, hunk, "stage")),
            "ok",
            "{name}"
        );
        assert_eq!(
            out(&r, &["diff", "--cached"]),
            out(&alone, &["diff", "--cached"]),
            "{name}"
        );
        // Unstaged again, the index is as it was.
        assert_eq!(
            call(&mut s, &hunk_call(&r, "f.txt", true, 0, "unstage")),
            "ok",
            "{name}"
        );
        assert!(out(&r, &["diff", "--cached"]).is_empty(), "{name}");
    }
}

#[test]
fn whole_files_are_staged_unstaged_and_removed() {
    let r = repository(
        "vc-whole",
        &[("gone.txt", b"bye\n"), ("keep.txt", b"keep\n")],
    );
    std::fs::remove_file(r.0.join("gone.txt")).unwrap();
    std::fs::write(r.0.join("new.txt"), "new\n").unwrap();
    std::fs::write(r.0.join("keep.txt"), "changed\n").unwrap();
    let mut s = server_in(&r, "keep.txt");
    let root = r.0.display();

    let both = format!("(vc-git-stage-files \"{root}\" (list \"gone.txt\" \"new.txt\"))");
    assert_eq!(call(&mut s, &both), "ok");
    assert_eq!(
        out(&r, &["diff", "--cached", "--name-status"]),
        b"D\tgone.txt\nA\tnew.txt\n"
    );
    let both = format!("(vc-git-unstage-files \"{root}\" (list \"gone.txt\" \"new.txt\"))");
    assert_eq!(call(&mut s, &both), "ok");
    assert!(out(&r, &["diff", "--cached"]).is_empty());

    // A file Git does not know goes only when it is listed as untracked.
    let gone = format!("(vc-git-delete-untracked \"{root}\" (list \"keep.txt\"))");
    assert!(call(&mut s, &gone).contains("not an untracked file"));
    assert!(r.0.join("keep.txt").exists());
    let gone = format!("(vc-git-delete-untracked \"{root}\" (list \"new.txt\"))");
    assert_eq!(call(&mut s, &gone), "ok");
    assert!(!r.0.join("new.txt").exists());
    let discard = format!("(vc-git-discard-files \"{root}\" (list \"keep.txt\" \"gone.txt\") #f)");
    assert_eq!(call(&mut s, &discard), "ok");
    assert!(out(&r, &["status", "--porcelain"]).is_empty());
    let outside = format!("(vc-git-stage-files \"{root}\" (list \"../x\"))");
    assert!(call(&mut s, &outside).contains("not a path in the repository"));
}

#[test]
fn a_stale_hunk_and_a_binary_file_are_refused_and_change_nothing() {
    let r = repository(
        "vc-stale",
        &[("f.txt", &twenty(&[], "\n", true)), ("pic", b"a\0b\0c")],
    );
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "TWO")], "\n", true)).unwrap();
    std::fs::write(r.0.join("pic"), b"a\0b\0d\0").unwrap();
    let mut s = server_in(&r, "f.txt");
    let root = r.0.display();

    // The diff is read, then the file is edited again, as an editor may do.
    let read = format!("(vc-git-file-hunks \"{root}\" \"f.txt\" #f)");
    s.eval(&format!("(define old-hunks {read})")).unwrap();
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "OTHER")], "\n", true)).unwrap();
    let stale = call(
        &mut s,
        &format!("(vc-git-apply-hunk \"{root}\" \"f.txt\" #f 0 \"stage\" (car old-hunks))"),
    );
    assert!(stale.contains("changed since its diff was read"), "{stale}");
    assert!(out(&r, &["diff", "--cached"]).is_empty());
    // A hunk number the diff no longer has is refused the same way.
    let gone = call(
        &mut s,
        &format!("(vc-git-apply-hunk \"{root}\" \"f.txt\" #f 3 \"stage\" (car old-hunks))"),
    );
    assert!(gone.contains("changed since"), "{gone}");

    let binary = call(
        &mut s,
        &format!("(vc-git-apply-hunk \"{root}\" \"pic\" #f 0 \"stage\" (list \"@@ -1 +1 @@\"))"),
    );
    assert!(binary.contains("binary"), "{binary}");
    assert!(out(&r, &["diff", "--cached"]).is_empty());
    // As a whole it can be staged.
    assert_eq!(
        call(
            &mut s,
            &format!("(vc-git-stage-files \"{root}\" (list \"pic\"))")
        ),
        "ok"
    );
    assert_eq!(out(&r, &["diff", "--cached", "--name-only"]), b"pic\n");
}

#[test]
fn the_keys_stage_unstage_and_discard_after_asking() {
    let r = repository("vc-keys", &[("f.txt", &twenty(&[], "\n", true))]);
    std::fs::write(
        r.0.join("f.txt"),
        twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true),
    )
    .unwrap();
    std::fs::write(r.0.join("loose"), "x").unwrap();
    let mut s = server_in(&r, "f.txt");
    // No trash: the real one is never used by a test, and the two questions stand.
    s.eval("(set-setting! 'vc-trash \"none\")").unwrap();
    s.run("C-x g");
    s.heard();

    // On the file: n to Untracked file, n to the Unstaged section, n to its file.
    s.run("n n n n");
    s.run("TAB");
    s.run("n");
    s.run("s");
    assert_eq!(s.heard().pop().unwrap(), "Staged a hunk of f.txt");
    assert!(
        String::from_utf8(out(&r, &["diff", "--cached"]))
            .unwrap()
            .contains("+TWO")
    );
    assert!(s.text().contains("▾ Staged changes (1)"), "{}", s.text());
    s.run("U");
    assert!(out(&r, &["diff", "--cached"]).is_empty());
    s.run("S");
    assert_eq!(
        out(&r, &["diff", "--cached", "--name-status"]),
        b"M\tf.txt\nA\tloose\n"
    );
    s.run("U");

    // k asks; no keeps the file as it is, and RET alone answers no.
    s.run("g");
    s.run("p p p p p p p p");
    s.run("n n");
    s.run("k");
    s.run("RET");
    let heard = s.heard();
    assert!(heard.contains(&"Nothing discarded".to_owned()), "{heard:?}");
    assert!(r.0.join("loose").exists());
    // An untracked file is asked about twice.
    s.run("p p");
    s.run("n");
    s.run("k");
    s.run("y e s RET");
    assert!(r.0.join("loose").exists(), "once is not enough");
    s.run("y e s RET");
    assert!(!r.0.join("loose").exists());
    assert!(!s.text().contains("loose"), "{}", s.text());
}

fn lines_call(root: &Directory, file: &str, staged: bool, action: &str, lines: &str) -> String {
    let (root, flag) = (root.0.display(), if staged { "#t" } else { "#f" });
    format!(
        "(vc-git-apply-lines \"{root}\" \"{file}\" {flag} 0 \"{action}\" \
         (car (vc-git-file-hunks \"{root}\" \"{file}\" {flag})) (list {lines}))"
    )
}

/// A file of six lines with three more after "c": N1, N2 and N3, at 3, 4 and 5 in the hunk.
fn three_added(name: &str) -> (Directory, Server) {
    let r = repository(name, &[("f.txt", b"a\nb\nc\nd\ne\nf\n")]);
    std::fs::write(r.0.join("f.txt"), "a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n").unwrap();
    let s = server_in(&r, "f.txt");
    (r, s)
}

#[test]
fn one_added_line_is_staged_unstaged_and_discarded() {
    let (r, mut s) = three_added("vc-line-stage");
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "stage", "4")),
        "ok"
    );
    let cached = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(
        cached.contains("+N2\n") && !cached.contains("N1") && !cached.contains("N3"),
        "{cached}"
    );
    // The other two are still unstaged.
    let loose = String::from_utf8(out(&r, &["diff"])).unwrap();
    assert!(
        loose.contains("+N1\n") && loose.contains("+N3\n") && !loose.contains("+N2"),
        "{loose}"
    );

    // Staged, N2 is the middle of a hunk of one line: unstage it again.
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", true, "unstage", "3")),
        "ok"
    );
    assert!(out(&r, &["diff", "--cached"]).is_empty());
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        b"a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n"
    );

    // One line of three of a staged hunk goes back to the worktree.
    git(&r, &["add", "f.txt"]);
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", true, "unstage", "4")),
        "ok"
    );
    let cached = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(
        cached.contains("+N1\n") && cached.contains("+N3\n") && !cached.contains("+N2"),
        "{cached}"
    );
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        b"a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n"
    );
}

#[test]
fn one_line_of_a_hunk_is_discarded_in_the_worktree() {
    let (r, mut s) = three_added("vc-line-discard");
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "discard", "4")),
        "ok"
    );
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        b"a\nb\nc\nN1\nN3\nd\ne\nf\n"
    );
    // A removed line and an added one, only the removal discarded: it comes back.
    std::fs::write(r.0.join("f.txt"), "a\nB\nc\nd\ne\nf\n").unwrap();
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "discard", "1")),
        "ok"
    );
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        b"a\nb\nB\nc\nd\ne\nf\n"
    );
    // Nothing chosen changes nothing and says so.
    let none = call(&mut s, &lines_call(&r, "f.txt", false, "discard", "0 1"));
    assert!(none.contains("No changed lines in the region"), "{none}");
}

#[test]
fn lines_by_a_missing_final_newline_and_in_crlf() {
    // The last line has no break: d is chosen, and e with its note is dropped.
    let r = repository("vc-line-eof", &[("f.txt", b"a\nb\nc\n")]);
    std::fs::write(r.0.join("f.txt"), "a\nb\nc\nd\ne").unwrap();
    let mut s = server_in(&r, "f.txt");
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "stage", "3")),
        "ok"
    );
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd\n");
    // Now e, which ends the file without a break, is the only one left.
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "stage", "3")),
        "ok"
    );
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd\ne");
    // Unstaged again, it goes back as it was.
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", true, "unstage", "4")),
        "ok"
    );
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd\n");

    // A line that gains its break and is followed by an added one.
    let r = repository("vc-line-eof2", &[("f.txt", b"a\nb\nc")]);
    std::fs::write(r.0.join("f.txt"), "a\nb\nc\nd").unwrap();
    let mut s = server_in(&r, "f.txt");
    // Only d would leave c both with and without its break: the change of c that gives it
    // one is staged with it, as it must be (it was refused before).
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "stage", "5")),
        "ok"
    );
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd");
    let r = repository("vc-line-crlf", &[("f.txt", b"a\r\nb\r\nc\r\n")]);
    std::fs::write(r.0.join("f.txt"), "a\r\nb\r\nX\r\nY\r\nc\r\n").unwrap();
    let mut s = server_in(&r, "f.txt");
    assert_eq!(
        call(&mut s, &lines_call(&r, "f.txt", false, "stage", "3")),
        "ok"
    );
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\r\nb\r\nY\r\nc\r\n");
}

#[test]
fn a_stale_hunk_is_refused_for_lines_too() {
    let r = repository("vc-line-stale", &[("f.txt", &twenty(&[], "\n", true))]);
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "TWO")], "\n", true)).unwrap();
    let mut s = server_in(&r, "f.txt");
    let root = r.0.display();
    s.eval(&format!(
        "(define old-hunks (vc-git-file-hunks \"{root}\" \"f.txt\" #f))"
    ))
    .unwrap();
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "OTHER")], "\n", true)).unwrap();
    let stale = call(
        &mut s,
        &format!(
            "(vc-git-apply-lines \"{root}\" \"f.txt\" #f 0 \"stage\" (car old-hunks) (list 2))"
        ),
    );
    assert!(stale.contains("changed since its diff was read"), "{stale}");
    assert!(out(&r, &["diff", "--cached"]).is_empty());
}

#[test]
fn a_region_stages_unstages_and_discards_just_its_lines() {
    let (r, mut s) = three_added("vc-region");
    s.run("C-x g");
    s.heard();
    // The file's row is line 3: TAB shows its hunk, whose lines go from 5, N2 being 9.
    s.run("n n TAB");
    s.run("C-n C-n C-n C-n C-n C-n");
    s.run("C-SPC");
    s.run("C-n");
    s.run("s");
    assert_eq!(s.heard().pop().unwrap(), "Staged 1 line of f.txt");
    let cached = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(
        cached.contains("+N2\n") && !cached.contains("+N1") && !cached.contains("+N3"),
        "{cached}"
    );

    // A region reaching the file's row is not within one hunk.
    s.run("C-p C-p C-p C-p C-p C-p C-SPC C-n C-n C-n C-n C-n C-n s");
    assert_eq!(s.heard().pop().unwrap(), "The region must lie in one hunk");
}

#[test]
fn k_on_a_region_asks_for_its_lines_and_discards_them() {
    let (r, mut s) = three_added("vc-region-k");
    s.run("C-x g");
    s.heard();
    // N1 and N2 are on lines 8 and 9; the region ends at the start of N3.
    s.run("n n TAB C-n C-n C-n C-n C-n C-SPC C-n C-n k");
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        b"a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n",
        "asked first"
    );
    s.run("y e s RET");
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        b"a\nb\nc\nN3\nd\ne\nf\n"
    );
}

// G4: commit.

use vyne_core::{Effect, Event, ProcessEnd, ProcessJob};

fn git_text(directory: &Directory, arguments: &[&str]) -> String {
    String::from_utf8(out(directory, arguments)).unwrap()
}

/// A repository with one commit, an identity for the plain Git the commit runs, and a
/// change to stage, with its status buffer open.
fn committing(test: &str) -> (Directory, Server) {
    let r = repository(test, &[("f.txt", b"one\n")]);
    git(&r, &["config", "user.name", "t"]);
    git(&r, &["config", "user.email", "t@t"]);
    git(&r, &["config", "commit.gpgsign", "false"]);
    std::fs::write(r.0.join("f.txt"), "two\n").unwrap();
    git(&r, &["add", "f.txt"]);
    let mut s = server_in(&r, "f.txt");
    s.run("C-x g");
    s.heard();
    (r, s)
}

/// Answers the request to read the file the command asked to open, with what it holds.
fn open_asked(s: &mut Server) {
    let (request, path) = s
        .asked
        .iter()
        .rev()
        .find_map(|effect| match effect {
            Effect::ReadFile { request, path } => Some((*request, path.clone())),
            _ => None,
        })
        .expect("a file is asked for");
    s.asked.clear();
    let text = std::fs::read_to_string(&path).unwrap();
    s.send(loaded(request, &path.to_string_lossy(), &text, None));
    s.settle();
}

fn started(s: &Server) -> bool {
    s.asked
        .iter()
        .any(|effect| matches!(effect, Effect::Process(_)))
}

/// Runs the program the editor asked for, as the server would, and tells how it ended.
/// Returns the command it ran.
fn run_process(s: &mut Server) -> Vec<String> {
    let (buffer, process, command, directory) = s
        .asked
        .iter()
        .find_map(|effect| match effect {
            Effect::Process(ProcessJob::Start {
                buffer,
                process,
                command,
                directory,
                ..
            }) => Some((*buffer, *process, command.clone(), directory.clone())),
            _ => None,
        })
        .expect("a process is asked for");
    s.asked.clear();
    let done = std::process::Command::new(&command[0])
        .args(&command[1..])
        .current_dir(directory)
        .output()
        .unwrap();
    let end = ProcessEnd::Exited(done.status.code().unwrap());
    s.send(Event::ProcessEnded {
        buffer,
        process,
        end,
    });
    s.settle();
    command
}

#[test]
fn c_c_commits_what_is_typed_and_leaves_the_comment_lines_out() {
    let (r, mut s) = committing("vc-commit");
    s.asked.clear();
    s.run("c c");
    open_asked(&mut s);
    // The message is first, empty; the comments follow, naming the branch and the files.
    assert!(
        s.text()
            .starts_with("\n# On main.\n# 1 file staged. Lines starting with # are left out.\n"),
        "{}",
        s.text()
    );
    s.enter(A, "feat: two");
    s.run("C-c C-c");
    let command = run_process(&mut s);
    assert!(
        command.contains(&"--cleanup=strip".to_owned()),
        "{command:?}"
    );
    assert_eq!(git_text(&r, &["log", "-1", "--format=%B"]), "feat: two\n\n");
    assert_eq!(git_text(&r, &["rev-list", "--count", "HEAD"]), "2\n");
    // The message and the diff are closed, and the status reads again.
    assert!(s.heard().contains(&"Committed".to_owned()));
    assert!(s.text().contains("▸ Recent commits (2)"), "{}", s.text());
    s.command("probe-gone", "C-c g", "(message! cx (to-string (list (buffer-id cx \"COMMIT_EDITMSG\") (buffer-id cx \"*vc-diff: staged*\"))))");
    s.run("C-c g");
    assert_eq!(s.heard().pop().unwrap(), "(#false #false)");
}

#[test]
fn c_c_k_leaves_and_the_next_commit_starts_from_the_text() {
    let (r, mut s) = committing("vc-cancel");
    s.run("c c");
    open_asked(&mut s);
    s.enter(A, "half written");
    s.run("C-c C-k");
    assert!(s.text().starts_with("Head:     main"), "{}", s.text());
    assert_eq!(git_text(&r, &["rev-list", "--count", "HEAD"]), "1\n");
    s.run("c c");
    s.asked.clear();
    assert!(
        s.text().starts_with("half written\n# On main."),
        "{}",
        s.text()
    );
    // An empty message is not committed.
}

#[test]
fn an_empty_message_is_not_committed_and_a_failure_keeps_the_message() {
    let (r, mut s) = committing("vc-empty");
    s.run("c c");
    open_asked(&mut s);
    s.run("C-c C-c");
    assert!(
        s.heard()
            .iter()
            .any(|line| line.contains("message is empty"))
    );
    assert!(!started(&s));
    // A hook that refuses fails the commit: the buffer stays and the output is shown.
    let hook = r.0.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    s.enter(A, "refused");
    s.run("C-c C-c");
    s.run("y RET");
    run_process(&mut s);
    assert_eq!(git_text(&r, &["rev-list", "--count", "HEAD"]), "1\n");
    assert!(
        s.heard()
            .iter()
            .any(|line| line.contains("The commit failed"))
    );
    assert!(s.text().contains("$ git -C"), "{}", s.text());
}

#[test]
fn e_extends_and_w_rewords_head() {
    let (r, mut s) = committing("vc-edit-head");
    s.run("c e");
    run_process(&mut s);
    assert_eq!(git_text(&r, &["log", "-1", "--format=%s"]), "first\n");
    assert_eq!(git_text(&r, &["rev-list", "--count", "HEAD"]), "1\n");
    assert_eq!(git_text(&r, &["show", "HEAD:f.txt"]), "two\n");

    // w starts from HEAD's message and changes only that.
    std::fs::write(r.0.join("g.txt"), "x").unwrap();
    git(&r, &["add", "g.txt"]);
    s.run("g");
    s.run("c w");
    open_asked(&mut s);
    assert!(s.text().starts_with("first\n\n# On main."), "{}", s.text());
    s.enter(A, "better ");
    s.run("C-c C-c");
    run_process(&mut s);
    assert_eq!(
        git_text(&r, &["log", "-1", "--format=%s"]),
        "better first\n"
    );
    assert_eq!(
        git_text(&r, &["diff", "--cached", "--name-only"]),
        "g.txt\n"
    );

    // a amends with the staged change too.
    s.run("g");
    s.run("c a");
    open_asked(&mut s);
    s.run("C-c C-c");
    run_process(&mut s);
    assert_eq!(
        git_text(&r, &["show", "--name-only", "--format=", "HEAD"]),
        "f.txt\ng.txt\n"
    );
}

#[test]
fn f_makes_a_fixup_of_the_commit_chosen() {
    let (r, mut s) = committing("vc-fixup");
    s.run("c f");
    let hash = git_text(&r, &["rev-parse", "--short", "HEAD"]);
    s.run(&format!(
        "{} RET",
        hash.trim()
            .chars()
            .map(String::from)
            .collect::<Vec<_>>()
            .join(" ")
    ));
    run_process(&mut s);
    assert_eq!(
        git_text(&r, &["log", "-1", "--format=%s"]),
        "fixup! first\n"
    );
}

fn hooked(test: &str) -> (Directory, Server, std::path::PathBuf) {
    let (r, mut s) = committing(test);
    // The answer about hooks is kept in the data directory: a temporary one here.
    std::fs::create_dir_all(r.0.join(".git/vyne-state")).unwrap();
    s.eval(&format!(
        "(set-setting! 'project-state-directory \"{}\")",
        r.0.join(".git/vyne-state").display()
    ))
    .unwrap();
    let marker = r.0.join("hook-ran");
    let hook = r.0.join(".git/hooks/pre-commit");
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (r, s, marker)
}

#[test]
fn hooks_are_asked_about_once_and_n_commits_without_them() {
    let (r, mut s, marker) = hooked("vc-hooks-no");
    s.run("c c");
    open_asked(&mut s);
    s.enter(A, "one");
    s.run("C-c C-c");
    // Asked, not committed.
    assert!(!started(&s));
    s.run("n RET");
    let command = run_process(&mut s);
    assert!(
        command
            .windows(2)
            .any(|pair| pair == ["-c", "core.hooksPath=/dev/null"]),
        "{command:?}"
    );
    assert!(!marker.exists(), "the hook ran");
    assert_eq!(git_text(&r, &["log", "-1", "--format=%s"]), "one\n");
    // Kept in the data directory, apart from the prompt history, so a new run knows it.
    let root = r.0.display().to_string();
    assert_eq!(
        value(
            &mut s,
            &format!("(project-data {} \"vc-hooks\")", quoted(&root))
        ),
        "n"
    );
    assert_eq!(
        value(&mut s, &format!("(vc-hooks-answer {})", quoted(&root))),
        "n"
    );
    // Remembered: the next commit is not asked about, and runs no hook.
    std::fs::write(r.0.join("f.txt"), "three\n").unwrap();
    git(&r, &["add", "f.txt"]);
    s.run("g");
    s.run("c c");
    open_asked(&mut s);
    s.enter(A, "two");
    s.run("C-c C-c");
    run_process(&mut s);
    assert!(!marker.exists(), "the hook ran");
    assert_eq!(git_text(&r, &["log", "-1", "--format=%s"]), "two\n");
}

#[test]
fn y_runs_the_hooks_and_v_shows_them_first() {
    let (r, mut s, marker) = hooked("vc-hooks-yes");
    s.run("c c");
    open_asked(&mut s);
    s.enter(A, "one");
    s.run("C-c C-c");
    s.run("v RET");
    assert!(s.text().contains("pre-commit"), "{}", s.text());
    assert!(s.text().contains("touch"), "{}", s.text());
    // It asks again.
    s.run("y RET");
    run_process(&mut s);
    assert!(marker.exists(), "the hook did not run");
    assert_eq!(git_text(&r, &["log", "-1", "--format=%s"]), "one\n");
}

#[test]
fn n_in_the_menu_skips_the_hooks_for_one_commit() {
    let (_r, mut s, marker) = hooked("vc-no-verify");
    s.run("c - n c");
    open_asked(&mut s);
    s.enter(A, "one");
    s.run("C-c C-c");
    let command = run_process(&mut s);
    assert!(command.contains(&"--no-verify".to_owned()), "{command:?}");
    assert!(!marker.exists());
}

#[test]
fn the_hooks_and_recent_commits_are_read_from_the_repository() {
    let (r, mut s, _marker) = hooked("vc-read");
    std::fs::write(r.0.join(".git/hooks/post-commit.sample"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(
        r.0.join(".git/hooks/post-commit.sample"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    std::fs::write(r.0.join(".git/hooks/commit-msg"), "#!/bin/sh\n").unwrap();
    let root = r.0.display();
    assert_eq!(
        call(
            &mut s,
            &format!("(map vc-base-name (vc-git-hooks \"{root}\"))")
        ),
        "ok"
    );
    s.command(
        "probe-hooks",
        "C-c h",
        &format!("(message! cx (to-string (map vc-base-name (vc-git-hooks \"{root}\"))))"),
    );
    s.run("C-c h");
    // commit-msg is not executable, a .sample is not a hook.
    assert_eq!(s.heard().pop().unwrap(), "(\"pre-commit\")");
    // A hooks path of the repository's own configuration is followed.
    std::fs::create_dir(r.0.join("mine")).unwrap();
    std::fs::write(r.0.join("mine/pre-push"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(
        r.0.join("mine/pre-push"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    git(&r, &["config", "core.hooksPath", "mine"]);
    s.run("C-c h");
    assert_eq!(s.heard().pop().unwrap(), "(\"pre-push\")");
    // The recent commits: newest first, with the message.
    git(&r, &["commit", "-q", "-m", "second\n\nbody"]);
    s.command("probe-recent", "C-c r", &format!(
        "(message! cx (string-join (apply append (map (lambda (row) (list (cadr row) (caddr row))) (vc-git-recent \"{root}\" 5))) \"|\"))"));
    s.run("C-c r");
    assert_eq!(
        s.heard().pop().unwrap(),
        "second|second\n\nbody|first|first"
    );
}

// G5: diff views.

type Faces = Vec<(std::ops::Range<usize>, &'static str)>;

fn diff_buffer(s: &Server, name: &str) -> Option<(String, Faces)> {
    let (_, open) = s.editor.buffers().find(|(_, open)| open.name() == name)?;
    Some((open.buffer().text().to_string(), open.faces().to_vec()))
}

/// The text and faces of a diff buffer once its task has filled it.
fn shown(s: &mut Server, name: &str) -> (String, Faces) {
    until(s, |s| {
        diff_buffer(s, name).is_some_and(|(text, _)| !text.starts_with("Reading"))
    });
    diff_buffer(s, name).unwrap()
}

fn faced<'a>(text: &'a str, faces: &Faces, face: &str) -> Vec<&'a str> {
    faces
        .iter()
        .filter(|(_, f)| *f == face)
        .map(|(r, _)| &text[r.clone()])
        .collect()
}

/// Leaves a diff buffer for the status buffer, if the cursor is in one.
fn to_status(s: &mut Server) {
    s.command("probe-mode", "C-c m", "(message! cx (major-mode cx))");
    s.run("C-c m");
    if s.heard().iter().any(|said| said.contains("vc-diff-mode")) {
        s.run("q");
    }
}

#[test]
fn the_diff_menu_shows_unstaged_staged_and_a_commit_with_word_faces() {
    let r = repository(
        "vc-diff-views",
        &[
            ("a.txt", b"alpha one two\nsecond\n"),
            ("b.txt", b"b1\nb2\n"),
        ],
    );
    std::fs::write(r.0.join("a.txt"), "alpha one 2\nsecond\n").unwrap();
    std::fs::write(r.0.join("b.txt"), "b1\nstaged\n").unwrap();
    git(&r, &["add", "b.txt"]);
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.heard();

    s.run("d u");
    let (text, faces) = shown(&mut s, "*vc-diff: unstaged*");
    assert!(
        text.contains("▾ a.txt") && !text.contains("b.txt"),
        "{text}"
    );
    assert!(
        text.contains("alpha one two") && text.contains("alpha one 2"),
        "{text}"
    );
    // diff.rs's word faces: only the word that differs.
    assert_eq!(faced(&text, &faces, "diff-added-word"), ["2"], "{text}");
    assert_eq!(faced(&text, &faces, "diff-removed-word"), ["two"], "{text}");

    to_status(&mut s);
    s.run("d s");
    let (text, _) = shown(&mut s, "*vc-diff: staged*");
    assert!(
        text.contains("▾ b.txt") && !text.contains("a.txt") && text.contains("staged"),
        "{text}"
    );

    to_status(&mut s);
    s.run("d w");
    let (text, _) = shown(&mut s, "*vc-diff: worktree*");
    assert!(
        text.contains("▾ a.txt") && text.contains("▾ b.txt"),
        "{text}"
    );

    // A commit, typed: its header, then its files.
    git(&r, &["commit", "-q", "-m", "second change"]);
    to_status(&mut s);
    s.run("g");
    s.run("d c");
    // The recent commits first; what is typed is offered ahead of them.
    assert_eq!(found(&mut s).len(), 2);
    s.enter(A, "HEAD");
    assert_eq!(found(&mut s)[0], "HEAD this revision, as typed");
    s.run("RET");
    let (text, _) = shown(&mut s, "*vc-diff: HEAD*");
    assert!(text.starts_with("commit "), "{text}");
    assert!(
        text.contains("Author: t <t@t>") && text.contains("    second change"),
        "{text}"
    );
    assert!(
        text.contains("▾ b.txt") && text.contains("staged") && !text.contains("▾ a.txt"),
        "{text}"
    );

    // A range, as A..B.
    to_status(&mut s);
    s.run("d r");
    s.run("H E A D ~ 1 . . H E A D RET");
    let (text, _) = shown(&mut s, "*vc-diff: HEAD~1..HEAD*");
    assert!(text.contains("▾ b.txt"), "{text}");
}

#[test]
fn added_deleted_renamed_and_binary_files_each_have_a_heading() {
    let lines: String = (0..20).map(|n| format!("line {n}\n")).collect();
    let r = repository(
        "vc-diff-kinds",
        &[
            ("keep.txt", b"k\n"),
            ("gone.txt", b"bye\n"),
            ("old.txt", lines.as_bytes()),
            ("bin.dat", b"\0\x01\x02"),
        ],
    );
    std::fs::write(r.0.join("new.txt"), "fresh\n").unwrap();
    std::fs::write(r.0.join("bin.dat"), b"\0\x03\x04\x05").unwrap();
    git(&r, &["rm", "-q", "gone.txt"]);
    git(&r, &["mv", "old.txt", "renamed.txt"]);
    git(&r, &["add", "-A"]);
    let mut s = server_in(&r, "keep.txt");
    s.run("C-x g");
    s.run("d s");
    let (text, _) = shown(&mut s, "*vc-diff: staged*");
    assert!(text.contains("▾ new.txt  (added)"), "{text}");
    assert!(text.contains("▾ gone.txt  (deleted)"), "{text}");
    assert!(text.contains("▾ old.txt → renamed.txt"), "{text}");
    assert!(
        text.contains("▾ bin.dat\n  Binary file differs\n"),
        "{text}"
    );
    assert!(text.contains("fresh") && text.contains("bye"), "{text}");
}

#[test]
fn files_past_the_cap_are_headings_only_with_a_count() {
    let r = repository("vc-diff-cap", &[("seed", b"x\n")]);
    for n in 0..53 {
        std::fs::write(r.0.join(format!("f{n:02}.txt")), format!("text {n}\n")).unwrap();
    }
    git(&r, &["add", "-A"]);
    let mut s = server_in(&r, "seed");
    s.run("C-x g");
    s.run("d s");
    let (text, _) = shown(&mut s, "*vc-diff: staged*");
    assert!(text.starts_with("3 more files left out"), "{text}");
    assert_eq!(
        text.lines().filter(|line| line.starts_with("▾ f")).count(),
        50,
        "{text}"
    );
    assert_eq!(
        text.lines().filter(|line| line.starts_with("▸ f")).count(),
        3,
        "{text}"
    );
    assert!(
        text.contains("text 49") && !text.contains("text 50"),
        "{text}"
    );
}

#[test]
fn keys_move_between_hunks_and_files_and_ret_visits_the_new_line() {
    let old: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    let new = old
        .replace("row 4\n", "row four\n")
        .replace("row 25\n", "row twenty-five\n");
    let r = repository(
        "vc-diff-keys",
        &[("a.txt", old.as_bytes()), ("z.txt", b"z\n")],
    );
    std::fs::write(r.0.join("a.txt"), &new).unwrap();
    std::fs::write(r.0.join("z.txt"), "zz\n").unwrap();
    let mut s = server_in(&r, "z.txt");
    s.run("C-x g");
    s.run("d u");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged*");
    let at = |s: &mut Server| {
        s.command(
            "probe-line",
            "C-c l",
            "(message! cx (number->string (line-at cx (car (cdr (list-ref (selections cx) 0))))))",
        );
        s.run("C-c l");
        s.heard()[0].parse::<usize>().unwrap()
    };
    let line_of = |needle: &str| text.lines().position(|line| line.contains(needle)).unwrap();
    // n goes to the first part's heading, N to the next file's.
    s.run("n");
    assert_eq!(at(&mut s), line_of("▾ lines"));
    s.run("N");
    assert_eq!(at(&mut s), line_of("▾ z.txt"));
    s.run("P");
    assert_eq!(at(&mut s), line_of("▾ a.txt"));
    // On the added line of the second hunk, RET opens a.txt there.
    let target = line_of("row twenty-five");
    s.run("n n");
    for _ in at(&mut s)..target {
        s.run("C-n");
    }
    s.run("RET");
    open_asked(&mut s);
    s.command("probe-visit", "C-c v", "(message! cx (string-append (buffer-name cx) \":\" (number->string (+ 1 (line-at cx (car (cdr (list-ref (selections cx) 0))))))))");
    s.run("C-c v");
    assert_eq!(s.heard(), ["a.txt:25"]);
}

#[test]
fn the_history_of_a_file_lists_the_commits_that_changed_it() {
    let r = repository("vc-diff-history", &[("a.txt", b"v1\n"), ("b.txt", b"b\n")]);
    std::fs::write(r.0.join("a.txt"), "v2\n").unwrap();
    git(&r, &["commit", "-q", "-am", "make v2"]);
    std::fs::write(r.0.join("b.txt"), "other\n").unwrap();
    git(&r, &["commit", "-q", "-am", "only b"]);
    std::fs::write(r.0.join("a.txt"), "v3\n").unwrap();
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.run("n n");
    s.run("d d");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged a.txt*");
    assert!(text.contains("v3") && !text.contains("▾ b.txt"), "{text}");
    to_status(&mut s);
    s.run("d f");
    let (text, _) = shown(&mut s, "*vc-file: a.txt*");
    // The file's own versions: the commit that left b.txt alone is not among them.
    assert!(
        text.contains("version 1 of 2") && text.contains("make v2"),
        "{text}"
    );
    assert!(!text.contains("only b") && !text.contains("v3"), "{text}");
    s.run("p");
    let (text, _) = shown(&mut s, "*vc-file: a.txt*");
    assert!(
        text.contains("version 2 of 2") && text.contains("first"),
        "{text}"
    );
}

// D1: the look of the status buffer and its key bar.

#[test]
fn the_head_and_upstream_lines_and_the_counts_on_file_rows() {
    let r = repository("vc-look", &[("a.txt", b"1\n2\n3\n"), ("b.txt", b"b\n")]);
    git(&r, &["branch", "other"]);
    git(&r, &["branch", "--set-upstream-to=other", "main"]);
    std::fs::write(r.0.join("b.txt"), "b\nc\n").unwrap();
    git(&r, &["commit", "-q", "-am", "second one"]);
    std::fs::write(r.0.join("a.txt"), "1\nx\ny\n3\n").unwrap();
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    let text = s.text();
    let lines: Vec<&str> = text.lines().take(7).collect();
    assert_eq!(lines[0], "Head:     main  second one");
    assert_eq!(lines[1], "Upstream: other  ↑1 ↓0");
    assert_eq!(lines[4], "▸ modified   a.txt  +2 −1");
    // No upstream: no line.
    git(&r, &["branch", "--unset-upstream", "main"]);
    s.run("g");
    assert!(!s.text().contains("Upstream:"), "{}", s.text());
}

#[test]
fn the_key_bar_says_what_point_can_do() {
    let r = repository("vc-keybar", &[("a.txt", b"1\n2\n3\n")]);
    std::fs::write(r.0.join("a.txt"), "1\nx\ny\n2\n3\n").unwrap();
    let mut s = server_in(&r, "a.txt");
    s.command("keys", "C-c k", "(message! cx (to-string (vc-keys cx)))");
    s.run("C-x g");
    let keys = |s: &mut Server| {
        s.run("C-c k");
        s.heard().join(" ")
    };
    // On the head: only g; the menus are those that exist.
    let said = keys(&mut s);
    assert!(
        said.contains("refresh") && !said.contains("stage"),
        "{said}"
    );
    assert!(
        said.contains("commit") && said.contains("diff") && said.contains("all actions"),
        "{said}"
    );
    // The design's few: the rest of the menus are under ? (all actions).
    for wanted in ["log", "branch", "push"] {
        assert!(said.contains(wanted), "{wanted} in {said}");
    }
    // On a file: stage, discard, fold, visit.
    s.run("n n");
    let said = keys(&mut s);
    for wanted in ["stage", "discard", "fold", "visit"] {
        assert!(said.contains(wanted), "{wanted} in {said}");
    }
    assert!(!said.contains("unstage"), "{said}");
    // In a hunk: the line it visits.
    s.run("TAB n");
    let said = keys(&mut s);
    assert!(
        said.contains("stage hunk") && said.contains("visit line 1"),
        "{said}"
    );
    // The panel is opened with the first vc buffer, and . draws it for point as it is now.
    s.command(
        "bar",
        "C-c j",
        "(message! cx (to-string (ui-state \"*vc-keys*\")))",
    );
    s.run(".");
    s.run("C-c j");
    let said = s.heard().join(" ");
    assert!(said.contains("stage hunk"), "{said}");
    // A region of two added lines in it.
    s.run("C-n C-n C-SPC C-n C-n");
    let said = keys(&mut s);
    assert!(said.contains("stage 2 lines"), "{said}");
}

#[test]
fn the_menus_are_labelled_as_the_canvas_has_them() {
    let source = include_str!("../packages/vc/vc.scm");
    // The no-verify switch names its flag once, as the menu adds the flag itself.
    assert!(source.contains("(menu-switch \"- n\" \"skip hooks\" \"--no-verify\")"));
    assert!(source.contains("(menu-action \"f\" \"history of this file\""));
    // The diff menu has no `h` for a file's history (the canvas has `f`); the log menu's `h` is HEAD.
    assert!(!source.contains("(menu-action \"h\" \"the history"));
    assert!(source.contains("(menu-action \"h\" \"HEAD\""));
}

// G6: the log with its commit graph, and what is done from a commit.

fn identity(r: &Directory) {
    git(r, &["config", "user.name", "t"]);
    git(r, &["config", "user.email", "t@t"]);
    git(r, &["config", "commit.gpgsign", "false"]);
}

fn commit_file(r: &Directory, name: &str, contents: &str, message: &str) {
    std::fs::write(r.0.join(name), contents).unwrap();
    git(r, &["add", name]);
    git(r, &["commit", "-q", "-m", message]);
}

/// The text of the log buffer once its task has filled it.
fn log_text(s: &mut Server, wanted: &str) -> String {
    until(s, |s| {
        diff_buffer(s, "*vc-log: ")
            .or_else(|| {
                s.editor
                    .buffers()
                    .find(|(_, open)| open.name().starts_with("*vc-log: "))
                    .map(|(_, open)| (open.buffer().text().to_string(), Vec::new()))
            })
            .is_some_and(|(text, _)| text.contains(wanted))
    });
    s.editor
        .buffers()
        .find(|(_, open)| open.name().starts_with("*vc-log: "))
        .map(|(_, open)| open.buffer().text().to_string())
        .unwrap()
}

#[test]
fn l_opens_the_log_with_its_graph_and_filters_it() {
    let r = repository("vc-log-graph", &[("a.txt", b"a\n")]);
    identity(&r);
    git(&r, &["checkout", "-q", "-b", "feature"]);
    commit_file(&r, "f.txt", "f\n", "feature work");
    git(&r, &["checkout", "-q", "main"]);
    commit_file(&r, "m.txt", "m\n", "main work");
    git(
        &r,
        &["merge", "-q", "--no-ff", "-m", "merge feature", "feature"],
    );
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.heard();

    s.run("l l");
    let text = log_text(&mut s, "merge feature");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("Log of main · 4 commits"), "{text}");
    assert!(
        lines[2].contains("○─╮")
            && lines[2].contains("[main]")
            && lines[2].contains("merge feature"),
        "{text}"
    );
    assert!(
        text.contains('╯') && text.contains("feature work") && text.contains("first"),
        "{text}"
    );
    // The branch HEAD is on carries the name, and the author and the age follow.
    assert!(lines[2].contains("  t  "), "{text}");
    // The commit at the cursor is shown beside the log, and follows it.
    let pane = |s: &Server| {
        s.editor
            .buffers()
            .find(|(_, open)| open.name() == "*vc-commit*")
            .map(|(_, open)| open.buffer().text().to_string())
            .unwrap_or_default()
    };
    until(&mut s, |s| pane(s).contains("merge feature"));
    assert!(s.text().starts_with("Log of"), "the log keeps the keys");
    s.run("n");
    until(&mut s, |s| {
        !pane(s).contains("merge feature") && pane(s).contains("work")
    });

    // The menu's switch and filter: only first parents, then by message.
    s.run("l - f l");
    let text = log_text(&mut s, "--first-parent");
    assert!(
        !text.contains("feature work") && text.contains("main work"),
        "{text}"
    );
    s.run("l - g f e a t u r e RET l");
    let text = log_text(&mut s, "--grep=feature");
    assert!(
        text.contains("merge feature") && !text.contains("main work"),
        "{text}"
    );

    // A file's log, and a range; a name that is an option is refused.
    s.run("l f f . t x t RET");
    let text = log_text(&mut s, "· f.txt");
    assert!(
        text.contains("feature work") && !text.contains("main work"),
        "{text}"
    );
    s.run("l r f e a t u r e . . m a i n RET");
    let text = log_text(&mut s, "feature..main");
    assert!(
        text.contains("main work") && !text.contains("feature work"),
        "{text}"
    );
    s.run("l o - - o u t p u t = x RET");
    let text = log_text(&mut s, "is not");
    assert!(!r.0.join("x").exists(), "{text}");
}

#[test]
fn a_long_history_is_read_a_page_at_a_time() {
    let r = repository("vc-log-pages", &[("a.txt", b"0\n")]);
    identity(&r);
    // 230 commits in one go, without 230 Git runs of this test's.
    let mut stream = String::new();
    for n in 1..=230 {
        let from = if n == 1 {
            "from refs/heads/main^0\n"
        } else {
            ""
        };
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter t <t@t> {} +0000\ndata 3\nc{}\n{from}\n",
            1_700_000_000 + n,
            n % 10
        ));
    }
    let mut importer = Command::new("git")
        .args(["fast-import", "--quiet", "--force"])
        .current_dir(&r.0)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        importer
            .stdin
            .take()
            .unwrap()
            .write_all(stream.as_bytes())
            .unwrap();
    }
    assert!(importer.wait().unwrap().success());
    git(&r, &["reset", "-q", "--hard", "main"]);
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.heard();
    s.run("l l");
    let text = log_text(&mut s, "more commits");
    assert!(
        text.lines()
            .next()
            .unwrap()
            .contains("200 of 231 commits, more below"),
        "{text}"
    );
    // Going down to near the end reads the next page; the cursor stays on its commit.
    for _ in 0..195 {
        s.run("n");
    }
    let text = log_text(&mut s, "main · 231 commits");
    assert!(!text.contains("more commits"), "{text}");
}

#[test]
fn a_commit_is_shown_and_checked_out_cherry_picked_reverted_and_reset_after_asking() {
    let r = repository("vc-log-acts", &[("a.txt", b"one\n")]);
    identity(&r);
    commit_file(&r, "a.txt", "two\n", "second");
    commit_file(&r, "b.txt", "b\n", "third");
    git(&r, &["checkout", "-q", "-b", "side", "HEAD~2"]);
    commit_file(&r, "c.txt", "c\n", "side work");
    git(&r, &["checkout", "-q", "main"]);
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "third");

    // RET shows the commit in the diff buffer.
    s.run("RET");
    let short = git_text(&r, &["rev-parse", "--short=7", "HEAD"])
        .trim()
        .to_owned();
    let (text, _) = shown(&mut s, &format!("*vc-diff: {short}*"));
    assert!(
        text.starts_with("commit ") && text.contains("third") && text.contains("▾ b.txt"),
        "{text}"
    );
    // From the commit's buffer: no stops everything.
    s.run("V");
    s.run("RET");
    assert!(s.heard().contains(&"Nothing done".to_owned()));
    assert_eq!(git_text(&r, &["rev-list", "--count", "HEAD"]).trim(), "3");
    s.run("q");

    // Revert, from the log: asks, then makes a new commit.
    s.run("V");
    s.run("y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["rev-list", "--count", "HEAD"]).trim() == "4"
    });
    assert!(git_text(&r, &["log", "-1", "--format=%s"]).starts_with("Revert \"third\""));
    assert!(!r.0.join("b.txt").exists());
    log_text(&mut s, "Revert \"third\"");

    // Checkout of the commit before the revert leaves a detached HEAD.
    s.run("n");
    s.run("o y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["rev-parse", "--abbrev-ref", "HEAD"]).trim() == "HEAD"
    });
    assert!(r.0.join("b.txt").exists());
    git(&r, &["checkout", "-q", "main"]);

    // A cherry-pick of the side branch's one commit, from the log of that range.
    s.run("l r m a i n . . s i d e RET");
    log_text(&mut s, "main..side");
    until(&mut s, |s| {
        s.editor
            .buffers()
            .any(|(_, o)| o.buffer().text().to_string().contains("side work"))
    });
    s.run("A y e s RET");
    until(&mut s, |_| r.0.join("c.txt").exists());
    assert_eq!(
        git_text(&r, &["log", "-1", "--format=%s"]).trim(),
        "side work"
    );
}

#[test]
fn a_hard_reset_says_it_discards_and_asks_twice_before_it_does() {
    let r = repository("vc-log-reset", &[("a.txt", b"one\n")]);
    identity(&r);
    commit_file(&r, "a.txt", "two\n", "second");
    commit_file(&r, "a.txt", "three\n", "third");
    std::fs::write(r.0.join("a.txt"), "dirty\n").unwrap();
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "third");
    s.run("n");
    // The kinds of reset are offered, with what each loses; hard asks plainly.
    s.run("X");
    s.run("h a r d RET");
    s.run("RET");
    assert!(s.heard().contains(&"Nothing done".to_owned()));
    assert_eq!(
        std::fs::read_to_string(r.0.join("a.txt")).unwrap(),
        "dirty\n"
    );
    s.run("X h a r d RET");
    s.run("y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["rev-list", "--count", "HEAD"]).trim() == "2"
    });
    assert_eq!(std::fs::read_to_string(r.0.join("a.txt")).unwrap(), "two\n");

    // Soft keeps the change staged: reset back to the first commit.
    s.run("l l");
    log_text(&mut s, "first");
    s.run("n X s o f t RET y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["rev-list", "--count", "HEAD"]).trim() == "1"
    });
    assert_eq!(
        git_text(&r, &["diff", "--cached", "--name-only"]).trim(),
        "a.txt"
    );
}

#[test]
fn git_refusing_a_change_is_said_with_its_reason_and_a_repository_naming_a_filter_is_refused() {
    let r = repository("vc-log-refuse", &[("a.txt", b"one\n")]);
    identity(&r);
    commit_file(&r, "a.txt", "two\n", "second");
    git(&r, &["checkout", "-q", "-b", "side", "HEAD~1"]);
    commit_file(&r, "a.txt", "side\n", "side change");
    git(&r, &["checkout", "-q", "main"]);
    let mut s = server_in(&r, "a.txt");
    // Cherry-picking the side change onto main conflicts: Git's reason is the message.
    let said = call(
        &mut s,
        &format!(
            "(vc-git-act \"{}\" \"cherry-pick\" \"side\" \"\")",
            r.0.display()
        ),
    );
    assert!(said.contains("Git failed"), "{said}");
    git(&r, &["cherry-pick", "--abort"]);
    // Options are not names.
    let said = call(
        &mut s,
        &format!(
            "(vc-git-act \"{}\" \"checkout\" \"--orphan=x\" \"\")",
            r.0.display()
        ),
    );
    assert!(said.contains("not a revision"), "{said}");
    let said = call(
        &mut s,
        &format!(
            "(vc-git-act \"{}\" \"reset\" \"HEAD\" \"--hard\")",
            r.0.display()
        ),
    );
    assert!(said.contains("not soft, mixed or hard"), "{said}");
    // A filter named by the repository would run on a checkout.
    git(&r, &["config", "filter.x.smudge", "touch /tmp/vyne-ran-it"]);
    let said = call(
        &mut s,
        &format!(
            "(vc-git-act \"{}\" \"checkout\" \"HEAD~1\" \"\")",
            r.0.display()
        ),
    );
    assert!(said.contains("filter or a merge driver"), "{said}");
    assert_eq!(
        git_text(&r, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
}

// G7: branches, checkout and worktrees.

/// What a call to Scheme comes to, shown; a failure is its reason.
fn value(s: &mut Server, code: &str) -> String {
    s.command(
        "probe-value",
        "C-c v",
        &format!("(message! cx (to-string (with-handler (lambda (e) (to-string e)) {code})))"),
    );
    s.run("C-c v");
    s.heard().pop().unwrap_or_default()
}

/// The rows of a helper that lists, a row a line with its cells between bars.
fn listed(s: &mut Server, code: &str) -> Vec<Vec<String>> {
    let said = value(
        s,
        &format!("(string-join (map (lambda (row) (string-join row \"|\")) {code}) \";;\")"),
    );
    said.split(";;")
        .filter(|line| !line.is_empty())
        .map(|line| line.split('|').map(str::to_owned).collect())
        .collect()
}

/// A repository cloned from another, which has a branch of its own, and the helpers.
fn branched(test: &str) -> (Directory, Directory, Server) {
    let remote = repository(&format!("{test}-remote"), &[("a.txt", b"a\n")]);
    identity(&remote);
    git(&remote, &["branch", "feature"]);
    let r = Directory::with(&format!("{test}-local"), &[]);
    git(&r, &["clone", "-q", &remote.0.display().to_string(), "."]);
    identity(&r);
    commit_file(&r, "b.txt", "b\n", "local one");
    commit_file(&remote, "c.txt", "c\n", "remote one");
    git(&r, &["fetch", "-q"]);
    git(&r, &["branch", "spike"]);
    let s = server_in(&r, "a.txt");
    (remote, r, s)
}

#[test]
fn branches_are_listed_in_one_read_with_their_upstream_and_worktree() {
    let (_remote, r, mut s) = branched("vc-br-list");
    let root = r.0.display().to_string();
    let rows = listed(&mut s, &format!("(vc-git-branches \"{root}\")"));
    let name = |kind: &str, n: &str| {
        rows.iter()
            .find(|row| row[0] == kind && row[1] == n)
            .cloned()
    };
    let main = name("local", "main").expect("main");
    // Name, upstream, ahead, behind, subject, here, and the worktree that has it.
    assert_eq!(
        (&main[2][..], &main[3][..], &main[4][..]),
        ("origin/main", "1", "1"),
        "{main:?}"
    );
    assert_eq!(
        (&main[6][..], &main[9][..], &main[10][..]),
        ("local one", "1", &root[..]),
        "{main:?}"
    );
    let spike = name("local", "spike").expect("spike");
    assert_eq!(
        (&spike[2][..], &spike[9][..], &spike[10][..]),
        ("", "", ""),
        "{spike:?}"
    );
    assert!(name("remote", "origin/feature").is_some() && name("remote", "origin/main").is_some());
    assert!(name("remote", "origin/HEAD").is_none());
    // The locals come first.
    assert!(
        rows.iter().position(|row| row[0] == "remote")
            > rows.iter().rposition(|row| row[0] == "local")
    );
}

#[test]
fn branches_are_made_renamed_deleted_and_followed_only_by_names_git_accepts() {
    let (_remote, r, mut s) = branched("vc-br-act");
    let root = r.0.display().to_string();
    let act = |s: &mut Server, action: &str, name: &str, other: &str, track: bool| {
        let track = if track { "#t" } else { "#f" };
        value(
            s,
            &format!("(vc-git-branch-act \"{root}\" \"{action}\" \"{name}\" \"{other}\" {track})"),
        )
    };
    let heads = || {
        git_text(
            &r,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        )
    };

    assert_eq!(act(&mut s, "create", "topic", "spike", false), "topic");
    assert!(act(&mut s, "create", "topic", "", false).contains("already a branch"));
    // A name that is an option, a shorthand or not a name at all never reaches a command.
    for bad in [
        "-x", "--detach", "a..b", "@{-1}", "HEAD", "bad name", "x~1", "",
    ] {
        let said = act(&mut s, "create", bad, "", false);
        assert!(said.contains("is not a branch name"), "{bad}: {said}");
    }
    assert!(act(&mut s, "create", "ok", "--output=x", false).contains("not a revision"));
    assert!(!r.0.join("x").exists());
    assert_eq!(act(&mut s, "rename", "topic", "topic2", false), "topic2");
    assert!(heads().contains("topic2") && !heads().lines().any(|line| line == "topic"));
    assert_eq!(act(&mut s, "delete", "topic2", "", false), "topic2");
    assert!(!heads().contains("topic2"));

    // A branch with a commit of its own is not deleted by the safe delete; the forced one is.
    git(&r, &["switch", "-q", "spike"]);
    commit_file(&r, "u.txt", "u\n", "only on spike");
    git(&r, &["switch", "-q", "main"]);
    assert!(act(&mut s, "delete", "spike", "", false).contains("not fully merged"));
    assert!(heads().contains("spike"));
    assert_eq!(act(&mut s, "delete-force", "spike", "", false), "spike");
    assert!(!heads().contains("spike"));
    // The branch checked out is not deleted.
    assert!(act(&mut s, "delete", "main", "", false).contains("Git failed"));

    // A remote branch gets a local one that follows it; an upstream is set and unset.
    assert_eq!(
        act(&mut s, "create-checkout", "feature", "origin/feature", true),
        "feature"
    );
    assert_eq!(
        git_text(&r, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "feature"
    );
    assert_eq!(
        git_text(&r, &["config", "branch.feature.remote"]).trim(),
        "origin"
    );
    assert_eq!(act(&mut s, "upstream", "feature", "", false), "feature");
    assert!(
        Command::new("git")
            .args(["config", "branch.feature.merge"])
            .current_dir(&r.0)
            .output()
            .unwrap()
            .stdout
            .is_empty()
    );
    assert_eq!(
        act(&mut s, "upstream", "feature", "origin/feature", false),
        "feature"
    );
    assert_eq!(
        git_text(&r, &["config", "branch.feature.merge"]).trim(),
        "refs/heads/feature"
    );
    assert!(act(&mut s, "upstream", "feature", "nowhere", false).contains("is not a branch"));
    assert!(act(&mut s, "checkout", "nope", "", false).contains("not a local branch"));
    assert!(act(&mut s, "frobnicate", "main", "", false).contains("not something to do"));
}

#[test]
fn a_checkout_over_changes_is_refused_by_git_and_never_forced() {
    let (_remote, r, mut s) = branched("vc-br-dirty");
    let root = r.0.display().to_string();
    git(&r, &["switch", "-q", "-c", "other"]);
    commit_file(&r, "a.txt", "other\n", "other edit");
    git(&r, &["switch", "-q", "main"]);
    std::fs::write(r.0.join("a.txt"), "mine\n").unwrap();
    let said = value(
        &mut s,
        &format!("(vc-git-branch-act \"{root}\" \"checkout\" \"other\" \"\" #f)"),
    );
    assert!(
        // Newer Git leaves out the advice to commit or stash.
        said.contains("Git failed")
            && (said.contains("commit your changes") || said.contains("would be overwritten")),
        "{said}"
    );
    assert_eq!(
        git_text(&r, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(
        std::fs::read_to_string(r.0.join("a.txt")).unwrap(),
        "mine\n"
    );
    // A repository that names a filter has nothing checked out by Vyne.
    git(&r, &["checkout", "--", "a.txt"]);
    git(&r, &["config", "filter.x.smudge", "touch /tmp/vyne-ran-it"]);
    let said = value(
        &mut s,
        &format!("(vc-git-branch-act \"{root}\" \"checkout\" \"other\" \"\" #f)"),
    );
    assert!(said.contains("filter or a merge driver"), "{said}");
}

#[test]
fn a_branch_is_spun_off_reset_and_forced_and_a_worktree_is_detached_moved_and_locked() {
    let (_remote, r, mut s) = branched("vc-g7-more");
    let root = r.0.display().to_string();
    let act = |s: &mut Server, action: &str, name: &str, other: &str| {
        value(
            s,
            &format!("(vc-git-branch-act \"{root}\" \"{action}\" \"{name}\" \"{other}\" #f)"),
        )
    };
    let rev = |name: &str| git_text(&r, &["rev-parse", name]).trim().to_owned();
    let main_before = rev("main");
    // Spin-off: the local commit goes to the new branch, which is checked out; main goes
    // back to origin/main.
    assert_eq!(act(&mut s, "spin-off", "hotfix", ""), "hotfix");
    assert_eq!(
        git_text(&r, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "hotfix"
    );
    assert_eq!(rev("hotfix"), main_before);
    assert_eq!(rev("main"), rev("origin/main"));
    assert!(act(&mut s, "spin-off", "hotfix", "").contains("already a branch"));
    // A branch with no upstream has nothing to go back to.
    assert!(act(&mut s, "spin-off", "again", "").contains("no upstream"));
    // Reset: another branch is moved; the one checked out is left to the log's reset.
    assert_eq!(act(&mut s, "reset", "spike", "origin/main"), "spike");
    assert_eq!(rev("spike"), rev("origin/main"));
    assert!(act(&mut s, "reset", "hotfix", "origin/main").contains("is checked out"));
    assert!(
        act(&mut s, "reset", "spike", "--oops").contains("Git failed")
            || act(&mut s, "reset", "spike", "--oops").contains("not")
    );
    // A forced check out throws the changes away, as a plain one would refuse to.
    std::fs::write(r.0.join("b.txt"), "changed\n").unwrap();
    assert!(act(&mut s, "checkout", "spike", "").contains("Git failed"));
    assert_eq!(act(&mut s, "checkout-force", "spike", ""), "spike");
    assert_eq!(git_text(&r, &["status", "--porcelain"]).trim(), "");

    let place = Directory::with("vc-g7-more-place", &[]);
    let at = |name: &str| place.0.join(name).display().to_string();
    let tree = |s: &mut Server, action: &str, path: &str, branch: &str| {
        value(
            s,
            &format!("(vc-git-worktree-act \"{root}\" \"{action}\" \"{path}\" \"{branch}\" \"\")"),
        )
    };
    assert_eq!(
        tree(&mut s, "add-detached", &at("loose"), "main"),
        at("loose")
    );
    let head = git_text(
        &r,
        &["-C", &at("loose"), "rev-parse", "--abbrev-ref", "HEAD"],
    );
    assert_eq!(head.trim(), "HEAD");
    assert_eq!(
        tree(&mut s, "move", &at("loose"), &at("moved")),
        at("moved")
    );
    assert!(place.0.join("moved/a.txt").exists() && !place.0.join("loose").exists());
    assert_eq!(
        tree(&mut s, "lock", &at("moved"), "agent working"),
        at("moved")
    );
    let rows = listed(&mut s, &format!("(vc-git-worktrees \"{root}\")"));
    let locked = rows.iter().find(|row| row[0].ends_with("/moved")).unwrap();
    assert_eq!(
        (&locked[4][..], &locked[5][..]),
        ("1", "agent working"),
        "{locked:?}"
    );
    // A locked worktree is not moved or removed by the plain commands; unlock lets it.
    assert!(tree(&mut s, "move", &at("moved"), &at("again")).contains("Git failed"));
    assert_eq!(tree(&mut s, "unlock", &at("moved"), ""), at("moved"));
    // The main worktree and one that is not a worktree stay.
    assert!(tree(&mut s, "move", &root, &at("elsewhere")).contains("main worktree"));
    assert!(tree(&mut s, "lock", &at("nothing"), "").contains("not a worktree"));
    assert!(tree(&mut s, "lock", &at("moved"), "two\nlines").contains("one line"));
}

#[test]
fn a_branch_of_a_remote_is_deleted_there_by_a_push_run_as_a_process() {
    let (remote, r, mut s) = branched("vc-g7-remote-delete");
    let root = r.0.display().to_string();
    s.command(
        "del-remote",
        "C-c D",
        &format!("(begin (vc-run! cx \"{root}\" \"push-delete\" (list) \"origin\" \"feature\" \"\") (vc-process-show! cx \"{root}\"))"),
    );
    s.run("C-c D");
    until(&mut s, started);
    let command = run_process(&mut s);
    assert!(
        command
            .windows(2)
            .any(|pair| pair == ["--delete", "--end-of-options"]),
        "{command:?}"
    );
    until(&mut s, |_| {
        !git_text(&remote, &["branch", "--list", "feature"]).contains("feature")
    });
    // Only a branch of a remote: a remote or branch that is not one never reaches Git.
    let said = value(
        &mut s,
        &format!(
            "(vc-run! cx \"{root}\" \"push-delete\" (list) \"--upload-pack=x\" \"main\" \"\")"
        ),
    );
    assert!(!said.is_empty());
    assert!(git_text(&remote, &["branch", "--list", "main"]).contains("main"));
}

#[test]
fn worktrees_are_added_listed_removed_with_a_question_for_changes_and_pruned() {
    let (_remote, r, mut s) = branched("vc-wt-act");
    let root = r.0.display().to_string();
    let place = Directory::with("vc-wt-place", &[]);
    let at = |name: &str| place.0.join(name).display().to_string();
    let act = |s: &mut Server, action: &str, path: &str, branch: &str| {
        value(
            s,
            &format!("(vc-git-worktree-act \"{root}\" \"{action}\" \"{path}\" \"{branch}\" \"\")"),
        )
    };
    let trees = |s: &mut Server| listed(s, &format!("(vc-git-worktrees \"{root}\")"));

    assert_eq!(act(&mut s, "add", &at("one"), "spike"), at("one"));
    assert_eq!(act(&mut s, "add-new", &at("two"), "fresh"), at("two"));
    assert!(place.0.join("one/a.txt").exists());
    let rows = trees(&mut s);
    assert_eq!(rows.len(), 3, "{rows:?}");
    // Path, HEAD, branch, main, locked, why, prunable, changed, here.
    assert_eq!(
        (&rows[0][2][..], &rows[0][3][..], &rows[0][8][..]),
        ("main", "1", "1"),
        "{rows:?}"
    );
    let one = rows.iter().find(|row| row[2] == "spike").unwrap();
    assert!(
        one[0].ends_with("/one") && one[3].is_empty() && one[7] == "0" && one[8].is_empty(),
        "{one:?}"
    );
    assert_eq!(
        listed(&mut s, &format!("(vc-git-branches \"{root}\")"))
            .iter()
            .find(|row| row[1] == "spike")
            .unwrap()[10],
        one[0]
    );

    // Paths that climb or reach into .git are refused before Git is asked; so are bad branches.
    for path in ["../x", "a/../b", "/x/.git/y", "", &format!("{root}/.git/w")] {
        let said = act(&mut s, "add", path, "spike");
        assert!(
            said.contains("not a place for a worktree"),
            "{path}: {said}"
        );
    }
    assert!(act(&mut s, "add-new", &at("three"), "-x").contains("not a branch name"));
    assert!(act(&mut s, "add", &at("three"), "nope").contains("not a local branch"));
    assert!(act(&mut s, "add-new", &at("three"), "spike").contains("already a branch"));
    assert!(!place.0.join("three").exists());

    // Removing one with changes is refused, saying how; forcing is a separate action.
    std::fs::write(place.0.join("one/new.txt"), "x").unwrap();
    assert_eq!(
        trees(&mut s).iter().find(|row| row[2] == "spike").unwrap()[7],
        "1"
    );
    let said = act(&mut s, "remove", &at("one"), "");
    assert!(
        said.contains("--force") && place.0.join("one").exists(),
        "{said}"
    );
    assert_eq!(act(&mut s, "remove-force", &at("one"), ""), at("one"));
    assert!(!place.0.join("one").exists());
    // A locked one is refused with Git's reason, even when forced once; the main one never goes.
    git(
        &r,
        &["worktree", "lock", "--reason", "agent working", &at("two")],
    );
    let rows = trees(&mut s);
    let two = rows.iter().find(|row| row[2] == "fresh").unwrap();
    assert_eq!(
        (&two[4][..], &two[5][..]),
        ("1", "agent working"),
        "{two:?}"
    );
    assert!(act(&mut s, "remove-force", &at("two"), "").contains("Git failed"));
    assert!(place.0.join("two").exists());
    assert!(act(&mut s, "remove", &root, "").contains("main worktree"));
    git(&r, &["worktree", "unlock", &at("two")]);

    // A worktree whose directory is gone is stale until pruned.
    std::fs::remove_dir_all(place.0.join("two")).unwrap();
    let rows = trees(&mut s);
    assert!(rows.iter().any(|row| !row[6].is_empty()), "{rows:?}");
    assert_eq!(act(&mut s, "prune", "", ""), "");
    assert_eq!(trees(&mut s).len(), 1);
}

#[test]
fn the_b_menu_checks_out_and_deletes_after_asking_and_the_table_shows_the_branches() {
    let (_remote, r, mut s) = branched("vc-br-ui");
    s.run("C-x g");
    s.heard();
    let list = format!(
        "*vc-branches: {}*",
        r.0.file_name().unwrap().to_str().unwrap()
    );
    let names = |s: &Server| -> Vec<String> {
        s.editor
            .surfaces()
            .by_name(&list)
            .map(|surface| {
                surface
                    .shown("table", "branches")
                    .iter()
                    .map(|one| one.row.text.clone())
                    .filter(|text| !text.starts_with('▾'))
                    .collect()
            })
            .unwrap_or_default()
    };
    // b B: the list, one row for each branch, local ones first, under a heading each:
    // "Local" and the remote's name, as the canvas has them.
    s.run("b B");
    until(&mut s, |s| names(s).len() == 4);
    let headings: Vec<String> = s
        .editor
        .surfaces()
        .by_name(&list)
        .unwrap()
        .shown("table", "branches")
        .iter()
        .map(|one| one.row.text.clone())
        .filter(|text| text.starts_with('▾'))
        .collect();
    assert_eq!(headings, ["▾ Local (2)", "▾ origin (2)"]);
    let shown = names(&s);
    assert!(
        shown[0].starts_with("● main") && shown.iter().any(|name| name.trim() == "spike"),
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|name| name.trim() == "origin/feature"),
        "{shown:?}"
    );
    let cursor =
        |s: &Server| s.editor.surfaces().by_name(&list).unwrap().cursors["branches"].clone();
    let to = |s: &mut Server, key: &str| {
        for _ in 0..8 {
            if cursor(s) == key {
                return;
            }
            s.run("C-n");
        }
        panic!("no row {key}: at {}", cursor(s));
    };
    // The cursor begins on the branch that is checked out; down to spike, then k and no.
    assert_eq!(cursor(&s), "local:main");
    to(&mut s, "local:spike");
    s.run("k");
    s.run("n o RET");
    assert!(s.heard().contains(&"Nothing done".to_owned()));
    assert!(git_text(&r, &["branch", "--list", "spike"]).contains("spike"));
    s.run("k");
    s.run("y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["branch", "--list", "spike"])
            .trim()
            .is_empty()
    });
    until(&mut s, |s| names(s).len() == 3);
    // RET on a remote branch makes a local one that follows it and checks it out.
    to(&mut s, "remote:origin/feature");
    s.run("RET");
    until(&mut s, |_| {
        git_text(&r, &["rev-parse", "--abbrev-ref", "HEAD"]).trim() == "feature"
    });
}

#[test]
fn the_z_menu_adds_visits_and_removes_worktrees_asking_twice_for_one_with_changes() {
    let (_remote, r, mut s) = branched("vc-wt-ui");
    // The default path is a sibling of the repository, named for it and the branch.
    let sibling = Directory(r.0.with_file_name(format!(
        "{}-spike",
        r.0.file_name().unwrap().to_str().unwrap()
    )));
    let one = sibling.0.clone();
    s.run("C-x g");
    s.heard();
    // Z b: a branch, then the path; the path asked for starts as a sibling of the repository.
    s.run("Z b");
    let listed = found(&mut s);
    assert!(
        listed
            .iter()
            .any(|candidate| candidate.starts_with("spike ")),
        "{listed:?}"
    );
    s.run("s p i k e");
    found(&mut s);
    s.run("RET");
    s.run("RET");
    until(&mut s, |_| one.join("a.txt").exists());
    let head = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&one)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "spike");

    // The list: two rows, the cursor on this window's.
    s.run("Z l");
    let list = format!(
        "*vc-worktrees: {}*",
        r.0.file_name().unwrap().to_str().unwrap()
    );
    let rows = |s: &Server| -> Vec<String> {
        s.editor
            .surfaces()
            .by_name(&list)
            .map(|surface| {
                surface
                    .shown("table", "worktrees")
                    .iter()
                    .map(|one| one.row.text.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    until(&mut s, |s| rows(s).len() == 2);

    let cursor =
        |s: &Server| s.editor.surfaces().by_name(&list).unwrap().cursors["worktrees"].clone();
    assert!(
        cursor(&s).trim_end_matches('/') == r.0.display().to_string().trim_end_matches('/')
            || cursor(&s).ends_with("local"),
        "{}",
        cursor(&s)
    );
    while !cursor(&s).ends_with("-spike") {
        s.run("C-n");
    }
    // k asks; a change in the worktree makes Git refuse, and a second question says it is lost.
    std::fs::write(one.join("new.txt"), "x").unwrap();
    // k asks; a change in the worktree makes Git refuse and say K asks again, plainly.
    std::fs::write(one.join("new.txt"), "x").unwrap();
    s.run("k");
    s.run("y e s RET");
    s.next_report();
    s.settle();
    let said = s.heard().join(" ");
    assert!(
        said.contains("K removes it anyway") && one.exists(),
        "{said}"
    );
    s.run("K");
    s.run("n o RET");
    assert!(one.exists());
    s.run("K");
    s.run("y e s RET");
    until(&mut s, |_| !one.exists());
}

#[test]
fn a_branch_with_commits_of_its_own_is_deleted_only_by_d_after_a_plain_question() {
    let (_remote, r, mut s) = branched("vc-br-force");
    git(&r, &["switch", "-q", "spike"]);
    commit_file(&r, "u.txt", "u\n", "only on spike");
    git(&r, &["switch", "-q", "main"]);
    s.run("C-x g");
    s.heard();
    s.run("b B");
    let list = format!(
        "*vc-branches: {}*",
        r.0.file_name().unwrap().to_str().unwrap()
    );
    let cursor = |s: &Server| {
        s.editor
            .surfaces()
            .by_name(&list)
            .and_then(|surface| surface.cursors.get("branches").cloned())
            .unwrap_or_default()
    };
    until(&mut s, |s| cursor(s) == "local:main");
    for _ in 0..6 {
        if cursor(&s) == "local:spike" {
            break;
        }
        // The branch with the newest commit is listed first.
        s.run("C-p");
    }
    assert_eq!(cursor(&s), "local:spike");
    // k asks, Git refuses, and the message points to D.
    s.run("k");
    s.run("y e s RET");
    s.next_report();
    s.settle();
    let said = s.heard().join(" ");
    assert!(
        said.contains("not fully merged") && said.contains("D deletes it anyway"),
        "{said}"
    );
    assert!(git_text(&r, &["branch", "--list", "spike"]).contains("spike"));
    // D asks that the commits may be lost for good, and no leaves them.
    s.run("D");
    s.run("n o RET");
    assert!(git_text(&r, &["branch", "--list", "spike"]).contains("spike"));
    s.run("D");
    s.run("y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["branch", "--list", "spike"])
            .trim()
            .is_empty()
    });
}

// G8a: fetch, pull, push, merge and rebase, and the process buffer.

/// A bare remote, a clone of it that has one commit of its own and a second clone that
/// pushed two commits to the same file: fetching brings them, pushing is rejected and
/// pulling conflicts. Returns the remote, the clone and a server in it.
fn diverged(test: &str) -> (Directory, Directory, Directory, Server) {
    let remote = Directory::with(&format!("{test}-remote"), &[]);
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let url = remote.0.display().to_string();
    let me = Directory::with(&format!("{test}-me"), &[]);
    git(&me, &["clone", "-q", &url, "."]);
    identity(&me);
    git(&me, &["config", "commit.gpgsign", "false"]);
    commit_file(&me, "f", "one\n", "one");
    commit_file(&me, "g", "base\n", "base");
    git(&me, &["push", "-q", "origin", "main"]);
    let other = Directory::with(&format!("{test}-other"), &[]);
    git(&other, &["clone", "-q", &url, "."]);
    identity(&other);
    git(&other, &["config", "commit.gpgsign", "false"]);
    commit_file(&other, "f", "two-other\n", "other: change f");
    commit_file(&other, "g", "base\nmore\n", "other: change g");
    git(&other, &["push", "-q", "origin", "main"]);
    commit_file(&me, "f", "two-me\n", "me: change f");
    let s = server_in(&me, "f");
    (remote, me, other, s)
}

/// The line `vc-git-command` builds, or the reason it was refused.
fn built(
    s: &mut Server,
    root: &str,
    verb: &str,
    options: &[&str],
    remote: &str,
    branch: &str,
) -> Result<Vec<String>, String> {
    let options: Vec<String> = options.iter().map(|o| format!("\"{o}\"")).collect();
    let said = value(
        s,
        &format!(
            "(string-join (vc-git-command \"{root}\" \"{verb}\" (list {}) \"{remote}\" \"{branch}\") \"@@@\")",
            options.join(" ")
        ),
    );
    let lines: Vec<String> = said.split("@@@").map(str::to_owned).collect();
    // A line that is built starts with the command as it is read.
    if lines.len() > 3 && lines.iter().any(|line| line == "/usr/bin/env") {
        Ok(lines)
    } else {
        Err(said)
    }
}

/// Runs a built line as Vyne's process runner would, in the repository, with both
/// outputs in one text. Returns the text and the exit code.
fn ran(root: &str, line: &[String]) -> (String, i64) {
    let done = Command::new(&line[1])
        .args(&line[2..])
        .current_dir(root)
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&done.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&done.stderr));
    (text, i64::from(done.status.code().unwrap_or(-1)))
}

/// What `vc-git-summary` says: state, line, hint and the output.
fn summary(s: &mut Server, root: &str, verb: &str, text: &str, code: i64) -> Vec<String> {
    let text = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    let said = value(
        s,
        &format!("(string-join (vc-git-summary \"{root}\" \"{verb}\" \"{text}\" {code}) \"@@@\")"),
    );
    said.split("@@@").map(str::to_owned).collect()
}

#[test]
fn remote_commands_run_with_the_protocols_limited_and_names_checked() {
    let (_remote, me, _other, mut s) = diverged("vc-g8-line");
    let root = me.0.display().to_string();
    let line = built(&mut s, &root, "fetch", &["--prune"], "origin", "").unwrap();
    let all = line.join(" ");
    for wanted in [
        "-c protocol.allow=never",
        "-c protocol.https.allow=always",
        "-c protocol.ssh.allow=always",
        "-c protocol.git.allow=always",
        "-c protocol.file.allow=always",
        "-c protocol.ext.allow=never",
        "-c commit.gpgsign=false",
        "-c core.hooksPath=/dev/null",
        "GIT_TERMINAL_PROMPT=0",
        "GIT_EDITOR=true",
        "GIT_ASKPASS=",
        "--progress",
        "--prune",
        "--end-of-options origin",
    ] {
        assert!(all.contains(wanted), "{wanted} in {all}");
    }
    assert_eq!(line[0], "git fetch --prune origin");
    // A push sends HEAD to the branch named, which never takes a leading +.
    let push = built(
        &mut s,
        &root,
        "push",
        &["--set-upstream"],
        "origin",
        "topic",
    )
    .unwrap()
    .join(" ");
    assert!(
        push.contains("--end-of-options origin HEAD:refs/heads/topic"),
        "{push}"
    );
    // Names and arguments that Git would take for something else are refused.
    for (verb, options, remote, branch, why) in [
        ("fetch", vec![], "-x", "", "not a remote"),
        (
            "fetch",
            vec![],
            "ext::sh -c touch /tmp/x",
            "",
            "not a remote",
        ),
        ("fetch", vec![], "nowhere", "", "not a remote"),
        ("push", vec![], "origin", "+main", "not a branch name"),
        ("push", vec![], "origin", "a..b", "not a branch name"),
        ("push", vec![], "origin", "-f", "not a branch name"),
        ("push", vec![], "origin", "", "A branch is needed"),
        (
            "push",
            vec!["--force"],
            "origin",
            "main",
            "not an argument of push",
        ),
        (
            "fetch",
            vec!["--upload-pack=x"],
            "origin",
            "",
            "not an argument of fetch",
        ),
        (
            "pull",
            vec!["--no-verify"],
            "origin",
            "main",
            "not an argument of pull",
        ),
        ("merge", vec![], "", "--orphan", "not a revision"),
        ("merge", vec![], "", "a..b", "not a commit"),
        ("rebase", vec![], "", "no-such-thing", "not a commit"),
        ("frobnicate", vec![], "", "", "not something to run"),
        ("skip", vec![], "", "", "Nothing is going on"),
    ] {
        let said = built(&mut s, &root, verb, &options, remote, branch).unwrap_err();
        assert!(said.contains(why), "{verb} {remote} {branch}: {said}");
    }
    // Force with lease is an argument of its own; plain force never is.
    assert!(
        built(
            &mut s,
            &root,
            "push",
            &["--force-with-lease"],
            "origin",
            "main"
        )
        .is_ok()
    );
}

#[test]
fn a_repository_that_names_a_program_for_the_remote_is_refused_with_why() {
    let (_remote, me, _other, mut s) = diverged("vc-g8-refuse");
    let root = me.0.display().to_string();
    for (name, value_) in [
        ("core.sshCommand", "touch /tmp/vyne-ran-it"),
        ("core.gitProxy", "touch /tmp/vyne-ran-it"),
        ("credential.helper", "!touch /tmp/vyne-ran-it"),
        ("credential.https://x.org.helper", "!touch /tmp/vyne-ran-it"),
        ("remote.origin.uploadpack", "touch /tmp/vyne-ran-it"),
        ("remote.origin.receivepack", "touch /tmp/vyne-ran-it"),
        ("remote.origin.vcs", "x"),
        (
            "url.ext::sh -c touch /tmp/vyne-ran-it %S.insteadOf",
            "https://x.org/",
        ),
    ] {
        git(&me, &["config", "--local", name, value_]);
        for verb in ["fetch", "pull", "push"] {
            let (remote, branch) = if verb == "fetch" {
                ("origin", "")
            } else {
                ("origin", "main")
            };
            let said = built(&mut s, &root, verb, &[], remote, branch).unwrap_err();
            assert!(
                said.contains("name a program") && said.contains("do it in a terminal"),
                "{name}: {said}"
            );
        }
        git(&me, &["config", "--local", "--unset-all", name]);
        assert!(
            built(&mut s, &root, "fetch", &[], "origin", "").is_ok(),
            "{name} was unset"
        );
    }
    // A setting that an included file of the repository's own config makes counts too.
    let extra = me.0.join(".git").join("extra.cfg");
    std::fs::write(&extra, "[core]\n\tsshCommand = touch /tmp/vyne-ran-it\n").unwrap();
    git(&me, &["config", "--local", "include.path", "extra.cfg"]);
    let said = built(&mut s, &root, "fetch", &[], "origin", "").unwrap_err();
    assert!(said.to_lowercase().contains("sshcommand"), "{said}");
    git(&me, &["config", "--local", "--unset", "include.path"]);
    // The user's own settings are theirs: a global one is not looked at.
    // A filter or a merge driver stops what checks files out, not a fetch or a push.
    git(&me, &["config", "merge.x.driver", "touch /tmp/vyne-ran-it"]);
    assert!(built(&mut s, &root, "fetch", &[], "origin", "").is_ok());
    assert!(built(&mut s, &root, "push", &[], "origin", "main").is_ok());
    for verb in ["pull", "merge", "rebase"] {
        let said = built(&mut s, &root, verb, &[], "origin", "main")
            .map(|_| String::new())
            .unwrap_or_else(|why| why);
        let target = if verb == "pull" { "origin" } else { "" };
        let said2 = built(
            &mut s,
            &root,
            verb,
            &[],
            target,
            if verb == "pull" {
                "main"
            } else {
                "origin/main"
            },
        )
        .unwrap_err();
        assert!(
            said2.contains("filter or a merge driver"),
            "{verb}: {said} {said2}"
        );
    }
}

#[test]
fn a_fetch_a_rejected_push_and_a_conflicting_pull_say_what_came_of_them() {
    let (_remote, me, _other, mut s) = diverged("vc-g8-runs");
    let root = me.0.display().to_string();
    // Fetch: the two commits of the other clone are new.
    let line = built(&mut s, &root, "fetch", &[], "origin", "").unwrap();
    let (text, code) = ran(&root, &line);
    let said = summary(&mut s, &root, "fetch", &text, code);
    assert_eq!(said[0], "ok", "{said:?} {text}");
    assert!(said[1].contains("2 new commits on main"), "{said:?}");
    let again = ran(&root, &line);
    let said = summary(&mut s, &root, "fetch", &again.0, again.1);
    assert_eq!(
        (said[0].as_str(), said[1].as_str()),
        ("ok", "nothing new"),
        "{said:?}"
    );
    // Push: refused, because the remote has commits that are not here.
    let line = built(&mut s, &root, "push", &[], "origin", "main").unwrap();
    let (text, code) = ran(&root, &line);
    assert_ne!(code, 0);
    let said = summary(&mut s, &root, "push", &text, code);
    assert_eq!(
        (said[0].as_str(), said[2].as_str()),
        ("failed", "rejected"),
        "{said:?} {text}"
    );
    assert!(said[1].contains("rejected"), "{said:?}");
    assert_eq!(
        value(
            &mut s,
            &format!("(vc-git-behind \"{root}\" \"origin\" \"main\")")
        ),
        "2"
    );
    // Pull with a merge stops at the conflict, which is a merge going on.
    let line = built(&mut s, &root, "pull", &[], "origin", "main").unwrap();
    let (text, code) = ran(&root, &line);
    let said = summary(&mut s, &root, "pull", &text, code);
    assert_eq!(
        (said[0].as_str(), said[2].as_str()),
        ("stopped", "conflict"),
        "{said:?} {text}"
    );
    let now = value(
        &mut s,
        &format!("(string-join (vc-git-operation \"{root}\") \"|\")"),
    );
    assert!(now.starts_with("merge|"), "{now}");
    assert_eq!(
        value(
            &mut s,
            &format!("(string-join (vc-git-conflicts \"{root}\") \"|\")")
        ),
        "f"
    );
    // Skipping a merge is refused; aborting it ends it.
    assert!(
        built(&mut s, &root, "skip", &[], "", "")
            .unwrap_err()
            .contains("cannot be skipped")
    );
    let line = built(&mut s, &root, "abort", &[], "", "").unwrap();
    let (text, code) = ran(&root, &line);
    assert_eq!(code, 0, "{text}");
    assert_eq!(summary(&mut s, &root, "abort", &text, code)[1], "aborted");
    assert!(
        value(
            &mut s,
            &format!("(string-join (vc-git-operation \"{root}\") \"|\")")
        )
        .starts_with('|')
    );
    // Pull with a rebase stops at the commit that conflicts: step 1 of 1.
    let line = built(&mut s, &root, "pull", &["--rebase"], "origin", "main").unwrap();
    let (text, code) = ran(&root, &line);
    let said = summary(&mut s, &root, "pull", &text, code);
    assert_eq!(said[0], "stopped", "{said:?} {text}");
    assert!(said[1].contains("at 1/1"), "{said:?}");
    let now = value(
        &mut s,
        &format!("(string-join (vc-git-operation \"{root}\") \"|\")"),
    );
    assert!(now.starts_with("rebase|1|1|main|"), "{now}");
    // Resolved and staged, it continues, and then a push goes through and sets the upstream.
    std::fs::write(me.0.join("f"), "settled\n").unwrap();
    git(&me, &["add", "f"]);
    let line = built(&mut s, &root, "continue", &[], "", "").unwrap();
    let (text, code) = ran(&root, &line);
    assert_eq!(code, 0, "{text}");
    assert_eq!(summary(&mut s, &root, "continue", &text, code)[0], "ok");
    let line = built(
        &mut s,
        &root,
        "push",
        &["--set-upstream"],
        "origin",
        "topic",
    )
    .unwrap();
    let (text, code) = ran(&root, &line);
    assert_eq!(code, 0, "{text}");
    let said = summary(&mut s, &root, "push", &text, code);
    assert_eq!(said[0], "ok", "{said:?}");
    assert!(said[1].contains("new branch"), "{said:?}");
    assert!(git_text(&me, &["ls-remote", "--heads", "origin"]).contains("refs/heads/topic"));
    // The rebase can be skipped, too: make it stop again, then skip.
    commit_file(&_other, "f", "three-other\n", "other: again");
    git(&_other, &["push", "-q", "origin", "main"]);
    commit_file(&me, "f", "again-me\n", "me: again");
    git(&me, &["fetch", "-q"]);
    let line = built(&mut s, &root, "rebase", &[], "", "origin/main").unwrap();
    let (text, code) = ran(&root, &line);
    assert_eq!(
        summary(&mut s, &root, "rebase", &text, code)[0],
        "stopped",
        "{text}"
    );
    let line = built(&mut s, &root, "skip", &[], "", "").unwrap();
    let (text, code) = ran(&root, &line);
    // The next commit conflicts as well, so it stops again, a step on.
    let said = summary(&mut s, &root, "skip", &text, code);
    assert_eq!(
        (said[0].as_str(), said[2].as_str()),
        ("stopped", "conflict"),
        "{said:?} {text}"
    );
    let line = built(&mut s, &root, "abort", &[], "", "").unwrap();
    assert_eq!(ran(&root, &line).1, 0);
}

#[test]
fn what_git_prints_has_no_password_in_it_and_a_missing_credential_is_said_plainly() {
    let (_remote, me, _other, mut s) = diverged("vc-g8-secret");
    let root = me.0.display().to_string();
    let text = "From https://me:s3cret-token@host.example/a/b.git\n * branch main -> FETCH_HEAD\nfatal: could not read Username for 'https://host.example': terminal prompts disabled\n";
    let said = summary(&mut s, &root, "fetch", text, 128);
    assert_eq!(
        (said[0].as_str(), said[2].as_str()),
        ("failed", "credentials"),
        "{said:?}"
    );
    assert!(
        said[1].contains("ssh-agent") && said[1].contains("credential helper"),
        "{said:?}"
    );
    assert!(!said.join("\n").contains("s3cret-token"), "{said:?}");
    assert!(said[3].contains("https://host.example/a/b.git"));
    assert_eq!(
        value(
            &mut s,
            "(vc-strip-userinfo \"to ssh://git:pw@h.org/x and https://a:b@c/d\")"
        ),
        "to ssh://h.org/x and https://c/d"
    );
    // Ended by the user.
    assert_eq!(
        summary(&mut s, &root, "push", "", -1)[1],
        "stopped before it ended"
    );
}

/// Runs the Git process the editor asked for, with its output given as the server would
/// give it, and tells how it ended.
fn run_git_process(s: &mut Server) -> Vec<String> {
    let (buffer, process, command, directory) = s
        .asked
        .iter()
        .find_map(|effect| match effect {
            Effect::Process(ProcessJob::Start {
                buffer,
                process,
                command,
                directory,
                ..
            }) => Some((*buffer, *process, command.clone(), directory.clone())),
            _ => None,
        })
        .expect("a process is asked for");
    s.asked.clear();
    let done = Command::new(&command[0])
        .args(&command[1..])
        .current_dir(directory)
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&done.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&done.stderr));
    s.send(Event::ProcessOutput {
        buffer,
        process,
        printed: vyne_core::Printed {
            text,
            faces: Vec::new(),
            rewind: false,
        },
    });
    s.settle();
    s.send(Event::ProcessEnded {
        buffer,
        process,
        end: ProcessEnd::Exited(done.status.code().unwrap_or(-1)),
    });
    s.settle();
    command
}

fn buffer_text(s: &mut Server, name: &str) -> String {
    s.command("probe-buffer", "C-c q", &format!("(message! cx (to-string (buffer-substring-of cx (buffer-id cx \"{name}\") 0 (buffer-size-of cx (buffer-id cx \"{name}\")))))"));
    s.run("C-c q");
    s.heard().pop().unwrap_or_default()
}

#[test]
fn the_menus_run_git_into_the_process_buffer_and_the_status_reads_again() {
    let (_remote, me, _other, mut s) = diverged("vc-g8-ui");
    let name = format!(
        "*vc-process: {}*",
        me.0.file_name().unwrap().to_str().unwrap()
    );
    s.run("C-x g");
    s.heard();
    // f u: fetch from the upstream's remote, on a task, into a run of its own.
    s.run("f u");
    s.heard();
    until(&mut s, started);
    let command = run_git_process(&mut s);
    assert!(
        command.iter().any(|part| part == "fetch") && command.iter().any(|part| part == "origin"),
        "{command:?}"
    );
    wait_for(&mut s, &name, "✓ git fetch origin");
    let text = buffer_text(&mut s, &name);
    assert!(
        text.contains("✓ git fetch origin") && text.contains("2 new commits on main"),
        "{text}"
    );
    assert!(
        !text.contains("▾ ✓"),
        "a run that went well is folded: {text}"
    );
    // The status shows the commits that arrived: behind by two, ahead by one.
    let status = buffer_text(
        &mut s,
        &format!("*vc: {}*", me.0.file_name().unwrap().to_str().unwrap()),
    );
    assert!(status.contains("↑1 ↓2"), "{status}");
    // P u: the push is rejected, which the buffer explains, with the fixes.
    s.run("P u");
    until(&mut s, started);
    run_git_process(&mut s);
    wait_for(&mut s, &name, "✗ git push origin main");
    let text = buffer_text(&mut s, &name);
    assert!(
        text.contains("rejected")
            && text.contains("Push rejected: origin/main has 2 commits you don't have"),
        "{text}"
    );
    assert!(
        text.contains("r  Pull with rebase, then push") && text.contains("Force with lease"),
        "{text}"
    );
    assert_eq!(
        git_text(&me, &["rev-parse", "HEAD"]),
        git_text(&me, &["rev-parse", "main"])
    );
    // Nothing was pushed.
    assert!(
        !git_text(&me, &["ls-remote", "origin", "main"])
            .contains(git_text(&me, &["rev-parse", "HEAD"]).trim())
    );
}

/// Takes what tasks report until a buffer says something.
fn wait_for(s: &mut Server, name: &str, wanted: &str) {
    // Polled: the text may come with no report after it, which a blocking wait for the
    // next report would take for a hang.
    let end = std::time::Instant::now() + common::LIMIT;
    while std::time::Instant::now() < end {
        s.settle();
        if buffer_text(s, name).contains(wanted) {
            return;
        }
        if let Ok(report) = s
            .reports
            .recv_timeout(std::time::Duration::from_millis(250))
        {
            s.send(report);
        }
    }
    panic!("{wanted} never came to {name}: {}", buffer_text(s, name));
}

#[test]
fn a_pull_that_conflicts_stops_and_the_status_says_which_rebase_and_offers_its_keys() {
    let (_remote, me, _other, mut s) = diverged("vc-g8-stop");
    let short = me.0.file_name().unwrap().to_str().unwrap().to_owned();
    let (process, status) = (format!("*vc-process: {short}*"), format!("*vc: {short}*"));
    s.run("C-x g");
    s.heard();
    // F - r u: pull from the upstream with a rebase, which stops at the conflict.
    s.run("F - r u");
    until(&mut s, started);
    let command = run_git_process(&mut s);
    assert!(
        command.iter().any(|part| part == "--rebase")
            && !command.iter().any(|part| part == "--force"),
        "{command:?}"
    );
    wait_for(&mut s, &process, "stopped at 1/1 on a conflict");
    let text = buffer_text(&mut s, &process);
    assert!(
        text.contains("✗ git pull --rebase origin main")
            && text.contains("Conflicted files:")
            && text.contains("S  skip this commit"),
        "{text}"
    );
    // The status has the rebase, its step and its keys, and the file under Unmerged.
    let text = buffer_text(&mut s, &status);
    assert!(
        text.contains("Rebasing: main onto")
            && text.contains("step 1/1")
            && text.contains("r c continue · r s skip · r a abort"),
        "{text}"
    );
    assert!(text.contains("Unmerged (1)"), "{text}");
    // Continuing with the file still in conflict is refused before Git is asked.
    s.run("r c");
    assert!(s.heard().join(" ").contains("still have conflicts"));
}

// G8b: the interactive rebase's todo, and stashes.

/// A string as Scheme text, for code that is built here.
fn quoted(text: &str) -> String {
    format!(
        "\"{}\"",
        text.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    )
}

/// A repository with a branch `base` at its first commit and five commits above it.
fn five(test: &str) -> (Directory, Server) {
    let r = repository(test, &[("a.txt", b"a\n")]);
    identity(&r);
    git(&r, &["branch", "base"]);
    for (n, word) in ["one", "two", "three", "four", "five"].iter().enumerate() {
        commit_file(&r, &format!("f{n}.txt"), &format!("{word}\n"), word);
    }
    let s = server_in(&r, "a.txt");
    (r, s)
}

#[test]
fn an_interactive_rebase_is_given_the_checked_todo_and_stops_at_a_reword() {
    let (r, mut s) = five("vc-g8b-rebase");
    let root = r.0.display().to_string();
    let todo = value(
        &mut s,
        &format!(
            "(string-join (vc-git-rebase-todo {} \"base\") \"@@@\")",
            quoted(&root)
        ),
    );
    let todo = todo.replace("\\n", "\n");
    let parts: Vec<&str> = todo.split("@@@").collect();
    assert_eq!((parts[1], parts[3]), ("main", "5"), "{todo}");
    assert!(
        parts[4].starts_with("# Rebase 5 commits of main onto "),
        "{todo}"
    );
    // A fixup, a reword and a drop; the rest are picked.
    let mut chosen = String::new();
    for line in parts[4].lines() {
        let verb = [(" two", "fixup"), (" three", "reword"), (" four", "drop")]
            .iter()
            .find(|(subject, _)| line.ends_with(subject))
            .map(|(_, verb)| *verb);
        match verb {
            Some(verb) => chosen.push_str(&line.replacen("pick", verb, 1)),
            None => chosen.push_str(line),
        }
        chosen.push('\n');
    }
    let saved = value(
        &mut s,
        &format!(
            "(vc-git-rebase-save {} \"base\" {})",
            quoted(&root),
            quoted(&chosen)
        ),
    );
    let saved = saved.replace("\\n", "\n");
    assert!(
        saved.contains("\nfixup ")
            && saved.contains("\nedit ")
            && saved.contains("\ndrop ")
            && !saved.contains("\nreword "),
        "{saved}"
    );
    // What is not a verb Vyne allows, or not a commit of the range, is refused.
    for (text, why) in [
        ("pick 0000000 x\n", "not one of the commits"),
        ("exec touch /tmp/vyne-ran-it\n", "not allowed"),
        ("break\n", "break"),
        ("# nothing\n", "Nothing to rebase"),
    ] {
        let said = value(
            &mut s,
            &format!(
                "(vc-git-rebase-save {} \"base\" {})",
                quoted(&root),
                quoted(text)
            ),
        );
        assert!(said.contains(why), "{text:?}: {said}");
    }
    // The file is checked once more as Git is started: a line put in it by hand is refused.
    let file = parts[0];
    std::fs::write(file, "exec true\n").unwrap();
    assert!(
        built(&mut s, &root, "rebase-i", &[], "", "base")
            .unwrap_err()
            .contains("not allowed")
    );
    let again = value(
        &mut s,
        &format!(
            "(vc-git-rebase-save {} \"base\" {})",
            quoted(&root),
            quoted(&chosen)
        ),
    );
    assert_eq!(again.replace("\\n", "\n"), saved);

    let line = built(&mut s, &root, "rebase-i", &[], "", "base").unwrap();
    let all = line.join(" ");
    assert!(
        all.contains("GIT_SEQUENCE_EDITOR=/bin/cp -- '") && all.contains("--end-of-options"),
        "{all}"
    );
    assert!(
        all.contains("GIT_EDITOR=true") && all.contains("-c commit.gpgsign=false"),
        "{all}"
    );
    let (text, code) = ran(&root, &line);
    assert_eq!(code, 0, "{text}");
    // The rebase stopped at the commit that was to be reworded.
    let said = summary(&mut s, &root, "rebase-i", &text, code);
    assert_eq!(
        (said[0].as_str(), said[2].as_str()),
        ("stopped", "reword"),
        "{said:?}"
    );
    assert_eq!(
        git_text(&r, &["log", "--format=%s", "base..HEAD"])
            .lines()
            .collect::<Vec<_>>(),
        ["three", "one"]
    );
    let operation = value(
        &mut s,
        &format!("(string-join (vc-git-operation {}) \"|\")", quoted(&root)),
    );
    assert!(
        operation.starts_with("rebase|") && operation.ends_with("|1"),
        "{operation}"
    );
    let go = built(&mut s, &root, "continue", &[], "", "").unwrap();
    let (text, code) = ran(&root, &go);
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        git_text(&r, &["log", "--format=%s", "base..HEAD"])
            .lines()
            .collect::<Vec<_>>(),
        ["five", "three", "one"]
    );
    // The two was folded into the one, and the four dropped.
    assert_eq!(
        git_text(&r, &["show", "--stat", "--format=", "HEAD~2"])
            .lines()
            .filter(|l| l.contains("f"))
            .count(),
        3
    );
    assert_eq!(
        value(&mut s, &format!("(vc-git-rebase-forget {})", quoted(&root))),
        "#true"
    );
}

#[test]
fn a_rebase_that_has_no_todo_or_no_commits_is_not_started() {
    let (r, mut s) = five("vc-g8b-none");
    let root = r.0.display().to_string();
    assert!(
        built(&mut s, &root, "rebase-i", &[], "", "base")
            .unwrap_err()
            .contains("No rebase todo is waiting")
    );
    let said = value(
        &mut s,
        &format!("(vc-git-rebase-todo {} \"HEAD\")", quoted(&root)),
    );
    assert!(said.contains("Nothing to rebase"), "{said}");
    let said = value(
        &mut s,
        &format!("(vc-git-rebase-todo {} \"--orphan\")", quoted(&root)),
    );
    assert!(said.contains("not a revision"), "{said}");
}

#[test]
fn stashes_are_listed_previewed_and_named_only_by_position() {
    let r = repository("vc-g8b-stash", &[("a.txt", b"a\n")]);
    identity(&r);
    for (note, text) in [("first stash", "a1\n"), ("second stash", "a2\n")] {
        std::fs::write(r.0.join("a.txt"), text).unwrap();
        git(&r, &["stash", "push", "-m", note]);
    }
    let mut s = server_in(&r, "a.txt");
    let root = r.0.display().to_string();
    let rows = listed(&mut s, &format!("(vc-git-stashes {})", quoted(&root)));
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        (rows[0][1].as_str(), rows[1][1].as_str()),
        ("stash@{0}", "stash@{1}")
    );
    assert!(
        rows[0][2].contains("second stash") && rows[0][5] == "main",
        "{rows:?}"
    );
    let preview = value(
        &mut s,
        &format!(
            "(string-join (vc-git-stash-preview {} \"stash@{{1}}\") \"@@@\")",
            quoted(&root)
        ),
    );
    let preview = preview.replace("\\n", "\n");
    let parts: Vec<&str> = preview.split("@@@").collect();
    assert_eq!(
        &parts[..6],
        ["stash@{1}", "main", "1", "1", "1", "0"],
        "{preview}"
    );
    assert_eq!(parts[7], "▾ a.txt\n@@ -1 +1 @@\n-a\n+a1", "{preview}");
    // Nothing but a position of the list is a stash; no option or ref gets to Git.
    for name in [
        "--help",
        "stash@{2}",
        "HEAD",
        "stash@{0} stash@{1}",
        "refs/stash",
        "stash@{-1}",
        "",
    ] {
        let said = value(
            &mut s,
            &format!("(vc-git-stash-preview {} {})", quoted(&root), quoted(name)),
        );
        assert!(
            said.contains("is not a stash of this repository"),
            "{name:?}: {said}"
        );
        let said = built(&mut s, &root, "stash-drop", &[], name, "").unwrap_err();
        assert!(
            said.contains("is not a stash of this repository"),
            "{name:?}: {said}"
        );
    }
    assert!(
        built(&mut s, &root, "stash-push", &["--all"], "", "")
            .unwrap_err()
            .contains("not an argument")
    );
    assert!(
        built(&mut s, &root, "stash-push", &[], "", "two\nlines")
            .unwrap_err()
            .contains("one line")
    );
    assert!(
        built(&mut s, &root, "stash-branch", &[], "stash@{0}", "-x")
            .unwrap_err()
            .contains("not a branch name")
    );
    assert_eq!(
        built(&mut s, &root, "stash-apply", &[], "stash@{1}", "").unwrap()[0],
        "git stash apply stash@{1}"
    );

    // A pop that conflicts says so and keeps the stash.
    commit_file(&r, "a.txt", "changed in the commit\n", "move a");
    let pop = built(&mut s, &root, "stash-pop", &[], "stash@{0}", "").unwrap();
    let (text, code) = ran(&root, &pop);
    assert_ne!(code, 0, "{text}");
    let said = summary(&mut s, &root, "stash-pop", &text, code);
    assert_eq!(
        (said[0].as_str(), said[2].as_str()),
        ("failed", "stash-conflict"),
        "{said:?}"
    );
    assert!(said[1].contains("the stash is kept"), "{said:?}");
    assert_eq!(git_text(&r, &["stash", "list"]).lines().count(), 2);
    // Dropping says which commit it was, and stashing says it did.
    git(&r, &["reset", "-q", "--hard"]);
    let drop = built(&mut s, &root, "stash-drop", &[], "stash@{0}", "").unwrap();
    let (text, code) = ran(&root, &drop);
    assert_eq!(code, 0, "{text}");
    let said = summary(&mut s, &root, "stash-drop", &text, code);
    assert!(said[1].starts_with("Dropped "), "{said:?}");
    std::fs::write(r.0.join("a.txt"), "again\n").unwrap();
    std::fs::write(r.0.join("new.txt"), "untracked\n").unwrap();
    let push = built(
        &mut s,
        &root,
        "stash-push",
        &["--include-untracked"],
        "",
        "a message",
    )
    .unwrap();
    let (text, code) = ran(&root, &push);
    assert_eq!(code, 0, "{text}");
    assert!(git_text(&r, &["stash", "list"]).contains("a message"));
    assert!(!r.0.join("new.txt").exists());
    let rows = listed(&mut s, &format!("(vc-git-stashes {})", quoted(&root)));
    let preview = value(
        &mut s,
        &format!(
            "(string-join (vc-git-stash-preview {} \"stash@{{0}}\") \"@@@\")",
            quoted(&root)
        ),
    );
    assert!(
        preview.starts_with("stash@{0}@@@main@@@1@@@1@@@1@@@1@@@"),
        "{rows:?} {preview}"
    );
}

/// Stops an interactive rebase of `five`'s commits at the reword of "three", through the UI.
fn rebased_to_reword(test: &str) -> (Directory, Server) {
    rebased_with(test, (" three", "reword"), "to reword the commit")
}

/// As `rebased_to_reword`, with the verb for the commit whose subject ends as given, and the
/// words of the message that says where the rebase stopped.
fn rebased_with(test: &str, (ending, verb): (&str, &str), stop: &str) -> (Directory, Server) {
    let (r, mut s) = five(test);
    let root = r.0.display().to_string();
    let todo = value(
        &mut s,
        &format!(
            "(string-join (vc-git-rebase-todo {} \"base\") \"@@@\")",
            quoted(&root)
        ),
    );
    let todo = todo.replace("\\n", "\n");
    let mut chosen = String::new();
    for line in todo.split("@@@").nth(4).unwrap().lines() {
        chosen.push_str(&if line.ends_with(ending) {
            line.replacen("pick", verb, 1)
        } else {
            line.to_owned()
        });
        chosen.push('\n');
    }
    value(
        &mut s,
        &format!(
            "(vc-git-rebase-save {} \"base\" {})",
            quoted(&root),
            quoted(&chosen)
        ),
    );
    s.command(
        "go-rebase",
        "C-c R",
        &format!(
            "(vc-run! cx {} \"rebase-i\" (list) \"\" \"base\" \"\")",
            quoted(&root)
        ),
    );
    s.run("C-c R");
    until(&mut s, started);
    run_process(&mut s);
    until(&mut s, |s| {
        s.said.iter().any(|(_, text)| text.contains(stop))
    });
    s.command("probe-ready", "C-c Q", "(vc-mg-ready! cx)");
    s.run("C-c Q");
    until(&mut s, |s| {
        s.asked.iter().any(|effect| matches!(effect, Effect::ReadFile { path, .. } if path.ends_with("COMMIT_EDITMSG")))
    });
    open_asked(&mut s);
    (r, s)
}

#[test]
fn a_rebase_that_stops_at_a_reword_opens_the_message_and_c_c_c_amends_it_and_goes_on() {
    let (r, mut s) = rebased_to_reword("vc-g10-reword-amend");
    assert!(s.text().starts_with("three\n"), "{}", s.text());
    s.enter(A, "better ");
    s.run("C-c C-c");
    run_process(&mut s);
    until(&mut s, started);
    run_process(&mut s);
    until(&mut s, |_| !r.0.join(".git/rebase-merge").exists());
    assert_eq!(
        git_text(&r, &["log", "--format=%s", "base..HEAD"])
            .lines()
            .collect::<Vec<_>>(),
        ["five", "four", "better three", "two", "one"]
    );
}

#[test]
fn a_squash_stops_for_its_joined_message_and_c_c_c_amends_it_and_goes_on() {
    let (r, mut s) = rebased_with(
        "vc-g8-squash",
        (" four", "squash"),
        "joined message of a squash",
    );
    assert!(s.text().starts_with("three\n\nfour\n"), "{}", s.text());
    s.enter(A, "all of it: ");
    s.run("C-c C-c");
    run_process(&mut s);
    until(&mut s, started);
    run_process(&mut s);
    until(&mut s, |_| !r.0.join(".git/rebase-merge").exists());
    let log = git_text(&r, &["log", "--format=%B%x00", "base..HEAD"]);
    assert!(log.starts_with("five\n"), "{log}");
    assert!(log.contains("all of it: three\n\nfour"), "{log}");
    assert_eq!(
        git_text(&r, &["rev-list", "--count", "base..HEAD"]).trim(),
        "4"
    );
}

#[test]
fn the_status_buffer_has_a_stashes_section_that_opens_the_list_at_a_stash() {
    let r = repository("vc-stashes-section", &[("a.txt", b"a\n")]);
    identity(&r);
    std::fs::write(r.0.join("a.txt"), "b\n").unwrap();
    git(&r, &["stash", "push", "-q", "-m", "away for now"]);
    std::fs::write(r.0.join("a.txt"), "c\n").unwrap();
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.settle();
    let text = s.text();
    assert!(
        text.contains("▸ Stashes (1)\n") && !text.contains("away for now"),
        "{text}"
    );
    // Folded as Recent commits are: TAB opens it, and a stash row is no change to stage.
    s.run("n n n TAB");
    let opened = s.text();
    assert!(
        opened.contains("stash@{0}") && opened.contains("away for now"),
        "{opened}"
    );
    s.run("n RET");
    until(&mut s, |s| s.text().contains("stash@{0}"));
    assert!(s.text().contains("away for now"), "{}", s.text());
}

#[test]
fn the_todos_mode_line_counts_its_commits() {
    let (r, mut s) = five("vc-g8-todo-count");
    let root = r.0.display().to_string();
    s.command(
        "open-todo",
        "C-c T",
        &format!("(vc-rebase-start! cx {} \"base\" (list))", quoted(&root)),
    );
    s.run("C-c T");
    until(&mut s, |s| s.text().starts_with("# Rebase 5 commits"));
    s.command(
        "probe-line",
        "C-c L",
        "(message! cx (to-string (list (vc-rebase-get \"count\") (vc-rebase-get \"root\"))))",
    );
    s.run("C-c L");
    s.heard();
    // The mode line counts the lines of the todo, so it follows what is typed and drops.
    assert_eq!(
        value(
            &mut s,
            "(vc-rebase-counts \"# Rebase 3 commits\\npick aaa a\\nd bbb b\\ndrop ccc c\\n#\\n\")"
        ),
        "(3 2)"
    );
    assert_eq!(value(&mut s, "(vc-rebase-get \"count\")"), "5");
}

#[test]
fn c_c_k_in_a_reword_goes_on_with_the_message_as_it_is() {
    let (r, mut s) = rebased_to_reword("vc-g10-reword-leave");
    s.enter(A, "never used ");
    s.run("C-c C-k");
    until(&mut s, started);
    run_process(&mut s);
    until(&mut s, |_| !r.0.join(".git/rebase-merge").exists());
    assert_eq!(
        git_text(&r, &["log", "--format=%s", "base..HEAD"])
            .lines()
            .collect::<Vec<_>>(),
        ["five", "four", "three", "two", "one"]
    );
}

#[test]
fn a_repository_that_names_a_filter_is_not_stashed_into_or_rebased() {
    let (r, mut s) = five("vc-g8b-filter");
    let root = r.0.display().to_string();
    git(&r, &["config", "filter.x.clean", "true"]);
    for verb in ["stash-push", "stash-apply", "stash-pop", "stash-branch"] {
        let said = built(&mut s, &root, verb, &[], "stash@{0}", "b").unwrap_err();
        assert!(said.contains("filter or a merge driver"), "{verb}: {said}");
    }
    let todo = value(
        &mut s,
        &format!(
            "(string-join (vc-git-rebase-todo {} \"base\") \"@@@\")",
            quoted(&root)
        ),
    );
    let text = todo.split("@@@").nth(4).unwrap().to_owned();
    value(
        &mut s,
        &format!(
            "(vc-git-rebase-save {} \"base\" {})",
            quoted(&root),
            quoted(&text)
        ),
    );
    assert!(
        built(&mut s, &root, "rebase-i", &[], "", "base")
            .unwrap_err()
            .contains("filter or a merge driver")
    );
}

// G9: the merge editor.

/// A repository whose merge of `side` stopped on a.txt, which has two conflicts, and b.txt.
fn merging(test: &str) -> (Directory, Server) {
    let r = repository(
        test,
        &[("a.txt", b"top\none\nmid\ntwo\nend\n"), ("b.txt", b"b\n")],
    );
    identity(&r);
    git(&r, &["switch", "-q", "-c", "side"]);
    std::fs::write(r.0.join("a.txt"), "top\nONE\nmid\nTWO\nend\n").unwrap();
    std::fs::write(r.0.join("b.txt"), "side\n").unwrap();
    git(&r, &["commit", "-q", "-a", "-m", "side"]);
    git(&r, &["switch", "-q", "main"]);
    std::fs::write(r.0.join("a.txt"), "top\nuno\nmid\ndos\nend\n").unwrap();
    std::fs::write(r.0.join("b.txt"), "main\n").unwrap();
    git(&r, &["commit", "-q", "-a", "-m", "main"]);
    // The merge stops on its conflicts: Git says so by failing.
    let stopped = Command::new("git")
        .args(["merge", "side"])
        .current_dir(&r.0)
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    let s = server_in(&r, "a.txt");
    (r, s)
}

fn named_text(s: &Server, name: &str) -> Option<String> {
    s.editor
        .buffers()
        .find(|(_, open)| open.name() == name)
        .map(|(_, open)| open.buffer().text().to_string())
}

/// The label of A's prompt, if one is open.
fn question(s: &Server) -> Option<String> {
    s.editor
        .session(A)
        .unwrap()
        .prompt()
        .map(|prompt| prompt.label().to_owned())
}

/// Opens the merge editor on the nth unmerged file of the status buffer (1 is the first),
/// and waits until its result is drawn and editable.
fn merge_open(s: &mut Server, name: &str, nth: usize) {
    s.run("C-x g");
    s.heard();
    s.run(&"n ".repeat(nth + 1));
    s.run("RET");
    let buffer = format!("*vc-merge: {name}*");
    until(s, |s| {
        named_text(s, &buffer).is_some_and(|text| text.contains("<<<<<<<"))
    });
    s.settle();
    s.command("probe-ready", "C-c R", "(vc-mg-ready! cx)");
    s.run("C-c R");
}

fn staged_unmerged(r: &Directory) -> String {
    String::from_utf8(out(r, &["ls-files", "-u"])).unwrap()
}

#[test]
fn the_merge_editor_chooses_undoes_and_marks_resolved_in_a_temporary_repository() {
    let (r, mut s) = merging("vc-g9-flow");
    merge_open(&mut s, "a.txt", 1);
    let result = named_text(&s, "*vc-merge: a.txt*").unwrap();
    assert!(result.starts_with("top\n<<<<<<< ours\nuno\n"), "{result}");
    let panes = named_text(&s, "*vc-merge-panes: a.txt*").unwrap();
    assert!(
        panes.contains("conflict 1 of 2") && panes.contains("uno") && panes.contains("ONE"),
        "{panes}"
    );

    // Ours for the first conflict, then undone, then theirs.
    s.run("C-c m o");
    let text = named_text(&s, "*vc-merge: a.txt*").unwrap();
    assert!(text.starts_with("top\nuno\nmid\n<<<<<<<"), "{text}");
    s.run("C-/");
    assert_eq!(named_text(&s, "*vc-merge: a.txt*").unwrap(), result);
    s.run("C-c m t");
    assert!(
        named_text(&s, "*vc-merge: a.txt*")
            .unwrap()
            .starts_with("top\nONE\nmid\n<<<<<<<")
    );
    // Both, ours first, for the conflict left.
    s.run("C-c m b");
    let text = named_text(&s, "*vc-merge: a.txt*").unwrap();
    assert_eq!(text, "top\nONE\nmid\ndos\nTWO\nend\n");
    // Nothing is written or staged until asked.
    assert!(
        std::fs::read_to_string(r.0.join("a.txt"))
            .unwrap()
            .contains("<<<<<<<")
    );
    assert!(staged_unmerged(&r).contains("a.txt"));

    // Mark resolved: no marker is left, so no question; the file is written and staged.
    s.run("C-c C-c");
    until(&mut s, |_| {
        !std::fs::read_to_string(r.0.join("a.txt"))
            .unwrap()
            .contains("<<<<<<<")
    });
    s.settle();
    assert_eq!(
        std::fs::read_to_string(r.0.join("a.txt")).unwrap(),
        "top\nONE\nmid\ndos\nTWO\nend\n"
    );
    assert!(
        !staged_unmerged(&r).contains("a.txt"),
        "{}",
        staged_unmerged(&r)
    );
    assert!(staged_unmerged(&r).contains("b.txt"));
    assert!(
        s.heard()
            .iter()
            .any(|said| said.contains("1 file is still unmerged")),
        "still one file"
    );
}

#[test]
fn markers_left_are_asked_about_and_the_default_is_no() {
    let (r, mut s) = merging("vc-g9-markers");
    let before = std::fs::read(r.0.join("b.txt")).unwrap();
    merge_open(&mut s, "b.txt", 2);
    s.run("C-c C-c");
    let label = question(&s).expect("a question");
    assert!(label.contains("still between markers"), "{label}");
    s.run("RET");
    assert_eq!(
        std::fs::read(r.0.join("b.txt")).unwrap(),
        before,
        "nothing was written"
    );
    assert!(staged_unmerged(&r).contains("b.txt"));
}

#[test]
fn leaving_keeps_the_file_unmerged_and_asks_when_choices_are_unsaved() {
    let (r, mut s) = merging("vc-g9-leave");
    let before = std::fs::read(r.0.join("b.txt")).unwrap();
    merge_open(&mut s, "b.txt", 2);
    s.run("C-c m t");
    s.run("C-c C-k");
    assert!(question(&s).is_some_and(|label| label.contains("unsaved")));
    s.run("RET");
    assert!(
        named_text(&s, "*vc-merge: b.txt*").is_some(),
        "the default stays in the editor"
    );
    s.run("C-c C-k");
    s.run("y e s RET");
    assert!(named_text(&s, "*vc-merge: b.txt*").is_none());
    assert_eq!(std::fs::read(r.0.join("b.txt")).unwrap(), before);
    assert!(staged_unmerged(&r).contains("b.txt"));
}

#[test]
fn when_no_file_is_left_unmerged_the_merge_is_offered_to_continue() {
    let (r, mut s) = merging("vc-g9-continue");
    for (name, nth) in [("b.txt", 2), ("a.txt", 1)] {
        merge_open(&mut s, name, nth);
        s.run("C-c m O");
        s.run("C-c C-c");
        let target = r.0.join(name);
        until(&mut s, |_| {
            !std::fs::read_to_string(&target)
                .unwrap()
                .contains("<<<<<<<")
        });
        s.settle();
    }
    assert!(staged_unmerged(&r).is_empty());
    let label = question(&s).expect("the offer to continue");
    assert!(
        label.contains("No file is unmerged. Continue the merge?"),
        "{label}"
    );
    s.run("RET");
    assert!(r.0.join(".git/MERGE_HEAD").exists(), "no is the default");
}

/// A merge that stops on a file deleted by them (a.txt), a binary file (bin.dat) and a file
/// that one side renamed while the other deleted it (old.txt, which is new.txt).
fn merging_other(test: &str) -> (Directory, Server) {
    let lines: String = (1..=12).map(|n| format!("line {n}\n")).collect();
    let r = repository(
        test,
        &[
            ("a.txt", b"x\n"),
            ("bin.dat", b"a\0b\n"),
            ("old.txt", lines.as_bytes()),
        ],
    );
    identity(&r);
    git(&r, &["switch", "-q", "-c", "side"]);
    std::fs::write(r.0.join("bin.dat"), b"s\0side\n").unwrap();
    std::fs::remove_file(r.0.join("a.txt")).unwrap();
    git(&r, &["mv", "old.txt", "new.txt"]);
    git(&r, &["commit", "-q", "-a", "-m", "side"]);
    git(&r, &["switch", "-q", "main"]);
    std::fs::write(r.0.join("bin.dat"), b"m\0main\n").unwrap();
    std::fs::write(r.0.join("a.txt"), "changed\nmore\n").unwrap();
    git(&r, &["rm", "-q", "old.txt"]);
    git(&r, &["commit", "-q", "-a", "-m", "main"]);
    assert!(
        !Command::new("git")
            .args(["merge", "side"])
            .current_dir(&r.0)
            .output()
            .unwrap()
            .status
            .success()
    );
    let s = server_in(&r, "a.txt");
    (r, s)
}

fn conflicts_name(r: &Directory) -> String {
    format!(
        "*vc-conflicts: {}*",
        r.0.file_name().unwrap().to_string_lossy()
    )
}

/// Opens the conflicts buffer from the status buffer with C, and waits for it to be drawn.
fn conflicts_open(r: &Directory, s: &mut Server) -> String {
    s.run("C-x g");
    s.heard();
    s.run("C");
    let name = conflicts_name(r);
    until(s, |s| {
        named_text(s, &name).is_some_and(|text| text.contains("o take ours"))
    });
    s.settle();
    named_text(s, &name).unwrap()
}

#[test]
fn a_conflict_that_is_not_text_opens_the_conflicts_buffer_and_not_the_merge_editor() {
    let (r, mut s) = merging_other("vc-g10-open");
    for (name, nth) in [("a.txt", 1), ("bin.dat", 2)] {
        s.run("C-x g");
        s.heard();
        s.run(&"n ".repeat(nth + 1));
        s.run("RET");
        let buffer = conflicts_name(&r);
        let editor = format!("*vc-merge: {name}*");
        s.settle();
        // The key bar's tick (here, asked for by hand) shows the conflicts buffer.
        s.command("probe-ready", "C-c R", "(vc-mg-ready! cx)");
        s.run("C-c R");
        // The status screen's RET starts the merge editor, which steps aside once it
        // has read a file that has no text to merge.
        until(&mut s, |s| {
            named_text(s, &editor).is_none()
                && named_text(s, &buffer).is_some_and(|text| text.contains(name))
        });
        s.settle();
        assert!(
            named_text(&s, &editor).is_none(),
            "{name} stays out of the merge editor"
        );
    }
    let text = named_text(&s, &conflicts_name(&r)).unwrap();
    for wanted in [
        "Merging branch 'side' · 3 conflicts",
        "deleted by them  ",
        "a.txt: deleted by them, changed by us",
        "changed, 2 lines",
        "d shows our change",
        "o keep ours    t delete it    e keep and edit",
        "binary",
        "no merging inside a binary file",
        "o take ours    t take theirs",
        "old.txt → new.txt",
    ] {
        assert!(text.contains(wanted), "{wanted:?} is not in\n{text}");
    }
}

#[test]
fn the_conflicts_buffer_settles_each_kind_and_asks_before_losing_our_changes() {
    let (r, mut s) = merging_other("vc-g10-settle");
    let text = conflicts_open(&r, &mut s);
    assert!(text.contains("3 conflicts"), "{text}");
    // a.txt: deleted by them. t deletes it, which loses our change, so it asks, and no is the default.
    s.run("n");
    s.run("t");
    let label = question(&s).expect("a question before a delete");
    assert!(
        label.contains("Delete a.txt?")
            && label.contains("changed, 2 lines")
            && label.contains("is lost"),
        "{label}"
    );
    s.run("RET");
    assert!(
        r.0.join("a.txt").exists() && staged_unmerged(&r).contains("a.txt"),
        "no is the default"
    );
    // e keeps ours, stages it and opens the file.
    s.run("e");
    until(&mut s, |_| !staged_unmerged(&r).contains("a.txt"));
    assert_eq!(
        std::fs::read_to_string(r.0.join("a.txt")).unwrap(),
        "changed\nmore\n"
    );
    s.settle();
    let text = named_text(&s, &conflicts_name(&r)).unwrap();
    assert!(
        !text.contains("a.txt: deleted by them") && text.contains("2 conflicts"),
        "{text}"
    );
}

#[test]
fn a_take_of_theirs_or_a_delete_that_is_confirmed_is_done_and_the_offer_to_continue_follows() {
    let (r, mut s) = merging_other("vc-g10-confirm");
    conflicts_open(&r, &mut s);
    s.run("n");
    s.run("t");
    s.run("y e s RET");
    until(&mut s, |_| !staged_unmerged(&r).contains("a.txt"));
    assert!(!r.0.join("a.txt").exists(), "deleted from the work tree");
    s.settle();
    // bin.dat is the first row now: t takes theirs, asking first, as it replaces ours.
    s.settle();
    s.run("g");
    // The list is read again on a task: rows are counted only once it has.
    let name = conflicts_name(&r);
    until(&mut s, |s| {
        named_text(s, &name).is_some_and(|text| !text.contains("a.txt:"))
    });
    s.settle();
    s.run("M-< n");
    s.run("t");
    let label = question(&s).expect("a question before taking theirs");
    assert!(
        label.contains("Take theirs for bin.dat?") && label.contains("is lost"),
        "{label}"
    );
    s.run("y e s RET");
    until(&mut s, |_| !staged_unmerged(&r).contains("bin.dat"));
    assert_eq!(std::fs::read(r.0.join("bin.dat")).unwrap(), b"s\0side\n");
    // The renamed file: theirs has new.txt, ours deleted old.txt; o would delete it.
    s.settle();
    s.run("g");
    until(&mut s, |s| {
        named_text(s, &name).is_some_and(|text| !text.contains("bin.dat:"))
    });
    s.settle();
    s.run("M-< n");
    s.run("t");
    until(&mut s, |_| !staged_unmerged(&r).contains("new.txt"));
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, text)| text.starts_with("Kept theirs for new.txt"))
    });
    s.settle();
    assert!(staged_unmerged(&r).is_empty(), "{}", staged_unmerged(&r));
    let label = match question(&s) {
        Some(label) => label,
        None => {
            s.command("probe-ready", "C-c R", "(vc-mg-ready! cx)");
            s.run("C-c R");
            question(&s).expect("the offer to continue")
        }
    };
    assert!(
        label.contains("No file is unmerged. Continue the merge?"),
        "{label}"
    );
}

#[test]
fn acting_on_a_conflict_is_refused_for_a_path_not_in_conflict_a_filter_and_an_unknown_verb() {
    let (r, mut s) = merging_other("vc-g10-guards");
    let root = quoted(&r.0.display().to_string());
    let act = |s: &mut Server, path: &str, how: &str| {
        value(
            s,
            &format!(
                "(with-handler (lambda (e) (to-string e)) (vc-merge-act {root} {} {}))",
                quoted(path),
                quoted(how)
            ),
        )
    };
    assert!(act(&mut s, "../outside", "ours").contains("has no conflict left"));
    assert!(act(&mut s, "zzz.txt", "ours").contains("has no conflict left"));
    assert!(act(&mut s, "a.txt", "force").contains("is not what to do"));
    git(&r, &["config", "filter.x.clean", "true"]);
    assert!(act(&mut s, "a.txt", "theirs").contains("filter or a merge driver"));
    assert!(staged_unmerged(&r).contains("a.txt"), "nothing was changed");
    // A merge tool's files are checked before the editor is asked, and nothing is waiting for a refusal.
    let said = value(
        &mut s,
        "(with-handler (lambda (e) (to-string e)) (vc-mergetool-open \"rel\" \"rel\" \"rel\" \"rel\" \"/nowhere/done\"))",
    );
    assert!(said.contains("not one only you can enter"), "{said}");
}

#[test]
fn a_repository_that_names_a_filter_is_not_written_or_staged_by_the_merge_editor() {
    let (r, mut s) = merging("vc-g9-filter");
    git(&r, &["config", "filter.x.clean", "true"]);
    let root = r.0.display().to_string();
    let said = value(
        &mut s,
        &format!(
            "(with-handler (lambda (e) (to-string e)) (vc-merge-resolve {} \"a.txt\" \"x\\n\"))",
            quoted(&root)
        ),
    );
    assert!(said.contains("filter or a merge driver"), "{said}");
    assert!(
        std::fs::read_to_string(r.0.join("a.txt"))
            .unwrap()
            .contains("<<<<<<<"),
        "nothing written"
    );
}

#[test]
fn the_margin_tags_what_a_choice_took_and_the_panes_follow_the_cursor() {
    let (_r, mut s) = merging("vc-g9-margin");
    merge_open(&mut s, "a.txt", 1);
    let id = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == "*vc-merge: a.txt*")
        .map(|(id, _)| id)
        .unwrap();
    let notes = |s: &Server| {
        s.editor
            .decorations(id)
            .iter()
            .map(|d| (d.line, d.text.clone()))
            .collect::<Vec<_>>()
    };
    // Both unchosen: each has its note, beside its opening marker, and none is in the text.
    let before = notes(&s);
    assert!(
        before.iter().any(|(line, text)| *line == 1
            && text.contains("conflict 1 not chosen yet: markers stay until you choose")),
        "{before:?}"
    );
    assert!(
        before
            .iter()
            .any(|(_, text)| text.contains("conflict 2 not chosen yet")),
        "{before:?}"
    );
    s.run("C-c m b");
    let after = notes(&s);
    assert!(
        after.contains(&(1, "  ours".to_owned())) && after.contains(&(2, "  theirs".to_owned())),
        "{after:?}"
    );
    assert!(
        !after
            .iter()
            .any(|(_, text)| text.contains("conflict 1 not chosen")),
        "{after:?}"
    );
    assert!(
        !named_text(&s, "*vc-merge: a.txt*")
            .unwrap()
            .contains("ours  "),
        "tags are never in the text"
    );
    // Moving the cursor into the other conflict by any key draws its panes after the next tick.
    s.run("C-c R");
    let panes = named_text(&s, "*vc-merge-panes: a.txt*").unwrap();
    assert!(
        panes.contains("conflict 2 of 2") && panes.contains("dos"),
        "{panes}"
    );
    s.run("M-<");
    s.run("C-c R");
    // With nothing at point, the one drawn stays.
    assert!(
        named_text(&s, "*vc-merge-panes: a.txt*")
            .unwrap()
            .contains("conflict")
    );
}

// G11: blame.

fn by(r: &Directory, who: &str, message: &str) {
    git(
        r,
        &[
            "commit",
            "-q",
            "--author",
            &format!("{who} <{who}@x>"),
            "-m",
            message,
        ],
    );
}

/// The margin decorations of a buffer, by line: each line's pieces (commit, author, age,
/// pull request, number) in the order they were put, joined.
fn margins(s: &Server, name: &str) -> Vec<(usize, String)> {
    let id = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == name)
        .map(|(id, _)| id)
        .unwrap();
    let mut found: std::collections::BTreeMap<usize, String> = std::collections::BTreeMap::new();
    for d in s
        .editor
        .decorations(id)
        .iter()
        .filter(|d| d.kind == vyne_core::decorate::Kind::Margin)
    {
        found.entry(d.line).or_default().push_str(&d.text);
    }
    found.into_iter().collect()
}

/// The rows under a line, by line: the rows of one line (the commit, its subject, the
/// keys) joined by a line break.
fn details(s: &Server, name: &str) -> Vec<(usize, String)> {
    let id = s
        .editor
        .buffers()
        .find(|(_, open)| open.name() == name)
        .map(|(id, _)| id)
        .unwrap();
    let mut found: std::collections::BTreeMap<usize, String> = std::collections::BTreeMap::new();
    for d in s
        .editor
        .decorations(id)
        .iter()
        .filter(|d| d.kind == vyne_core::decorate::Kind::Below)
    {
        let row = found.entry(d.line).or_default();
        if !row.is_empty() {
            row.push('\n');
        }
        row.push_str(&d.text);
    }
    found.into_iter().collect()
}

#[test]
fn blame_writes_each_commit_in_the_margin_and_b_goes_to_the_file_before_it() {
    let r = repository("vc-g11-blame", &[("f.txt", b"one\ntwo\n")]);
    identity(&r);
    std::fs::write(r.0.join("f.txt"), "one\ntwo\nthree\n").unwrap();
    git(&r, &["add", "f.txt"]);
    by(&r, "ada", "second (#7)");
    std::fs::write(r.0.join("f.txt"), "ONE\ntwo\nthree\n").unwrap();
    git(&r, &["add", "f.txt"]);
    by(&r, "ben", "third");
    let before = git_text(&r, &["rev-parse", "--short=7", "HEAD~2"])
        .trim()
        .to_owned();
    let path = format!("{}/f.txt", r.0.display());
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    // The buffer has a line that is not saved.
    visit(&mut s, &path, "ONE\ntwo\nthree\nfour\n");
    s.settle();
    s.command("tick", "C-c T", "(vc-blame-follow! cx)");
    s.run("C-x v g");
    until(&mut s, |s| margins(s, "f.txt").len() == 4);
    let all = margins(&s, "f.txt");
    assert!(
        all[0].1.contains("ben") && all[1].1.contains(" t ") || all[1].1.contains("t "),
        "{all:?}"
    );
    assert!(
        all[2].1.contains("ada") && all[2].1.contains("#7"),
        "{all:?}"
    );
    assert!(all[3].1.contains("not committed"), "{all:?}");
    // All as wide as each other, the text of the buffer unchanged and read-only.
    assert!(
        all.iter()
            .all(|(_, text)| text.chars().count() == all[0].1.chars().count()),
        "{all:?}"
    );
    assert_eq!(named_text(&s, "f.txt").unwrap(), "ONE\ntwo\nthree\nfour\n");
    // Under the cursor's line, what its commit was; it follows the cursor.
    s.run("C-c T");
    let detail = details(&s, "f.txt");
    assert!(
        detail.len() == 1 && detail[0].0 == 0 && detail[0].1.contains("third"),
        "{detail:?}"
    );
    // Three rows: the commit, its subject, and the keys, which are the whole of them in a
    // window that holds them and shortened in a narrow one.
    assert!(
        detail[0].1.lines().count() == 3 && detail[0].1.contains("RET"),
        "{detail:?}"
    );
    s.run("C-n");
    s.run("C-n");
    s.run("C-c T");
    let detail = details(&s, "f.txt");
    assert!(
        detail.len() == 1 && detail[0].0 == 2 && detail[0].1.contains("second (#7)"),
        "{detail:?}"
    );
    // b: the file as it was before the commit of this line, in a buffer of its own.
    s.run("b");
    let older = format!("{before}:f.txt");
    until(&mut s, |s| {
        named_text(s, &older).is_some_and(|text| text == "one\ntwo\n")
            && margins(s, &older).len() == 2
    });
    assert!(margins(&s, &older)[0].1.contains("one") || !margins(&s, &older)[0].1.is_empty());
    // Typing is refused where blame is on: the text stays.
    s.run("x");
    assert_eq!(named_text(&s, &older).unwrap(), "one\ntwo\n");
    // B comes back to the newest and closes it; q leaves blame.
    s.run("B");
    s.settle();
    assert!(named_text(&s, &older).is_none());
    s.run("q");
    s.settle();
    assert!(margins(&s, "f.txt").is_empty() && details(&s, "f.txt").is_empty());
    s.run("x");
    assert!(
        named_text(&s, "f.txt").unwrap().contains('x'),
        "typing works again"
    );
}

#[test]
fn blame_says_when_there_is_nothing_to_blame() {
    let r = repository("vc-g11-none", &[("a.txt", b"a\n")]);
    std::fs::write(r.0.join("new.txt"), "n\n").unwrap();
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    visit(&mut s, &format!("{}/new.txt", r.0.display()), "n\n");
    s.settle();
    s.run("C-x v g");
    let mut heard = Vec::new();
    for _ in 0..200 {
        s.settle();
        heard.extend(s.heard());
        if heard.iter().any(|line| line.contains("no history")) {
            break;
        }
        s.next_report();
    }
    assert!(
        heard.iter().any(|line| line.contains("no history")),
        "{heard:?}"
    );
    assert!(margins(&s, "new.txt").is_empty());
    // The failed blame left the buffer as it was.
    s.run("x");
    assert!(named_text(&s, "new.txt").unwrap().contains('x'));
}

// G12: bisect.

fn marked(s: &mut Server, root: &str, verb: &str, branch: &str, expect: i64) -> String {
    let line = built(s, root, verb, &[], "", branch).unwrap();
    let (text, code) = ran(root, &line);
    assert_eq!(code, expect, "{verb}: {text}");
    text
}

#[test]
fn bisect_is_run_by_git_as_a_process_and_its_range_and_first_bad_commit_are_read() {
    let r = repository("vc-g12-line", &[("n.txt", b"1\n")]);
    identity(&r);
    for n in 2..=8 {
        commit_file(&r, "n.txt", &format!("{n}\n"), &format!("commit {n}"));
    }
    let root = r.0.display().to_string();
    let mut s = server_in(&r, "n.txt");
    let hashes: Vec<String> = (1..=8)
        .map(|n| {
            git_text(&r, &["rev-parse", &format!("HEAD~{}", 8 - n)])
                .trim()
                .to_owned()
        })
        .collect();
    let hash = |n: usize| hashes[n - 1].clone();
    let (bad, good) = (hash(8), hash(1));
    // Nothing is going on: nothing can be marked, and what is not allowed is refused.
    assert!(
        built(&mut s, &root, "bisect-bad", &[], "", "")
            .unwrap_err()
            .contains("No bisect is going on")
    );
    assert!(
        built(&mut s, &root, "bisect-start", &["--term-old"], "", "")
            .unwrap_err()
            .contains("not an argument")
    );
    assert!(
        built(&mut s, &root, "bisect-run", &[], "", "true")
            .unwrap_err()
            .contains("No bisect is going on")
    );
    let text = marked(&mut s, &root, "bisect-start", "", 0);
    assert_eq!(
        summary(&mut s, &root, "bisect-start", &text, 0)[1],
        "started: mark a bad commit and a good one"
    );
    let operation = value(
        &mut s,
        &format!("(string-join (vc-git-operation {}) \"|\")", quoted(&root)),
    );
    assert!(operation.starts_with("bisect|0|0|main|"), "{operation}");
    assert!(
        built(&mut s, &root, "bisect-start", &[], "", "")
            .unwrap_err()
            .contains("going on already")
    );
    // A name Git would take for an option is not a commit.
    assert!(built(&mut s, &root, "bisect-bad", &[], "", "--help").is_err());
    marked(&mut s, &root, "bisect-bad", &bad, 0);
    let rows = listed(&mut s, &format!("(vc-git-bisect {})", quoted(&root)));
    assert_eq!(
        (rows[0][0].as_str(), rows[0][7].as_str()),
        ("waiting", "good"),
        "{rows:?}"
    );
    let text = marked(&mut s, &root, "bisect-good", &good, 0);
    let said = summary(&mut s, &root, "bisect-good", &text, 0);
    assert!(said[1].contains("left to test"), "{said:?}");
    let rows = listed(&mut s, &format!("(vc-git-bisect {})", quoted(&root)));
    assert_eq!(
        (
            rows[0][0].as_str(),
            rows[0][5].as_str(),
            rows[0][3].as_str()
        ),
        ("testing", "7", "main"),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|row| row[0] == "testing")
            && rows[1][0] == "bad"
            && rows.last().unwrap()[0] == "good",
        "{rows:?}"
    );
    let operation = value(
        &mut s,
        &format!("(string-join (vc-git-operation {}) \"|\")", quoted(&root)),
    );
    assert!(operation.starts_with("bisect|7|"), "{operation}");
    // Skip the commit checked out.
    marked(&mut s, &root, "bisect-skip", "", 0);
    let rows = listed(&mut s, &format!("(vc-git-bisect {})", quoted(&root)));
    assert!(rows.iter().any(|row| row[0] == "skip"), "{rows:?}");
    // Start again: a command run at each step finds the first bad commit, which is the
    // first of those with a 5 or more in them.
    marked(&mut s, &root, "bisect-reset", "", 0);
    marked(&mut s, &root, "bisect-start", "", 0);
    marked(&mut s, &root, "bisect-bad", &bad, 0);
    marked(&mut s, &root, "bisect-good", &good, 0);
    let text = marked(&mut s, &root, "bisect-run", "test $(cat n.txt) -lt 5", 0);
    let said = summary(&mut s, &root, "bisect-run", &text, 0);
    assert!(
        said[1].contains(&hash(5)[..7]) && said[1].contains("first bad commit"),
        "{said:?} {text}"
    );
    let rows = listed(&mut s, &format!("(vc-git-bisect {})", quoted(&root)));
    assert_eq!(
        (rows[0][0].as_str(), rows[0][6].as_str()),
        ("done", hash(5).as_str()),
        "{rows:?}"
    );
    let operation = value(
        &mut s,
        &format!("(string-join (vc-git-operation {}) \"|\")", quoted(&root)),
    );
    assert!(operation.contains(&hash(5)[..7]), "{operation}");
    // An empty command is refused; a continue or an abort is not what ends a bisect.
    assert!(
        built(&mut s, &root, "bisect-run", &[], "", "  ")
            .unwrap_err()
            .contains("command")
    );
    assert!(
        built(&mut s, &root, "abort", &[], "", "")
            .unwrap_err()
            .contains("bisect is going on")
    );
    // Reset goes back to the branch.
    marked(&mut s, &root, "bisect-reset", "", 0);
    assert_eq!(
        git_text(&r, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    assert!(listed(&mut s, &format!("(vc-git-bisect {})", quoted(&root)))[0][0] == "none");
    // A repository whose settings name a filter is not given a checkout to make.
    git(&r, &["config", "filter.x.clean", "true"]);
    assert!(
        built(&mut s, &root, "bisect-start", &[], "", "")
            .unwrap_err()
            .contains("filter or a merge driver")
    );
}

#[test]
fn the_bisect_buffer_lists_the_range_and_marks_run_as_processes() {
    let r = repository("vc-g12-ui", &[("n.txt", b"1\n")]);
    identity(&r);
    for n in 2..=8 {
        commit_file(&r, "n.txt", &format!("{n}\n"), &format!("commit {n}"));
    }
    let short = r.0.file_name().unwrap().to_str().unwrap().to_owned();
    let (bisect, status, process) = (
        format!("*vc-bisect: {short}*"),
        format!("*vc: {short}*"),
        format!("*vc-process: {short}*"),
    );
    git(&r, &["bisect", "start"]);
    git(&r, &["bisect", "bad", "HEAD"]);
    git(&r, &["bisect", "good", "HEAD~7"]);
    let mut s = server_in(&r, "n.txt");
    s.run("C-x v b");
    wait_for(&mut s, &bisect, "▾ Range");
    let text = buffer_text(&mut s, &bisect);
    assert!(
        text.starts_with("Bisecting: from ") && text.contains("Left: 7 commits, about "),
        "{text}"
    );
    assert!(
        text.contains("  bad     ")
            && text.contains("  testing ")
            && text.contains("← checked out")
            && text.contains("  good    "),
        "{text}"
    );
    assert!(
        text.contains("Run: none · r runs a test at each step"),
        "{text}"
    );
    // The status says so too, as it does of a rebase.
    s.run("C-x g");
    s.heard();
    let text = buffer_text(&mut s, &status);
    assert!(text.contains("Bisecting: 7 left, about "), "{text}");
    // s skips the commit checked out, through Git, as a process whose output is kept.
    s.run("C-x v b");
    s.run("s");
    until(&mut s, started);
    let command = run_git_process(&mut s);
    assert!(
        command.iter().any(|part| part == "bisect") && command.iter().any(|part| part == "skip"),
        "{command:?}"
    );
    wait_for(&mut s, &process, "git bisect skip");
    wait_for(&mut s, &bisect, "  skip    ");
    // r asks for the command, and x asks before it goes back.
    s.run("r");
    assert_eq!(question(&s).as_deref(), Some("Run at each step: "));
    s.run("C-g");
    s.run("x");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("Reset the bisect, going back to main")),
        "{:?}",
        question(&s)
    );
    s.run("RET");
    until(&mut s, started);
    let command = run_git_process(&mut s);
    assert!(command.iter().any(|part| part == "reset"), "{command:?}");
    wait_for(&mut s, &bisect, "No bisect is going on");
    assert_eq!(
        git_text(&r, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
}

/// Commits one file with the date Git is told, for both author and committer.
fn commit_at(r: &Directory, name: &str, contents: &str, message: &str, when: u64) {
    std::fs::write(r.0.join(name), contents).unwrap();
    git(r, &["add", name]);
    let date = format!("{when} +0000");
    let done = Command::new("git")
        .args(["commit", "-q", "-m", message])
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .current_dir(&r.0)
        .status()
        .unwrap();
    assert!(done.success());
}

#[test]
fn the_log_is_read_in_topological_order_so_a_commit_dated_before_its_parent_leaves_no_stray_lane() {
    let r = repository("vc-log-topo", &[("a.txt", b"a\n")]);
    identity(&r);
    git(&r, &["checkout", "-q", "-b", "side"]);
    // B is dated before its parent A, and X after it: by date alone A comes before B.
    commit_at(&r, "b.txt", "b\n", "B", 1_000_000_000);
    git(&r, &["checkout", "-q", "main"]);
    commit_at(&r, "x.txt", "x\n", "X", 1_300_000_000);
    git(&r, &["merge", "-q", "--no-ff", "-m", "M", "side"]);
    let mut s = server_in(&r, "a.txt");
    let subjects = value(
        &mut s,
        &format!(
            "(string-join (map (lambda (row) (list-ref row 5)) (cdr (vc-git-log {} \"current\" \"\" (list) 0 200 (list)))) \",\")",
            quoted(&r.0.display().to_string())
        ),
    );
    let order: Vec<&str> = subjects.split(',').collect();
    let at = |name: &str| order.iter().position(|s| *s == name).unwrap();
    assert!(at("M") < at("B") && at("B") < at("first"), "{subjects}");
}

#[test]
fn the_log_has_a_total_a_cap_a_head_and_follows_a_file_across_a_rename() {
    let r = repository("vc-log-switches", &[("old.txt", b"one\n")]);
    identity(&r);
    git(&r, &["mv", "old.txt", "new.txt"]);
    git(&r, &["commit", "-q", "-m", "renamed"]);
    commit_file(&r, "new.txt", "two\n", "edited");
    let root = quoted(&r.0.display().to_string());
    let mut s = server_in(&r, "new.txt");
    let said = |s: &mut Server, options: &str| {
        value(
            s,
            &format!(
                "(string-join (map (lambda (row) (list-ref row 5)) (cdr (vc-git-log {root} \"current\" \"\" {options} 0 200 (list)))) \",\")"
            ),
        )
    };
    assert_eq!(
        said(&mut s, "(list \"--follow\" \"--\" \"new.txt\")"),
        "edited,renamed,first"
    );
    assert_eq!(said(&mut s, "(list \"--\" \"new.txt\")"), "edited,renamed");
    assert!(said(&mut s, "(list \"--follow\")").contains("follows one file"));
    assert_eq!(said(&mut s, "(list \"--max-count=2\")"), "edited,renamed");
    assert!(said(&mut s, "(list \"--max-count=0\")").contains("needs a number"));
    let total = |s: &mut Server, options: &str| {
        value(
            s,
            &format!("(vc-git-log-total {root} \"current\" \"\" {options})"),
        )
    };
    assert_eq!(total(&mut s, "(list)"), "3");
    assert_eq!(total(&mut s, "(list \"--max-count=2\")"), "2");
    assert_eq!(total(&mut s, "(list \"--follow\" \"--\" \"new.txt\")"), "");
    // The menu: a cap, no graph and no branch names, then the HEAD.
    s.run("C-x g");
    s.heard();
    s.run("l - n 2 RET - G - d h");
    let text = log_text(&mut s, "--max-count=2");
    let first = text.lines().next().unwrap();
    assert!(
        first.starts_with("Log of HEAD ·") && first.ends_with("2 commits"),
        "{text}"
    );
    assert!(!text.contains('●') && !text.contains("[main]"), "{text}");
    // The first page says how many there are in all.
    s.run("q C-x g l a");
    let text = log_text(&mut s, "all branches");
    assert!(
        text.lines().next().unwrap().ends_with("3 commits"),
        "{text}"
    );
}

#[test]
fn the_diff_menu_ignores_whitespace_and_a_hunk_opens_its_file_at_that_hunk() {
    let old: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    let new = old
        .replace("row 4\n", "row  4\n")
        .replace("row 9\n", "row nine\n")
        .replace("row 25\n", "row twenty-five\n");
    let r = repository("vc-diff-w", &[("a.txt", old.as_bytes())]);
    std::fs::write(r.0.join("a.txt"), &new).unwrap();
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.run("d - w u");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged*");
    assert!(
        text.contains("row nine") && !text.contains("row  4"),
        "{text}"
    );
    s.run("g");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged*");
    assert!(!text.contains("row  4"), "g keeps the switch: {text}");
    s.run("q");
    s.run("d u");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged*");
    assert!(text.contains("row  4"), "{text}");
    s.run("q");
    // d d on the last hunk of the status buffer puts the cursor on that hunk's heading.
    s.command(
        "probe-row",
        "C-c r",
        "(message! cx (string-join (map to-string (vc-row cx)) \" \"))",
    );
    let go_to = |s: &mut Server, wanted: &str| {
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..80 {
            s.run("C-c r");
            let heard = s.heard();
            seen.push(heard.join("/"));
            if heard.iter().any(|said| said.starts_with(wanted)) {
                return;
            }
            s.run("n");
        }
        panic!("no row {wanted}: {seen:?}");
    };
    go_to(&mut s, "file unstaged a.txt");
    s.run("TAB");
    go_to(&mut s, "hunk unstaged a.txt 22");
    s.run("d d");
    let (_, _) = shown(&mut s, "*vc-diff: unstaged a.txt*");
    s.command(
        "probe-heading",
        "C-c h",
        "(message! cx (buffer-substring cx (line-start cx (vc-current-line cx)) (line-end cx (vc-current-line cx))))",
    );
    s.run("C-c h");
    let heard = s.heard();
    assert!(
        heard[0].starts_with("▾ lines 22") || heard[0].starts_with("▾ line 25"),
        "{heard:?}"
    );
}

#[test]
fn the_history_of_a_file_goes_back_across_a_rename_and_a_left_out_file_is_read_in_place() {
    let r = repository("vc-diff-follow", &[("old.txt", b"one\n")]);
    identity(&r);
    git(&r, &["mv", "old.txt", "new.txt"]);
    git(&r, &["commit", "-q", "-m", "renamed"]);
    commit_file(&r, "new.txt", "two\n", "edited");
    let root = quoted(&r.0.display().to_string());
    let mut s = server_in(&r, "new.txt");
    let kinds = value(
        &mut s,
        &format!("(string-join (vc-git-diff {root} \"history\" \"new.txt\" (list)) \"|\")"),
    );
    assert!(
        kinds.contains("old.txt") && kinds.contains("commit"),
        "{kinds}"
    );

    // A large diff: RET on a heading left out reads that file and draws it there.
    let big = repository("vc-diff-expand", &[("seed", b"x\n")]);
    for n in 0..53 {
        std::fs::write(big.0.join(format!("f{n:02}.txt")), format!("text {n}\n")).unwrap();
    }
    git(&big, &["add", "-A"]);
    let mut s = server_in(&big, "seed");
    s.run("C-x g");
    s.run("d s");
    let (text, _) = shown(&mut s, "*vc-diff: staged*");
    assert!(!text.contains("text 52"), "{text}");
    s.run("C-x o");
    s.run("N");
    for _ in 0..49 {
        s.run("N");
    }
    s.command(
        "probe-here",
        "C-c h",
        "(message! cx (buffer-substring cx (line-start cx (vc-current-line cx)) (line-end cx (vc-current-line cx))))",
    );
    s.run("C-c h");
    let heard = s.heard();
    assert!(heard[0].starts_with("▸ f50.txt"), "{heard:?}");
    s.run("RET");
    until(&mut s, |s| {
        diff_buffer(s, "*vc-diff: staged*").is_some_and(|(text, _)| text.contains("text 50"))
    });
    let (text, _) = shown(&mut s, "*vc-diff: staged*");
    assert!(
        text.contains("text 50") && text.starts_with("2 more files left out"),
        "{text}"
    );
}

/// The hunks of a helper's rows, a hunk a line of its strings between bars.
fn hunk_lines_of(s: &mut Server, code: &str) -> String {
    value(
        s,
        &format!("(string-join (map (lambda (hunk) (string-join hunk \"|\")) {code}) \";;\")"),
    )
    .replace("\\\\", "\\")
}

#[test]
fn files_git_has_no_plain_diff_for_are_read_as_hunks() {
    let r = repository(
        "vc-g1-hunks",
        &[
            ("a.txt", b"a\n"),
            ("b.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n"),
        ],
    );
    let root = r.0.display().to_string();
    std::fs::write(r.0.join("u.txt"), "l1\nl2").unwrap();
    let mut s = server_in(&r, "a.txt");
    // A file Git does not know: one hunk, all added, with the note of a missing break.
    let said = hunk_lines_of(
        &mut s,
        &format!("(vc-git-untracked-hunks \"{root}\" \"u.txt\")"),
    );
    assert_eq!(
        said, "@@ -0,0 +1,2 @@|0|0|1|2|+l1|+l2|\\ No newline at end of file",
        "{said}"
    );
    // The same as Git shows once the file is known with `git add -N`.
    git(&r, &["add", "-N", "u.txt"]);
    let known = hunk_lines_of(
        &mut s,
        &format!("(vc-git-file-hunks \"{root}\" \"u.txt\" #f)"),
    );
    assert_eq!(known, said);
    // A tracked file is not an untracked one.
    assert!(
        call(
            &mut s,
            &format!("(vc-git-untracked-hunks \"{root}\" \"a.txt\")")
        )
        .contains("not an untracked")
    );
    // A conflict: our side as removed lines, theirs as added ones.
    std::fs::write(
        r.0.join("c.txt"),
        "top\n<<<<<<< ours\nuno\ndos\n=======\nONE\n>>>>>>> theirs\nend\n",
    )
    .unwrap();
    let conflict = hunk_lines_of(
        &mut s,
        &format!("(vc-git-unmerged-hunks \"{root}\" \"c.txt\")"),
    );
    assert_eq!(
        conflict,
        "@@ -2,5 +2,4 @@ conflict 1|2|5|2|4| <<<<<<< ours|-uno|-dos| =======|+ONE| >>>>>>> theirs",
        "{conflict}"
    );
    // A staged rename that also changes a line shows that change, not the whole file.
    git(&r, &["mv", "b.txt", "c2.txt"]);
    std::fs::write(r.0.join("c2.txt"), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n9\n10\n").unwrap();
    git(&r, &["add", "c2.txt"]);
    let renamed = hunk_lines_of(
        &mut s,
        &format!("(vc-git-renamed-hunks \"{root}\" \"b.txt\" \"c2.txt\")"),
    );
    assert!(
        renamed.contains("-8|+EIGHT") && renamed.starts_with("@@ -5,6 +5,6 @@"),
        "{renamed}"
    );
    let whole = hunk_lines_of(
        &mut s,
        &format!("(vc-git-file-hunks \"{root}\" \"c2.txt\" #t)"),
    );
    assert!(whole.starts_with("@@ -0,0 +1,10 @@"), "{whole}");
}

#[test]
fn the_status_buffer_opens_untracked_and_unmerged_files_and_a_renamed_ones_edits() {
    let r = repository(
        "vc-g1-expand",
        &[("b.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n")],
    );
    std::fs::write(r.0.join("u.txt"), "l1\nl2\n").unwrap();
    git(&r, &["mv", "b.txt", "c2.txt"]);
    std::fs::write(r.0.join("c2.txt"), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n9\n10\n").unwrap();
    git(&r, &["add", "c2.txt"]);
    let mut s = server_in(&r, "c2.txt");
    s.run("C-x g");
    s.run("n n TAB");
    let text = s.text();
    assert!(
        text.contains("▾ new        u.txt\n  @@ -0,0 +1,2 @@\n  + l1\n  + l2\n"),
        "{text}"
    );
    // The renamed file, in Staged changes, shows its edit and no more.
    s.run("n n n TAB");
    let text = s.text();
    assert!(text.contains("b.txt -> c2.txt"), "{text}");
    assert!(
        text.contains("EIGHT") && !text.contains("@@ -0,0 +1,10") && text.contains("c2.txt  +1 −1"),
        "{text}"
    );
    // Its hunk is not staged on its own, as the index has the file under another name.
    s.run("n s");
    assert!(
        s.heard()
            .pop()
            .unwrap()
            .contains("renamed file is staged whole"),
        "said"
    );
}

#[test]
fn some_lines_of_a_new_file_are_staged_and_unstaged_through_intent_to_add() {
    let r = repository("vc-g2-newfile", &[("a.txt", b"a\n")]);
    let root = r.0.display().to_string();
    std::fs::write(r.0.join("n.txt"), "n1\nn2\nn3\nn4\n").unwrap();
    let mut s = server_in(&r, "a.txt");
    let stage = format!(
        "(vc-git-apply-lines \"{root}\" \"n.txt\" #f 0 \"stage\" (car (vc-git-untracked-hunks \"{root}\" \"n.txt\")) (list 0 1))"
    );
    assert_eq!(call(&mut s, &stage), "ok");
    assert_eq!(out(&r, &["show", ":n.txt"]), b"n1\nn2\n");
    // The rest of it shows in the working tree against the index, as any file's would.
    assert_eq!(out(&r, &["diff", "--name-only"]), b"n.txt\n");
    // All of it unstaged: the file leaves the index and is untracked again.
    let unstage = format!(
        "(vc-git-apply-lines \"{root}\" \"n.txt\" #t 0 \"unstage\" (car (vc-git-file-hunks \"{root}\" \"n.txt\" #t)) (list 0 1))"
    );
    assert_eq!(call(&mut s, &unstage), "ok");
    assert!(out(&r, &["ls-files", "n.txt"]).is_empty());
    assert!(r.0.join("n.txt").exists());
    assert_eq!(
        out(&r, &["ls-files", "--others", "--exclude-standard", "n.txt"]),
        b"n.txt\n"
    );
    // A whole hunk of an untracked file goes the same way.
    let whole = format!(
        "(vc-git-apply-hunk \"{root}\" \"n.txt\" #f 0 \"stage\" (car (vc-git-untracked-hunks \"{root}\" \"n.txt\")))"
    );
    assert_eq!(call(&mut s, &whole), "ok");
    assert_eq!(out(&r, &["show", ":n.txt"]), b"n1\nn2\nn3\nn4\n");
}

#[test]
fn a_deleted_file_is_staged_by_lines_and_its_last_lines_finish_the_deletion() {
    let r = repository(
        "vc-g2-deleted",
        &[("d.txt", b"a\nb\nc\n"), ("e.txt", b"x\ny\n")],
    );
    let root = r.0.display().to_string();
    std::fs::remove_file(r.0.join("d.txt")).unwrap();
    std::fs::remove_file(r.0.join("e.txt")).unwrap();
    let mut s = server_in(&r, "d.txt");
    assert_eq!(
        call(&mut s, &lines_call(&r, "d.txt", false, "stage", "1 2")),
        "ok"
    );
    assert_eq!(out(&r, &["show", ":d.txt"]), b"a\n");
    // The last line goes: the empty file leaves the index and the deletion is staged.
    assert_eq!(
        call(&mut s, &lines_call(&r, "d.txt", false, "stage", "0")),
        "ok"
    );
    assert!(out(&r, &["ls-files", "d.txt"]).is_empty());
    assert_eq!(
        out(&r, &["diff", "--cached", "--name-status"]),
        b"D\td.txt\n"
    );
    // A whole staged deletion is not unstaged by a hunk, nor a deleted file's hunk discarded.
    let unstage = call(&mut s, &hunk_call(&r, "d.txt", true, 0, "unstage"));
    assert!(unstage.contains("is deleted"), "{unstage}");
    let discard = call(&mut s, &hunk_call(&r, "e.txt", false, 0, "discard"));
    assert!(discard.contains("is deleted"), "{discard}");
    // Its hunk stages whole too.
    assert_eq!(
        call(&mut s, &hunk_call(&r, "e.txt", false, 0, "stage")),
        "ok"
    );
    assert_eq!(
        out(&r, &["diff", "--cached", "--name-status"]),
        b"D\td.txt\nD\te.txt\n"
    );
    let _ = root;
}

#[test]
fn a_staged_section_is_discarded_and_its_new_files_go_to_the_trash() {
    let r = repository("vc-g2-staged", &[("f.txt", b"one\n")]);
    let root = r.0.display().to_string();
    let trash = Directory::with("vc-g2-trash", &[]);
    let kept = trash.0.display().to_string();
    std::fs::write(r.0.join("f.txt"), "two\n").unwrap();
    std::fs::write(r.0.join("new.txt"), "fresh\n").unwrap();
    git(&r, &["add", "f.txt", "new.txt"]);
    let mut s = server_in(&r, "f.txt");
    let gone =
        format!("(vc-git-discard-staged \"{root}\" (list \"f.txt\" \"new.txt\") \"{kept}\")");
    assert_eq!(call(&mut s, &gone), "ok");
    assert_eq!(std::fs::read_to_string(r.0.join("f.txt")).unwrap(), "one\n");
    assert!(!r.0.join("new.txt").exists());
    assert!(out(&r, &["status", "--porcelain"]).is_empty());
    assert_eq!(
        std::fs::read_to_string(trash.0.join("files/new.txt")).unwrap(),
        "fresh\n"
    );
    let note = std::fs::read_to_string(trash.0.join("info/new.txt.trashinfo")).unwrap();
    assert!(
        note.starts_with("[Trash Info]\nPath=") && note.contains("new.txt"),
        "{note}"
    );
}

#[test]
fn an_untracked_file_is_moved_to_the_trash_after_one_question() {
    let r = repository("vc-g2-trashed", &[("f.txt", b"one\n")]);
    let root = r.0.display().to_string();
    let trash = Directory::with("vc-g2-trashed-bin", &[]);
    let kept = trash.0.display().to_string();
    std::fs::write(r.0.join("loose"), "x").unwrap();
    std::fs::write(r.0.join("loose2"), "y").unwrap();
    let mut s = server_in(&r, "f.txt");
    // There is no trash to use, or one that is, by the setting.
    s.eval("(set-setting! 'vc-trash \"none\")").unwrap();
    assert_eq!(
        value(&mut s, &format!("(vc-git-trash-ready \"{root}\" \"none\")")),
        "#false"
    );
    s.eval(&format!("(set-setting! 'vc-trash \"{kept}\")"))
        .unwrap();
    assert_eq!(
        value(
            &mut s,
            &format!("(vc-git-trash-ready \"{root}\" \"{kept}\")")
        ),
        "#true"
    );
    // A tracked file is never moved.
    let tracked = call(
        &mut s,
        &format!("(vc-git-trash-untracked \"{root}\" (list \"f.txt\") \"{kept}\")"),
    );
    assert!(tracked.contains("not an untracked file"), "{tracked}");
    s.run("C-x g");
    s.run("n n");
    s.run("k");
    assert!(
        question(&s).is_some_and(|q| q.contains("Move loose to the Trash")),
        "{:?}",
        question(&s)
    );
    s.run("y e s RET");
    assert!(!r.0.join("loose").exists(), "one question is enough");
    assert_eq!(
        std::fs::read_to_string(trash.0.join("files/loose")).unwrap(),
        "x"
    );
    // A second file of the same name does not replace the first.
    std::fs::write(r.0.join("loose"), "z").unwrap();
    let again = format!("(vc-git-trash-untracked \"{root}\" (list \"loose\") \"{kept}\")");
    assert_eq!(call(&mut s, &again), "ok");
    assert_eq!(
        std::fs::read_to_string(trash.0.join("files/loose 2")).unwrap(),
        "z"
    );
    assert!(r.0.join("loose2").exists());
}

// The last of G6 and G8: search and the pickaxe in the log, the mainline of a merge, paging by
// the wheel, the stash preview that follows the cursor, and the todo's new verbs and switches.

/// The line the cursor is on in the text of the buffer on show.
fn cursor_line(s: &Server) -> String {
    let at = s.selection()[0].1;
    let text = s.text();
    let before = &text[..at];
    let start = before.rfind('\n').map_or(0, |n| n + 1);
    let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
    text[start..end].to_owned()
}

#[test]
fn the_log_is_searched_as_any_buffer_is_and_filtered_by_what_a_commit_changed() {
    let r = repository("vc-log-search", &[("a.txt", b"a\n")]);
    identity(&r);
    commit_file(&r, "n.txt", "a needle here\n", "add the thing");
    commit_file(&r, "m.txt", "plain\n", "other work");
    commit_file(&r, "n.txt", "plain now\n", "remove it");
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "other work");
    // C-s works in the log, as in every buffer: the cursor comes to the end of what it finds.
    s.run("C-s o t h e r RET");
    assert!(
        cursor_line(&s).contains("other work"),
        "{}",
        cursor_line(&s)
    );
    s.run("C-s a d d RET");
    assert!(
        cursor_line(&s).contains("add the thing"),
        "{}",
        cursor_line(&s)
    );
    // -S: the commits that add or remove the text; -G: those with a changed line that matches.
    s.run("l - s n e e d l e RET l");
    let text = log_text(&mut s, "-Sneedle");
    assert!(
        text.contains("add the thing")
            && text.contains("remove it")
            && !text.contains("other work"),
        "{text}"
    );
    s.run("l - r n e . d l e RET l");
    let text = log_text(&mut s, "-Gne.dle");
    assert!(
        text.contains("add the thing")
            && text.contains("remove it")
            && !text.contains("other work"),
        "{text}"
    );
    // The two together with a message filter narrow it down; what is not a pickaxe is refused.
    s.run("l - s p l a i n RET - g r e m o v e RET l");
    let text = log_text(&mut s, "--grep=remove");
    assert!(
        text.contains("remove it") && !text.contains("add the thing"),
        "{text}"
    );
    let root = r.0.display().to_string();
    for bad in ["-O/tmp/x", "-Sa\\nb", "--pickaxe-all"] {
        let said = value(
            &mut s,
            &format!(
                "(vc-git-log {} \"current\" \"\" (list \"{bad}\") 0 10 (list))",
                quoted(&root)
            ),
        );
        assert!(
            said.contains("is not a log switch") || said.contains("needs text"),
            "{bad}: {said}"
        );
    }
}

/// A repository whose main has a merge of `side` as its last commit, and a branch `other` at
/// its first.
fn merged(test: &str) -> (Directory, Server) {
    let r = repository(test, &[("a.txt", b"a\n")]);
    identity(&r);
    git(&r, &["branch", "other"]);
    git(&r, &["checkout", "-q", "-b", "side"]);
    commit_file(&r, "c.txt", "c\n", "side work");
    git(&r, &["checkout", "-q", "main"]);
    commit_file(&r, "m.txt", "m\n", "main work");
    git(&r, &["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let s = server_in(&r, "a.txt");
    (r, s)
}

#[test]
fn a_merge_asks_for_its_mainline_before_it_is_cherry_picked_or_reverted() {
    let (r, mut s) = merged("vc-log-mainline");
    let root = r.0.display().to_string();
    let merge = git_text(&r, &["rev-parse", "HEAD"]).trim().to_owned();
    // The parents are listed first parent first, each as a short hash and its subject.
    let parents = value(
        &mut s,
        &format!(
            "(string-join (vc-git-commit-parents {} \"HEAD\") \"|\")",
            quoted(&root)
        ),
    );
    let main_work = git_text(&r, &["rev-parse", "--short", "HEAD^1"])
        .trim()
        .to_owned();
    let side_work = git_text(&r, &["rev-parse", "--short", "HEAD^2"])
        .trim()
        .to_owned();
    assert_eq!(
        parents,
        format!("{main_work} main work|{side_work} side work")
    );
    // Rust refuses what has no mainline, and a number that is not a parent's.
    for (rev, mode, why) in [
        ("HEAD", "", "is a merge: say which of its 2 parents"),
        ("HEAD", "3", "from 1 to 2"),
        ("HEAD", "0", "from 1 to 2"),
        ("HEAD", "x", "from 1 to 2"),
        ("HEAD^1", "1", "is not a merge"),
    ] {
        let said = value(
            &mut s,
            &format!(
                "(vc-git-act {} \"cherry-pick\" \"{rev}\" \"{mode}\")",
                quoted(&root)
            ),
        );
        assert!(said.contains(why), "{rev} {mode}: {said}");
    }
    assert_eq!(git_text(&r, &["rev-parse", "HEAD"]).trim(), merge);

    // From the log: V asks for the mainline, RET takes 1, and then it asks as it always does.
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "merge side");
    s.run("V");
    let label = question(&s).expect("the mainline is asked");
    assert!(
        label.contains("Mainline of") && label.contains("1 to 2"),
        "{label}"
    );
    s.run("RET");
    let label = question(&s).expect("the usual question follows");
    assert!(label.contains("parent 1 as the mainline"), "{label}");
    s.run("y e s RET");
    until(&mut s, |_| {
        git_text(&r, &["rev-list", "--count", "HEAD"]).trim() == "5"
    });
    assert!(git_text(&r, &["log", "-1", "--format=%s"]).starts_with("Revert \"merge side\""));
    // With parent 1 the mainline, the side's work is what was undone.
    assert!(!r.0.join("c.txt").exists() && r.0.join("m.txt").exists());

    // A cherry-pick of the merge with parent 2 as the mainline brings what main did.
    git(&r, &["checkout", "-q", "other"]);
    let said = value(
        &mut s,
        &format!(
            "(vc-git-act {} \"cherry-pick\" \"{merge}\" \"2\")",
            quoted(&root)
        ),
    );
    assert_eq!(said, merge[..7].to_owned());
    assert!(r.0.join("m.txt").exists() && !r.0.join("c.txt").exists());
    assert_eq!(
        git_text(&r, &["log", "-1", "--format=%s"]).trim(),
        "merge side"
    );
    assert_eq!(
        git_text(&r, &["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        2
    );
}

#[test]
fn a_mainline_that_is_not_a_parent_is_said_and_nothing_is_done() {
    let (r, mut s) = merged("vc-log-mainline-bad");
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "merge side");
    s.run("A 7 RET");
    // The prompt takes only a parent's number: nothing else goes on.
    assert!(s.heard().contains(&"No match".to_owned()));
    s.run("C-g");
    assert!(question(&s).is_none());
    assert_eq!(git_text(&r, &["rev-list", "--count", "HEAD"]).trim(), "4");
    // A commit that is not a merge is asked as it always was, with no mainline.
    s.run("n");
    s.run("n");
    s.run("A");
    let label = question(&s).expect("the usual question");
    assert!(
        label.starts_with("Cherry-pick ") && !label.contains("mainline"),
        "{label}"
    );
}

#[test]
fn the_wheel_that_reaches_the_end_of_the_log_reads_the_next_page() {
    let r = repository("vc-log-wheel", &[("a.txt", b"0\n")]);
    identity(&r);
    let mut stream = String::new();
    for n in 1..=230 {
        let from = if n == 1 {
            "from refs/heads/main^0\n"
        } else {
            ""
        };
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter t <t@t> {} +0000\ndata 3\nc{}\n{from}\n",
            1_700_000_000 + n,
            n % 10
        ));
    }
    let mut importer = Command::new("git")
        .args(["fast-import", "--quiet", "--force"])
        .current_dir(&r.0)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        importer
            .stdin
            .take()
            .unwrap()
            .write_all(stream.as_bytes())
            .unwrap();
    }
    assert!(importer.wait().unwrap().success());
    git(&r, &["reset", "-q", "--hard", "main"]);
    let mut s = server_in(&r, "a.txt");
    s.send(Event::Viewport {
        session: A,
        rows: 30,
    });
    s.run("C-x g");
    s.heard();
    s.run("l l");
    let text = log_text(&mut s, "more commits");
    assert!(
        text.lines().next().unwrap().contains("200 of 231"),
        "{text}"
    );
    let first = |s: &Server| {
        let window = s.editor.session(A).unwrap().window();
        s.editor.first_line_of(window).unwrap()
    };
    // The wheel down a little reads nothing: the end is far.
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: 20,
        offset: 0,
    });
    s.settle();
    std::thread::sleep(std::time::Duration::from_millis(500));
    s.take_reports();
    assert!(log_text(&mut s, "more commits").contains("more commits"));
    // The wheel down to the end does; the cursor never moved, and the window stays there.
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: 160,
        offset: 0,
    });
    let text = log_text(&mut s, "main · 231 commits");
    assert!(!text.contains("more commits"), "{text}");
    // 162: the wheel stops at the log's end, its last line at the window's foot.
    assert_eq!(first(&s), 162);
}

#[test]
fn the_stash_preview_follows_any_motion_of_the_cursor() {
    let r = repository("vc-stashes-follow", &[("a.txt", b"a\n")]);
    identity(&r);
    for (note, text) in [("first stash", "a1\n"), ("second stash", "a2\n")] {
        std::fs::write(r.0.join("a.txt"), text).unwrap();
        git(&r, &["stash", "push", "-m", note]);
    }
    let mut s = server_in(&r, "a.txt");
    // The held changes are drawn in the pane beside the list.
    let pane = |s: &Server| {
        diff_buffer(s, "*vc-stash*")
            .map(|(t, _)| t)
            .unwrap_or_default()
    };
    s.run("C-x g");
    s.heard();
    s.run("z l");
    until(&mut s, |s| pane(s).contains("+ a2"));
    assert!(
        pane(&s).contains("stash@{0}") || s.text().contains("▸ stash@{0}"),
        "{}",
        s.text()
    );
    // Any move of the cursor, here one that no key of the list is bound to, shows the
    // stash it comes to: the second row of the list is the third line.
    s.command(
        "probe-move",
        "C-c m",
        "(let ([at (line-start cx 3)]) (select! cx (list (list at at)) 0))",
    );
    s.run("C-c m");
    until(&mut s, |s| {
        s.text().contains("▸ stash@{1}") && pane(s).contains("+ a1")
    });
    assert!(!s.text().contains("▸ stash@{0}"), "{}", s.text());
    assert!(
        cursor_line(&s).starts_with("▸ stash@{1}"),
        "{}",
        cursor_line(&s)
    );
    // And back, by a motion of the list's own.
    s.run("<up>");
    until(&mut s, |s| {
        s.text().contains("▸ stash@{0}") && pane(s).contains("+ a2")
    });
}

#[test]
fn a_fixup_with_a_message_keeps_the_message_of_the_commit_folded_in() {
    let (r, mut s) = five("vc-g8-fixup-c");
    let root = r.0.display().to_string();
    let todo = value(
        &mut s,
        &format!(
            "(string-join (vc-git-rebase-todo {} \"base\") \"@@@\")",
            quoted(&root)
        ),
    );
    let todo = todo.replace("\\n", "\n");
    let text = todo.split("@@@").nth(4).unwrap();
    let text: String = text
        .lines()
        .map(|line| {
            if line.ends_with(" three") {
                line.replacen("pick", "fixup -C", 1)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let saved = value(
        &mut s,
        &format!(
            "(vc-git-rebase-save {} \"base\" {})",
            quoted(&root),
            quoted(&text)
        ),
    );
    assert!(saved.contains("\\nfixup -C "), "{saved}");
    let line = built(&mut s, &root, "rebase-i", &[], "", "base").unwrap();
    let (out, code) = ran(&root, &line);
    assert_eq!(code, 0, "{out}");
    // Three went into two, with the message of three.
    assert_eq!(
        git_text(&r, &["log", "--format=%s", "base..HEAD"])
            .lines()
            .collect::<Vec<_>>(),
        ["five", "four", "three", "one"]
    );
    assert_eq!(
        git_text(&r, &["show", "--stat", "--format=", "HEAD~2"])
            .lines()
            .filter(|l| l.contains("f"))
            .count(),
        3
    );
}

#[test]
fn a_fixup_with_a_message_to_edit_stops_to_open_it_in_the_commit_buffer() {
    let (r, mut s) = rebased_with(
        "vc-g8-fixup-edit",
        (" three", "fixup -c"),
        "joined message of a squash",
    );
    assert!(s.text().starts_with("three\n"), "{}", s.text());
    s.enter(A, "edited ");
    s.run("C-c C-c");
    run_process(&mut s);
    until(&mut s, started);
    run_process(&mut s);
    until(&mut s, |_| !r.0.join(".git/rebase-merge").exists());
    assert_eq!(
        git_text(&r, &["log", "--format=%s", "base..HEAD"])
            .lines()
            .collect::<Vec<_>>(),
        ["five", "four", "edited three", "one"]
    );
}

#[test]
fn the_keys_of_the_todo_set_and_change_a_fixup_with_a_message() {
    let (r, mut s) = five("vc-g8-fixup-keys");
    let root = r.0.display().to_string();
    s.command(
        "open-todo",
        "C-c T",
        &format!("(vc-rebase-start! cx {} \"base\" (list))", quoted(&root)),
    );
    s.run("C-c T");
    until(&mut s, |s| s.text().starts_with("# Rebase 5 commits"));
    // F makes `fixup -C` of the pick on the second commit line; s turns it to a squash with
    // no -C left; c makes `fixup -c`, f a plain fixup, and RET still shows the right commit.
    s.run("n");
    s.command(
        "probe-down",
        "C-c j",
        "(let ([at (line-start cx 2)]) (select! cx (list (list at at)) 0))",
    );
    s.run("C-c j");
    s.run("F");
    assert!(
        cursor_line(&s).starts_with("fixup -C "),
        "{}",
        cursor_line(&s)
    );
    s.run("c");
    assert!(
        cursor_line(&s).starts_with("fixup -c "),
        "{}",
        cursor_line(&s)
    );
    s.run("s");
    assert!(
        cursor_line(&s).starts_with("squash ") && !cursor_line(&s).contains("-c"),
        "{}",
        cursor_line(&s)
    );
    s.run("F f");
    assert!(
        cursor_line(&s).starts_with("fixup ") && !cursor_line(&s).contains("-C"),
        "{}",
        cursor_line(&s)
    );
    s.run("F");
    assert_eq!(
        value(&mut s, "(vc-rebase-hash \"fixup -C 1234567 two\")"),
        "1234567"
    );
    s.run("RET");
    until(&mut s, |s| s.text().starts_with("commit "));
}

/// A repository with `newbase` one commit after `base`, and above `base` a branch `topic`, a
/// merge of it into main, and another branch `other` at the merge.
fn shaped_history(test: &str) -> (Directory, Server) {
    let r = repository(test, &[("a.txt", b"a\n")]);
    identity(&r);
    git(&r, &["branch", "base"]);
    git(&r, &["checkout", "-q", "-b", "newbase"]);
    commit_file(&r, "x.txt", "x\n", "new base");
    git(&r, &["checkout", "-q", "-b", "topic", "base"]);
    commit_file(&r, "t.txt", "t\n", "topic one");
    git(&r, &["checkout", "-q", "main"]);
    commit_file(&r, "m.txt", "m\n", "main one");
    git(
        &r,
        &["merge", "-q", "--no-ff", "-m", "merge topic", "topic"],
    );
    git(&r, &["branch", "other"]);
    commit_file(&r, "n.txt", "n\n", "main two");
    let s = server_in(&r, "a.txt");
    (r, s)
}

#[test]
fn a_rebase_of_merges_and_of_refs_keeps_their_shape_and_moves_the_branches() {
    let (r, mut s) = shaped_history("vc-g8-merges");
    let root = r.0.display().to_string();
    let head = git_text(&r, &["rev-parse", "HEAD"]).trim().to_owned();
    // Git's own todo, which says the shape: labels, resets, the merge and the branches.
    let todo = value(
        &mut s,
        &format!(
            "(string-join (vc-git-rebase-todo-for {} \"newbase\" (list \"--rebase-merges\" \"--update-refs\")) \"@@@\")",
            quoted(&root)
        ),
    );
    let todo = todo.replace("\\n", "\n");
    let parts: Vec<&str> = todo.split("@@@").collect();
    let text = parts[4];
    for wanted in [
        "label onto\n",
        "reset onto\n",
        "merge -C ",
        "update-ref refs/heads/topic",
        "update-ref refs/heads/other",
    ] {
        assert!(text.contains(wanted), "{wanted}: {text}");
    }
    // Reading it changed nothing: no rebase is going on, HEAD is where it was.
    assert!(!r.0.join(".git/rebase-merge").exists());
    assert_eq!(git_text(&r, &["rev-parse", "HEAD"]).trim(), head);
    // What Git's todo helps with is not left in the buffer.
    assert!(
        !text.contains("# Commands:") && !text.contains("exec <command>"),
        "{text}"
    );
    // The todo is checked and kept; Git is given the switches and the checked todo.
    let saved = value(
        &mut s,
        &format!(
            "(vc-git-rebase-save {} \"newbase\" {})",
            quoted(&root),
            quoted(text)
        ),
    );
    assert!(
        saved.contains("\\nmerge -C ") && saved.contains("topic # merge topic"),
        "{saved}"
    );
    let line = built(
        &mut s,
        &root,
        "rebase-i",
        &["--rebase-merges", "--update-refs"],
        "",
        "newbase",
    )
    .unwrap();
    let all = line.join(" ");
    assert!(
        all.contains("--rebase-merges") && all.contains("--update-refs"),
        "{all}"
    );
    let (out, code) = ran(&root, &line);
    assert_eq!(code, 0, "{out}");
    // The merge is still a merge, the commits are on the new base, and the two branches moved.
    assert_eq!(
        git_text(&r, &["log", "--merges", "-1", "--format=%s"]).trim(),
        "merge topic"
    );
    assert_eq!(
        git_text(&r, &["merge-base", "--is-ancestor", "newbase", "HEAD"]),
        ""
    );
    assert_eq!(
        git_text(&r, &["rev-parse", "other"]).trim(),
        git_text(&r, &["rev-parse", "HEAD~1"]).trim()
    );
    assert_eq!(
        git_text(&r, &["log", "-1", "--format=%s", "topic"]).trim(),
        "topic one"
    );
    assert_eq!(
        git_text(&r, &["merge-base", "--is-ancestor", "newbase", "topic"]),
        ""
    );
    assert!(r.0.join("t.txt").exists() && r.0.join("x.txt").exists() && r.0.join("m.txt").exists());
    // Without the switches the same range is picked without merges, as it was.
    let plain = value(
        &mut s,
        &format!(
            "(string-join (vc-git-rebase-todo {} \"base\") \"@@@\")",
            quoted(&root)
        ),
    );
    assert!(!plain.contains("label onto"), "{plain}");
}

#[test]
fn a_todo_of_merges_is_not_made_in_the_middle_of_changes_and_is_not_run_from_a_hand_made_file() {
    let (r, mut s) = shaped_history("vc-g8-merges-dirty");
    let root = r.0.display().to_string();
    // Git will not make the todo with changes in the way: it is said, and nothing is left.
    std::fs::write(r.0.join("a.txt"), "changed\n").unwrap();
    let said = value(
        &mut s,
        &format!(
            "(vc-git-rebase-todo-for {} \"newbase\" (list \"--update-refs\"))",
            quoted(&root)
        ),
    );
    assert!(said.contains("Git cannot make the todo"), "{said}");
    assert!(!r.0.join(".git/rebase-merge").exists());
    // A switch the todo has no use of is refused.
    let said = value(
        &mut s,
        &format!(
            "(vc-git-rebase-todo-for {} \"newbase\" (list \"--exec=true\"))",
            quoted(&root)
        ),
    );
    assert!(said.contains("not an argument"), "{said}");
}

#[test]
fn the_rebase_menu_has_the_switches_and_the_todo_shows_the_shape_of_the_merges() {
    let (r, mut s) = shaped_history("vc-g8-merges-ui");
    s.run("C-x g");
    s.heard();
    // The menu has the two switches (the prompt after them is read by a task, as for every
    // base); what they come to is the arguments the todo is started with.
    let source = include_str!("../packages/vc/vc.scm");
    assert!(source.contains(
        "(menu-switch \"- m\" \"keep the merges, making them again\" \"--rebase-merges\")"
    ));
    assert!(source.contains(
        "(menu-switch \"- u\" \"move the branches that point into the commits\" \"--update-refs\")"
    ));
    let root = r.0.display().to_string();
    s.command(
        "open-todo",
        "C-c T",
        &format!(
            "(vc-rebase-start! cx {} \"newbase\" (list \"--rebase-merges\" \"--update-refs\"))",
            quoted(&root)
        ),
    );
    s.run("C-c T");
    until(&mut s, |s| s.text().contains("label onto"));
    let text = s.text();
    assert!(
        text.contains("update-ref refs/heads/other") && text.contains("merge -C "),
        "{text}"
    );
    assert!(text.contains("fixup -C keeps the folded message"), "{text}");
    // The count in the mode line counts the merge among the commits.
    assert_eq!(
        value(
            &mut s,
            "(vc-rebase-counts \"label onto\\npick aaa a\\nmerge -C bbb x # m\\nupdate-ref refs/heads/x\\n\")"
        ),
        "(2 0)"
    );
    // The drop key changes the text, so the count is said again with no pause after it.
    s.status = true;
    s.run("M-< C-s p i c k SPC RET d");
    let said = |s: &Server| {
        let buffer = s.editor.session(A).unwrap().window().buffer;
        s.editor
            .buffer(buffer)
            .unwrap()
            .segment("vc-rebase")
            .map(str::to_owned)
    };
    while !said(&s).is_some_and(|said| said.contains("1 dropped")) {
        s.next_report();
    }
    s.run("C-c C-k");
    drop(r);
}

#[test]
fn under_evil_the_log_is_searched_with_a_slash() {
    let r = repository("vc-log-evil", &[("a.txt", b"a\n")]);
    identity(&r);
    commit_file(&r, "m.txt", "plain\n", "other work");
    commit_file(&r, "n.txt", "plain\n", "other again");
    commit_file(&r, "o.txt", "plain\n", "third thing");
    let mut s = Server::new();
    s.eval(include_str!("../packages/evil/evil.scm")).unwrap();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    s.eval("(set-setting! 'evil #t)").unwrap();
    visit(&mut s, &format!("{}/a.txt", r.0.display()), "x");
    s.settle();
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "third thing");
    // Evil's search, and its `n` goes to the next match (the log's `n` is the next commit
    // with Evil off).
    s.run("/ o t h e r RET");
    assert!(
        cursor_line(&s).contains("other again"),
        "{}",
        cursor_line(&s)
    );
    s.run("n");
    assert!(
        cursor_line(&s).contains("other work"),
        "{}",
        cursor_line(&s)
    );
}

#[test]
fn the_log_s_commit_pane_never_takes_back_a_window_shown_since() {
    let r = repository("vc-bisect-log", &[("n.txt", b"1\n")]);
    identity(&r);
    for n in 2..=6 {
        commit_file(&r, "n.txt", &format!("{n}\n"), &format!("commit {n}"));
    }
    let short = r.0.file_name().unwrap().to_str().unwrap().to_owned();
    let bisect = format!("*vc-bisect: {short}*");
    let mut s = server_in(&r, "n.txt");
    s.run("C-x g");
    s.heard();
    s.run("l l");
    log_text(&mut s, "commit 6");
    // B b starts the bisect and marks the commit at point bad: two processes.
    s.run("B b");
    until(&mut s, started);
    run_git_process(&mut s);
    until(&mut s, started);
    run_git_process(&mut s);
    wait_for(&mut s, &bisect, "Bisecting:");
    let shown = |s: &Server| -> Vec<String> {
        let session = s.editor.session(A).unwrap();
        (session.windows())
            .map(|w| s.editor.buffer(w.buffer).unwrap().name().to_owned())
            .collect()
    };
    assert!(shown(&s).contains(&bisect), "{:?}", shown(&s));
    // Moving in the log does not bring its commit pane back over the bisect.
    s.run("n n n");
    for _ in 0..20 {
        s.take_reports();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(shown(&s).contains(&bisect), "{:?}", shown(&s));
}

/// Types into A's prompt, and waits until the text is offered as it is.
fn typed(s: &mut Server, text: &str) {
    let keys: Vec<String> = text.chars().map(String::from).collect();
    s.run(&keys.join(" "));
    until(s, |s| {
        let prompt = s.editor.session(A).unwrap().prompt();
        prompt.is_some_and(|prompt| prompt.candidates_from(0).any(|c| c.text == text))
    });
}

#[test]
fn an_interactive_rebase_from_the_status_takes_a_revision_that_is_typed() {
    let (r, mut s) = five("vc-dead-end-rebase");
    let short = r.0.file_name().unwrap().to_str().unwrap().to_owned();
    s.run("C-x g");
    wait_for(&mut s, &format!("*vc: {short}*"), "five");

    // A revision that is none says so.
    s.run("r i");
    typed(&mut s, "nonsense");
    s.run("RET");
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, said)| said.starts_with("nonsense is not a commit"))
    });
    s.run("C-g");

    s.run("r i");
    typed(&mut s, "HEAD~2");
    s.run("RET");
    until(&mut s, |s| {
        s.editor.buffers().any(|(_, open)| {
            open.name() == "git-rebase-todo" && {
                let text = open.buffer().text().to_string();
                text.contains(" four") && text.contains(" five")
            }
        })
    });
}

#[test]
fn c_x_g_in_a_git_buffer_opens_the_status_of_its_repository() {
    let (r, mut s) = five("vc-dead-end-status");
    let short = r.0.file_name().unwrap().to_str().unwrap().to_owned();
    let status = format!("*vc: {short}*");
    s.run("C-x g");
    wait_for(&mut s, &status, "five");
    // The log, then the commit's diff beside it: neither has a folder of its own.
    s.run("l l");
    log_text(&mut s, "five");
    s.run("C-x g");
    s.settle();
    assert!(
        !s.heard()
            .iter()
            .any(|said| said.contains("Not in a repository"))
    );
    let buffer = s.editor.session(A).unwrap().window().buffer;
    assert_eq!(s.editor.buffer(buffer).unwrap().name(), status);

    s.run("l l");
    log_text(&mut s, "five");
    s.run("RET");
    s.settle();
    s.run("C-x g");
    s.settle();
    let buffer = s.editor.session(A).unwrap().window().buffer;
    assert_eq!(s.editor.buffer(buffer).unwrap().name(), status);
}

// A repository nobody can be sure of.

/// Git with no settings but the repository's own and an identity.
fn plain(directory: &std::path::Path, arguments: &[&str]) -> Vec<u8> {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(directory)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    done.stdout
}

/// A repository that names a program for every setting Git would run one by. Each writes
/// its name to the file returned. `big.bin` is kept in large file storage, unchanged.
fn trapped(test: &str) -> (Directory, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let r = Directory::with(test, &[]);
    let root = &r.0;
    let outside = root
        .join("../")
        .join(format!("{test}-traps-{}", std::process::id()));
    std::fs::create_dir_all(outside.join("hooks")).unwrap();
    let ran = outside.join("ran");
    let program = |name: &str, body: String| {
        let path = outside.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let trap = program(
        "trap",
        format!("echo \"$1\" >> {ran:?}\n[ \"$1\" = fsmonitor ] || cat \"$2\" 2>/dev/null\n"),
    );
    let gpg = program("gpg", format!("echo gpg >> {ran:?}\n"));
    for hook in ["post-index-change", "reference-transaction"] {
        program(
            &format!("hooks/{hook}"),
            format!("echo hook-{hook} >> {ran:?}\n"),
        );
    }

    // A submodule, whose own settings name a filter too.
    let inner = outside.join("inner");
    std::fs::create_dir(&inner).unwrap();
    plain(&inner, &["init", "-q", "-b", "main"]);
    std::fs::write(inner.join("in.txt"), "one\n").unwrap();
    std::fs::write(inner.join(".gitattributes"), "*.txt filter=inner\n").unwrap();
    plain(&inner, &["add", "."]);
    plain(&inner, &["commit", "-q", "-m", "first"]);

    plain(root, &["init", "-q", "-b", "main"]);
    std::fs::write(
        root.join(".gitattributes"),
        "*.txt filter=own diff=own\n*.bin filter=lfs\n",
    )
    .unwrap();
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    // The pointer git-lfs would commit for "big file", and then the file itself.
    let sum = Command::new("sh")
        .args(["-c", "printf 'big file\\n' | shasum -a 256 | cut -c1-64"])
        .output()
        .unwrap();
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 9\n",
        String::from_utf8_lossy(&sum.stdout).trim()
    );
    std::fs::write(outside.join("pointer"), pointer).unwrap();
    std::fs::write(root.join("big.bin"), "big file\n").unwrap();
    // As after a checkout with git-lfs: the index has the pointer, and the size and times
    // of the file itself.
    let stand_in = format!(
        "filter.lfs.clean=cat >/dev/null; cat '{}'",
        outside.join("pointer").display()
    );
    plain(root, &["-c", &stand_in, "add", "."]);
    plain(
        root,
        &["submodule", "add", "-q", inner.to_str().unwrap(), "sub"],
    );
    plain(root, &["commit", "-q", "-m", "first"]);
    // A commit that says it is signed, for the signature check.
    let tree = String::from_utf8(plain(root, &["write-tree"])).unwrap();
    let parent = String::from_utf8(plain(root, &["rev-parse", "HEAD"])).unwrap();
    let signed = format!(
        "tree {}\nparent {}\nauthor t <t@t> 1 +0000\ncommitter t <t@t> 1 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\nsigned\n",
        tree.trim(),
        parent.trim()
    );
    std::fs::write(outside.join("signed"), signed).unwrap();
    let object = plain(
        root,
        &[
            "hash-object",
            "-t",
            "commit",
            "-w",
            outside.join("signed").to_str().unwrap(),
        ],
    );
    std::fs::write(root.join(".git/refs/heads/main"), object).unwrap();

    let set = |directory: &std::path::Path, name: &str, value: &str| {
        plain(directory, &["config", name, value]);
    };
    let said = |what: &str| format!("'{trap}' {what}");
    for (name, value) in [
        ("core.fsmonitor", said("fsmonitor")),
        ("core.pager", said("pager")),
        ("diff.external", said("external")),
        ("diff.own.textconv", said("textconv")),
        ("diff.own.command", said("driver")),
        ("filter.own.clean", said("clean")),
        ("filter.own.smudge", said("smudge")),
        ("filter.lfs.clean", said("lfs-clean")),
        ("filter.lfs.smudge", said("lfs-smudge")),
        ("filter.lfs.process", said("lfs-process")),
        ("lfs.extension.x.clean", said("lfs-extension")),
        ("filter.lfs.required", "true".to_owned()),
        ("log.showSignature", "true".to_owned()),
        ("gpg.program", gpg),
        (
            "core.hooksPath",
            outside.join("hooks").to_str().unwrap().to_owned(),
        ),
    ] {
        set(root, name, &value);
    }
    // Hooks of the settings, which `core.hooksPath` does not turn off.
    for event in ["post-index-change", "reference-transaction", "pre-commit"] {
        set(root, &format!("hook.a={event}.command"), &said("set-hook"));
        set(root, &format!("hook.a={event}.event"), event);
    }
    let sub = root.join("sub");
    set(&sub, "filter.inner.clean", &said("submodule-clean"));
    set(&sub, "core.fsmonitor", &said("submodule-fsmonitor"));

    // Changed, and files that are only newer than the index says, as in a copied folder.
    std::fs::write(root.join("a.txt"), "two\n").unwrap();
    std::fs::write(sub.join("in.txt"), "two\n").unwrap();
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1);
    let big = std::fs::File::options()
        .append(true)
        .open(root.join("big.bin"));
    big.unwrap().set_modified(old).unwrap();
    let _ = std::fs::remove_file(&ran);
    (r, ran)
}

#[test]
fn looking_at_a_repository_runs_nothing_it_names() {
    let (r, ran) = trapped("vc-trapped");
    let root = r.0.display().to_string();
    let mut s = server_in(&r, "a.txt");
    s.run("C-x g");
    s.settle();
    assert!(s.text().contains("a.txt"), "{}", s.text());
    // Kept as its pointer says, though the filter it names was not run.
    assert!(
        !s.text().contains("big.bin"),
        "{}\n{:?}",
        s.text(),
        std::fs::read_to_string(&ran)
    );
    for code in [
        format!("(vc-git-status \"{root}\")"),
        format!("(vc-git-file-hunks \"{root}\" \"a.txt\" #f)"),
        format!("(vc-git-file-hunks \"{root}\" \"a.txt\" #t)"),
        format!("(vc-git-diff \"{root}\" \"worktree\" \"\" '())"),
        format!("(vc-git-diff \"{root}\" \"unstaged\" \"\" '())"),
        format!("(vc-git-diff \"{root}\" \"commit\" \"HEAD~1\" '())"),
        format!("(vc-git-recent \"{root}\" 10)"),
        format!("(vc-git-log \"{root}\" \"current\" \"\" '(\"-Sone\") 0 50 '())"),
        format!("(vc-git-blame \"{root}\" \"a.txt\" \"\" \"\")"),
        format!("(vc-git-blame \"{root}\" \"a.txt\" \"\" \"three\\n\")"),
        format!("(vc-git-hooks \"{root}\")"),
        format!("(vc-git-stashes \"{root}\")"),
        format!("(vc-git-branches \"{root}\")"),
    ] {
        assert_eq!(call(&mut s, &code), "ok", "{code}");
        assert!(!ran.exists(), "{code}: {:?}", std::fs::read_to_string(&ran));
    }
    assert!(!ran.exists(), "{:?}", std::fs::read_to_string(&ran));
    // A part of a file that goes through a filter is not staged: it would be stored as it
    // was read, without the filter.
    let said = call(&mut s, &hunk_call(&r, "a.txt", false, 0, "stage"));
    assert!(said.contains("goes through a filter"), "{said}");

    // Large file storage is still told apart: a change to the file is listed.
    std::fs::write(r.0.join("big.bin"), "big fine\n").unwrap();
    s.run("C-x g");
    s.settle();
    assert!(s.text().contains("big.bin"), "{}", s.text());
    assert!(!ran.exists(), "{:?}", std::fs::read_to_string(&ran));

    // Staging the whole file does run the filter it names, or it would be stored wrong.
    assert_eq!(
        call(
            &mut s,
            &format!("(vc-git-stage-files \"{root}\" (list \"a.txt\"))")
        ),
        "ok"
    );
    let said = std::fs::read_to_string(&ran).unwrap();
    assert!(said.lines().all(|line| line == "clean"), "{said}");

    // The traps are set: Git asked as usual springs them.
    let _ = std::fs::remove_file(&ran);
    // The large file trap speaks no protocol, which would end Git: it is left out here.
    plain(
        &r.0,
        &[
            "-c",
            "filter.lfs.process=",
            "-c",
            "filter.lfs.required=false",
            "status",
        ],
    );
    plain(&r.0, &["log", "-2"]);
    let said = std::fs::read_to_string(&ran).unwrap();
    for name in ["fsmonitor", "submodule-clean", "gpg", "set-hook"] {
        assert!(said.lines().any(|line| line == name), "{name}: {said}");
    }
}

#[test]
fn a_commit_can_be_typed_where_a_branch_or_a_commit_is_asked_for() {
    let r = repository("vc-typed-commit", &[("a.txt", b"one\n")]);
    std::fs::write(r.0.join("a.txt"), "two\n").unwrap();
    git(&r, &["commit", "-qam", "second"]);
    git(&r, &["tag", "older", "HEAD~1"]);
    let mut s = server_in(&r, "a.txt");
    s.command("ask", "C-c 8", "(vc-rebase-ask! cx (list))");
    s.run("C-x g");
    s.settle();
    s.run("C-c 8");
    s.settle();
    assert!(question(&s).is_some(), "{:?}", s.heard());
    s.run("o l d e r RET");
    s.settle();
    assert_eq!(question(&s), None, "{:?}", s.heard());
    // The commits are read on a task, and said once they are.
    let mut said = Vec::new();
    while !said
        .iter()
        .any(|said: &String| said.contains("Rebase of 1"))
    {
        let report = s
            .reports
            .recv_timeout(common::LIMIT)
            .expect("the todo is read");
        s.send(report);
        said.extend(s.heard());
    }
}

/// A repository one commit ahead of the bare remote it follows, its status open, with a
/// `pre-push` hook that says `words`, leaves a mark and ends with `code`.
fn pushing(
    test: &str,
    words: &str,
    code: i32,
) -> (Directory, Directory, Server, std::path::PathBuf) {
    let remote = Directory::with(&format!("{test}-remote"), &[]);
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let me = repository(test, &[("f.txt", b"one\n")]);
    identity(&me);
    let url = remote.0.display().to_string();
    git(&me, &["remote", "add", "origin", &url]);
    git(&me, &["push", "-q", "-u", "origin", "main"]);
    commit_file(&me, "f.txt", "two\n", "second");
    let marker = me.0.join(".git/pushed-through-the-hook");
    hook(
        &me,
        "pre-push",
        &format!(
            "echo '{words}' >&2\ntouch '{}'\nexit {code}",
            marker.display()
        ),
    );
    let mut s = server_in(&me, "f.txt");
    // The answer about hooks is kept in the data directory: a temporary one here.
    std::fs::create_dir_all(me.0.join(".git/vyne-state")).unwrap();
    s.eval(&format!(
        "(set-setting! 'project-state-directory \"{}\")",
        me.0.join(".git/vyne-state").display()
    ))
    .unwrap();
    s.run("C-x g");
    s.settle();
    (remote, me, s, marker)
}

fn hook(r: &Directory, name: &str, script: &str) {
    let path = r.0.join(".git/hooks").join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// Runs the push that was asked for and waits for what the runs buffer says of it.
fn push_ran(s: &mut Server, me: &Directory, wanted: &str) -> (Vec<String>, String) {
    until(s, started);
    let command = run_git_process(s);
    let name = format!(
        "*vc-process: {}*",
        me.0.file_name().unwrap().to_str().unwrap()
    );
    wait_for(s, &name, wanted);
    (command, buffer_text(s, &name))
}

fn pushed(me: &Directory) -> bool {
    git_text(me, &["ls-remote", "origin", "main"])
        .contains(git_text(me, &["rev-parse", "HEAD"]).trim())
}

#[test]
fn a_push_asks_about_hooks_as_a_commit_does_and_y_runs_them_for_both() {
    let (_remote, me, mut s, marker) = pushing("vc-push-yes", "checked", 0);
    s.run("P u");
    let asked = question(&s).expect("asked about hooks");
    assert!(
        asked.contains("Run this repository's hooks? pre-push"),
        "{asked}"
    );
    assert!(!started(&s) && !pushed(&me));
    s.run("y RET");
    let (command, _) = push_ran(&mut s, &me, "✓ git push");
    assert!(command.iter().any(|one| one == "--verify"), "{command:?}");
    assert!(
        !command.iter().any(|one| one.contains("hooksPath")),
        "{command:?}"
    );
    assert!(marker.exists() && pushed(&me));
    // Kept, and for the commits too: neither is asked again.
    let root = quoted(&me.0.display().to_string());
    assert_eq!(value(&mut s, &format!("(vc-hooks-answer {root})")), "y");
    commit_file(&me, "f.txt", "three\n", "third");
    std::fs::remove_file(&marker).unwrap();
    s.run("g P u");
    assert_eq!(question(&s), None);
    push_ran(&mut s, &me, "✓ git push");
    assert!(marker.exists() && pushed(&me));
}

#[test]
fn a_hook_that_stops_a_push_is_quoted_and_n_pushes_without_it() {
    let (_remote, me, mut s, marker) = pushing("vc-push-stopped", "git-lfs was not found", 2);
    s.run("P u");
    s.run("y RET");
    let (_, runs) = push_ran(&mut s, &me, "✗ git push");
    assert!(
        runs.contains("nothing was pushed: git-lfs was not found"),
        "{runs}"
    );
    assert!(marker.exists() && !pushed(&me));
    // Answering n turns the hooks off, and the push goes.
    let root = quoted(&me.0.display().to_string());
    value(
        &mut s,
        &format!("(project-data-set! {root} \"vc-hooks\" \"n\")"),
    );
    std::fs::remove_file(&marker).unwrap();
    s.run("g P u");
    let (command, _) = push_ran(&mut s, &me, "✓ git push");
    assert!(
        command
            .iter()
            .any(|one| one.contains("core.hooksPath") || one == "GIT_CONFIG_KEY_1=core.hooksPath"),
        "{command:?}"
    );
    assert!(!marker.exists() && pushed(&me));
}

#[test]
fn a_commits_answer_does_not_count_for_a_push_unless_it_was_given_of_the_push_hook() {
    let (_remote, me, mut s, marker) = pushing("vc-push-unseen", "checked", 0);
    let root = quoted(&me.0.display().to_string());
    // As an answer to a commit's question leaves it, when no push hook was among them.
    value(
        &mut s,
        &format!("(project-data-set! {root} \"vc-hooks\" \"y\")"),
    );
    s.run("P u");
    assert!(question(&s).expect("asked again").contains("pre-push"));
    s.run("v RET");
    let shown = named_text(&s, "*vc-hooks*").unwrap();
    assert!(shown.contains("echo 'checked'"), "{shown}");
    assert!(question(&s).expect("asked once more").contains("pre-push"));
    s.run("C-g");
    assert!(!started(&s) && !marker.exists() && !pushed(&me));
}

#[test]
fn without_the_push_hook_nothing_of_git_lfs_is_sent_without_its_contents() {
    let (_remote, me, mut s, marker) = pushing("vc-push-lfs", "uploaded", 0);
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 3\n",
        "a".repeat(64)
    );
    commit_file(&me, "big.bin", &pointer, "large");
    s.run("g P u");
    s.run("n RET");
    let name = format!(
        "*vc-process: {}*",
        me.0.file_name().unwrap().to_str().unwrap()
    );
    wait_for(&mut s, &name, "big.bin is in Git LFS");
    assert!(!started(&s) && !pushed(&me) && !marker.exists());
    // The menu's switch runs the hook for one push, whatever was answered.
    s.run("P - h u");
    push_ran(&mut s, &me, "✓ git push");
    assert!(marker.exists() && pushed(&me));
}

#[test]
fn the_hooks_of_a_project_on_another_machine_are_found_and_run_when_asked_for() {
    vyne_core::remote::add_test_method();
    let (_remote, me, mut s, marker) = pushing("vc-push-there", "there", 0);
    let there = format!("/fake:box:{}", me.0.canonicalize().unwrap().display());
    let root = quoted(&there);
    let hooks = value(&mut s, &format!("(vc-git-hooks {root})"));
    assert!(
        hooks.contains("/fake:box:") && hooks.contains(".git/hooks/pre-push"),
        "{hooks}"
    );
    assert_eq!(
        value(
            &mut s,
            &format!("(vc-pushes-run? {root} (vc-git-hooks {root}))")
        ),
        "#true"
    );
    let shown = value(
        &mut s,
        &format!("(vc-git-hook-text {root} (car (vc-git-hooks {root})))"),
    );
    assert!(shown.contains("echo 'there'"), "{shown}");
    let line = built(&mut s, &there, "push", &["--verify"], "origin", "main").unwrap();
    let (said, code) = ran(&me.0.display().to_string(), &line);
    assert_eq!(code, 0, "{said}");
    assert!(marker.exists() && pushed(&me), "{said}");
}

#[test]
fn a_hook_given_by_the_settings_is_asked_about_before_deleting_a_branch_too() {
    let (_remote, me, mut s, marker) = pushing("vc-push-set", "unused", 0);
    std::fs::remove_file(me.0.join(".git/hooks/pre-push")).unwrap();
    let root = quoted(&me.0.display().to_string());
    let runs = format!("(vc-pushes-run? {root} (vc-git-hooks {root}))");
    assert_eq!(value(&mut s, &runs), "#false");
    git(&me, &["config", "hook.check.event", "pre-push"]);
    let command = format!("touch '{}'", marker.display());
    git(&me, &["config", "hook.check.command", &command]);
    assert_eq!(value(&mut s, &runs), "#true");
    git(&me, &["push", "-q", "origin", "HEAD:refs/heads/old"]);
    std::fs::remove_file(&marker).ok();
    let root = me.0.display().to_string();
    let line = built(&mut s, &root, "push-delete", &[], "origin", "old").unwrap();
    assert!(line.join(" ").contains("hook.check.enabled"), "{line:?}");
    let line = built(&mut s, &root, "push-delete", &["--verify"], "origin", "old").unwrap();
    let (said, code) = ran(&root, &line);
    assert_eq!(code, 0, "{said}");
    assert!(marker.exists(), "{said}");
    // Git's closing words are the same when no hook had anything to do with it.
    let said = "error: unable to delete 'old': remote ref does not exist\n\
                error: failed to push some refs to '../r.git'\n";
    let why = &summary(&mut s, &root, "push-delete", said, 1)[1];
    assert!(why.contains("remote ref does not exist"), "{why}");
    assert!(!why.contains("hook"), "{why}");
}

#[test]
fn nothing_is_pushed_while_the_hooks_of_a_repository_elsewhere_cannot_be_listed() {
    let (_remote, _me, mut s, marker) = pushing("vc-push-unreached", "checked", 0);
    // No connection was opened to it, and none is for this.
    let push = "(vc-run! cx \"/ssh:nowhere.invalid:/work/\" \"push\" (list) \"\" \"\" \"\")";
    s.command("probe-push", "C-c y", push);
    s.run("C-c y");
    let said = s.heard().join("\n");
    assert!(said.contains("Not pushed: cannot tell"), "{said}");
    assert!(question(&s).is_none() && !started(&s) && !marker.exists());
}

// M50: reverting and keeping one hunk of a diff, and the diff of what a branch has alone.

#[test]
fn u_in_a_diff_reverts_the_hunk_at_the_cursor_in_the_file_and_undo_brings_it_back() {
    let r = repository(
        "vc-diff-hunk-revert",
        &[("f.txt", &twenty(&[], "\n", true))],
    );
    let edited = twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true);
    std::fs::write(r.0.join("f.txt"), &edited).unwrap();
    // The file is open with what it holds.
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    visit(
        &mut s,
        &format!("{}/f.txt", r.0.display()),
        &String::from_utf8(edited.clone()).unwrap(),
    );
    s.settle();
    s.run("C-x g");
    s.run("d u");
    shown(&mut s, "*vc-diff: unstaged*");
    // The second hunk: n to the first heading, n to the next.
    s.run("n n");
    s.run("u");
    s.heard();
    s.run("y e s RET");
    let reverted = twenty(&[(2, "TWO")], "\n", true);
    assert_eq!(s.text().as_bytes(), reverted, "{}", s.text());
    // Not saved: the file on disk is as it was.
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), edited);
    s.run("C-/");
    assert_eq!(s.text().as_bytes(), edited);
}

#[test]
fn u_asks_first_and_no_leaves_the_file_alone() {
    let r = repository("vc-diff-hunk-no", &[("f.txt", &twenty(&[], "\n", true))]);
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "TWO")], "\n", true)).unwrap();
    let mut s = server_in(&r, "f.txt");
    s.run("C-x g");
    s.run("d u");
    shown(&mut s, "*vc-diff: unstaged*");
    s.run("n u RET");
    assert!(s.heard().contains(&"Nothing reverted".to_owned()));
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        twenty(&[(2, "TWO")], "\n", true)
    );
}

#[test]
fn k_capital_keeps_only_the_hunk_at_the_cursor_in_the_diff() {
    let r = repository("vc-diff-hunk-keep", &[("f.txt", &twenty(&[], "\n", true))]);
    std::fs::write(
        r.0.join("f.txt"),
        twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true),
    )
    .unwrap();
    let mut s = server_in(&r, "f.txt");
    s.run("C-x g");
    s.run("d u");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged*");
    assert!(text.contains("TWO") && text.contains("EIGHTEEN"), "{text}");
    s.run("n n K");
    let (text, _) = diff_buffer(&s, "*vc-diff: unstaged*").unwrap();
    assert!(text.contains("EIGHTEEN") && !text.contains("TWO"), "{text}");
    // The file is as it was; g reads every hunk again.
    assert_eq!(
        std::fs::read(r.0.join("f.txt")).unwrap(),
        twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true)
    );
    s.run("g");
    let (text, _) = shown(&mut s, "*vc-diff: unstaged*");
    assert!(text.contains("TWO") && text.contains("EIGHTEEN"), "{text}");
}

#[test]
fn the_unintegrated_diff_shows_what_the_branch_has_that_main_lacks() {
    let r = repository(
        "vc-unintegrated",
        &[("f.txt", b"one\n"), ("g.txt", b"base\n")],
    );
    git(&r, &["switch", "-q", "-c", "feature"]);
    std::fs::write(r.0.join("f.txt"), "one\nbranch only\n").unwrap();
    git(&r, &["commit", "-q", "-am", "feature work"]);
    // main moves on: its own change is not the branch's.
    git(&r, &["switch", "-q", "main"]);
    std::fs::write(r.0.join("g.txt"), "base\nmain only\n").unwrap();
    git(&r, &["commit", "-q", "-am", "main work"]);
    git(&r, &["switch", "-q", "feature"]);
    let mut s = server_in(&r, "f.txt");
    s.run("C-x g");
    s.run("d i");
    let (text, _) = shown(&mut s, "*vc-diff: not in main*");
    assert!(
        text.contains("branch only") && !text.contains("main only"),
        "{text}"
    );
    until(&mut s, |s| {
        diff_buffer(s, "*vc-log: not in main*").is_some()
            || s.editor
                .buffers()
                .any(|(_, b)| b.buffer().text().to_string().contains("feature work"))
    });
    // On main itself there is nothing to compare with.
    git(&r, &["switch", "-q", "main"]);
    s.run("C-x g");
    s.run("g");
    s.run("d i");
    assert!(
        s.heard().iter().any(|said| said.contains("itself")),
        "{:?}",
        s.heard()
    );
}

#[test]
fn the_same_file_is_opened_in_a_sibling_worktree_at_the_same_line() {
    let r = repository("vc-match", &[("a.txt", b"one\ntwo\nthree\n")]);
    identity(&r);
    let place = Directory::with("vc-match-place", &[]);
    let other = place.0.join("other").display().to_string();
    git(&r, &["worktree", "add", "-q", &other, "-b", "other"]);
    let mut s = Server::new();
    visit(
        &mut s,
        &format!("{}/a.txt", r.0.display()),
        "one\ntwo\nthree\n",
    );
    s.run("C-n C-n C-x p m");
    // Only the worktree is offered, not the one the file is in.
    let offered = found(&mut s);
    assert_eq!(offered.len(), 1, "{offered:?}");
    assert!(
        offered[0].contains("other") && offered[0].contains("worktree, other"),
        "{offered:?}"
    );
    s.asked.clear();
    s.run("RET");
    let path = format!("{other}/a.txt");
    let request = read_asked(&s.asked).expect("the file is asked for");
    s.send(loaded(request, &path, "one\ntwo\nthree\n", None));
    s.settle();
    let state = s.editor.session(A).unwrap();
    let shown = s.editor.buffer(state.window().buffer).unwrap();
    assert!(
        shown
            .path()
            .is_some_and(|shown| shown.ends_with("other/a.txt")),
        "{:?}",
        shown.path()
    );
    // The line of the cursor was the third.
    assert_eq!(s.selection(), [(8, 8)]);
}
