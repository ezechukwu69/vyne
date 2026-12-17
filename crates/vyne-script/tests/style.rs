//! The themes and settings Vyne ships, which are the owner's design, and what a
//! script may do with them.

use crate::common;

use std::collections::BTreeMap;

use common::{A, Server};
use vyne_core::{DARK_THEME, Face, LIGHT_THEME, MATCH_FACE, SEARCH_FACE, Setting, Theme};

/// The faces Vyne has that the design does not, each with the design's face whose
/// colour it takes.
const ADDED: [(&str, &str); 43] = [
    ("ui-heading", "text"),
    ("fold-marker", "subtle"),
    ("status-branch", "subtle"),
    ("diff-heading", "surface"),
    ("symbol-highlight", "menu-selected"),
    (SEARCH_FACE, "merge-theirs"),
    (MATCH_FACE, "merge-ours"),
    ("link", "info"),
    ("code-lens", "comment"),
    ("inlay-hint", "comment"),
    ("diagnostic-error", "error"),
    ("diagnostic-warning", "warning"),
    ("diagnostic-info", "info"),
    ("diagnostic-unused", "comment"),
    ("misspelling", "warning"),
    ("git-added", "success"),
    ("git-changed", "warning"),
    ("git-removed", "error"),
    ("compile-place", "info"),
    ("terminal-black", "subtle"),
    ("terminal-red", "error"),
    ("terminal-green", "success"),
    ("terminal-yellow", "warning"),
    ("terminal-blue", "info"),
    ("terminal-magenta", "keyword"),
    ("terminal-cyan", "type"),
    ("terminal-white", "text"),
    ("terminal-bright-black", "comment"),
    ("terminal-bright-red", "error"),
    ("terminal-bright-green", "success"),
    ("terminal-bright-yellow", "warning"),
    ("terminal-bright-blue", "info"),
    ("terminal-bright-magenta", "keyword"),
    ("terminal-bright-cyan", "type"),
    ("terminal-bright-white", "text"),
    ("terminal-on-black", "raised"),
    ("terminal-on-red", "diff-removed-word"),
    ("terminal-on-green", "diff-added-word"),
    ("terminal-on-yellow", "merge-base"),
    ("terminal-on-blue", "merge-ours"),
    ("terminal-on-magenta", "merge-theirs"),
    ("terminal-on-cyan", "selection"),
    ("terminal-on-white", "menu-selected"),
];

const DESIGN: &str = include_str!("../../../docs/design/design-scheme.md");

/// The design's colour table: each face with its colour by night and by day.
fn design() -> BTreeMap<&'static str, [u32; 2]> {
    let colour = |cell: &str| {
        let digits = cell.strip_prefix("`#")?.strip_suffix('`')?;
        u32::from_str_radix(digits, 16).ok()
    };
    DESIGN
        .lines()
        .filter_map(|line| {
            let mut cells = line.split('|').map(str::trim).skip(1);
            let name = cells.next()?.strip_prefix('`')?.strip_suffix('`')?;
            Some((name, [colour(cells.next()?)?, colour(cells.next()?)?]))
        })
        .collect()
}

fn chosen(server: &Server, setting: &str) -> Theme {
    let theme = server.editor.style().chosen(setting);
    theme.expect("a theme is chosen").clone()
}

/// A face's one colour, wherever it applies it.
fn colour(face: &Face) -> u32 {
    match (face.foreground, face.background) {
        (Some(colour), None) | (None, Some(colour)) => colour,
        _ => panic!("{face:?} should have one colour"),
    }
}

