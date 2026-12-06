//! What the window shows, as plain data: the engine's answers, the lanes and columns
//! they fall into, and how focus moves between cards. No GPUI and no IO, so all of it is
//! tested without a window.

use std::collections::BTreeMap;

use board_core::{
    Card, CardId, Changes, Knowledge, Origin, ProjectId, ProjectInfo, Question, Remote, Session,
    Stage, Status, Step, overlapping,
};
use serde_json::Value;

/// The lanes, top to bottom.
pub const LANES: [Stage; 3] = [Stage::Plan, Stage::Build, Stage::Test];

pub fn lane_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Plan => "PLAN",
        Stage::Build => "BUILD",
        Stage::Test => "TEST",
    }
}

/// The columns of a lane, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    /// Cards not yet ready: no agent sees them until promoted.
    Drafts,
    Queued,
    Waiting,
    Ongoing,
    NeedsYou,
    Completed,
    Failed,
}

impl Column {
    pub const ALL: [Column; COLUMNS] = [
        Column::Drafts,
        Column::Queued,
        Column::Waiting,
        Column::Ongoing,
        Column::NeedsYou,
        Column::Completed,
        Column::Failed,
    ];

    /// The column of a card's status. An assigned card waits in the queue for its agent
    /// to claim it; only one with no live agent shows as waiting for one.
    pub fn of(status: Status) -> Column {
        match status {
            Status::Draft => Column::Drafts,
            Status::Queued | Status::Assigned => Column::Queued,
            Status::WaitingForAgent => Column::Waiting,
            Status::Claimed => Column::Ongoing,
            Status::NeedsYou => Column::NeedsYou,
            Status::Completed => Column::Completed,
            Status::Failed => Column::Failed,
        }
    }

    pub fn index(self) -> usize {
        Column::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }

    pub fn label(self) -> &'static str {
        match self {
            Column::Drafts => "Drafts",
            Column::Queued => "Queued",
            Column::Waiting => "Waiting for agent",
            Column::Ongoing => "Ongoing",
            Column::NeedsYou => "Needs you",
            Column::Completed => "Completed",
            Column::Failed => "Failed",
        }
    }

    /// A symbol and a word as well as a face, so colour is never the only signal.
    pub fn symbol(self) -> &'static str {
        match self {
            Column::Drafts => "✎",
            Column::Queued => "○",
            Column::Waiting => "◌",
            Column::Ongoing => "⟳",
            Column::NeedsYou => "?",
            Column::Completed => "✓",
            Column::Failed => "✖",
        }
    }

    /// Completed and Failed show only a count until focus is in them.
    pub fn collapses(self) -> bool {
        matches!(self, Column::Completed | Column::Failed)
    }
}

/// Everything the engine said at one poll.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub cards: Vec<Card>,
    pub sessions: Vec<Session>,
    pub projects: Vec<ProjectInfo>,
    pub remotes: Vec<Remote>,
    pub settings: BTreeMap<String, String>,
    pub paused: bool,
    pub orchestrator: board_core::OrchestratorSettings,
    pub import: crate::views::ImportSettings,
}

impl Snapshot {
    /// Reads the engine's answers to `board.cards`, `board.sessions`, `board.projects`,
    /// `board.remotes` and `board.settings`.
    pub fn parse(
        cards: &Value,
        sessions: &Value,
        projects: &Value,
        remotes: &Value,
        settings: &Value,
    ) -> Result<Self, String> {
        fn list<T: serde::de::DeserializeOwned>(
            value: &Value,
            key: &str,
        ) -> Result<Vec<T>, String> {
            serde_json::from_value(value[key].clone()).map_err(|e| format!("{key}: {e}"))
        }
        let settings: BTreeMap<String, String> = settings
            .as_object()
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            cards: list(cards, "cards")?,
            sessions: list(sessions, "sessions")?,
            projects: list(projects, "projects")?,
            remotes: list(remotes, "remotes")?,
            paused: settings.get("paused").is_some_and(|v| v == "true"),
            settings,
            orchestrator: board_core::OrchestratorSettings::default(),
            import: crate::views::ImportSettings::default(),
        })
    }

    pub fn card(&self, id: CardId) -> Option<&Card> {
        self.cards.iter().find(|card| card.id == id)
    }

    pub fn session(&self, id: board_core::SessionId) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
    }

    pub fn needs_you(&self, project: Option<&ProjectId>) -> usize {
        self.cards
            .iter()
            .filter(|c| c.status == Status::NeedsYou && project.is_none_or(|p| &c.project == p))
            .count()
    }

    pub fn flag(&self, key: &str) -> bool {
        self.settings.get(key).is_some_and(|v| v == "true")
    }
}

