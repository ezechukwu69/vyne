//! The themes and settings Vyne ships, which are the owner's design, and what a
//! script may do with them.

mod common;

use std::collections::BTreeMap;

use common::Server;
use vyne_core::{DARK_THEME, Face, LIGHT_THEME, MATCH_FACE, SEARCH_FACE, Setting, Theme};

/// The faces Vyne has that the design does not, each with the design's face whose
/// colour it takes.
const ADDED: [(&str, &str); 3] = [
    (SEARCH_FACE, "merge-theirs"),
    (MATCH_FACE, "merge-ours"),
    ("link", "info"),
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
        "diff-added",
        "diff-removed",
        "diff-added-word",
        "diff-removed-word",
        "merge-ours",
        "merge-base",
        "merge-theirs",
        SEARCH_FACE,
        MATCH_FACE,
    ];
    for (setting, column, name, dark) in [
        (DARK_THEME, 0, "vyne-night", true),
        (LIGHT_THEME, 1, "vyne-day", false),
    ] {
        let theme = chosen(&server, setting);
        assert_eq!((theme.name.as_str(), theme.dark), (name, dark));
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
            assert_eq!(face.bold, face_name == "mention", "{face_name}");
            // What colour alone must not be all that tells.
            let underlined =
                face_name.ends_with("-word") || face_name == SEARCH_FACE || face_name == "link";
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
        (&written, &plain, 4.5, [4.62, 5.04]),
        (&["text"], &["selection"], 4.5, [7.09, 11.79]),
        (&written, &marked, 3.0, [3.23, 4.63]),
        (&written, &strong, 3.0, [3.16, 3.44]),
        (&["mention"], &plain, 4.5, [7.27, 7.12]),
        (&["subtle", "cursor"], &["bg"], 3.0, [4.03, 3.88]),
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
        ("line-height", 20),
        ("spacing", 4),
        ("border-width", 1),
        ("popup-radius", 6),
        ("status-line-height", 24),
        ("message-area-height", 20),
        ("menu-row-height", 22),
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
    assert_eq!(
        theme.faces,
        BTreeMap::from([("text".to_owned(), text), ("bg".to_owned(), bg)])
    );
    let setting = |s: &Server, name: &str| s.editor.style().setting(name).cloned();
    assert_eq!(setting(&s, "font-size"), Some(Setting::Integer(18)));
    assert_eq!(setting(&s, "gutter-columns"), Some(Setting::Integer(4)));
    // Scheme reads what is in force.
    s.command(
        "tell",
        "C-t",
        r#"(message! cx (string-append (setting "theme-light") " "
                                     (number->string (setting "font-size"))))"#,
    );
    s.run("C-t");
    assert_eq!(s.heard(), ["mine 18"]);

    // Replacing a theme replaces all of it.
    s.eval(r#"(define-theme "mine" "dark" (list))"#).unwrap();
    let theme = chosen(&s, LIGHT_THEME);
    assert!(theme.dark && theme.faces.is_empty());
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
    // Two themes are there already, and replacing one is not another.
    let more = |from: usize, to: usize| {
        (from..to)
            .map(|n| format!(r#"(define-theme "t{n}" "dark" (list))"#))
            .collect::<String>()
    };
    s.eval(&more(0, 98)).unwrap();
    s.eval(&more(0, 1)).unwrap();
    let error = s.eval(&more(98, 99)).unwrap_err();
    assert!(error.contains("100 themes"), "{error}");

    let many: String = (0..1000)
        .map(|n| format!(r#"(define-setting "s{n}" 1)"#))
        .collect();
    let error = s.eval(&many).unwrap_err();
    assert!(error.contains("1000 settings"), "{error}");
    s.eval(r#"(define-setting "s0" 2) (set-setting! "font-size" 15)"#)
        .unwrap();
}
