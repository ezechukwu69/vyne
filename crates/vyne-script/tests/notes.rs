//! Notes: a folder of Markdown files, found, followed, linked and searched.

use crate::common;

use std::fs;

use common::{A, Directory, Server, found, said, until};
use vyne_core::*;

/// A folder of three linked notes, and a server that has it as its notes folder.
fn folder(test: &str) -> (Directory, Server) {
    let d = Directory::with(test, &[]);
    let note = |name: &str, text: &str| fs::write(d.0.join(name), text).unwrap();
    note(
        "Alpha.md",
        "# Alpha\n\nSee [[Beta]] and [[Beta#Part|the part]].\n",
    );
    note(
        "Beta.md",
        "---\naliases: [Second]\n---\n# Beta\n\nBack to [[alpha]].\n\n## Part\n\ntext\n",
    );
    note(
        "Gamma.md",
        "# Gamma\n\n[[Second]] and [[Beta]] and [[Missing]]\n",
    );
    let mut s = Server::new();
    let setting = format!("(set-setting! 'notes-directory \"{}\")", d.0.display());
    s.eval(&setting).unwrap();
    (d, s)
}

fn opened(s: &Server) -> Vec<String> {
    let reads = s.asked.iter().filter_map(|effect| match effect {
        Effect::ReadFile { path, .. } => Some(path.display().to_string()),
        _ => None,
    });
    reads.collect()
}

/// Waits for the candidates of the prompt that is open for what has been typed.
fn candidates(s: &mut Server) {
    found(s);
}

fn cursor_at(s: &mut Server, text: &str) {
    let at = s.text().find(text).unwrap();
    s.eval(&format!("(define-command \"go\" \"test\" \"Go.\" \"(go cx)\" (lambda (cx) (select! cx (list (list {at} {at})) 0)))"))
        .unwrap();
    s.run("M-x g o RET");
}

/// What following the link at the cursor in a note asks to read.
fn follows(test: &str, note: &str, at: &str) -> (Directory, Vec<String>) {
    let (d, mut s) = folder(test);
    let path = d.0.join(note);
    s.open(
        A,
        &path.display().to_string(),
        &fs::read_to_string(&path).unwrap(),
    );
    cursor_at(&mut s, at);
    s.run("C-c C-o");
    until(&mut s, |s| !opened(s).is_empty());
    let read = opened(&s);
    (d, read)
}

#[test]
fn following_a_link_opens_its_note_by_name_case_or_alias() {
    let _one = common::one_notes_folder();
    for (test, note, at) in [
        ("by-name", "Alpha.md", "[[Beta]]"),
        ("by-case", "Beta.md", "[[alpha]]"),
        ("by-alias", "Gamma.md", "[[Second]]"),
        ("by-heading", "Alpha.md", "[[Beta#Part"),
    ] {
        let (d, read) = follows(test, note, at);
        let wanted = if note == "Beta.md" {
            "Alpha.md"
        } else {
            "Beta.md"
        };
        assert_eq!(read, [d.0.join(wanted).display().to_string()], "{test}");
    }
}

#[test]
fn following_a_link_to_no_note_makes_the_note() {
    let _one = common::one_notes_folder();
    let (d, mut s) = folder("make");
    let gamma = d.0.join("Gamma.md");
    s.open(
        A,
        &gamma.display().to_string(),
        &fs::read_to_string(&gamma).unwrap(),
    );
    cursor_at(&mut s, "[[Missing]]");
    s.run("C-c C-o");
    until(&mut s, |_| d.0.join("Missing.md").exists());
    assert_eq!(
        fs::read_to_string(d.0.join("Missing.md")).unwrap(),
        "# Missing\n\n"
    );
    said(&mut s, "Made the note Missing");
    // Not on a link, it says so.
    cursor_at(&mut s, "Gamma");
    s.run("C-c C-o");
    said(&mut s, "No note link here");
}