#[test]
fn the_themes_are_the_colours_of_the_design() {
    let server = Server::new();
    let design = design();
    assert_eq!(design.len(), 33);
    // What the design colours behind text.
    let behind = [
        "bg",
        "surface",
        "raised",
        "menu",
        "menu-selected",
        "current-line",
        "selection",
        "cursor",
        "diff-heading",
        "symbol-highlight",
        "diff-added",
        "diff-removed",
        "diff-added-word",
        "diff-removed-word",
        "merge-ours",
        "merge-base",
        "merge-theirs",
        SEARCH_FACE,
        MATCH_FACE,
        "terminal-on-black",
        "terminal-on-red",
        "terminal-on-green",
        "terminal-on-yellow",
        "terminal-on-blue",
        "terminal-on-magenta",
        "terminal-on-cyan",
        "terminal-on-white",
    ];
    for (setting, column, name, dark) in [
        (DARK_THEME, 0, "vyne-night", true),
        (LIGHT_THEME, 1, "vyne-day", false),
    ] {
        let mut theme = chosen(&server, setting);
        assert_eq!((theme.name.as_str(), theme.dark), (name, dark));
        // These give no colour: they are the weight and slant of what Markdown marks,
        // and the line through what is deprecated; and the sizes of headings.
        theme.faces.retain(|name, _| {
            // The version control package's own faces and the chips of states, which have a text and a
            // background colour of their own and which every theme is given.
            let sized =
                name.starts_with("syntax.") || name.starts_with("vc-") || name.starts_with("chip-");
            // The agenda's faces, each with a colour of its own in every theme.
            let sized = sized || name.starts_with("agenda-");
            // The nano status line's badge, of white or dark on a colour, and its name in bold.
            let sized = sized || name.starts_with("status-badge") || name == "status-name";
            !(name.starts_with("markdown-")
                || name == "help-heading"
                || sized
                || name == "terminal-bold")
                && name != "deprecated"
        });
        let ours: BTreeMap<&str, u32> = theme
            .faces
            .iter()
            .map(|(name, face)| (name.as_str(), colour(face)))
            .collect();
        let theirs: BTreeMap<&str, u32> = design
            .iter()
            .map(|(&name, colours)| (name, colours[column]))
            .chain(ADDED.map(|(name, like)| (name, design[like][column])))
            .collect();
        assert_eq!(ours, theirs, "{name}");
        for (face_name, face) in &theme.faces {
            let face_name = face_name.as_str();
            let is_behind = behind.contains(&face_name);
            assert_eq!(face.background.is_some(), is_behind, "{face_name}");
            assert_eq!(
                face.bold,
                face_name == "mention" || face_name == "ui-heading",
                "{face_name}"
            );
            // What colour alone must not be all that tells.
            let underlined = face_name.ends_with("-word")
                || face_name.starts_with("diagnostic-")
                || face_name == SEARCH_FACE
                || face_name == "link"
                || face_name == "compile-place"
                || face_name == "misspelling";
            assert_eq!(face.underline, underlined, "{face_name}");
            assert!(!face.italic, "{face_name}");
        }
    }
}

