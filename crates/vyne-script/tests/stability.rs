//! What a version of the Scheme interface promises to keep is still there. The list is
//! `api/<version>.txt`; see `docs/decisions/0012-api-stability.md`. Run with
//! `VYNE_BLESS=1` to add new names to it, which never takes one away.

use crate::common;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use common::*;
use vyne_core::*;

/// Every name the promise covers, one to a line.
fn surface(s: &Server) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for function in s.scripts.documentation() {
        if function.category != "internal" && !function.name.starts_with('%') {
            let call = format!("{} {}", function.name, function.arguments);
            names.insert(format!("function ({})", call.trim_end()));
        }
    }
    for command in s.editor.registry().iter() {
        if !command.name.starts_with('%') {
            names.insert(format!("command {}", command.name));
        }
    }
    for (name, value) in s.editor.style().settings() {
        let kind = match value {
            Setting::Bool(_) => "boolean",
            Setting::Integer(_) => "integer",
            Setting::Text(_) => "string",
        };
        names.insert(format!("setting {name} {kind}"));
    }
    let theme = s.editor.style().theme("vyne-night").expect("Vyne's own");
    for face in theme.faces.keys() {
        names.insert(format!("face {face}"));
    }
    for mode in s.editor.modes().iter() {
        let kind = match mode.kind {
            ModeKind::Major => "major",
            ModeKind::Minor => "minor",
            ModeKind::Input => "input",
        };
        names.insert(format!("mode {} {kind}", mode.name));
    }
    let of_modes = std::iter::once("<mode>")
        .chain(INPUT_MODES)
        .flat_map(|mode| [mode_hook(mode), exit_hook(mode)]);
    for hook in HOOKS.map(str::to_owned).into_iter().chain(of_modes) {
        names.insert(format!("hook {hook}"));
    }
    names
}

#[test]
fn what_this_version_of_the_interface_promised_is_still_there() {
    let mut s = Server::new();
    let now = surface(&s);
    s.define(
        "version",
        "(message! cx (number->string (vyne-api-version)))",
    );
    s.run("M-x v e r s i o n RET");
    let version = s.heard().pop().expect("the version");

    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("api/{version}.txt"));
    let written = fs::read_to_string(&file).unwrap_or_default();
    let promised: BTreeSet<String> = written
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let gone: Vec<&String> = promised.difference(&now).collect();
    assert!(
        gone.is_empty(),
        "version {version} of the Scheme interface promises these, which are gone or \
         changed. Restore them, or raise vyne-api-version and note the change in \
         docs/site/stability.md: {gone:#?}"
    );
    if std::env::var_os("VYNE_BLESS").is_some() {
        let mut text = format!(
            "# What version {version} of Vyne's Scheme interface keeps. Names are only added.\n\
             # See docs/decisions/0012-api-stability.md.\n"
        );
        for name in &now {
            text += name;
            text.push('\n');
        }
        fs::create_dir_all(file.parent().expect("it is in a directory")).unwrap();
        fs::write(&file, text).unwrap();
        return;
    }
    let new: Vec<&String> = now.difference(&promised).collect();
    assert!(
        new.is_empty(),
        "promise these too, with VYNE_BLESS=1 cargo test -p vyne-script --test all stability::: \
         {new:#?}"
    );
}

/// The symbols of Scheme code, leaving out comments, strings and characters.
fn symbols(code: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut word = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            ';' => {
                chars.find(|&c| c == '\n');
            }
            '"' => {
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => drop(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            // `#\(` and the like are characters, not brackets.
            '\\' if word == "#" => {
                chars.next();
            }
            c if !c.is_whitespace() && !"()[]{}'`,".contains(c) => {
                word.push(c);
                continue;
            }
            _ => {}
        }
        found.insert(std::mem::take(&mut word));
    }
    found.insert(word);
    found
}

/// Every package Vyne comes with lists, in its `api-used.txt`, the API version it
/// needs and each function of that API it calls.
#[test]
fn the_packages_say_what_they_use_of_the_api() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    for package in fs::read_dir(here.join("packages")).unwrap() {
        let package = package.unwrap().path();
        let name = package.file_name().unwrap().to_string_lossy().into_owned();
        let manifest = fs::read_to_string(package.join("vyne-package")).unwrap();
        let version = manifest
            .lines()
            .find_map(|line| line.strip_prefix("api "))
            .expect("an api line");
        let promised = fs::read_to_string(here.join(format!("api/{version}.txt"))).unwrap();
        let functions: BTreeSet<&str> = promised
            .lines()
            .filter_map(|line| line.strip_prefix("function ("))
            .filter_map(|call| call.split([' ', ')']).next())
            .collect();
        let mut written = BTreeSet::new();
        for file in fs::read_dir(&package).unwrap() {
            let file = file.unwrap().path();
            if file.extension().is_some_and(|kind| kind == "scm") {
                written.extend(symbols(&fs::read_to_string(file).unwrap()));
            }
        }
        let mut text = format!(
            "# The functions of API {version} that {name} calls, kept by a test: \
             see docs/site/packages.md.\napi {version}\n"
        );
        for used in written
            .iter()
            .filter(|one| functions.contains(one.as_str()))
        {
            text += used;
            text.push('\n');
        }
        let file = package.join("api-used.txt");
        if std::env::var_os("VYNE_BLESS").is_some() {
            fs::write(&file, text).unwrap();
        } else {
            let listed = fs::read_to_string(&file).unwrap_or_default();
            assert_eq!(
                listed, text,
                "{name}/api-used.txt is not what {name} uses: run with VYNE_BLESS=1 \
                 cargo test -p vyne-script --test all stability::"
            );
        }
    }
}
