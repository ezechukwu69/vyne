//! Attachments: what the user gives a card or a draft for its agent to read. `A` (or the
//! right-click menu) offers a picture or file, a piece of text, or a link; files may also
//! be dropped on the card or its panel. The engine keeps them, in the card's project.

use std::path::PathBuf;

use board_core::{AttachmentId, CardId};
use serde_json::json;

use super::{Input, Job, Menu, Mode, State, Target, Then};

/// The attach menu's items, in order.
pub(super) const ATTACH_ITEMS: [&str; 3] = ["A picture or file…", "A piece of text", "A link"];

impl State {
    /// `A`: the menu of what can be attached to `card`.
    pub(super) fn attach_menu(&mut self, card: CardId) {
        self.mode = Mode::Menu(Menu {
            title: "Attach to the card".to_owned(),
            items: ATTACH_ITEMS.iter().map(|s| (*s).to_owned()).collect(),
            filter: String::new(),
            selected: 0,
            then: Then::Attach(card),
        });
    }

    /// An item of the attach menu chosen.
    pub(super) fn attach_chosen(&mut self, card: CardId, item: &str) {
        match ATTACH_ITEMS.iter().position(|s| *s == item) {
            Some(0) => self.jobs.push(Job::PickFiles(card)),
            Some(1) => self.mode = Mode::Typing(Target::AttachText(card), Input::default()),
            Some(2) => self.mode = Mode::Typing(Target::AttachLink(card), Input::default()),
            _ => {}
        }
    }

    /// Files dropped on a card or chosen in the picker: each is attached, as a picture
    /// where it is one.
    pub fn attach_paths(&mut self, card: CardId, paths: &[PathBuf]) {
        for path in paths {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            self.call(
                "board.attach",
                json!({ "card_id": card, "path": path }),
                format!("{name} attached"),
            );
        }
    }

    /// A line typed for the attach menu: a text, or a link.
    pub(super) fn attach_typed(&mut self, target: Target, text: &str) {
        let (card, key, what) = match target {
            Target::AttachText(card) => (card, "text", "text"),
            Target::AttachLink(card) => (card, "url", "link"),
            _ => return,
        };
        if text.is_empty() {
            self.message = format!("nothing typed: no {what} attached");
            return;
        }
        self.call(
            "board.attach",
            json!({ "card_id": card, key: text }),
            format!("{what} attached"),
        );
    }

    /// The remove button of an attachment.
    pub fn detach(&mut self, id: AttachmentId) {
        self.call(
            "board.detach",
            json!({ "attachment_id": id }),
            "attachment removed",
        );
    }
}