#[test]
fn the_backlinks_panel_lists_the_notes_that_link_to_the_note_shown() {
    let _one = common::one_notes_folder();
    let (d, mut s) = folder("backlinks");
    let beta = d.0.join("Beta.md");
    s.open(
        A,
        &beta.display().to_string(),
        &fs::read_to_string(&beta).unwrap(),
    );
    s.run("C-c n b");
    let rows = |s: &Server| -> Vec<String> {
        let surface = s.editor.surfaces().by_name("*backlinks*");
        let shown = surface.map(|surface| surface.shown("table", "backlinks"));
        shown
            .unwrap_or_default()
            .iter()
            .map(|one| one.row.text.clone())
            .collect()
    };
    until(&mut s, |s| rows(s).len() == 4);
    // Each link counts: Alpha's two, and Gamma's by an alias and by name.
    let mut found = rows(&s);
    found.sort();
    assert_eq!(found, ["Alpha:3", "Alpha:3", "Gamma:3", "Gamma:3"]);
    // Out of the folder, it says so.
    s.open(A, "/elsewhere/x.md", "# x\n");
    s.run("C-c n b");
    said(&mut s, "not a note in the notes folder");
}

#[test]
fn typing_two_brackets_completes_a_link_to_the_note_chosen() {
    let _one = common::one_notes_folder();
    let (d, mut s) = folder("brackets");
    let path = d.0.join("Scratch.md");
    s.open(A, &path.display().to_string(), "");
    s.run("[");
    assert_eq!(s.text(), "[]");
    s.run("[");
    assert_eq!(s.text(), "[[]]");
    // The prompt lists the notes; naming one writes its link between the brackets.
    s.enter(A, "Alp");
    candidates(&mut s);
    s.run("RET");
    until(&mut s, |s| s.text() == "[[Alpha]]");
    // An alias is written as the note's own name, and a new name makes a note.
    s.run("C-c n l");
    s.enter(A, "Brand new");
    candidates(&mut s);
    s.run("RET");
    until(&mut s, |s| s.text().contains("[[Brand new]]"));
    assert!(d.0.join("Brand new.md").exists());
}

#[test]
fn finding_a_note_by_a_new_name_makes_it_with_its_name_as_the_first_line() {
    let _one = common::one_notes_folder();
    let (d, mut s) = folder("find");
    s.open(A, "/elsewhere/x.md", "");
    s.run("C-c n f");
    s.enter(A, "Fresh idea");
    candidates(&mut s);
    s.run("RET");
    until(&mut s, |_| d.0.join("Fresh idea.md").exists());
    assert_eq!(
        fs::read_to_string(d.0.join("Fresh idea.md")).unwrap(),
        "# Fresh idea\n\n"
    );
}

#[test]
fn rebuilding_the_index_says_how_many_notes_it_has() {
    let _one = common::one_notes_folder();
    let (_d, mut s) = folder("rebuild");
    s.open(A, "/elsewhere/x.md", "");
    s.run("M-x n o t e s - r e b u i l d - i n d e x RET");
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, line)| line.contains("Notes indexed: 3"))
    });
}

/// Lets the timers come due, as a server does, until a condition holds, for a while at most.
fn ticking(s: &mut Server, done: impl Fn(&Server) -> bool) {
    for _ in 0..150 {
        if done(s) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        s.send(Event::SurfaceTick);
        s.settle();
        s.take_reports();
    }
    assert!(done(s), "the folder is not followed");
}

#[test]
fn a_note_written_from_outside_is_followed_without_a_notes_command() {
    let _one = common::one_notes_folder();
    let (d, mut s) = folder("watch");
    let beta = d.0.join("Beta.md");
    s.open(
        A,
        &beta.display().to_string(),
        &fs::read_to_string(&beta).unwrap(),
    );
    s.run("C-c n b");
    let rows = |s: &Server| -> usize {
        let surface = s.editor.surfaces().by_name("*backlinks*");
        surface.map_or(0, |surface| surface.shown("table", "backlinks").len())
    };
    until(&mut s, |s| rows(s) == 4);
    // Another program writes a note that links here, and one into a folder of a dot.
    fs::create_dir_all(d.0.join(".hidden")).unwrap();
    fs::write(d.0.join(".hidden").join("Ghost.md"), "[[Beta]]\n").unwrap();
    fs::write(d.0.join("Delta.md"), "# Delta\n\nSee [[Beta]].\n").unwrap();
    ticking(&mut s, |s| rows(s) == 5);
    // Gone, it goes from the list.
    fs::remove_file(d.0.join("Delta.md")).unwrap();
    ticking(&mut s, |s| rows(s) == 4);
}
