//! The directory explorer, against a directory of its own on the disk.

use crate::common;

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
            new_format: Default::default(),
            settings: Default::default(),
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

const NAME: &str = "*explorer*";

/// What the explorer shows below its first line: each row's marker and text, indented
/// by its depth, as the tree draws it.
fn tree(s: &Server) -> Vec<String> {
    let Some(surface) = s.editor.surfaces().by_name(NAME) else {
        return Vec::new();
    };
    surface
        .shown("tree", "files")
        .iter()
        .map(|one| {
            let marker = if one.open {
                "▾ "
            } else if one.row.children {
                "▸ "
            } else {
                "  "
            };
            format!(
                "{}{marker}{}",
                "  ".repeat(one.depth as usize),
                one.row.text
            )
        })
        .collect()
}

/// The first line: the folder's name and what changes the tree.
fn header(s: &Server) -> String {
    let surface = s
        .editor
        .surfaces()
        .by_name(NAME)
        .expect("the explorer is open");
    match &surface.state {
        vyne_core::ui::UiData::Map(pairs) => match pairs.iter().find(|(key, _)| key == "header") {
            Some((_, vyne_core::ui::UiData::Text(text))) => text.clone(),
            _ => String::new(),
        },
        _ => String::new(),
    }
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
        !tree(s).is_empty() && !tree(s).iter().any(|line| line.contains("Listing..."))
    });
    s
}

/// The place of the row the cursor is on among the rows shown, if it is on one.
fn cursor_at(s: &Server) -> Option<usize> {
    let surface = s.editor.surfaces().by_name(NAME)?;
    let shown = surface.shown("tree", "files");
    surface.cursor_at(&shown, "files")
}

/// Moves the cursor to the row of a name, with the keys.
fn go(s: &mut Server, name: &str) {
    let surface = s
        .editor
        .surfaces()
        .by_name(NAME)
        .expect("the explorer is open");
    let line = surface
        .shown("tree", "files")
        .iter()
        .position(|one| one.row.text.starts_with(name))
        .unwrap_or_else(|| panic!("{name} in {:?}", tree(s)));
    let from = cursor_at(s).map_or(-1, |at| at as isize);
    for _ in 0..(line as isize - from).abs() {
        s.run(if (line as isize) > from { "n" } else { "p" });
    }
}

/// Whether the window in front shows the explorer.
fn in_explorer(s: &Server) -> bool {
    s.text().starts_with(NAME)
}

