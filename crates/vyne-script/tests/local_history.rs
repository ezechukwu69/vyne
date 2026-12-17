//! Local history: a copy of a file at each save, and its list, diff and restore
//! (`local-history.scm`).

use crate::common;

use common::*;
use vyne_core::local_history::{list, read};
use vyne_core::*;

/// Answers every write asked for, as one that succeeded.
fn written(s: &mut Server) {
    loop {
        let asked = std::mem::take(&mut s.asked);
        let writes: Vec<_> = asked
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::WriteFile { request, .. } => Some(request),
                _ => None,
            })
            .collect();
        if writes.is_empty() {
            return;
        }
        for request in writes {
            let result = Ok(FileStamp::of(b"written"));
            s.send(Event::FileWritten { request, result });
            s.settle();
        }
    }
}

fn save(s: &mut Server) {
    s.run("C-x C-s");
    written(s);
}

fn kept(path: &str) -> Vec<u64> {
    list(&state_directory().unwrap(), path)
        .iter()
        .map(|snapshot| snapshot.stamp)
        .collect()
}

fn text_of(s: &Server, name: &str) -> Option<String> {
    let (_, open) = s.editor.buffers().find(|(_, open)| open.name() == name)?;
    Some(open.buffer().text().to_string())
}

#[test]
fn a_save_keeps_a_copy_and_a_save_of_the_same_text_keeps_none() {
    let path = "/lh/save.txt";
    let mut s = Server::new();
    visit(&mut s, path, "x");
    s.settle();
    s.enter(A, "!");
    save(&mut s);
    assert_eq!(kept(path).len(), 1);
    // Typed and taken back: the buffer is changed, the text is the copy's.
    s.enter(A, "?");
    s.run("DEL");
    save(&mut s);
    assert_eq!(kept(path).len(), 1);
    let stamp = kept(path)[0];
    let copy = read(&state_directory().unwrap(), path, stamp).unwrap();
    assert_eq!(copy, b"!x");
    s.enter(A, "?");
    save(&mut s);
    assert_eq!(kept(path).len(), 2);
}

#[test]
fn only_the_newest_copies_up_to_the_limit_are_kept_and_the_setting_turns_it_off() {
    let path = "/lh/limit.txt";
    let mut s = Server::new();
    s.eval("(set-setting! 'local-history-limit 2)").unwrap();
    visit(&mut s, path, "x");
    s.settle();
    for _ in 0..3 {
        s.enter(A, "a");
        save(&mut s);
    }
    let stamps = kept(path);
    assert_eq!(stamps.len(), 2);
    let newest = read(&state_directory().unwrap(), path, stamps[0]).unwrap();
    assert_eq!(newest, b"aaax");

    s.eval("(set-setting! 'local-history #f)").unwrap();
    s.enter(A, "b");
    save(&mut s);
    assert_eq!(kept(path), stamps);

    // A file over the size cap is not copied.
    s.eval("(set-setting! 'local-history #t) (set-setting! 'local-history-max-file-size 3)")
        .unwrap();
    s.enter(A, "c");
    save(&mut s);
    assert_eq!(kept(path), stamps);
}

#[test]
fn the_list_diffs_a_copy_and_restores_it_after_asking_and_undo_takes_it_back() {
    let path = "/lh/restore.txt";
    let mut s = Server::new();
    visit(&mut s, path, "one\n");
    s.settle();
    s.enter(A, "two\n");
    save(&mut s);
    s.enter(A, "three\n");
    save(&mut s);
    assert_eq!(kept(path).len(), 2);
    assert_eq!(s.text(), "two\nthree\none\n");

    s.run("C-x v H");
    let name = format!("*local-history: {path}*");
    let list_text = text_of(&s, &name).unwrap();
    assert!(list_text.contains("2 copies, newest first"), "{list_text}");
    assert!(list_text.contains("▸ "), "{list_text}");

    // n moves to the older copy, which d compares with the buffer.
    s.run("n");
    let diff = format!("*local-history diff: {path}*");
    s.run("d");
    let shown = text_of(&s, &diff).unwrap();
    assert!(shown.contains("three"), "{shown}");
    // The diff has the keyboard, and q gives it back to the list.
    s.run("q");
    s.run("RET");
    let copy = s.editor.buffers().any(|(_, open)| {
        open.name()
            .starts_with(&format!("*local-history copy: {path}"))
            && open.buffer().text().to_string() == "two\none\n"
    });
    assert!(copy);
    s.run("q");

    // r asks, and an answer of no changes nothing.
    let file = |s: &Server| text_of(s, "restore.txt").unwrap();
    s.run("r");
    s.run("n o RET");
    assert_eq!(file(&s), "two\nthree\none\n");
    s.run("r");
    s.run("y e s RET");
    assert_eq!(s.text(), "two\none\n");
    s.run("C-/");
    assert_eq!(s.text(), "two\nthree\none\n");
}

#[test]
fn the_project_lists_its_saved_files_and_return_opens_one() {
    let project = Directory::with("lh-project", &["a.txt"]);
    std::fs::create_dir(project.0.join(".git")).unwrap();
    let path = format!("{}/a.txt", project.0.display());
    let mut s = Server::new();
    visit(&mut s, &path, "a.txt");
    s.settle();
    s.enter(A, "!");
    save(&mut s);
    s.run("M-x l o c a l - h i s t o r y - p r o j e c t RET");
    let listed = text_of(&s, "*local-history-project*").unwrap();
    assert!(listed.contains(&path), "{listed}");
    s.run("RET");
    let timeline = text_of(&s, &format!("*local-history: {path}*")).unwrap();
    assert!(timeline.contains("1 copy, newest first"), "{timeline}");
}
