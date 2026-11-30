//! The directory explorer, against a directory of its own on the disk.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{A, Directory, Server, said, until};
use vyne_core::*;

/// Answers the reads asked for with what the disk holds.
fn answer(s: &mut Server) {
    for effect in std::mem::take(&mut s.asked) {
        let Effect::ReadFile { request, path } = effect else {
            continue;
        };
        if path.is_dir() {
            s.send(Event::DirectoryFound { request, path });
            continue;
        }
        let file = fs::read(&path).ok().map(|bytes| {
            let (text, format) = decode(&bytes).unwrap();
            LoadedFile {
                text,
                format,
                stamp: FileStamp::of(&bytes),
            }
        });
        let result = Ok(Loaded {
            settings: Vec::new(),
            path,
            recovery: None,
            file,
        });
        s.send(Event::FileRead { request, result });
    }
    s.settle();
}

fn open_path(s: &mut Server, path: &Path) {
    s.send(Event::OpenFile {
        session: A,
        path: path.to_owned(),
    });
    answer(s);
}

/// What the explorer shows below its first line.
fn tree(s: &Server) -> Vec<String> {
    s.text().lines().skip(1).map(str::to_owned).collect()
}

/// A server whose explorer shows the directory.
fn explore(directory: &Directory) -> Server {
    explore_at(&directory.0)
}

fn explore_at(path: &Path) -> Server {
    let mut s = Server::new();
    s.eval("(set-setting! 'directory-view 'explorer)").unwrap();
    open_path(&mut s, path);
    until(&mut s, |s| {
        s.text().lines().count() > 1 && !s.text().contains("Listing...")
    });
    s
}

/// Moves to the line of a name.
fn go(s: &mut Server, name: &str) {
    let line = s.text().lines().position(|line| line.ends_with(name));
    let line = line.unwrap_or_else(|| panic!("{name} in {}", s.text()));
    s.run("M-<");
    for _ in 0..line {
        s.run("n");
    }
}

/// Whether a text is the explorer's: its first line names a folder and where it is.
fn is_explorer(text: &str) -> bool {
    let first = text.lines().next().unwrap_or_default();
    first.starts_with("  vyne-") && first.contains("  /")
}

/// The first line the window showing the explorer shows.
fn explorer_top(s: &Server) -> usize {
    let session = s.editor.session(A).unwrap();
    let found = session.windows().find(|window| {
        let open = s.editor.buffer(window.buffer);
        open.is_some_and(|open| is_explorer(&open.buffer().text().to_string()))
    });
    let window = found.expect("the explorer is on screen");
    s.editor.first_line_of(window).unwrap()
}

/// The line the cursor of the window showing the explorer is on.
fn explorer_line(s: &Server) -> String {
    let session = s.editor.session(A).unwrap();
    let found = session.windows().find_map(|window| {
        let open = s.editor.buffer(window.buffer)?;
        let text = open.buffer().text().to_string();
        let head = open.buffer().selection(window.view)?.primary().head;
        let explorer = is_explorer(&text);
        explorer.then(|| {
            let start = text[..head].rfind('\n').map_or(0, |at| at + 1);
            text[start..].lines().next().unwrap_or_default().to_owned()
        })
    });
    found.expect("the explorer is on screen")
}

#[test]
fn folders_open_in_place_filter_as_typed_and_follow_the_file() {
    let files = ["alpha", ".dotted", "sub/xray", "sub/yak"];
    let directory = Directory::with("tree", &files);
    let mut s = explore(&directory);
    assert_eq!(tree(&s), ["▸ sub/", "  alpha"]);
    s.run("H");
    assert_eq!(tree(&s), ["▸ sub/", "  .dotted", "  alpha"]);
    s.run("H");
    go(&mut s, "sub/");
    s.run("RET");
    until(&mut s, |s| s.text().contains("yak"));
    assert_eq!(tree(&s), ["▾ sub/", "    xray", "    yak", "  alpha"]);
    s.run("h");
    assert_eq!(tree(&s), ["▸ sub/", "  alpha"]);
    s.run("l");
    until(&mut s, |s| s.text().contains("yak"));
    s.run("/ R a");
    assert_eq!(tree(&s), ["▾ sub/", "    xray"], "{}", s.text());
    assert!(explorer_line(&s).ends_with("xray"), "{}", explorer_line(&s));
    s.run("DEL DEL DEL");
    assert_eq!(tree(&s).len(), 4, "{}", s.text());
    s.run("/ y RET");
    assert_eq!(tree(&s), ["▾ sub/", "    xray", "    yak"]);
    s.run("/ DEL RET");
    assert_eq!(tree(&s).len(), 4, "{}", s.text());
    // File names are asked for in the folder at the cursor.
    s.run("C-x C-f");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    assert!(prompt.input().ends_with("/sub/"), "{}", prompt.input());
    s.run("C-g");
    // A path asked for here opens beside the explorer.
    s.run("C-x C-f");
    s.enter(A, "xray");
    s.run("RET");
    answer(&mut s);
    assert_eq!(s.text(), "sub/xray");
    s.run("C-x o");
    assert!(is_explorer(&s.text()), "{}", s.text());
    // A file opens beside the explorer, which stays.
    go(&mut s, "yak");
    s.run("RET");
    answer(&mut s);
    assert_eq!(s.text(), "sub/yak");
    assert!(explorer_line(&s).ends_with("yak"));
    // Coming to another file moves the explorer to it, opening the way there.
    open_path(&mut s, &directory.0.join("alpha"));
    until(&mut s, |s| explorer_line(s).ends_with("alpha"));
    // Following moves the cursor without scrolling the lines above it away.
    assert_eq!(explorer_top(&s), 0);
    s.run("C-x o Z");
    assert_eq!(tree(&s), ["▸ sub/", "  alpha"]);
    s.run("C-x o");
    open_path(&mut s, &directory.0.join("sub/xray"));
    until(&mut s, |s| explorer_line(s).ends_with("xray"));
}

