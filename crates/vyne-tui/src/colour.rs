//! How many colours the terminal has, and the nearest of them to a theme's.

/// What the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// 24-bit colour.
    True,
    /// The 256 of xterm.
    Palette256,
    /// The 16 of the terminal's own palette.
    Ansi16,
    /// None: only bold, reverse and underline, as `NO_COLOR` asks.
    None,
}

impl Depth {
    /// From what the environment says. Detection is unreliable over SSH and in tmux,
    /// so `--colours` overrides it.
    pub fn detect(colorterm: Option<&str>, term: Option<&str>, no_color: bool) -> Self {
        if no_color {
            return Self::None;
        }
        let truecolor = matches!(colorterm, Some("truecolor" | "24bit"));
        match term {
            _ if truecolor => Self::True,
            Some(term) if term.ends_with("-256color") => Self::Palette256,
            Some(term) if term.contains("direct") => Self::True,
            _ => Self::Ansi16,
        }
    }

    /// The depth a `--colours` argument names. `auto` is `None`.
    pub fn named(name: &str) -> Option<Option<Self>> {
        Some(match name {
            "auto" => None,
            "24bit" => Some(Self::True),
            "256" => Some(Self::Palette256),
            "16" => Some(Self::Ansi16),
            "none" => Some(Self::None),
            _ => return None,
        })
    }

    /// The parameters of an SGR sequence that set the text colour (`background`
    /// false) or the colour behind it, or none for no colours.
    pub fn sgr(self, rgb: u32, background: bool) -> Option<String> {
        let (r, g, b) = (
            ((rgb >> 16) & 255) as u8,
            ((rgb >> 8) & 255) as u8,
            (rgb & 255) as u8,
        );
        let base = if background { 48 } else { 38 };
        match self {
            Self::True => Some(format!("{base};2;{r};{g};{b}")),
            Self::Palette256 => Some(format!("{base};5;{}", to_256(r, g, b))),
            Self::Ansi16 => {
                let n = u32::from(to_16(r, g, b));
                let code = match (n < 8, background) {
                    (true, false) => 30 + n,
                    (false, false) => 90 + n - 8,
                    (true, true) => 40 + n,
                    (false, true) => 100 + n - 8,
                };
                Some(code.to_string())
            }
            Self::None => None,
        }
    }
}

/// How far apart two colours look, roughly: the "redmean" weights.
fn distance(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| u32::from(x.abs_diff(y)).pow(2);
    let red = (u32::from(a.0) + u32::from(b.0)) / 2;
    (2 * 256 + red) * d(a.0, b.0) / 256
        + 4 * d(a.1, b.1)
        + (2 * 256 + 255 - red) * d(a.2, b.2) / 256
}

/// The levels of each colour in the 6×6×6 cube.
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The nearest colour of the 256: the cube or the grey ramp.
pub fn to_256(r: u8, g: u8, b: u8) -> u8 {
    let near = |v: u8| (0..6).min_by_key(|&i| v.abs_diff(CUBE[i])).unwrap_or(0);
    let (i, j, k) = (near(r), near(g), near(b));
    let cube = (CUBE[i], CUBE[j], CUBE[k]);
    let cube_index = 16 + 36 * i + 6 * j + k;
    let average = ((u16::from(r) + u16::from(g) + u16::from(b)) / 3) as u8;
    let step = (0..24u8)
        .min_by_key(|&s| average.abs_diff(8 + 10 * s))
        .unwrap_or(0);
    let level = 8 + 10 * step;
    if distance((r, g, b), (level, level, level)) < distance((r, g, b), cube) {
        232 + step
    } else {
        cube_index as u8
    }
}

/// xterm's default colours for the 16 of the terminal's palette.
const ANSI: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

/// The nearest of the 16, which stand for whatever the user's terminal makes them.
pub fn to_16(r: u8, g: u8, b: u8) -> u8 {
    let nearest = (0..16).min_by_key(|&i| distance((r, g, b), ANSI[i]));
    nearest.unwrap_or(0) as u8
}

/// Whether the terminal's background is dark, from `COLORFGBG` (`fg;bg`, the last
/// number being the background's colour of the 16), or dark if it does not say.
pub fn dark_background(colorfgbg: Option<&str>) -> bool {
    let background = colorfgbg.and_then(|said| said.rsplit(';').next());
    match background.and_then(|number| number.parse::<u8>().ok()) {
        Some(number) => number != 7 && number != 15,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_depth_is_read_from_the_environment() {
        let at = |colorterm, term, no_color| Depth::detect(colorterm, term, no_color);
        assert_eq!(at(Some("truecolor"), Some("xterm"), false), Depth::True);
        assert_eq!(at(Some("24bit"), None, false), Depth::True);
        assert_eq!(at(None, Some("xterm-256color"), false), Depth::Palette256);
        assert_eq!(at(None, Some("linux"), false), Depth::Ansi16);
        assert_eq!(at(None, None, false), Depth::Ansi16);
        assert_eq!(at(Some("truecolor"), None, true), Depth::None);
        assert_eq!(Depth::named("256"), Some(Some(Depth::Palette256)));
        assert_eq!(Depth::named("auto"), Some(None));
        assert_eq!(Depth::named("lots"), None);
    }

    #[test]
    fn colours_are_reduced_to_the_nearest() {
        assert_eq!(to_256(0, 0, 0), 16);
        assert_eq!(to_256(255, 255, 255), 231);
        assert_eq!(to_256(255, 0, 0), 196);
        // A grey between the cube's levels is on the ramp.
        assert_eq!(to_256(128, 128, 128), 244);
        assert_eq!(to_16(0, 0, 0), 0);
        assert_eq!(to_16(255, 0, 0), 9);
        assert_eq!(to_16(250, 250, 250), 15);
        assert_eq!(Depth::True.sgr(0x112233, false).unwrap(), "38;2;17;34;51");
        assert_eq!(Depth::Palette256.sgr(0xff0000, true).unwrap(), "48;5;196");
        assert_eq!(Depth::Ansi16.sgr(0xff0000, false).unwrap(), "91");
        assert_eq!(Depth::Ansi16.sgr(0x000000, true).unwrap(), "40");
        assert_eq!(Depth::None.sgr(0xff0000, false), None);
    }

    #[test]
    fn the_background_is_light_only_where_the_terminal_says() {
        assert!(dark_background(None));
        assert!(dark_background(Some("15;0")));
        assert!(!dark_background(Some("0;15")));
        assert!(!dark_background(Some("0;default;7")));
        assert!(dark_background(Some("garbage")));
    }
}
