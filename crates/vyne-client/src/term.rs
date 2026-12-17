//! What both clients share in drawing a terminal window: which face a palette colour is,
//! and what a run of cells looks like once the theme has been asked. Faces are named
//! `term-red` and so on; a theme that gives none gets the face the design maps it to
//! (`docs/design/terminal.md`), so every theme works unchanged.

use vyne_protocol::{TermRun, TermScreen};

use crate::look::Palette;

/// The name a client declares to be sent terminal screens.
pub const CAPABILITY: &str = "terminal";

/// The face of palette colour 0 to 15, and the face a theme is asked instead.
const FACES: [(&str, &str); 16] = [
    ("term-black", "surface"),
    ("term-red", "error"),
    ("term-green", "success"),
    ("term-yellow", "warning"),
    ("term-blue", "info"),
    ("term-magenta", "keyword"),
    ("term-cyan", "type"),
    ("term-white", "muted"),
    ("term-bright-black", "subtle"),
    ("term-bright-red", "error"),
    ("term-bright-green", "success"),
    ("term-bright-yellow", "warning"),
    ("term-bright-blue", "info"),
    ("term-bright-magenta", "keyword"),
    ("term-bright-cyan", "type"),
    ("term-bright-white", "text"),
];

/// A run's colours and marks, ready to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looks {
    pub foreground: u32,
    /// None where the window's own background shows.
    pub background: Option<u32>,
    pub bold: bool,
    pub faint: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub hidden: bool,
}

/// The colour of an entry of the 256-colour palette beyond the first 16.
#[must_use]
pub fn xterm(index: u8) -> u32 {
    match index {
        16..=231 => {
            let n = u32::from(index) - 16;
            let level = |c: u32| if c == 0 { 0 } else { 55 + c * 40 };
            level(n / 36) << 16 | level(n / 6 % 6) << 8 | level(n % 6)
        }
        232..=255 => {
            let v = 8 + (u32::from(index) - 232) * 10;
            v << 16 | v << 8 | v
        }
        _ => 0,
    }
}

fn colour(palette: &Palette<'_>, packed: u32, background: bool) -> Option<u32> {
    let value = packed & 0xff_ffff;
    match packed >> 24 {
        1 => {
            let index = (value & 0xff) as u8;
            match FACES.get(usize::from(index)) {
                Some(&(own, other)) => {
                    let get = |face: &str| match background {
                        true => palette
                            .own_background(face)
                            .or_else(|| palette.own_foreground(face)),
                        false => palette
                            .own_foreground(face)
                            .or_else(|| palette.own_background(face)),
                    };
                    get(own).or_else(|| get(other))
                }
                None => Some(xterm(index)),
            }
        }
        2 => Some(value),
        _ => None,
    }
}

/// How a run is drawn by this theme: the default colours are the faces
/// `term-foreground` and `term-background`, then `text` and none.
#[must_use]
pub fn looks(palette: &Palette<'_>, run: &TermRun) -> Looks {
    let text = palette
        .own_foreground("term-foreground")
        .unwrap_or_else(|| palette.text());
    let behind = palette.own_background("term-background");
    let mut foreground = colour(palette, run.fg, false).unwrap_or(text);
    let mut background = colour(palette, run.bg, true).or(behind);
    if run.attrs & 32 != 0 {
        // Swapped, so that it shows without colour: the other side is the default.
        let was = background.unwrap_or_else(|| palette.base());
        background = Some(foreground);
        foreground = was;
    }
    Looks {
        foreground,
        background,
        bold: run.attrs & 1 != 0,
        faint: run.attrs & 2 != 0,
        italic: run.attrs & 4 != 0,
        underline: run.attrs & 8 != 0,
        strike: run.attrs & 16 != 0,
        hidden: run.attrs & 64 != 0,
    }
}

/// A piece of a run, and whether it is part of a web address.
pub struct Piece {
    pub run: TermRun,
    pub link: bool,
}

/// The screen as to be drawn once the line saying the program ended is made room for:
/// the first row goes, the rest move up one, and the line goes in the last row. The
/// number is how many rows the runs move up.
#[must_use]
pub fn lifted(screen: &TermScreen) -> usize {
    usize::from(screen.ended.is_some() && screen.rows > 1)
}

