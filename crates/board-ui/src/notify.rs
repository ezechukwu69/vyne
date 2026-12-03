//! Desktop notifications for Needs You. A watcher thread asks the engine for the cards
//! that need the user, and for each new one shows a notification with the question;
//! clicking it opens `vyne://board/<project>/<card>`, which the system hands to Vyne
//! (the link entries `vyne launchers` registers), and which opens the card.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use board_core::{Card, CardId, ProjectInfo, Status};
use serde_json::json;

use crate::model::{Detail, link};

/// The cards that need the user and have not been told of yet. The cards there when the
/// watcher starts count as told of: the header shows them, and a notification for each
/// would be a burst of old news.
pub fn fresh<'a>(seen: &mut HashSet<CardId>, cards: &'a [Card], starting: bool) -> Vec<&'a Card> {
    let waiting: HashSet<CardId> = cards
        .iter()
        .filter(|card| card.status == Status::NeedsYou)
        .map(|card| card.id)
        .collect();
    // A card that was answered may ask again, and is then new again.
    seen.retain(|id| waiting.contains(id));
    cards
        .iter()
        .filter(|card| waiting.contains(&card.id) && seen.insert(card.id) && !starting)
        .collect()
}

/// The title and body: who asks, on what, and the question.
pub fn text(card: &Card, question: Option<&str>) -> (String, String) {
    let who = card.assignee.as_deref().unwrap_or("An agent");
    (
        format!("{who} needs you"),
        match question {
            Some(question) => format!("{}: {question}", card.title),
            None => card.title.clone(),
        },
    )
}

/// Starts the watcher for the engine at `engine`, once per process.
pub fn watch(engine: PathBuf) {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("board-notify".to_owned())
        .spawn(move || {
            let mut seen = HashSet::new();
            let mut starting = true;
            loop {
                if let Ok(()) = tell(&engine, &mut seen, starting) {
                    starting = false;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
}

fn tell(
    engine: &std::path::Path,
    seen: &mut HashSet<CardId>,
    starting: bool,
) -> Result<(), String> {
    let mut client = board_ipc::Client::connect(engine).map_err(|e| e.to_string())?;
    let mut ask = |tool: &str, args| client.call(tool, args).map_err(|e| e.to_string());
    let cards: Vec<Card> = serde_json::from_value(ask("board.cards", json!({}))?["cards"].clone())
        .map_err(|e| e.to_string())?;
    let projects: Vec<ProjectInfo> =
        serde_json::from_value(ask("board.projects", json!({}))?["projects"].clone())
            .map_err(|e| e.to_string())?;
    for card in fresh(seen, &cards, starting) {
        let said = ask("board.card", json!({ "card_id": card.id }))?;
        let question = Detail::parse(&said)?
            .open_question()
            .map(|q| q.text.clone());
        let (title, body) = text(card, question.as_deref());
        if let Some(project) = projects.iter().find(|p| p.id == card.project) {
            show(&title, &body, link(project, card.id));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn show(title: &str, body: &str, link: String) {
    use mac_notification_sys::{Notification, NotificationResponse};
    let (title, body) = (title.to_owned(), body.to_owned());
    // Waiting for the click blocks, so each notification has its own thread.
    let _ = std::thread::Builder::new()
        .name("board-notification".to_owned())
        .spawn(move || {
            let sent = Notification::new()
                .title(&title)
                .message(&body)
                .default_sound()
                .wait_for_click(true)
                .send();
            if matches!(sent, Ok(NotificationResponse::Click)) {
                let _ = std::process::Command::new("open").arg(link).status();
            }
        });
}

#[cfg(not(target_os = "macos"))]
fn show(_: &str, _: &str, _: String) {}

#[cfg(test)]
mod tests {
    use super::*;
    use board_core::{ProjectId, Stage};

    fn card(id: i64, status: Status) -> Card {
        let mut card = Card::new(
            CardId(id),
            ProjectId("/p".into()),
            Stage::Build,
            "wire it",
            "",
            0,
        );
        card.status = status;
        card.assignee = Some("claude-code".into());
        card
    }

    #[test]
    fn a_card_is_told_of_once_each_time_it_starts_needing_the_user() {
        let mut seen = HashSet::new();
        let old = [card(1, Status::NeedsYou)];
        assert!(
            fresh(&mut seen, &old, true).is_empty(),
            "what was there at the start is not news"
        );
        assert!(fresh(&mut seen, &old, false).is_empty());
        let two = [card(1, Status::NeedsYou), card(2, Status::NeedsYou)];
        let told: Vec<_> = fresh(&mut seen, &two, false)
            .iter()
            .map(|c| c.id.0)
            .collect();
        assert_eq!(told, [2]);
        assert!(fresh(&mut seen, &two, false).is_empty());
        // Answered, then asking again.
        let answered = [card(1, Status::Claimed), card(2, Status::NeedsYou)];
        assert!(fresh(&mut seen, &answered, false).is_empty());
        let again = [card(1, Status::NeedsYou), card(2, Status::NeedsYou)];
        let told: Vec<_> = fresh(&mut seen, &again, false)
            .iter()
            .map(|c| c.id.0)
            .collect();
        assert_eq!(told, [1]);
    }

    #[test]
    fn the_notification_says_who_asks_and_what() {
        let (title, body) = text(&card(1, Status::NeedsYou), Some("start the engine?"));
        assert_eq!(title, "claude-code needs you");
        assert_eq!(body, "wire it: start the engine?");
        assert_eq!(text(&card(1, Status::NeedsYou), None).1, "wire it");
    }
}
