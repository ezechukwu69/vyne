//! The agenda: headings with states and dates in notes and Org files, listed by day, and the
//! keys that change them.

use crate::common;

use std::fs;

use common::{A, Directory, Server, loaded, until};
use vyne_core::agenda::Day;
use vyne_core::*;

/// Today as the editor counts it: the local date, which `date` says.
fn today() -> Day {
    let out = std::process::Command::new("date").arg("+%Y-%m-%d").output();
    let text = out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    Day::from_iso(text.as_deref().unwrap_or("")).expect("date says the date")
}

fn stamp(day: Day) -> String {
    format!("<{} {}>", day.iso(), &day.label()[..3])
}

/// A notes folder and a folder of Org files in the agenda's files, with headings on days
/// near today, and a server that has both.
fn folder(test: &str) -> (Directory, Directory, Server) {
    let (notes, org) = (
        Directory::with(test, &[]),
        Directory::with(&format!("{test}-org"), &[]),
    );
    let now = today();
    let plan = format!(
        "# Plan\n\n## TODO Write the docs :work:\nSCHEDULED: {}\nbody\n\n## NEXT Ship it\nDEADLINE: {}\n\n## Plain heading\n",
        stamp(now),
        stamp(now.plus(2)),
    );
    fs::write(notes.0.join("Plan.md"), plan).unwrap();
    let home = format!("* TODO Pay the bill :home:\nDEADLINE: {}\n", stamp(now));
    fs::write(org.0.join("home.org"), home).unwrap();
    let mut s = Server::new();
    let setting = format!(
        "(set-setting! 'notes-directory \"{}\")\n(set-setting! 'agenda-files \"{}\")",
        notes.0.display(),
        org.0.display()
    );
    s.eval(&setting).unwrap();
    (notes, org, s)
}

/// What the agenda's table shows: the text of each row and its cells.
fn rows(s: &Server) -> Vec<Vec<String>> {
    let surface = s.editor.surfaces().by_name("*agenda*");
    let shown = surface.map(|surface| surface.shown("table", "agenda"));
    let shown = shown.unwrap_or_default();
    let each = shown.iter().map(|one| {
        let mut all = vec![one.row.text.clone()];
        all.extend(one.row.cells.iter().cloned());
        all
    });
    each.collect()
}

fn titles(s: &Server) -> Vec<String> {
    rows(s)
        .iter()
        .filter(|row| !row[0].is_empty())
        // The item cell is the title, then its tags and its warning, two blanks apart.
        .filter_map(|row| {
            row.get(2)
                .map(|cell| cell.split("  ").next().unwrap_or("").to_owned())
        })
        .filter(|t| !t.is_empty())
        .collect()
}

#[test]
fn the_agenda_lists_the_items_of_notes_and_org_files_by_day() {
    let _one = common::one_notes_folder();
    let (_notes, _org, mut s) = folder("lists");
    s.open(A, "/elsewhere/x.txt", "");
    s.run("C-c n a");
    until(&mut s, |s| !titles(s).is_empty());
    let found = titles(&s);
    for wanted in ["Write the docs", "Ship it", "Pay the bill"] {
        assert!(
            found.iter().any(|title| title == wanted),
            "{wanted} in {found:?}"
        );
    }
    assert!(!found.iter().any(|title| title == "Plain heading"));
    let all = rows(&s);
    // Today has its label with today after it, and the deadline says so.
    assert!(
        all.iter().any(|row| row[0].ends_with("·  today")),
        "{all:?}"
    );
    let of = |title: &str| {
        all.iter()
            .find(|row| row.get(2).is_some_and(|cell| cell.starts_with(title)))
            .unwrap()
    };
    let bill = of("Pay the bill");
    assert_eq!(bill[..2], ["Deadline", "TODO"]);
    assert!(bill[2].contains(":home:"), "{bill:?}");
    assert!(of("Ship it")[2].contains("in 2 d"));
}

/// Puts the cursor of the agenda on the item of a title.
fn pick(s: &mut Server, title: &str) {
    s.eval(&format!(
        "(define-command \"pick\" \"test\" \"Pick.\" \"(pick cx)\" (lambda (cx) (let loop ([left %agenda-items] [n 0]) (cond [(null? left) #f] [(equal? (list-ref (car left) 7) \"{title}\") (ui-model-view! cx \"*agenda*\" \"agenda\" (string-append \"i\" (number->string n)) (list))] [else (loop (cdr left) (+ n 1))]))))"
    ))
    .unwrap();
    s.run("M-x p i c k RET");
}

/// Answers the read of a file the agenda asked for, with what is on disk.
fn read_asked(s: &mut Server, path: &std::path::Path) {
    let asked = s.asked.iter().find_map(|effect| match effect {
        Effect::ReadFile {
            request,
            path: asked,
            ..
        } if asked == path => Some(*request),
        _ => None,
    });
    if let Some(request) = asked {
        s.asked.clear();
        let text = fs::read_to_string(path).unwrap();
        s.send(loaded(request, &path.display().to_string(), &text, None));
        s.settle();
    }
}

fn prompt(s: &Server) -> Option<&Prompt> {
    s.editor.session(A)?.prompt()
}

/// Types an answer and presses RET at once, before the date it reads as is shown.
fn answer(s: &mut Server, text: &str) {
    s.enter(A, text);
    s.run("RET");
    until(s, |s| prompt(s).is_none());
}

/// The text of the last file the editor was asked to write.
fn written(s: &Server) -> String {
    let last = s.asked.iter().rev().find_map(|effect| match effect {
        Effect::WriteFile { snapshot, .. } => Some(snapshot.text.to_string()),
        _ => None,
    });
    last.expect("a file is written")
}

