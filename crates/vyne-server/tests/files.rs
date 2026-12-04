//! Reading and saving files on this machine.

use crate::common;

use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use common::Directory;
use vyne_core::{Expect, FileStamp, WriteError};
use vyne_server::{Cancel, FileStore, LocalFiles, canonical};

fn read(path: &str) -> Result<(PathBuf, Option<Vec<u8>>), String> {
    LocalFiles.read(Path::new(path), &Cancel::default())
}

fn write(path: &str, contents: &str, expect: Expect) -> Result<FileStamp, WriteError> {
    LocalFiles.write(Path::new(path), contents.as_bytes(), expect)
}

fn failed(result: Result<FileStamp, WriteError>, why: &str) {
    let Err(WriteError::Failed(error)) = result else {
        panic!("{result:?}");
    };
    assert!(error.contains(why), "{error}");
}

/// The names in a directory, to see that nothing is left behind.
fn names(directory: &Directory) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(&directory.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_file_has_one_name_whether_or_not_it_exists() {
    let d = Directory::new();
    fs::create_dir(d.0.join("sub")).unwrap();
    let real = d.file("sub/real", "x");
    symlink(d.0.join("sub"), d.0.join("to-sub")).unwrap();
    symlink("sub/real", d.0.join("to-real")).unwrap();
    symlink("sub/later", d.0.join("to-later")).unwrap();
    symlink("round", d.0.join("round")).unwrap();
    let name = |path: &str| canonical(Path::new(&d.path(path)));
    for spelling in ["sub/real", "to-sub/real", "sub/./../sub/real", "to-real"] {
        assert_eq!(name(spelling).unwrap(), Path::new(&real), "{spelling}");
    }
    let new = d.0.join("sub/new");
    assert_eq!(name("to-sub/new").unwrap(), new);
    assert_eq!(
        name("to-sub/no/such/new").unwrap(),
        d.0.join("sub/no/such/new")
    );
    assert_eq!(name("to-later").unwrap(), d.0.join("sub/later"));
    assert!(name("round").is_err());
    assert!(name("sub/none/..").is_err());
}

#[test]
fn a_directory_is_listed_with_links_taken_for_what_they_lead_to() {
    let d = Directory::new();
    fs::create_dir(d.0.join("sub")).unwrap();
    d.file("plain", "x");
    d.file(".hidden", "x");
    symlink("sub", d.0.join("to-sub")).unwrap();
    symlink("plain", d.0.join("to-plain")).unwrap();
    symlink("nowhere", d.0.join("to-nowhere")).unwrap();
    let list = |path: &str| LocalFiles.list(Path::new(path), &Cancel::default());
    let mut found = list(&d.path("")).unwrap();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    let expected = [
        (".hidden", false),
        ("plain", false),
        ("sub", true),
        ("to-nowhere", false),
        ("to-plain", false),
        ("to-sub", true),
    ];
    let listed: Vec<(&str, bool)> = (found.iter())
        .map(|entry| (entry.name.as_str(), entry.directory))
        .collect();
    assert_eq!(listed, expected);
    // Beside a file is its size and age, and beside a directory its age.
    let note = |name: &str| &found.iter().find(|e| e.name == name).unwrap().note;
    assert_eq!(note("plain"), "1 B, just now");
    assert_eq!(note("to-plain"), "1 B, just now");
    assert_eq!(note("sub"), "just now");
    // A directory yet to be made has nothing in it.
    assert_eq!(list(&d.path("none/")).unwrap(), []);
    assert!(list(&d.path("plain")).is_err());
    let cancel = Cancel::default();
    cancel.cancel();
    let cancelled = LocalFiles.list(&d.0, &cancel);
    assert_eq!(cancelled.unwrap_err(), "cancelled");
}

#[test]
fn reading_gives_contents_or_says_why_not() {
    let d = Directory::new();
    let path = d.file("f", "contents");
    symlink("f", d.0.join("link")).unwrap();
    assert_eq!(
        read(&d.path("link")).unwrap(),
        (PathBuf::from(&path), Some(b"contents".to_vec()))
    );
    assert_eq!(read(&d.path("none")).unwrap().1, None);
    assert!(
        read(d.0.to_str().unwrap())
            .unwrap_err()
            .contains("directory")
    );
    // A pipe would keep a reader waiting for a writer that never comes.
    let pipe = d.path("pipe");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    assert!(read(&pipe).unwrap_err().contains("not a regular file"));
    failed(write(&pipe, "x", Expect::Anything), "not a regular file");
    // A file longer than one reading, and a read no longer wanted.
    let long = "y".repeat(3 * 1024 * 1024 + 7);
    let path = d.file("long", &long);
    assert_eq!(read(&path).unwrap().1.unwrap(), long.as_bytes());
    let cancel = Cancel::default();
    cancel.cancel();
    assert!(LocalFiles.read(Path::new(&path), &cancel).is_err());
}

#[test]
fn a_write_replaces_only_what_it_expects() {
    let d = Directory::new();
    let path = d.path("f");
    let one = write(&path, "one", Expect::Absent).unwrap();
    assert_eq!(one, FileStamp::of(b"one"));
    assert_eq!(
        write(&path, "two", Expect::Absent),
        Err(WriteError::Changed)
    );
    let two = write(&path, "two", Expect::Same(one)).unwrap();
    // Changed by another program, even to something of the same length.
    fs::write(&path, "owt").unwrap();
    assert_eq!(
        write(&path, "3", Expect::Same(two)),
        Err(WriteError::Changed)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "owt");
    write(&path, "3", Expect::Anything).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "3");
    // A file since removed may be written again.
    fs::remove_file(&path).unwrap();
    write(&path, "again", Expect::Same(two)).unwrap();
    assert_eq!(names(&d), ["f"]);
}