#[test]
fn ignored_files_are_hidden_until_asked_for() {
    let files = [
        "repo/kept",
        "repo/sub/a.log",
        "repo/sub/b",
        "repo/sub/built",
    ];
    let directory = Directory::with("ignored", &files);
    let repository = directory.0.join("repo");
    std::fs::create_dir(repository.join(".git")).unwrap();
    std::fs::write(repository.join(".gitignore"), "*.log\nbuilt\n").unwrap();
    // The top of the explorer is below the repository's.
    let mut s = explore_at(&repository.join("sub"));
    assert_eq!(tree(&s), ["  b"], "{}", s.text());
    s.run("I");
    assert_eq!(tree(&s), ["  a.log", "  b", "  built"]);
    assert!(
        s.text().starts_with("  sub/  (ignored shown)  /"),
        "{}",
        s.text()
    );
    s.run("I");
    assert_eq!(tree(&s), ["  b"]);
}

#[test]
fn adding_moving_and_deleting_change_only_what_was_asked() {
    let directory = Directory::with("changes", &["alpha"]);
    let mut s = explore(&directory);
    s.run("a");
    s.enter(A, "sub/");
    s.run("RET");
    until(&mut s, |s| tree(s) == ["▸ sub/", "  alpha"]);
    s.run("M-< a");
    s.enter(A, "new");
    s.run("RET");
    until(&mut s, |s| tree(s).len() == 3);
    s.heard();
    s.run("M-< a");
    s.enter(A, "alpha");
    s.run("RET");
    until(&mut s, |s| {
        s.said.iter().any(|(_, line)| line.contains("Not created"))
    });
    assert_eq!(directory.holds(), ["alpha=alpha", "new=", "sub="]);
    until(&mut s, |s| tree(s).len() == 3);
    // Copy a path, and paste it into a folder.
    go(&mut s, "alpha");
    s.run("y");
    go(&mut s, "sub/");
    s.heard();
    s.run("P");
    until(&mut s, |s| {
        s.said.iter().any(|(_, line)| line == "1 file pasted")
    });
    let inside = directory.0.join("sub/alpha");
    assert_eq!(fs::read_to_string(&inside).unwrap(), "alpha");
    // The folders are read again after a change.
    s.next_report();
    s.settle();
    // RET alone deletes nothing.
    go(&mut s, "alpha");
    s.run("d RET");
    said(&mut s, "Nothing deleted");
    assert_eq!(directory.holds(), ["alpha=alpha", "new=", "sub="]);
    s.run("d");
    s.enter(A, "yes");
    s.run("RET");
    until(&mut s, |s| tree(s) == ["▸ sub/", "  new"]);
    go(&mut s, "new");
    s.run("r C-a C-k");
    s.enter(A, "renamed");
    s.run("RET");
    until(&mut s, |s| tree(s) == ["▸ sub/", "  renamed"]);
    go(&mut s, "renamed");
    s.run("m");
    s.enter(A, "sub/");
    s.run("RET");
    until(&mut s, |s| tree(s) == ["▸ sub/"]);
    assert!(directory.0.join("sub/renamed").is_file());
    // The disk changes by itself.
    let watched: Vec<PathBuf> = s.editor.watched().into_iter().collect();
    assert_eq!(watched, [directory.0.join("")]);
    fs::write(directory.0.join("outside"), "").unwrap();
    s.send(Event::DirectoryChanged {
        path: directory.0.join(""),
    });
    until(&mut s, |s| tree(s) == ["▸ sub/", "  outside"]);
}

#[test]
fn dired_still_opens_listings_when_the_explorer_is_chosen() {
    let directory = Directory::with("choice", &["alpha"]);
    let mut s = Server::new();
    s.eval("(set-setting! 'directory-view 'explorer)").unwrap();
    // A dired command given a file leaves no wish behind for a listing.
    s.run("C-x d C-a C-k");
    s.enter(A, directory.0.join("alpha").to_str().unwrap());
    s.run("RET");
    answer(&mut s);
    assert_eq!(s.text(), "alpha");
    let whole = format!("{}/", directory.0.display());
    s.run("C-x C-f C-a C-k");
    s.enter(A, &whole);
    s.run("RET");
    answer(&mut s);
    until(&mut s, |s| s.text().contains("  alpha"));
    assert_eq!(tree(&s), ["  alpha"]);
    s.run("C-x o C-x d C-a C-k");
    s.enter(A, &whole);
    s.run("RET");
    answer(&mut s);
    until(&mut s, |s| s.text().contains("-rw"));
}