/// The card detail: the card's steps and questions.
#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub steps: Vec<Step>,
    pub questions: Vec<Question>,
    /// What the deliverable's branch changed, if the card has one and its repository reads.
    pub worktree: Option<Changes>,
    /// Why the card has its agent: a user's pick, a rule, or the orchestrator.
    pub assignment: Option<board_core::Assignment>,
    /// What the user attached to the card, for its agent.
    pub attachments: Vec<board_core::Attachment>,
    /// Where its agent starts: the card's host, else its deliverable's, else the Agents run
    /// on setting; empty for this machine, none when the engine did not say.
    pub runs_on: Option<String>,
}

impl Detail {
    pub fn parse(value: &Value) -> Result<Self, String> {
        let part = |key: &str| value[key].clone();
        Ok(Self {
            steps: serde_json::from_value(part("steps")).map_err(|e| format!("steps: {e}"))?,
            questions: serde_json::from_value(part("questions"))
                .map_err(|e| format!("questions: {e}"))?,
            worktree: serde_json::from_value(part("worktree"))
                .map_err(|e| format!("worktree: {e}"))?,
            assignment: serde_json::from_value(part("assignment")).unwrap_or(None),
            attachments: serde_json::from_value(part("attachments")).unwrap_or_default(),
            runs_on: value["runs_on"].as_str().map(str::to_owned),
        })
    }

    /// The question the user has yet to answer.
    pub fn open_question(&self) -> Option<&Question> {
        self.questions.iter().rev().find(|q| q.answer.is_none())
    }
}

pub fn parse_knowledge(value: &Value) -> Result<Vec<Knowledge>, String> {
    serde_json::from_value(value["knowledge"].clone()).map_err(|e| format!("knowledge: {e}"))
}

/// How many columns a lane has.
pub const COLUMNS: usize = 7;

/// Card ids by lane and column, in the order the board draws them.
pub type Layout = [[Vec<CardId>; COLUMNS]; 3];

/// Sorts the cards of a project (all, if none) into lanes and columns, keeping those whose
/// title or agent holds `filter`.
pub fn layout(cards: &[Card], project: Option<&ProjectId>, filter: &str) -> Layout {
    let filter = filter.trim().to_lowercase();
    let mut found: Layout = Default::default();
    // In the engine's order, which is the one the user gave them.
    for card in cards {
        let wanted = project.is_none_or(|p| &card.project == p)
            && (filter.is_empty()
                || card.title.to_lowercase().contains(&filter)
                || card
                    .assignee
                    .as_deref()
                    .is_some_and(|a| a.to_lowercase().contains(&filter)));
        if wanted {
            let lane = LANES.iter().position(|s| *s == card.stage).unwrap_or(0);
            found[lane][Column::of(card.status).index()].push(card.id);
        }
    }
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
}

/// Where focus goes from `at` (the first card if it is nowhere on the board). Left and
/// right pass over empty columns, up and down go on into the lane above or below (to its
/// nearest column with cards), and a folded lane is passed over. With nowhere to go, focus stays.
pub fn step(layout: &Layout, folded: &[bool; 3], at: Option<CardId>, to: Move) -> Option<CardId> {
    let position = at.and_then(|id| {
        (0..3).find_map(|lane| {
            (0..COLUMNS).find_map(|col| {
                layout[lane][col]
                    .iter()
                    .position(|c| *c == id)
                    .map(|row| (lane, col, row))
            })
        })
    });
    let Some((lane, col, row)) = position else {
        return (0..3)
            .filter(|lane| !folded[*lane])
            .find_map(|lane| layout[lane].iter().find_map(|cards| cards.first().copied()));
    };
    let pick = |lane: usize, col: usize, row: usize| {
        let cards = &layout[lane][col];
        cards.get(row.min(cards.len().saturating_sub(1))).copied()
    };
    let moved = match to {
        Move::Left => (0..col)
            .rev()
            .find(|c| !layout[lane][*c].is_empty())
            .and_then(|c| pick(lane, c, row)),
        Move::Right => (col + 1..COLUMNS)
            .find(|c| !layout[lane][*c].is_empty())
            .and_then(|c| pick(lane, c, row)),
        Move::Up if row > 0 => pick(lane, col, row - 1),
        Move::Down if row + 1 < layout[lane][col].len() => pick(lane, col, row + 1),
        Move::Up => (0..lane)
            .rev()
            .filter(|l| !folded[*l])
            .find_map(|l| nearest(layout, l, col).and_then(|c| layout[l][c].last().copied())),
        Move::Down => (lane + 1..3)
            .filter(|l| !folded[*l])
            .find_map(|l| nearest(layout, l, col).and_then(|c| layout[l][c].first().copied())),
    };
    moved.or(at)
}

