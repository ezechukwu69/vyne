//! What the mouse does, as plain state: a click chooses, a right-click opens a menu of
//! what the keys do there, and a dropped card moves as `H`, `J`, `K` and `L` move it.
//! Every one of these ends in the same keys or the same command as the keyboard's.

use board_core::{CardId, ProjectId, Section, Status};
use serde_json::json;

use super::{Input, Key, Menu, Mode, State, Target, Then, WorkTab};
use crate::model::{Column, LANES, Move, focused_column, moved};

/// The keys of the detail panel, which act on the card it shows.
const PANEL_KEYS: [&str; 9] = ["r", "a", "A", "c", "t", "u", "y", "i", "p"];

impl State {
    /// Moves a card by a key: up or down its column and on across lanes, or into or out of
    /// the drafts.
    pub(super) fn carry(&mut self, card: CardId, to: Move) {
        match moved(&self.layout(), card, to) {
            Some((lane, draft, before)) => self.move_card(card, lane, draft, before),
            None if matches!(to, Move::Left | Move::Right) => {
                self.message =
                    "only a queued card goes to the drafts, and only a draft out of them"
                        .to_owned();
            }
            None => {}
        }
    }

    /// The one way a card moves, by key or by drop: `board.move_card`.
    pub(super) fn move_card(
        &mut self,
        card: CardId,
        lane: usize,
        draft: bool,
        before: Option<CardId>,
    ) {
        let Some(stage) = LANES.get(lane).copied() else {
            return;
        };
        let done = match (draft, self.snapshot.card(card).map(|c| c.status)) {
            (false, Some(Status::Draft)) => "promoted: in the queue for an agent",
            (true, Some(status)) if status != Status::Draft => "back among the drafts",
            _ => "moved",
        };
        self.call(
            "board.move_card",
            json!({ "card_id": card, "stage": stage, "draft": draft, "before": before }),
            done,
        );
    }

    /// A card dropped on column `col` of lane `lane`, just before card `before` (none: at
    /// the column's end). Drafts and Queued take any card that can move; another column
    /// takes only its own cards, to reorder them, as a card's column is its status.
    pub fn drop_card(&mut self, card: CardId, lane: usize, col: usize, before: Option<CardId>) {
        let Some((_, from)) = focused_column(&self.layout(), Some(card)) else {
            return;
        };
        self.focus = Some(card);
        let drafts = Column::Drafts.index();
        if col != drafts && col != Column::Queued.index() && col != from {
            self.message = format!(
                "a card's column is its status: drop it in Drafts or Queued, not {}",
                Column::ALL[col].label()
            );
            return;
        }
        if before == Some(card) {
            return;
        }
        self.move_card(card, lane, col == drafts, before);
    }

    /// `n`: a new draft in the lane of the focused card (Plan without one), of the project
    /// being shown.
    pub(super) fn new_draft(&mut self) {
        let lane = focused_column(&self.layout(), self.focus).map(|(lane, _)| lane);
        if self.draft_project().is_none() {
            self.message = "choose a project first (C-x p p), so the draft has one".to_owned();
            return;
        }
        let stage = lane.and_then(|l| LANES.get(l).copied()).unwrap_or(LANES[0]);
        self.mode = Mode::Typing(Target::NewDraft(stage), Input::default());
    }

    /// The project a new draft goes in: the one shown, else the focused card's. Never a
    /// guess, so that no project gets another's card.
    pub(super) fn draft_project(&self) -> Option<ProjectId> {
        self.project
            .clone()
            .or_else(|| self.focused_card().map(|c| c.project.clone()))
    }

    /// A key pressed from the right-click menu, on `card` if it was a card's.
    pub(super) fn press_on(&mut self, card: Option<CardId>, key: &str) {
        if let Some(card) = card {
            self.focus = Some(card);
            let shown = self.panel.as_ref().is_some_and(|p| p.card == card);
            if PANEL_KEYS.contains(&key) && !shown {
                self.open_panel(card);
            }
            // The answer box waits for no detail: the engine says if nothing is asked.
            if key == "i" {
                self.mode = Mode::Typing(Target::Answer, Input::default());
                return;
            }
        }
        self.key(&Key::new(key));
    }

