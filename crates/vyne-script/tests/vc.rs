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
        "C-c t",
        &format!("(message! cx (to-string (with-handler (lambda (e) (to-string e)) (begin {code} \"ok\"))))"),
    );
    s.run("C-c t");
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
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true)).unwrap();
    let mut s = server_in(&r, "f.txt");

    assert_eq!(call(&mut s, &hunk_call(&r, "f.txt", false, 0, "stage")), "ok");
    let staged = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(staged.contains("+TWO") && !staged.contains("EIGHTEEN"), "{staged}");
    // What is left unstaged is the other hunk, which is now the first.
    let rest = String::from_utf8(out(&r, &["diff"])).unwrap();
    assert!(rest.contains("+EIGHTEEN") && !rest.contains("TWO"), "{rest}");

    assert_eq!(call(&mut s, &hunk_call(&r, "f.txt", true, 0, "unstage")), "ok");
    assert!(out(&r, &["diff", "--cached"]).is_empty());

    // Discarding puts one hunk back in the working file and leaves the other.
    assert_eq!(call(&mut s, &hunk_call(&r, "f.txt", false, 0, "discard")), "ok");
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
        std::fs::write(alone.0.join("f.txt"), twenty(&partial, ending, last_newline)).unwrap();
        git(&alone, &["add", "f.txt"]);

        let mut s = server_in(&r, "f.txt");
        assert_eq!(call(&mut s, &hunk_call(&r, "f.txt", false, hunk, "stage")), "ok", "{name}");
        assert_eq!(
            out(&r, &["diff", "--cached"]),
            out(&alone, &["diff", "--cached"]),
            "{name}"
        );
        // Unstaged again, the index is as it was.
        assert_eq!(call(&mut s, &hunk_call(&r, "f.txt", true, 0, "unstage")), "ok", "{name}");
        assert!(out(&r, &["diff", "--cached"]).is_empty(), "{name}");
    }
}

#[test]
fn whole_files_are_staged_unstaged_and_removed() {
    let r = repository("vc-whole", &[("gone.txt", b"bye\n"), ("keep.txt", b"keep\n")]);
    std::fs::remove_file(r.0.join("gone.txt")).unwrap();
    std::fs::write(r.0.join("new.txt"), "new\n").unwrap();
    std::fs::write(r.0.join("keep.txt"), "changed\n").unwrap();
    let mut s = server_in(&r, "keep.txt");
    let root = r.0.display();

    let both = format!("(vc-git-stage-files \"{root}\" (list \"gone.txt\" \"new.txt\"))");
    assert_eq!(call(&mut s, &both), "ok");
    assert_eq!(out(&r, &["diff", "--cached", "--name-status"]), b"D\tgone.txt\nA\tnew.txt\n");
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
    let r = repository("vc-stale", &[("f.txt", &twenty(&[], "\n", true)), ("pic", b"a\0b\0c")]);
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
    assert_eq!(call(&mut s, &format!("(vc-git-stage-files \"{root}\" (list \"pic\"))")), "ok");
    assert_eq!(out(&r, &["diff", "--cached", "--name-only"]), b"pic\n");
}

#[test]
fn the_keys_stage_unstage_and_discard_after_asking() {
    let r = repository("vc-keys", &[("f.txt", &twenty(&[], "\n", true))]);
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "TWO"), (18, "EIGHTEEN")], "\n", true)).unwrap();
    std::fs::write(r.0.join("loose"), "x").unwrap();
    let mut s = server_in(&r, "f.txt");
    s.run("C-x g");
    s.heard();

    // On the file: n to Untracked file, n to the Unstaged section, n to its file.
    s.run("n n n n");
    s.run("TAB");
    s.run("n");
    s.run("s");
    assert_eq!(s.heard().pop().unwrap(), "Staged a hunk of f.txt");
    assert!(String::from_utf8(out(&r, &["diff", "--cached"])).unwrap().contains("+TWO"));
    assert!(s.text().contains("▾ Staged changes (1)"), "{}", s.text());
    s.run("U");
    assert!(out(&r, &["diff", "--cached"]).is_empty());
    s.run("S");
    assert_eq!(out(&r, &["diff", "--cached", "--name-status"]), b"M\tf.txt\nA\tloose\n");
    s.run("U");

    // k asks; no keeps the file as it is, and RET alone answers no.
    s.run("g");
    s.run("n n");
    s.run("k");
    s.run("RET");
    assert!(s.heard().contains(&"Nothing discarded".to_owned()));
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
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "stage", "4")), "ok");
    let cached = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(cached.contains("+N2\n") && !cached.contains("N1") && !cached.contains("N3"), "{cached}");
    // The other two are still unstaged.
    let loose = String::from_utf8(out(&r, &["diff"])).unwrap();
    assert!(loose.contains("+N1\n") && loose.contains("+N3\n") && !loose.contains("+N2"), "{loose}");

    // Staged, N2 is the middle of a hunk of one line: unstage it again.
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", true, "unstage", "3")), "ok");
    assert!(out(&r, &["diff", "--cached"]).is_empty());
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), b"a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n");

    // One line of three of a staged hunk goes back to the worktree.
    git(&r, &["add", "f.txt"]);
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", true, "unstage", "4")), "ok");
    let cached = String::from_utf8(out(&r, &["diff", "--cached"])).unwrap();
    assert!(cached.contains("+N1\n") && cached.contains("+N3\n") && !cached.contains("+N2"), "{cached}");
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), b"a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n");
}