/// The pairs of a group, the ratio they need, and the lowest the design computed for
/// each theme.
type Group<'a> = (&'a [&'a str], &'a [&'a str], f64, [f64; 2]);

/// WCAG's contrast ratio between two colours.
fn contrast(a: u32, b: u32) -> f64 {
    let luminance = |colour: u32| {
        let channel = |shift: u32| {
            let value = f64::from((colour >> shift) & 0xff) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn the_themes_have_the_contrast_the_design_requires() {
    let server = Server::new();
    let written = [
        "text", "muted", "accent", "error", "warning", "info", "success", "keyword", "function",
        "type", "string", "number", "comment",
    ];
    let plain = ["bg", "current-line", "surface", "raised"];
    let marked = ["selection", "diff-added", "diff-removed"];
    let strong = [
        "diff-added-word",
        "diff-removed-word",
        "merge-ours",
        "merge-base",
        "merge-theirs",
        SEARCH_FACE,
        MATCH_FACE,
    ];
    let groups: [Group; 6] = [
        (&written, &plain, 4.5, [5.02, 5.36]),
        (&["text"], &["selection"], 4.5, [9.11, 13.40]),
        (&written, &marked, 3.0, [3.47, 4.92]),
        (&written, &strong, 3.0, [3.09, 3.64]),
        (&["mention"], &plain, 4.5, [8.57, 7.20]),
        (&["subtle", "cursor"], &["bg"], 3.0, [4.26, 4.20]),
    ];
    let mut wrong = Vec::new();
    for (column, setting) in [DARK_THEME, LIGHT_THEME].into_iter().enumerate() {
        let theme = chosen(&server, setting);
        let of = |name: &str| colour(&theme.faces[name]);
        for (over, under, needed, computed) in groups {
            let lowest = over
                .iter()
                .flat_map(|over| under.iter().map(move |under| (over, under)))
                .map(|(over, under)| contrast(of(over), of(under)))
                .fold(f64::INFINITY, f64::min);
            assert!(lowest >= needed, "{} {over:?} on {under:?}", theme.name);
            if (lowest - computed[column]).abs() >= 0.01 {
                let name = &theme.name;
                wrong.push(format!("{name} {over:?} on {under:?}: {lowest}"));
            }
        }
    }
    assert!(wrong.is_empty(), "not what the design computed: {wrong:#?}");
}

#[test]
fn the_settings_are_the_sizes_of_the_design() {
    let server = Server::new();
    let setting = |name: &str| server.editor.style().setting(name).cloned();
    for (name, value) in [
        ("font-size", 14),
        ("line-height", 24),
        ("spacing", 4),
        ("border-width", 1),
        ("popup-radius", 10),
        ("status-line-height", 32),
        ("message-area-height", 30),
        ("menu-row-height", 28),
        ("candidate-rows", 10),
    ] {
        assert_eq!(setting(name), Some(Setting::Integer(value)), "{name}");
    }
    assert_eq!(setting("ligatures"), Some(Setting::Bool(false)));
    for name in ["font-family", "interface-font-family"] {
        assert_eq!(setting(name), Some(Setting::Text(String::new())), "{name}");
    }
}

#[test]
fn a_script_can_define_themes_and_change_settings() {
    let mut s = Server::new();
    s.eval(
        r##"(define-theme "mine" "light"
             (list (list "text" "foreground" "#00FF00" "italic")
                   (list "bg" "background" "#000000" "bold" "underline")))
           (set-setting! "theme-light" "mine")
           (set-setting! "font-size" 18)
           (define-setting "gutter-columns" 4)"##,
    )
    .unwrap();
    let theme = chosen(&s, LIGHT_THEME);
    assert_eq!((theme.name.as_str(), theme.dark), ("mine", false));
    let text = Face {
        foreground: Some(0x00ff00),
        italic: true,
        ..Face::default()
    };
    let bg = Face {
        background: Some(0),
        bold: true,
        underline: true,
        ..Face::default()
    };
    // Beside them are the looks of faces that themes need not give.
    let strong = Face {
        bold: true,
        ..Face::default()
    };
    let emphasis = Face {
        italic: true,
        ..Face::default()
    };
    let struck = Face {
        strikethrough: true,
        ..Face::default()
    };
    let sized = |scale| Face {
        scale: Some(scale),
        ..Face::default()
    };
    let section = Face {
        bold: true,
        ..Face::default()
    };
    let heading = Face {
        foreground: Some(0x74b8ff),
        bold: true,
        ..Face::default()
    };
    let keycap = Face {
        foreground: Some(0xffab7a),
        background: Some(0x1c2029),
        ..Face::default()
    };
    let chip = |foreground, background| Face {
        foreground: Some(foreground),
        background: Some(background),
        ..Face::default()
    };
    // The blame margin's, the card's and the start screen title's faces are given to every theme too.
    let mut faces = theme.faces.clone();
    let own = |name: &String| {
        name.starts_with("vc-blame-")
            || name.starts_with("vc-card")
            || name.starts_with("vc-title")
            || name.starts_with("vc-avatar-")
    };
    assert_eq!(faces.keys().filter(|name| own(name)).count(), 21);
    faces.retain(|name, _| !own(name));
    // So are those of Markdown drawn as it reads: six levels of headings and eleven others.
    assert_eq!(
        faces
            .keys()
            .filter(|name| name.starts_with("markdown-live-"))
            .count(),
        17
    );
    faces.retain(|name, _| !name.starts_with("markdown-live-"));
    // The agenda's, for states, days, tags and warnings: twelve.
    assert_eq!(
        faces
            .keys()
            .filter(|name| name.starts_with("agenda-"))
            .count(),
        12
    );
    faces.retain(|name, _| !name.starts_with("agenda-"));
    assert_eq!(
        faces,
        BTreeMap::from([
            ("chip-warning".to_owned(), chip(0xf2c97d, 0x1c2029)),
            ("chip-info".to_owned(), chip(0x74b8ff, 0x142439)),
            ("chip-error".to_owned(), chip(0xff7a85, 0x2a1a20)),
            ("chip-muted".to_owned(), chip(0x868fa2, 0x1c2029)),
            ("chip-success".to_owned(), chip(0x6ee7a8, 0x132b22)),
            ("deprecated".to_owned(), struck),
            ("text".to_owned(), text),
            ("bg".to_owned(), bg),
            ("markdown-emphasis".to_owned(), emphasis),
            ("markdown-h1".to_owned(), sized(140)),
            ("markdown-h2".to_owned(), sized(120)),
            (
                "help-heading".to_owned(),
                Face {
                    bold: true,
                    scale: Some(120),
                    ..Face::default()
                },
            ),
            ("markdown-heading".to_owned(), strong.clone()),
            ("markdown-strong".to_owned(), strong.clone()),
            ("status-name".to_owned(), strong),
            ("status-badge".to_owned(), chip(0xffffff, 0x6f788a)),
            ("status-badge-modified".to_owned(), chip(0x0f1115, 0xf2c97d)),
            (
                "status-badge-read-only".to_owned(),
                chip(0x0f1115, 0x74b8ff)
            ),
            (
                "status-branch".to_owned(),
                Face {
                    foreground: Some(0x7b8496),
                    ..Face::default()
                },
            ),
            ("syntax.title.markup.h1".to_owned(), sized(140)),
            ("syntax.title.markup.h2".to_owned(), sized(120)),
            ("vc-section".to_owned(), section),
            ("vc-heading".to_owned(), heading),
            ("vc-keycap".to_owned(), keycap),
        ])
    );
    let setting = |s: &Server, name: &str| s.editor.style().setting(name).cloned();
    assert_eq!(setting(&s, "font-size"), Some(Setting::Integer(18)));
    assert_eq!(setting(&s, "gutter-columns"), Some(Setting::Integer(4)));
    // Scheme reads what is in force.
    s.command(
        "tell",
        "C-t",
        r#"(message! cx (string-append (symbol->string (setting 'theme-light)) " "
                                     (number->string (setting 'font-size))))"#,
    );
    s.run("C-t");
    assert_eq!(s.heard(), ["mine 18"]);

    // Replacing a theme replaces all of it.
    s.eval(r#"(define-theme "mine" "dark" (list))"#).unwrap();
    let theme = chosen(&s, LIGHT_THEME);
    let mut given = theme.faces.keys();
    assert!(
        theme.dark
            && given.all(|name| {
                // The version control package's own faces and the chips of states, which have a text and a
                // background colour of their own and which every theme is given.
                let sized = name.starts_with("syntax.")
                    || name.starts_with("vc-")
                    || name.starts_with("agenda-")
                    || name.starts_with("chip-")
                    || name.starts_with("status-");
                name.starts_with("markdown-")
                    || name == "help-heading"
                    || name == "deprecated"
                    || sized
            })
    );
}

#[test]
fn a_theme_can_be_built_on_another_and_tried_before_it_is_chosen() {
    let mut s = Server::new();
    s.eval("(derive-theme 'deep 'vyne-night (list (list 'bg 'background \"#000000\")))")
        .unwrap();
    s.eval("(derive-theme 'x 'nowhere (list))").unwrap_err();
    let night = chosen(&s, DARK_THEME);
    s.run("M-x");
    s.enter(A, "load-theme");
    s.run("RET");
    s.enter(A, "deep");
    // What is selected is drawn with, in either appearance, until the prompt closes.
    let tried = chosen(&s, LIGHT_THEME);
    assert_eq!((tried.name.as_str(), tried.dark), ("deep", true));
    assert_eq!(colour(&tried.faces["bg"]), 0);
    assert_eq!(tried.faces["text"], night.faces["text"]);
    assert_eq!(tried.faces.len(), night.faces.len());
    s.run("C-g");
    assert_eq!(chosen(&s, DARK_THEME), night);
    assert_eq!(chosen(&s, LIGHT_THEME).name, "vyne-day");
    s.run("M-x");
    s.enter(A, "load-theme");
    s.run("RET");
    s.enter(A, "deep");
    s.run("RET");
    assert_eq!(chosen(&s, DARK_THEME).name, "deep");
    assert_eq!(chosen(&s, LIGHT_THEME).name, "deep");
}

#[test]
fn wrong_themes_and_settings_are_refused() {
    let mut s = Server::new();
    let before = s.editor.style().clone();
    let long = "x".repeat(101);
    let theme = |faces: &str| format!(r#"(define-theme "t" "dark" (list {faces}))"#);
    for (code, why) in [
        (
            r#"(define-theme "" "dark" (list))"#.to_owned(),
            "needs a name",
        ),
        (
            format!(r#"(define-theme "{long}" "dark" (list))"#),
            "needs a name",
        ),
        (r#"(define-theme "t" "dim" (list))"#.to_owned(), "dim"),
        (theme("(list)"), "needs a name"),
        (theme(r##"(list "a" "colour" "#000000")"##), "cannot have"),
        (theme(r#"(list "a" "foreground")"#), "needs a colour"),
        (
            theme(r##"(list "a" "foreground" "#00000")"##),
            "needs a colour",
        ),
        (
            theme(r##"(list "a" "foreground" "#+00000")"##),
            "needs a colour",
        ),
        (
            theme(r#"(list "a" "background" "black")"#),
            "needs a colour",
        ),
        (theme(r#"(list "a") (list "a")"#), "there twice"),
        (
            r#"(set-setting! "no-such" 1)"#.to_owned(),
            "no setting no-such",
        ),
        (r#"(setting "no-such")"#.to_owned(), "no setting no-such"),
        (
            r#"(set-setting! "font-size" "big")"#.to_owned(),
            "takes a whole number, not a string",
        ),
        (
            r#"(set-setting! "ligatures" 1)"#.to_owned(),
            "takes true or false",
        ),
        (
            r#"(define-setting "list" (list 1))"#.to_owned(),
            "takes true or false, a whole",
        ),
        (
            r#"(set-setting! "cursor-shape" 'beam)"#.to_owned(),
            "takes one of block, bar, underline",
        ),
        (
            r#"(set-setting! "font-size" 200)"#.to_owned(),
            "font-size takes 6 to 96, not 200",
        ),
        (format!(r#"(define-setting "{long}" 1)"#), "needs a name"),
        (
            format!(r#"(define-setting "words" "{}")"#, "x".repeat(1001)),
            "at most 1000 bytes",
        ),
    ] {
        let error = s.eval(&code).expect_err(&code);
        assert!(error.contains(why), "{code}: {error}");
    }
    assert_eq!(s.editor.style(), &before);
}

#[test]
fn there_are_only_so_many_themes_and_settings() {
    let mut s = Server::new();
    // Vyne's two and the 28 popular themes are there already, and replacing one is not
    // another.
    let more = |from: usize, to: usize| {
        (from..to)
            .map(|n| format!(r#"(define-theme "t{n}" "dark" (list))"#))
            .collect::<String>()
    };
    s.eval(&more(0, 70)).unwrap();
    s.eval(&more(0, 1)).unwrap();
    let error = s.eval(&more(70, 71)).unwrap_err();
    assert!(error.contains("100 themes"), "{error}");

    let many: String = (0..1000)
        .map(|n| format!(r#"(define-setting "s{n}" 1)"#))
        .collect();
    let error = s.eval(&many).unwrap_err();
    assert!(error.contains("1000 settings"), "{error}");
    s.eval(r#"(define-setting "s0" 2) (set-setting! "font-size" 15)"#)
        .unwrap();
}

#[test]
fn a_face_can_look_the_same_in_every_theme() {
    let mut s = Server::new();
    let line = |s: &Server, theme| chosen(s, theme).faces.get("current-line").cloned();
    let (night, day) = (line(&s, DARK_THEME), line(&s, LIGHT_THEME));
    s.eval(r##"(set-face! "current-line" "background" "#202830")"##)
        .unwrap();
    let mine = Face {
        background: Some(0x20_2830),
        ..Face::default()
    };
    assert_eq!(line(&s, DARK_THEME), Some(mine.clone()));
    assert_eq!(line(&s, LIGHT_THEME), Some(mine.clone()));
    // A theme declared afterwards has it too.
    s.eval(r#"(define-theme "mine" "dark" (list)) (set-setting! "theme-dark" "mine")"#)
        .unwrap();
    assert_eq!(line(&s, DARK_THEME), Some(mine.clone()));
    // With no attributes, each theme says again.
    s.eval(r#"(set-face! "current-line") (set-setting! "theme-dark" "vyne-night")"#)
        .unwrap();
    assert_eq!(line(&s, DARK_THEME), night);
    assert_eq!(line(&s, LIGHT_THEME), day);
    for (code, why) in [
        (r#"(set-face! "")"#, "needs a name"),
        (r#"(set-face! "text" "foreground" "red")"#, "needs a colour"),
        (r#"(set-face! "text" "blink")"#, "cannot have"),
    ] {
        let error = s.eval(code).expect_err(code);
        assert!(error.contains(why), "{code}: {error}");
    }
}

/// What font lock shows of the buffer the session is looking at: text and face.
fn locked(s: &Server) -> Vec<(String, String)> {
    let window = s.editor.session(A).unwrap().window();
    let open = s.editor.buffer(window.buffer).unwrap();
    let text = s.text();
    let locks = s.editor.locks_of(open);
    locks
        .flat_map(|lock| {
            let found = lock.found(&text);
            found.map(|found| (text[found].to_owned(), lock.face.clone()))
        })
        .collect()
}

#[test]
fn a_script_says_which_text_is_shown_in_which_face() {
    let mut s = Server::new();
    s.open(A, "/notes.txt", "TODO(ann) fix");
    let pair = |text: &str, face: &str| (text.to_owned(), face.to_owned());
    s.eval(
        r##"(define-face "todo" "foreground" "#e5c07b" "bold")
           (font-lock! "todo" (list "any") "TODO" "todo")
           (font-lock! "who" (list "mode" "text-mode") "TODO\\((\\w+)\\)" "key" 1)"##,
    )
    .unwrap();
    assert_eq!(locked(&s), [pair("TODO", "todo"), pair("ann", "key")]);
    // The themes have the new face, and can give it another look.
    let face = |s: &Server| chosen(s, DARK_THEME).faces.get("todo").cloned();
    assert_eq!(face(&s).and_then(|face| face.foreground), Some(0xe5_c07b));
    s.eval(
        r##"(define-theme "mine" "dark" (list (list "todo" "foreground" "#ff0000")))
           (set-setting! "theme-dark" "mine")"##,
    )
    .unwrap();
    assert_eq!(face(&s).and_then(|face| face.foreground), Some(0xff_0000));
    // A rule of the same name replaces one, and is drawn over the rest.
    s.eval(r#"(font-lock! "todo" (list "buffer" "notes.txt") "fix" "todo")"#)
        .unwrap();
    assert_eq!(locked(&s), [pair("ann", "key"), pair("fix", "todo")]);
    s.eval(r#"(remove-font-lock! "who") (font-lock! "todo" (list "buffer" "other") "fix" "todo")"#)
        .unwrap();
    assert!(locked(&s).is_empty());
    for (code, why) in [
        (r#"(font-lock! "" (list "any") "a" "todo")"#, "needs a name"),
        (
            r#"(font-lock! "a" (list "any") "a" "nowhere")"#,
            "define-face",
        ),
        (r#"(font-lock! "a" (list "any") "(" "todo")"#, "unclosed"),
        (
            r#"(font-lock! "a" (list "any") "a" "todo" 2)"#,
            "no group 2",
        ),
        (
            r#"(font-lock! "a" (list "any") "a" "todo" -1)"#,
            "no group -1",
        ),
        (r#"(font-lock! "a" "any" "a" "todo")"#, "which buffers"),
        (
            r#"(font-lock! "a" (list "predicate") "a" "todo")"#,
            "procedures",
        ),
        (r#"(font-lock! "a" (list "files") "a" "todo")"#, "files"),
        (r#"(define-face "")"#, "needs a name"),
    ] {
        let error = s.eval(code).expect_err(code);
        assert!(error.contains(why), "{code}: {error}");
    }
    assert!(locked(&s).is_empty());
}

#[test]
fn a_face_can_have_a_weight() {
    let mut s = Server::new();
    s.eval(r#"(define-face "thin" "weight" "300" "italic")"#)
        .unwrap();
    let face = chosen(&s, DARK_THEME).faces["thin"].clone();
    assert_eq!((face.weight, face.italic), (Some(300), true));
    for written in ["99", "901", "light", ""] {
        let code = format!(r#"(define-face "thin" "weight" "{written}")"#);
        let error = s.eval(&code).expect_err(&code);
        assert!(error.contains("from 100 to 900"), "{code}: {error}");
    }
    let error = s.eval(r#"(define-face "thin" "weight")"#).unwrap_err();
    assert!(error.contains("from 100 to 900"), "{error}");
}

#[test]
fn a_face_can_have_a_scale_from_one_to_three() {
    let mut s = Server::new();
    s.eval(r#"(define-face "big" "scale" "1.3" "bold")"#)
        .unwrap();
    assert_eq!(chosen(&s, DARK_THEME).faces["big"].scale, Some(130));
    for written in ["0.9", "3.1", "big", ""] {
        let code = format!(r#"(define-face "big" "scale" "{written}")"#);
        let error = s.eval(&code).expect_err(&code);
        assert!(error.contains("scale from 1.0 to 3.0"), "{code}: {error}");
    }
    let error = s.eval(r#"(define-face "big" "scale")"#).unwrap_err();
    assert!(error.contains("scale from 1.0 to 3.0"), "{error}");
}

#[test]
fn a_setting_can_differ_by_mode_and_buffer() {
    let mut s = Server::new();
    s.open(A, "/notes.txt", "x");
    let own = |s: &Server| {
        let window = s.editor.session(A).unwrap().window();
        let open = s.editor.buffer(window.buffer).unwrap();
        let own = s.editor.local_settings(open);
        own.into_iter()
            // The spelling Vyne gives text modes is not what the test sets.
            .filter(|(name, _)| !name.starts_with("spell-"))
            .map(|(name, value)| (name.to_owned(), value.clone()))
            .collect::<Vec<_>>()
    };
    let text = |name: &str, value: &str| (name.to_owned(), Setting::Text(value.to_owned()));
    assert!(own(&s).is_empty());
    let set = |s: &mut Server, whose: &str, value: &str| {
        let code = format!(r#"(set-setting-for! (list {whose}) "line-numbers" "{value}")"#);
        s.eval(&code).unwrap();
    };
    // The kind of rule counts first, whatever the order they are declared in.
    set(&mut s, r#""buffer" "notes.txt""#, "relative");
    set(&mut s, r#""mode" "text-mode""#, "off");
    assert_eq!(own(&s), [text("line-numbers", "relative")]);
    s.eval(r#"(unset-setting-for! (list "buffer" "notes.txt") "line-numbers")"#)
        .unwrap();
    assert_eq!(own(&s), [text("line-numbers", "off")]);
    // A minor mode counts before the major one, the major one before a pattern.
    set(&mut s, r#""pattern" "txt$""#, "absolute");
    assert_eq!(own(&s), [text("line-numbers", "off")]);
    s.eval(r#"(define-minor-mode "quiet-mode" "Quiet" "Say little.")"#)
        .unwrap();
    set(&mut s, r#""mode" "quiet-mode""#, "relative");
    assert_eq!(own(&s), [text("line-numbers", "off")]);
    s.run("M-x q u i e t - m o d e RET");
    set(&mut s, r#""mode" "text-mode""#, "off");
    assert_eq!(own(&s), [text("line-numbers", "relative")]);
    s.eval(r#"(unset-setting-for! (list "mode" "quiet-mode") "line-numbers")"#)
        .unwrap();
    // Of two alike, the later, and each setting by its own rules.
    set(&mut s, r#""pattern" "^notes""#, "relative");
    s.eval(r#"(unset-setting-for! (list "mode" "text-mode") "line-numbers")"#)
        .unwrap();
    assert_eq!(own(&s), [text("line-numbers", "relative")]);
    s.eval(r#"(set-setting-for! (list "mode" "text-mode") "cursorline-unfocused" #t)"#)
        .unwrap();
    let both = [
        ("cursorline-unfocused".to_owned(), Setting::Bool(true)),
        text("line-numbers", "relative"),
    ];
    assert_eq!(own(&s), both);
    for (code, why) in [
        (
            r#"(set-setting-for! (list "mode" "text-mode") "font-size" 20)"#,
            "the same in every buffer",
        ),
        (
            r#"(set-setting-for! (list "mode" "text-mode") "line-numbers" #f)"#,
            "takes a string",
        ),
        (
            r#"(set-setting-for! (list "any" "") "line-numbers" "off")"#,
            "not any",
        ),
        (
            r#"(set-setting-for! (list "mode") "line-numbers" "off")"#,
            "which buffers",
        ),
        (
            r#"(set-setting-for! (list "pattern" "(") "line-numbers" "off")"#,
            "unclosed",
        ),
    ] {
        let error = s.eval(code).expect_err(code);
        assert!(error.contains(why), "{code}: {error}");
    }
    assert_eq!(own(&s), both);
}

#[test]
fn a_setting_of_a_script_s_own_can_differ_by_buffer() {
    let mut s = Server::new();
    s.eval("(define-setting 'indent 4) (set-setting-for! (list 'buffer \"*scratch*\") 'indent 2)")
        .unwrap();
    s.command(
        "tell",
        "C-t",
        "(message! cx (number->string (buffer-setting cx 'indent)))",
    );
    s.run("C-t");
    assert_eq!(s.heard(), ["2"]);
    s.eval("(unset-setting-for! (list 'buffer \"*scratch*\") 'indent)")
        .unwrap();
    s.run("C-t");
    assert_eq!(s.heard(), ["4"]);
}

#[test]
fn the_guide_s_font_lock_procedure_finds_the_large_numbers() {
    let page = include_str!("../../../docs/site/font-lock.md");
    let from = page.find("(define (large-numbers line)").unwrap();
    let example = &page[from..from + page[from..].find("```").unwrap()];
    let mut s = Server::new();
    s.eval(example).unwrap();
    s.eval(
        "(unless (equal? (large-numbers \"a 5 150 b 2000\") (list (list 4 7) (list 10 14)))
           (error (large-numbers \"a 5 150 b 2000\")))",
    )
    .unwrap();
}

#[test]
fn a_zed_theme_becomes_code_that_defines_it() {
    // A name and an author that would leave a comment or a string, if let.
    let file = r##"{
        "name": "Fam", "author": "A\n(error \"out\")", "license": "MIT",
        "themes": [{"name": "Dark \") (error 1) ;", "appearance": "dark", "style": {
            "editor.background": "#000000ff", "text": "#fefefe",
            "border": "#ff000080", "surface.background": null,
            "elevated_surface.background": "red", "tab.active_background": "#111111",
            "players": [{"cursor": "#123456ff"}],
            "syntax": {"keyword": {"color": "#abcdef", "font_style": "italic",
                                   "font_weight": 700},
                       "hint": {"color": "#222222"}}
        }}]
    }"##;
    let mut s = Server::new();
    s.open(A, "/theme.json", file);
    s.run("M-x i m p o r t - z e d - t h e m e RET");
    assert_eq!(s.heard(), Vec::<String>::new());
    let window = s.editor.session(A).unwrap().window();
    let shown = s.editor.buffer(window.buffer).unwrap();
    assert_eq!(shown.name(), "*zed-theme*");
    let written = shown.buffer().text().to_string();
    for part in [
        ";; Author: A (error \"out\")",
        ";; Licence: MIT",
        "(derive-theme 'dark-error-1 'vyne-night",
        "(list 'bg 'background \"#000000\")",
        "(list 'text 'foreground \"#fefefe\")",
        // Half of red over black.
        "(list 'border 'foreground \"#800000\")",
        "(list 'cursor 'background \"#123456\")",
        "(list 'keyword 'foreground \"#abcdef\" 'italic 'weight \"700\")",
        "tab.active_background",
        "syntax.hint",
    ] {
        assert!(written.contains(part), "{part}\n{written}");
    }
    assert!(!written.contains("'surface "), "{written}");
    s.eval(&written).unwrap();
    s.eval("(unless (member \"dark-error-1\" (theme-names)) (error \"not there\"))")
        .unwrap();
}

#[test]
fn indent_guides_are_turned_on_and_off_in_one_buffer() {
    let mut s = Server::new();
    s.command(
        "tell",
        "C-t",
        "(message! cx (number->string (buffer-setting cx 'indent-guides)))",
    );
    let toggled = |s: &mut Server| {
        s.run("M-x t o g g l e - i n d e n t - g u i d e s RET");
        s.heard();
        s.run("C-t");
        s.heard()
    };
    // None are set, so they are one step of indentation apart.
    assert_eq!(toggled(&mut s), ["4"]);
    assert_eq!(toggled(&mut s), ["0"]);
    s.eval("(set-setting! \"indent-guides\" 2)").unwrap();
    // They come back as they were, and the setting is left as it is.
    assert_eq!(toggled(&mut s), ["4"]);
    let set = s.editor.style().setting("indent-guides").cloned();
    assert_eq!(set, Some(Setting::Integer(2)));
}

#[test]
fn markdown_drawn_as_it_reads_is_turned_off_and_on_in_one_buffer() {
    let mut s = Server::new();
    s.command(
        "tell",
        "C-t",
        "(message! cx (if (equal? (buffer-setting cx 'markdown-live) #t) \"on\" \"off\"))",
    );
    let toggled = |s: &mut Server| {
        s.run("M-x m a r k d o w n - l i v e - t o g g l e RET");
        s.heard();
        s.run("C-t");
        s.heard()
    };
    // It is on in every buffer until a buffer is told otherwise.
    s.run("C-t");
    assert_eq!(s.heard(), ["on"]);
    assert_eq!(toggled(&mut s), ["off"]);
    assert_eq!(toggled(&mut s), ["on"]);
    // The setting for every buffer is left as it was.
    assert_eq!(
        s.editor.style().setting("markdown-live"),
        Some(&Setting::Bool(true))
    );
}

#[test]
fn line_numbers_are_toggled_between_relative_and_absolute() {
    let mut s = Server::new();
    let numbers = |s: &Server| s.editor.style().setting("line-numbers").cloned();
    let toggled = |s: &mut Server| {
        s.run("M-x t o g g l e - r e l a t i v e - l i n e - n u m b e r s RET");
        s.heard()
    };
    assert_eq!(toggled(&mut s), ["Line numbers relative to the cursor"]);
    assert_eq!(numbers(&s), Some(Setting::Text("relative".into())));
    assert_eq!(toggled(&mut s), ["Line numbers from the top"]);
    assert_eq!(numbers(&s), Some(Setting::Text("absolute".into())));
    // Off, they come back relative.
    s.eval("(set-setting! 'line-numbers \"off\")").unwrap();
    assert_eq!(toggled(&mut s), ["Line numbers relative to the cursor"]);
    assert_eq!(numbers(&s), Some(Setting::Text("relative".into())));
}

/// The popular themes built in: each is there, has every face Vyne Night has, and is
/// drawn with once chosen. Their notices name each one.
const POPULAR: [&str; 28] = [
    "catppuccin-latte",
    "catppuccin-frappe",
    "catppuccin-macchiato",
    "catppuccin-mocha",
    "dracula",
    "alucard",
    "everforest-dark-hard",
    "everforest-light-hard",
    "everforest-dark-medium",
    "everforest-light-medium",
    "everforest-dark-soft",
    "everforest-light-soft",
    "gruvbox-dark",
    "gruvbox-light",
    "kanagawa-wave",
    "kanagawa-dragon",
    "kanagawa-lotus",
    "nord",
    "one-dark",
    "one-light",
    "rose-pine",
    "rose-pine-moon",
    "rose-pine-dawn",
    "solarized-dark",
    "solarized-light",
    "tokyo-night",
    "tokyo-night-storm",
    "tokyo-night-light",
];

#[test]
fn the_built_in_popular_themes_load_and_apply() {
    let mut s = Server::new();
    let night = chosen(&s, DARK_THEME);
    let notices = include_str!("../../../docs/theme-notices.md");
    for name in POPULAR {
        let theme = s
            .editor
            .style()
            .theme(name)
            .expect("a built-in theme")
            .clone();
        assert_eq!(theme.faces.len(), night.faces.len(), "{name}");
        assert!(
            notices.contains(&format!("`{name}`")),
            "{name} has no notice"
        );
        let setting = if theme.dark { DARK_THEME } else { LIGHT_THEME };
        s.eval(&format!("(set-setting! '{setting} '{name})"))
            .unwrap();
        let drawn = chosen(&s, setting);
        assert_eq!(drawn.name, name);
        assert!(drawn.faces["bg"].background.is_some(), "{name}");
    }
}

#[test]
fn a_face_can_have_a_family() {
    let mut s = Server::new();
    s.eval(r#"(define-face "prose" "family" "Times New Roman")"#)
        .unwrap();
    let face = chosen(&s, DARK_THEME).faces["prose"].clone();
    assert_eq!(face.family.as_deref(), Some("Times New Roman"));
    let error = s.eval(r#"(define-face "prose" "family" "")"#).unwrap_err();
    assert!(error.contains("needs a font family"), "{error}");
}
