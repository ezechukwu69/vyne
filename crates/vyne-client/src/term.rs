//! What both clients share in drawing a terminal window: which face a palette colour is,
//! and what a run of cells looks like once the theme has been asked. Faces are named
//! `term-red` and so on; a theme that gives none gets the face the design maps it to
//! (`docs/design/terminal.md`), so every theme works unchanged.

use vyne_protocol::TermRun;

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
                        true => palette.own_background(face).or_else(|| palette.own_foreground(face)),
                        false => palette.own_foreground(face).or_else(|| palette.own_background(face)),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cube_and_the_grey_ramp() {
        assert_eq!(xterm(16), 0x000000);
        assert_eq!(xterm(231), 0xffffff);
        assert_eq!(xterm(232), 0x080808);
    }
}
