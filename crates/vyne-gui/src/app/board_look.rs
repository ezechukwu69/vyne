//! The Board's look, from the same `Style` the editor windows draw with: the interface
//! font and sizes, and the theme's faces for either appearance. `board-ui` takes nothing
//! from Vyne's crates, so this process reads the style and hands it over.

use std::collections::HashSet;

use gpui::App;
use vyne_client::look::{PLATFORM_FONT, Palette};
use vyne_protocol::Style;

use super::installed;

/// Has the Board's windows and panels draw with `style`, as it is now.
pub(super) fn follow(cx: &mut App, style: &Style, dark: Option<bool>, fonts: &HashSet<String>) {
    board_ui::set_look(cx, look(style, dark, fonts));
}

fn look(style: &Style, dark: Option<bool>, fonts: &HashSet<String>) -> board_ui::Look {
    let metrics = Palette::new(style, true).metrics();
    let mut font = metrics.interface_font;
    if !installed(fonts, &font) {
        font = PLATFORM_FONT.to_owned();
    }
    board_ui::Look {
        font,
        size: metrics.interface_size,
        line: metrics.line_height,
        font_size: metrics.font_size,
        night: faces(Palette::new(style, true), board_ui::NIGHT),
        day: faces(Palette::new(style, false), board_ui::DAY),
        dark,
    }
}

/// The Board's faces from a theme's, each the design's own where the theme gives none
/// (so a theme not yet sent draws as Night or Day, not as black and white).
fn faces(theme: Palette<'_>, design: board_ui::Palette) -> board_ui::Palette {
    let fore = |face: &str, otherwise: u32| theme.own_foreground(face).unwrap_or(otherwise);
    let back = |face: &str, otherwise: u32| theme.own_background(face).unwrap_or(otherwise);
    board_ui::Palette {
        bg: back("bg", design.bg),
        surface: back("surface", design.surface),
        raised: back("raised", design.raised),
        menu_selected: back("menu-selected", back("selection", design.menu_selected)),
        border: fore("border", design.border),
        text: fore("text", design.text),
        muted: fore("muted", design.muted),
        subtle: fore("subtle", design.subtle),
        accent: fore("accent", design.accent),
        key: fore("key", fore("number", design.key)),
        error: fore("error", fore("diagnostic-error", design.error)),
        warning: fore("warning", design.warning),
        info: fore("info", design.info),
        success: fore("success", fore("git-added", design.success)),
        keyword: fore("keyword", design.keyword),
        kind: fore("type", design.kind),
        diff_added: back("diff-added", design.diff_added),
        diff_removed: back("diff-removed", design.diff_removed),
        ..design
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use vyne_protocol::{Face, Theme, Value};

    use super::*;

    #[test]
    fn the_board_takes_the_interface_font_sizes_and_faces_of_the_style() {
        let face = |foreground, background| Face {
            foreground,
            background,
            ..Face::default()
        };
        let style = Style {
            dark: Some(Theme {
                name: "t".to_owned(),
                faces: BTreeMap::from([
                    ("bg".to_owned(), face(None, Some(0x10_1010))),
                    ("accent".to_owned(), face(Some(0x00_ff00), None)),
                ]),
            }),
            light: None,
            settings: BTreeMap::from([
                ("font-size".to_owned(), Value::Integer(20)),
                ("line-height".to_owned(), Value::Integer(30)),
                (
                    "interface-font-family".to_owned(),
                    Value::Text("Menlo".to_owned()),
                ),
            ]),
        };
        let fonts = HashSet::from(["menlo".to_owned()]);
        let found = look(&style, None, &fonts);
        assert_eq!(found.font, "Menlo");
        assert_eq!((found.size, found.line, found.font_size), (20., 30., 20.));
        assert_eq!(found.night.bg, 0x10_1010);
        assert_eq!(found.night.accent, 0x00_ff00);
        // What the theme leaves out is the design's.
        assert_eq!(found.night.text, board_ui::NIGHT.text);
        // A font that is not installed is the system's.
        assert_eq!(look(&style, None, &HashSet::new()).font, PLATFORM_FONT);
    }
}