#[test]
fn t_s_and_d_change_the_heading_of_the_item_in_its_file() {
    let _one = common::one_notes_folder();
    let (notes, _org, mut s) = folder("edits");
    s.open(A, "/elsewhere/x.txt", "");
    s.run("C-c n a");
    until(&mut s, |s| !titles(s).is_empty());
    let plan = notes.0.join("Plan.md");
    pick(&mut s, "Write the docs");
    s.run("t");
    read_asked(&mut s, &plan);
    s.settle();
    assert!(
        written(&s).contains("## NEXT Write the docs :work:\nSCHEDULED:"),
        "{}",
        written(&s)
    );
}

#[test]
fn d_writes_the_deadline_the_answer_reads_as() {
    let _one = common::one_notes_folder();
    let (notes, _org, mut s) = folder("deadline");
    s.open(A, "/elsewhere/x.txt", "");
    s.run("C-c n a");
    until(&mut s, |s| !titles(s).is_empty());
    let plan = notes.0.join("Plan.md");
    pick(&mut s, "Write the docs");
    s.run("d");
    answer(&mut s, "+3d");
    read_asked(&mut s, &plan);
    s.settle();
    let after = written(&s);
    let due = stamp(today().plus(3));
    assert!(
        after.contains(&format!("SCHEDULED: {} DEADLINE: {due}", stamp(today()))),
        "{after}"
    );
}

#[test]
fn a_note_changes_its_own_heading_with_the_keys_of_the_agenda() {
    let _one = common::one_notes_folder();
    let (notes, _org, mut s) = folder("keys");
    let plan = notes.0.join("Plan.md");
    let text = fs::read_to_string(&plan).unwrap();
    s.open(A, &plan.display().to_string(), &text);
    let at = s.text().find("Ship it").unwrap();
    s.eval(&format!("(define-command \"go\" \"test\" \"Go.\" \"(go cx)\" (lambda (cx) (select! cx (list (list {at} {at})) 0)))")).unwrap();
    s.run("M-x g o RET");
    s.run("C-c C-t");
    assert!(s.text().contains("## DONE Ship it"), "{}", s.text());
    s.run("C-c C-s");
    answer(&mut s, "tomorrow 9:00");
    let line = format!(
        "SCHEDULED: {} DEADLINE:",
        stamp(today().plus(1)).replace('>', " 09:00>")
    );
    assert!(s.text().contains(&line), "{}", s.text());
    // A time alone keeps the day the heading has; the date is shown before it is chosen.
    s.run("C-c C-d");
    s.enter(A, "6pm");
    until(&mut s, |s| {
        prompt(s).is_some_and(|prompt| !prompt.is_loading())
    });
    let due = stamp(today().plus(2)).replace('>', " 18:00>");
    let first = prompt(&s).unwrap().candidates_from(0).next().unwrap();
    assert_eq!((&*first.text, &*first.note), (&*due, "in 2 days"));
    s.run("RET");
    assert!(
        s.text().contains(&format!("DEADLINE: {due}")),
        "{}",
        s.text()
    );
    // An empty answer takes the deadline away.
    s.run("C-c C-d");
    answer(&mut s, "");
    assert!(!s.text().contains("DEADLINE"), "{}", s.text());
    // A word that is no date says so and changes nothing.
    s.run("C-c C-d");
    answer(&mut s, "banana");
    assert!(s.heard().iter().any(|line| line.contains("not a date")));
}

#[test]
fn the_agenda_follows_a_file_written_from_outside() {
    let _one = common::one_notes_folder();
    let (notes, _org, mut s) = folder("follows");
    s.open(A, "/elsewhere/x.txt", "");
    s.run("C-c n a");
    until(&mut s, |s| !titles(s).is_empty());
    let line = format!("## TODO Brand new\nDEADLINE: {}\n", stamp(today().plus(1)));
    fs::write(notes.0.join("Later.md"), line).unwrap();
    for _ in 0..150 {
        if titles(&s).iter().any(|title| title == "Brand new") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        s.send(Event::SurfaceTick);
        s.settle();
        s.take_reports();
    }
    panic!("the agenda did not follow: {:?}", titles(&s));
}

#[test]
fn f_and_b_go_to_the_next_and_the_earlier_week_with_evil_on() {
    let _one = common::one_notes_folder();
    let (_notes, _org, mut s) = folder("weeks");
    // Evil's normal state has an f and a b of its own, which must not take the agenda's.
    s.eval(include_str!("../packages/evil/evil.scm")).unwrap();
    s.eval("(set-setting! 'evil #t)").unwrap();
    s.open(A, "/elsewhere/x.txt", "");
    s.run("C-c n a");
    until(&mut s, |s| !titles(s).is_empty());
    s.eval("(define-command \"first\" \"test\" \"First.\" \"(first cx)\" (lambda (cx) (message! cx %agenda-first)))").unwrap();
    let monday = |s: &mut Server| {
        s.heard();
        s.run("M-x f i r s t RET");
        s.heard().pop().unwrap_or_default()
    };
    let this = monday(&mut s);
    s.run("f");
    let next = monday(&mut s);
    assert_ne!(next, this, "f moves to the next week");
    assert!(
        !titles(&s).iter().any(|title| title == "Write the docs"),
        "{:?}",
        titles(&s)
    );
    s.run("b");
    assert_eq!(monday(&mut s), this, "b moves back");
    until(&mut s, |s| {
        titles(s).iter().any(|title| title == "Write the docs")
    });
}