/// Where a key moves a card: `K` and `J` up and down its column, and on into the lane
/// above or below at its edge; `H` into the drafts from the queue, `L` out of them. The
/// answer is the lane, whether it is a draft, and the card it goes before (none: last).
pub fn moved(layout: &Layout, card: CardId, to: Move) -> Option<(usize, bool, Option<CardId>)> {
    let (lane, col) = focused_column(layout, Some(card))?;
    let cards = &layout[lane][col];
    let row = cards.iter().position(|c| *c == card)?;
    let draft = col == Column::Drafts.index();
    match to {
        Move::Up if row > 0 => Some((lane, draft, Some(cards[row - 1]))),
        Move::Up if lane > 0 => Some((lane - 1, draft, None)),
        Move::Down if row + 1 < cards.len() => Some((lane, draft, cards.get(row + 2).copied())),
        Move::Down if lane < 2 => Some((lane + 1, draft, layout[lane + 1][col].first().copied())),
        Move::Left if col == Column::Queued.index() => Some((lane, true, None)),
        Move::Right if draft => Some((lane, false, None)),
        _ => None,
    }
}

/// The column of `lane` with cards that is nearest to `col`, the left one if two are.
fn nearest(layout: &Layout, lane: usize, col: usize) -> Option<usize> {
    (0..COLUMNS)
        .filter(|c| !layout[lane][*c].is_empty())
        .min_by_key(|c| (c.abs_diff(col), *c))
}

/// The column that has focus: Completed and Failed open while it is in them.
pub fn focused_column(layout: &Layout, at: Option<CardId>) -> Option<(usize, usize)> {
    let at = at?;
    (0..3).find_map(|lane| {
        (0..COLUMNS).find_map(|col| layout[lane][col].contains(&at).then_some((lane, col)))
    })
}

/// How long ago, in the board's short words.
pub fn ago(now_ms: u64, then_ms: u64) -> String {
    let seconds = now_ms.saturating_sub(then_ms) / 1000;
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        3600..86400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86400),
    }
}

/// What a card shows besides its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    /// `claude-code · opus`, or `no assignment yet`.
    pub agent: String,
    /// `⌂` for Vyne's own sessions, `↗` for external ones, nothing before a claim.
    pub origin: &'static str,
    /// The state in words, with the heartbeat's age for a held card.
    pub line: String,
    /// How many of the card's files another held card also names.
    pub overlap: usize,
}

pub fn chip(snapshot: &Snapshot, card: &Card, now_ms: u64) -> Chip {
    let held = card.claim.and_then(|claim| snapshot.session(claim.session));
    let agent = match (&card.assignee, held.and_then(|s| s.model.as_deref())) {
        (Some(agent), Some(model)) => format!("{agent} · {model}"),
        (Some(agent), None) => agent.clone(),
        (None, _) => "no assignment yet".to_owned(),
    };
    let origin = match held.map(|s| s.origin) {
        Some(Origin::VyneAcp | Origin::VyneTerminal) => "⌂",
        Some(Origin::External) => "↗",
        None => "",
    };
    let line = match (card.status, held) {
        (Status::Claimed, Some(session)) => {
            format!("⟳ held · heard {} ago", ago(now_ms, session.heartbeat_ms))
        }
        (Status::Claimed, None) => "⟳ held".to_owned(),
        (Status::NeedsYou, _) => format!("? needs you · {} ago", ago(now_ms, card.updated_ms)),
        (Status::WaitingForAgent, _) => "◌ no live session".to_owned(),
        (Status::Completed, _) => format!("✓ done {} ago", ago(now_ms, card.updated_ms)),
        (Status::Draft, _) => "✎ draft · no agent sees it yet".to_owned(),
        (Status::Failed, _) => format!("✖ failed, attempt {}", card.attempt + 1),
        (Status::Assigned, _) => "○ assigned".to_owned(),
        (Status::Queued, _) => "○ queued".to_owned(),
    };
    let overlap = snapshot
        .cards
        .iter()
        .filter(|other| {
            // Both cards show it: the warning is for a pair of which one is held.
            other.id != card.id
                && other.project == card.project
                && !matches!(other.status, Status::Completed | Status::Failed)
                && (other.claim.is_some() || card.claim.is_some())
        })
        .map(|other| overlapping(&card.files, &other.files).len())
        .sum();
    Chip {
        agent,
        origin,
        line,
        overlap,
    }
}