#[test]
fn one_line_of_a_hunk_is_discarded_in_the_worktree() {
    let (r, mut s) = three_added("vc-line-discard");
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "discard", "4")), "ok");
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), b"a\nb\nc\nN1\nN3\nd\ne\nf\n");
    // A removed line and an added one, only the removal discarded: it comes back.
    std::fs::write(r.0.join("f.txt"), "a\nB\nc\nd\ne\nf\n").unwrap();
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "discard", "1")), "ok");
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), b"a\nb\nB\nc\nd\ne\nf\n");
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
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "stage", "3")), "ok");
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd\n");
    // Now e, which ends the file without a break, is the only one left.
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "stage", "3")), "ok");
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd\ne");
    // Unstaged again, it goes back as it was.
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", true, "unstage", "4")), "ok");
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd\n");

    // A line that gains its break and is followed by an added one.
    let r = repository("vc-line-eof2", &[("f.txt", b"a\nb\nc")]);
    std::fs::write(r.0.join("f.txt"), "a\nb\nc\nd").unwrap();
    let mut s = server_in(&r, "f.txt");
    // Only d would leave c both with and without its break: refused, the index as it was.
    let only_d = call(&mut s, &lines_call(&r, "f.txt", false, "stage", "5"));
    assert!(only_d.contains("The last line has no break"), "{only_d}");
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc");
    // With the change of c that gives it one, it goes.
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "stage", "2 4 5")), "ok");
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\nb\nc\nd");
    let r = repository("vc-line-crlf", &[("f.txt", b"a\r\nb\r\nc\r\n")]);
    std::fs::write(r.0.join("f.txt"), "a\r\nb\r\nX\r\nY\r\nc\r\n").unwrap();
    let mut s = server_in(&r, "f.txt");
    assert_eq!(call(&mut s, &lines_call(&r, "f.txt", false, "stage", "3")), "ok");
    assert_eq!(out(&r, &["show", ":f.txt"]), b"a\r\nb\r\nY\r\nc\r\n");
}

#[test]
fn a_stale_hunk_is_refused_for_lines_too() {
    let r = repository("vc-line-stale", &[("f.txt", &twenty(&[], "\n", true))]);
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "TWO")], "\n", true)).unwrap();
    let mut s = server_in(&r, "f.txt");
    let root = r.0.display();
    s.eval(&format!("(define old-hunks (vc-git-file-hunks \"{root}\" \"f.txt\" #f))")).unwrap();
    std::fs::write(r.0.join("f.txt"), twenty(&[(2, "OTHER")], "\n", true)).unwrap();
    let stale = call(
        &mut s,
        &format!("(vc-git-apply-lines \"{root}\" \"f.txt\" #f 0 \"stage\" (car old-hunks) (list 2))"),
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
    assert!(cached.contains("+N2\n") && !cached.contains("+N1") && !cached.contains("+N3"), "{cached}");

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
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), b"a\nb\nc\nN1\nN2\nN3\nd\ne\nf\n", "asked first");
    s.run("y e s RET");
    assert_eq!(std::fs::read(r.0.join("f.txt")).unwrap(), b"a\nb\nc\nN3\nd\ne\nf\n");
}