#[test]
fn saving_keeps_permissions_links_and_the_old_file_until_the_new_is_ready() {
    let d = Directory::new();
    let path = d.file("f", "old");
    fs::set_permissions(&path, Permissions::from_mode(0o751)).unwrap();
    let before = fs::metadata(&path).unwrap().ino();
    write(&path, "new", Expect::Anything).unwrap();
    let after = fs::metadata(&path).unwrap();
    assert_eq!(after.mode() & 0o7777, 0o751);
    // Another file took the name, so the old one was whole until then.
    assert_ne!(after.ino(), before);

    // Through a link, the link stays.
    symlink("f", d.0.join("link")).unwrap();
    write(&d.path("link"), "through", Expect::Anything).unwrap();
    assert!(fs::symlink_metadata(d.path("link")).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&path).unwrap(), "through");

    // Other names of the same file keep naming it.
    fs::hard_link(&path, d.path("other")).unwrap();
    write(&path, "both", Expect::Anything).unwrap();
    assert_eq!(fs::read_to_string(d.path("other")).unwrap(), "both");
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o751);
    assert_eq!(names(&d), ["f", "link", "other"]);

    // A new file is as other new files are.
    let usual = d.file("usual", "");
    write(&d.path("new"), "x", Expect::Absent).unwrap();
    let mode = |path: &str| fs::metadata(path).unwrap().mode();
    assert_eq!(mode(&d.path("new")), mode(&usual));

    // A name as long as names may be.
    let long = d.path(&"n".repeat(255));
    write(&long, "x", Expect::Absent).unwrap();
}

#[test]
fn a_write_that_fails_changes_nothing_and_leaves_nothing() {
    let d = Directory::new();
    let path = d.file("f", "kept");
    fs::set_permissions(&path, Permissions::from_mode(0o400)).unwrap();
    failed(write(&path, "x", Expect::Anything), "read-only");
    assert_eq!(fs::read_to_string(&path).unwrap(), "kept");
    failed(
        write(d.0.to_str().unwrap(), "x", Expect::Anything),
        "regular",
    );
    failed(
        write(&d.path("no/such"), "x", Expect::Absent),
        "No such file",
    );

    // A directory where nothing can be made. The superuser can make things anywhere.
    fs::create_dir(d.0.join("shut")).unwrap();
    let inside = d.file("shut/f", "kept");
    fs::set_permissions(d.0.join("shut"), Permissions::from_mode(0o500)).unwrap();
    if fs::write(d.0.join("shut/probe"), "").is_err() {
        failed(write(&inside, "x", Expect::Anything), "denied");
        assert_eq!(fs::read_to_string(&inside).unwrap(), "kept");
    }
    fs::set_permissions(d.0.join("shut"), Permissions::from_mode(0o700)).unwrap();
    assert_eq!(names(&d), ["f", "shut"]);
}