/// The name a link uses for a project: the name with anything but letters, digits, `.`,
/// `_` and `-` turned into `-`, since a link takes no percent-encoding.
pub fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// `vyne://board/<project>/<card>`, which opens the card.
pub fn link(project: &ProjectInfo, card: CardId) -> String {
    format!("vyne://board/{}/{}", slug(&project.name), card.0)
}

/// The project a link or `--project` names: by id, by name, or by the name a link uses.
pub fn find_project<'a>(projects: &'a [ProjectInfo], named: &str) -> Option<&'a ProjectInfo> {
    projects
        .iter()
        .find(|p| p.id.0 == named)
        .or_else(|| projects.iter().find(|p| p.name == named))
        .or_else(|| projects.iter().find(|p| slug(&p.name) == named))
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_core::Claim;

    #[test]
    fn a_detail_reads_the_worktrees_changes_when_there_are_some() {
        let said = serde_json::json!({ "steps": [], "questions": [], "worktree": {
            "branch": "deliv/x", "base": "main", "path": "/p/.vyne/worktrees/x",
            "commits": [{ "sha": "abc", "subject": "s" }], "files": ["a"], "diff": "+a", "truncated": false } });
        let detail = Detail::parse(&said).unwrap();
        assert_eq!(detail.worktree.unwrap().files, ["a"]);
        let none = serde_json::json!({ "steps": [], "questions": [], "worktree": null });
        assert!(Detail::parse(&none).unwrap().worktree.is_none());
    }

    fn card(id: i64, stage: Stage, status: Status) -> Card {
        let mut card = Card::new(
            CardId(id),
            ProjectId("/p".into()),
            stage,
            &format!("c{id}"),
            "",
            0,
        );
        card.status = status;
        card
    }

    fn board() -> Vec<Card> {
        vec![
            card(1, Stage::Plan, Status::Queued),
            card(2, Stage::Build, Status::Queued),
            card(3, Stage::Build, Status::Claimed),
            card(4, Stage::Build, Status::NeedsYou),
            card(5, Stage::Test, Status::NeedsYou),
            card(6, Stage::Build, Status::Completed),
            card(7, Stage::Build, Status::Assigned),
        ]
    }

    #[test]
    fn statuses_fall_into_the_six_columns_of_their_lane() {
        let layout = layout(&board(), None, "");
        let ids = |lane: usize, col: Column| {
            layout[lane][col.index()]
                .iter()
                .map(|c| c.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(0, Column::Queued), [1]);
        assert_eq!(ids(1, Column::Queued), [2, 7]);
        assert_eq!(ids(1, Column::Ongoing), [3]);
        assert_eq!(ids(1, Column::NeedsYou), [4]);
        assert_eq!(ids(2, Column::NeedsYou), [5]);
        assert_eq!(ids(1, Column::Completed), [6]);
        assert!(ids(2, Column::Failed).is_empty());
    }

    #[test]
    fn a_project_and_a_filter_narrow_the_board() {
        let mut cards = board();
        cards[0].project = ProjectId("/other".into());
        let mine = layout(&cards, Some(&ProjectId("/p".into())), "");
        assert!(mine[0].iter().all(Vec::is_empty));
        let found = layout(&cards, None, "C3");
        assert_eq!(found[1][Column::Ongoing.index()], [CardId(3)]);
        assert!(found[1][Column::Queued.index()].is_empty());
    }

    #[test]
    fn focus_moves_over_empty_columns_and_between_lanes() {
        let layout = layout(&board(), None, "");
        let folded = [false; 3];
        let go = |at: i64, to| step(&layout, &folded, Some(CardId(at)), to).map(|c| c.0);
        // Across the Build lane: queued, ongoing, needs you, completed.
        assert_eq!(go(2, Move::Right), Some(3));
        assert_eq!(go(3, Move::Right), Some(4));
        assert_eq!(go(4, Move::Right), Some(6));
        assert_eq!(go(6, Move::Right), Some(6));
        assert_eq!(go(3, Move::Left), Some(2));
        // Down inside a column, then out of it into the lane below.
        assert_eq!(go(2, Move::Down), Some(7));
        assert_eq!(go(4, Move::Down), Some(5));
        assert_eq!(go(5, Move::Up), Some(4));
        // Plan's one card is queued, as Build's first: up from there reaches it.
        assert_eq!(go(2, Move::Up), Some(1));
        // Down from a column that is empty below goes to the nearest one that is not.
        assert_eq!(go(3, Move::Down), Some(5));
        // Nowhere to go: stay.
        assert_eq!(go(5, Move::Down), Some(5));
        // Lost focus starts at the first card.
        assert_eq!(step(&layout, &folded, None, Move::Down), Some(CardId(1)));
        assert_eq!(
            step(&layout, &folded, Some(CardId(99)), Move::Down),
            Some(CardId(1))
        );
    }

    #[test]
    fn a_folded_lane_is_passed_over() {
        let layout = layout(&board(), None, "");
        let folded = [false, true, false];
        // Build is passed over, in both directions.
        assert_eq!(
            step(&layout, &folded, Some(CardId(1)), Move::Down),
            Some(CardId(5))
        );
        assert_eq!(
            step(&layout, &folded, Some(CardId(5)), Move::Up),
            Some(CardId(1))
        );
        assert_eq!(
            step(&layout, &[true, false, false], None, Move::Down),
            Some(CardId(2))
        );
    }

    #[test]
    fn times_are_written_short() {
        assert_eq!(ago(10_000, 7_000), "3 s");
        assert_eq!(ago(300_000, 0), "5 min");
        assert_eq!(ago(7_300_000, 0), "2 h");
        assert_eq!(ago(200_000_000, 0), "2 d");
        assert_eq!(ago(0, 5_000), "0 s");
    }

    fn info(name: &str) -> ProjectInfo {
        ProjectInfo {
            id: ProjectId(format!("/dev/{name}")),
            name: name.to_owned(),
            root: format!("/dev/{name}").into(),
        }
    }

    #[test]
    fn a_card_link_names_the_project_the_way_a_link_can_and_finds_it_again() {
        let projects = [info("vyne"), info("my notes")];
        assert_eq!(link(&projects[0], CardId(12)), "vyne://board/vyne/12");
        assert_eq!(link(&projects[1], CardId(3)), "vyne://board/my-notes/3");
        assert_eq!(
            find_project(&projects, "my-notes").unwrap().name,
            "my notes"
        );
        assert_eq!(find_project(&projects, "/dev/vyne").unwrap().name, "vyne");
        assert_eq!(
            find_project(&projects, "my notes").unwrap().name,
            "my notes"
        );
        assert!(find_project(&projects, "nope").is_none());
    }

    #[test]
    fn a_chip_names_the_agent_the_model_the_origin_and_overlaps() {
        let mut held = card(1, Stage::Build, Status::Claimed);
        held.assignee = Some("claude-code".into());
        held.claim = Some(Claim {
            session: board_core::SessionId(9),
            until_ms: 0,
        });
        held.files = vec!["src/a.rs".into()];
        let mut other = card(2, Stage::Build, Status::Claimed);
        other.claim = Some(Claim {
            session: board_core::SessionId(9),
            until_ms: 0,
        });
        other.files = vec!["src".into()];
        let snapshot = Snapshot {
            sessions: vec![Session {
                id: board_core::SessionId(9),
                agent: "claude-code".into(),
                origin: Origin::External,
                model: Some("opus".into()),
                cwd: "/p".into(),
                project: None,
                started_ms: 0,
                heartbeat_ms: 8_000,
                ended_ms: None,
                tab: None,
            }],
            cards: vec![held.clone(), other],
            ..Snapshot::default()
        };
        let chip = chip(&snapshot, &held, 12_000);
        assert_eq!(chip.agent, "claude-code · opus");
        assert_eq!(chip.origin, "↗");
        assert_eq!(chip.line, "⟳ held · heard 4 s ago");
        assert_eq!(chip.overlap, 1);
    }

    #[test]
    fn the_engines_answers_become_a_snapshot() {
        let snapshot = Snapshot::parse(
            &serde_json::json!({ "cards": [] }),
            &serde_json::json!({ "sessions": [] }),
            &serde_json::json!({ "projects": [{ "id": "/p", "name": "p", "root": "/p" }] }),
            &serde_json::json!({ "remotes": [] }),
            &serde_json::json!({ "paused": "true", "keep_background": "true" }),
        )
        .unwrap();
        assert!(snapshot.paused);
        assert!(snapshot.flag("keep_background"));
        assert_eq!(snapshot.projects.len(), 1);
        assert!(
            Snapshot::parse(
                &Value::Null,
                &Value::Null,
                &Value::Null,
                &Value::Null,
                &Value::Null
            )
            .is_err()
        );
    }
}