/// What a terminal says of its view in a label, if it has something to: copy mode,
/// or how far back the view is scrolled.
#[must_use]
pub fn state(screen: &TermScreen) -> Option<String> {
    match (screen.copy, screen.offset) {
        (Some(_), 0) => Some("⏸ copy".to_owned()),
        (Some(_), back) => Some(format!("⏸ copy ⇧ {back}")),
        (None, 0) => None,
        (None, back) => Some(format!("⇧ {back}")),
    }
}

/// The cells of a row that copy mode has selected, from the first to past the last.
#[must_use]
pub fn selected(screen: &TermScreen, row: u16) -> Option<(u16, u16)> {
    let copy = screen.copy?;
    let (col, at) = copy.mark?;
    let (cursor, here) = (copy.cursor, i32::from(row));
    // The start is the end that comes first in the text.
    let (a, b) = if (i32::from(cursor.1), cursor.0) < (at, col) {
        ((i32::from(cursor.1), cursor.0), (at, col))
    } else {
        ((at, col), (i32::from(cursor.1), cursor.0))
    };
    if !(a.0..=b.0).contains(&here) {
        return None;
    }
    if copy.lines {
        return Some((0, screen.cols));
    }
    let from = if here == a.0 { a.1 } else { 0 };
    let to = if here == b.0 { b.1 + 1 } else { screen.cols };
    Some((from, to.min(screen.cols)))
}

/// The runs, cut where a web address begins and ends. One cell is taken to be one
/// character.
#[must_use]
pub fn pieces(screen: &TermScreen) -> Vec<Piece> {
    let mut out = Vec::new();
    for run in &screen.runs {
        let chars: Vec<char> = run.text.chars().collect();
        let (from, to) = (usize::from(run.col), usize::from(run.col) + chars.len());
        let mut cuts = vec![from, to];
        for link in screen.links.iter().filter(|link| link.row == run.row) {
            let (a, b) = (
                usize::from(link.col),
                usize::from(link.col) + usize::from(link.len),
            );
            cuts.extend([a, b].into_iter().filter(|cut| (from..=to).contains(cut)));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let link = screen.links.iter().any(|link| {
                link.row == run.row
                    && usize::from(link.col) <= a
                    && b <= usize::from(link.col) + usize::from(link.len)
            });
            out.push(Piece {
                run: TermRun {
                    col: a as u16,
                    text: chars[a - from..b - from].iter().collect(),
                    ..run.clone()
                },
                link,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_cut_at_a_link_and_the_view_says_where_it_is() {
        let run = TermRun {
            row: 0,
            col: 0,
            text: "see http://a.b now".to_owned(),
            fg: 0,
            bg: 0,
            attrs: 0,
        };
        let screen = TermScreen {
            cols: 20,
            rows: 2,
            revision: 0,
            runs: vec![run],
            cursor: None,
            shape: 0,
            title: String::new(),
            mouse: 0,
            history: 5,
            ended: None,
            failed: false,
            offset: 3,
            copy: Some(vyne_protocol::TermCopy {
                cursor: (5, 3),
                mark: Some((2, 1)),
                lines: false,
            }),
            keyboard: 0,
            links: vec![vyne_protocol::TermLink {
                row: 0,
                col: 4,
                len: 10,
                url: "http://a.b".to_owned(),
            }],
        };
        let parts: Vec<(String, bool)> = pieces(&screen)
            .into_iter()
            .map(|p| (p.run.text, p.link))
            .collect();
        assert_eq!(
            parts,
            [
                ("see ".to_owned(), false),
                ("http://a.b".to_owned(), true),
                (" now".to_owned(), false)
            ]
        );
        assert_eq!(state(&screen).as_deref(), Some("⏸ copy ⇧ 3"));
        // From the mark to the cursor, which is further down: the first row from its
        // column on, the last up to the cursor's column, and nothing outside them.
        assert_eq!(selected(&screen, 1), Some((2, 20)));
        assert_eq!(selected(&screen, 2), Some((0, 20)));
        assert_eq!(selected(&screen, 3), Some((0, 6)));
        assert_eq!((selected(&screen, 0), selected(&screen, 4)), (None, None));
    }

    #[test]
    fn the_cube_and_the_grey_ramp() {
        assert_eq!(xterm(16), 0x000000);
        assert_eq!(xterm(231), 0xffffff);
        assert_eq!(xterm(232), 0x080808);
    }
}