/// The line the cursor is on, as the tree draws it.
fn explorer_line(s: &Server) -> String {
    cursor_at(s).map_or_else(String::new, |at| tree(s)[at].clone())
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
    until(&mut s, |s| tree(s).iter().any(|line| line.contains("yak")));
    assert_eq!(tree(&s), ["▾ sub/", "    xray", "    yak", "  alpha"]);
    s.run("h");
    assert_eq!(tree(&s), ["▸ sub/", "  alpha"]);
    s.run("l");
    until(&mut s, |s| tree(s).iter().any(|line| line.contains("yak")));
    s.run("/ R a");
    assert_eq!(tree(&s), ["▾ sub/", "    xray"], "{:?}", tree(&s));
    assert!(explorer_line(&s).ends_with("xray"), "{}", explorer_line(&s));
    s.run("DEL DEL DEL");
    assert_eq!(tree(&s).len(), 4, "{:?}", tree(&s));
    s.run("/ y RET");
    assert_eq!(tree(&s), ["▾ sub/", "    xray", "    yak"]);
    s.run("/ DEL RET");
    assert_eq!(tree(&s).len(), 4, "{:?}", tree(&s));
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
    assert!(in_explorer(&s), "{}", s.text());
    // A file opens beside the explorer, which stays.
    go(&mut s, "yak");
    s.run("RET");
    answer(&mut s);
    assert_eq!(s.text(), "sub/yak");
    assert!(explorer_line(&s).ends_with("yak"));
    // Coming to another file moves the explorer to it, opening the way there.
    open_path(&mut s, &directory.0.join("alpha"));
    until(&mut s, |s| explorer_line(s).ends_with("alpha"));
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
    assert_eq!(tree(&s), ["  b"], "{:?}", tree(&s));
    s.run("I");
    assert_eq!(tree(&s), ["  a.log", "  b", "  built"]);
    assert!(
        header(&s).starts_with("  sub/  (ignored shown)"),
        "{}",
        header(&s)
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
    go(&mut s, "alpha");
    s.run("a");
    s.enter(A, "new");
    s.run("RET");
    until(&mut s, |s| tree(s).len() == 3);
    s.heard();
    go(&mut s, "alpha");
    s.run("a");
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
    // The folder pasted into is opened, with the cursor on what was pasted.
    until(&mut s, |s| {
        tree(s) == ["▾ sub/", "    alpha", "  alpha", "  new"]
            && explorer_line(s).ends_with("alpha")
    });
    go(&mut s, "sub/");
    s.run("h");
    until(&mut s, |s| tree(s) == ["▸ sub/", "  alpha", "  new"]);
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
    until(&mut s, |s| {
        tree(s) == ["▾ sub/", "    alpha", "    renamed"] && explorer_line(s).ends_with("renamed")
    });
    assert!(directory.0.join("sub/renamed").is_file());
    go(&mut s, "sub/");
    s.run("h");
    until(&mut s, |s| tree(s) == ["▸ sub/"]);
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
fn what_is_made_renamed_or_deleted_shows_at_once_in_every_listing_of_its_folder() {
    let directory = Directory::with("shown-at-once", &["alpha"]);
    let whole = directory.0.join("").display().to_string();
    let mut s = explore(&directory);
    s.run("C-x o C-x d C-a C-k");
    s.enter(A, &whole);
    s.run("RET");
    answer(&mut s);
    until(&mut s, |s| s.text().contains("-rw"));
    let listed = |s: &Server| -> Vec<String> {
        let mut buffers = s.editor.buffers();
        let (_, dired) = buffers
            .find(|(_, open)| open.name() == whole)
            .expect("dired is open");
        let text = dired.buffer().text().to_string();
        let lines = text.lines().skip(1).filter(|line| !line.is_empty());
        lines.map(|line| line[40..].to_owned()).collect()
    };
    s.heard();
    // Nothing watches the disk here: each listing is read again by the change itself.
    s.run("C-x o a");
    s.enter(A, "made");
    s.run("RET");
    until(&mut s, |s| {
        tree(s) == ["  alpha", "  made"] && listed(s) == ["alpha", "made"]
    });
    assert!(explorer_line(&s).ends_with("made"), "{}", explorer_line(&s));
    s.run("a");
    s.enter(A, "sub/");
    s.run("RET");
    until(&mut s, |s| {
        listed(s) == ["alpha", "made", "sub"] && explorer_line(s).ends_with("sub/")
    });
    // Made in a folder that is closed: it is opened, and the cursor is on the file.
    s.run("a");
    s.enter(A, "inner");
    s.run("RET");
    until(&mut s, |s| {
        tree(s) == ["▾ sub/", "    inner", "  alpha", "  made"]
            && explorer_line(s).ends_with("inner")
    });
    go(&mut s, "made");
    s.run("r C-a C-k");
    s.enter(A, "renamed");
    s.run("RET");
    until(&mut s, |s| {
        listed(s) == ["alpha", "renamed", "sub"] && explorer_line(s).ends_with("renamed")
    });
    // Changed from dired, with the explorer beside it.
    s.run("C-x o M-< n R C-a C-k");
    s.enter(A, &format!("{whole}zed"));
    s.run("RET");
    until(&mut s, |s| {
        listed(s) == ["renamed", "sub", "zed"] && tree(s).contains(&"  zed".to_owned())
    });
    let here = s.text()[..s.selection()[0].0].lines().count();
    assert!(
        s.text()
            .lines()
            .nth(here)
            .unwrap_or_default()
            .ends_with("zed"),
        "{}",
        s.text()
    );
    s.run("D");
    s.enter(A, "yes");
    s.run("RET");
    until(&mut s, |s| {
        listed(s) == ["renamed", "sub"] && !tree(s).contains(&"  zed".to_owned())
    });
    let heard = s.heard();
    assert!(
        !heard.iter().any(|line| line.contains("out of date")),
        "{heard:?}"
    );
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
    until(&mut s, |s| tree(s) == ["  alpha"]);
    assert_eq!(tree(&s), ["  alpha"]);
    s.run("C-x o C-x d C-a C-k");
    s.enter(A, &whole);
    s.run("RET");
    answer(&mut s);
    until(&mut s, |s| s.text().contains("-rw"));
}

#[test]
fn the_explorer_shows_the_project_with_the_way_to_the_file_open() {
    let directory = Directory::with("project", &[".git/HEAD", "src/main.rs", "notes"]);
    let mut s = Server::new();
    open_path(&mut s, &directory.0.join("src/main.rs"));
    s.run("C-x C-j");
    until(&mut s, |s| {
        tree(s).iter().any(|line| line.contains("main.rs"))
    });
    assert_eq!(
        tree(&s),
        ["▾ src/", "    main.rs", "  notes"],
        "{:?}",
        tree(&s)
    );
    assert!(
        explorer_line(&s).ends_with("main.rs"),
        "{}",
        explorer_line(&s)
    );
}