    /// What the keys do on this screen, or on `card`, as (label, key) for the menu.
    pub fn actions(&self, card: Option<CardId>) -> Vec<(&'static str, &'static str)> {
        if let Some(card) = card.and_then(|id| self.snapshot.card(id)) {
            let mut all = vec![("Open", "enter")];
            match card.status {
                Status::Draft => all.push(("Promote to the queue", "L")),
                Status::Queued | Status::Assigned => all.push(("Back to the drafts", "H")),
                _ => {}
            }
            all.extend([
                ("Put in plan, build or test", "p"),
                ("Attach a picture, file, text or link", "A"),
                ("Move up", "K"),
                ("Move down", "J"),
            ]);
            if card.status == Status::NeedsYou {
                all.push(("Answer", "i"));
                all.push(("Approve the proposed agent", "y"));
            }
            if card.status == Status::Failed {
                all.push(("Retry", "r"));
            }
            all.push(("Give to an agent", "a"));
            if card.claim.is_some() {
                all.push(("Agent's terminal", "t"));
            }
            if !matches!(card.status, Status::Completed | Status::Failed) {
                all.push(("Cancel (choose twice)", "c"));
            }
            all.extend([("Turn into a rule", "u"), ("New draft here", "n")]);
            return all;
        }
        let mut all = match self.screen {
            Section::Workflow => vec![
                ("New draft", "n"),
                ("Filter", "/"),
                ("Fold the lane", "z"),
                ("Close the panel", "q"),
            ],
            Section::Projects => vec![("Open", "enter"), ("Add a project", "a"), ("Forget", "x")],
            Section::Agents => vec![
                ("Connect", "c"),
                ("Disconnect", "d"),
                ("Agent's terminal", "t"),
                ("Detect again", "g"),
            ],
            Section::Knowledge => vec![
                ("Search", "/"),
                ("Show the text", "enter"),
                ("Export as Markdown", "e"),
                ("Export as JSON", "E"),
            ],
            Section::Settings => vec![("Change", "enter"), ("Remove the remote or key", "x")],
            Section::Rules => vec![
                ("Previous tab", "["),
                ("Next tab", "]"),
                ("New rule", "n"),
                ("Accept", "a"),
                ("Reject", "r"),
                ("Turn off", "d"),
                ("Move up", "K"),
                ("Move down", "J"),
                ("Preview", "p"),
                ("Coverage", "c"),
                ("Export", "E"),
                ("Import", "I"),
            ],
            Section::Deliverables => {
                let mut tab = vec![("Previous tab", "["), ("Next tab", "]")];
                tab.extend(match self.work.tab {
                    WorkTab::Deliverables => vec![("New", "n"), ("Edit", "e"), ("Remove", "x")],
                    WorkTab::Plans => {
                        vec![
                            ("Pick the item", "space"),
                            ("Approve", "a"),
                            ("Reject", "r"),
                        ]
                    }
                    WorkTab::Import => vec![
                        ("Scan", "s"),
                        ("Accept", "a"),
                        ("Reject", "x"),
                        ("Mark", "space"),
                        ("Merge the marked", "m"),
                        ("Split", "S"),
                        ("Accept above the threshold", "A"),
                    ],
                });
                tab
            }
        };
        all.push(if self.snapshot.paused {
            ("Resume sync", "P")
        } else {
            ("Pause sync", "P")
        });
        all
    }

    /// The right-click menu: what the keys do on `card`, or on this screen.
    pub fn context_menu(&mut self, card: Option<CardId>) {
        let keys: Vec<(String, String)> = self
            .actions(card)
            .into_iter()
            .map(|(label, key)| (label.to_owned(), key.to_owned()))
            .collect();
        let title = match card.and_then(|id| self.snapshot.card(id)) {
            Some(card) => card.title.clone(),
            None => self.screen.label().to_owned(),
        };
        self.mode = Mode::Menu(Menu {
            title,
            items: keys.iter().map(|(label, _)| label.clone()).collect(),
            filter: String::new(),
            selected: 0,
            then: Then::Press(card, keys),
        });
    }

    /// A click on row `at` of a list screen, or of the form being filled.
    pub fn point(&mut self, at: usize) {
        match (self.screen, &mut self.rules.editor, &mut self.work.editor) {
            (Section::Rules, Some(editor), _) => editor.at = at,
            (Section::Deliverables, _, Some(editor)) => editor.at = at,
            _ => self.list = at,
        }
    }

    /// A click on row `row` of the open menu: it is chosen.
    pub fn choose_row(&mut self, row: usize) {
        if let Mode::Menu(menu) = &mut self.mode {
            menu.selected = row;
            self.key(&Key::new("enter"));
        }
    }

    /// A project chosen, by a click in the sidebar or from the menu; none is all projects.
    pub fn pick_project(&mut self, project: Option<ProjectId>) {
        self.project = project;
        self.focus = None;
        self.mend_focus();
        // The next poll fetches all again: the import settings are the project's own.
        self.tick = self.tick.next_multiple_of(5).saturating_sub(1);
    }

    /// A click on a lane's title folds it, or unfolds it.
    pub fn fold(&mut self, lane: usize) {
        if let Some(folded) = self.folded.get_mut(lane) {
            *folded = !*folded;
            self.mend_focus_after_fold();
        }
    }

    /// A click on a card: it has the focus, and the panel follows if it is open.
    pub fn click_card(&mut self, card: CardId) {
        self.focus = Some(card);
        self.sync_panel();
    }
}
