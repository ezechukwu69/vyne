//! The answers given to prompts, which order candidates and are recalled, and which
//! are kept between runs of the server if the user asks; and the arguments saved as
//! menus' defaults, which are always kept. See `docs/features/prompts.md` and
//! `docs/features/menus.md`.
//!
//! The core says when to read and write them; the files are the server's.

use std::collections::BTreeMap;

use super::{Editor, Effect, SessionId};
use crate::prompt::ANSWERS;
use crate::style::Setting;

/// The setting that keeps answers between runs of the server.
pub const SAVE_HISTORY_SETTING: &str = "save-history";

/// Lists of text by name, such as each command's answers, the latest first.
pub type Answered = BTreeMap<String, Vec<String>>;

/// How far what an earlier run kept has been taken in.
#[derive(Debug, Default, PartialEq)]
enum Earlier {
    #[default]
    Unread,
    Reading,
    /// Nothing is left of it to take in, so what is here may be written.
    Read,
    /// What is there could not be read, so it is left as it is.
    Unreadable,
}

#[derive(Debug, Default)]
pub(super) struct Answers {
    by_command: Answered,
    earlier: Earlier,
    /// Whether there is anything that has not been handed over to be written.
    changed: bool,
}

impl Answers {
    pub(super) fn of(&self, command: &str) -> &[String] {
        self.by_command.get(command).map_or(&[], Vec::as_slice)
    }

    /// Keeps an answer to a command's prompt, as the latest of its answers.
    pub(super) fn remember(&mut self, command: &str, answer: &str) {
        if answer.is_empty() {
            return;
        }
        let answers = self.by_command.entry(command.to_owned()).or_default();
        answers.retain(|earlier| earlier != answer);
        answers.insert(0, answer.to_owned());
        answers.truncate(ANSWERS);
        self.changed = true;
    }
}

/// The arguments saved as the defaults of menus, by the menu's name.
#[derive(Debug, Default)]
pub(super) struct Defaults {
    by_menu: Answered,
    /// What was kept could not be read, so it is left as it is.
    unreadable: bool,
}

impl Editor {
    /// Takes in the defaults an earlier run kept.
    pub(super) fn defaults_loaded(
        &mut self,
        result: Result<Answered, String>,
        effects: &mut Vec<Effect>,
    ) {
        match result {
            Ok(defaults) => {
                self.defaults.by_menu = defaults.clone();
                effects.push(Effect::RestoreDefaults { defaults });
            }
            Err(error) => {
                self.defaults.unreadable = true;
                let text = format!("cannot read the saved defaults of menus: {error}");
                // Said to whoever comes, since nobody may be here yet, unless there
                // is something to say already.
                self.notice.get_or_insert(text);
            }
        }
    }

    /// Makes `values` the defaults of a menu, or with none forgets those it had, and
    /// has them kept.
    pub(super) fn save_defaults(
        &mut self,
        session: SessionId,
        menu: String,
        values: Vec<String>,
        effects: &mut Vec<Effect>,
    ) {
        if values.is_empty() {
            self.defaults.by_menu.remove(&menu);
        } else {
            self.defaults.by_menu.insert(menu, values);
        }
        if self.defaults.unreadable {
            let text = "Saved until the server stops: the file of saved defaults cannot be read";
            effects.push(Effect::Message {
                session,
                text: text.to_owned(),
            });
            return;
        }
        let defaults = self.defaults.by_menu.clone();
        effects.push(Effect::KeepDefaults { session, defaults });
    }

    /// Keeps an answer a script remembers under a name, as it keeps prompts' answers.
    pub(super) fn remember(&mut self, name: &str, answer: &str) {
        self.answers.remember(name, answer);
    }

    fn saving_history(&self) -> bool {
        let setting = self.style.setting(SAVE_HISTORY_SETTING);
        matches!(setting, Some(Setting::Bool(true)))
    }

    /// Asks for what an earlier run kept, once, when that is first wanted.
    pub(super) fn want_history(&mut self, effects: &mut Vec<Effect>) {
        if self.answers.earlier == Earlier::Unread && self.saving_history() {
            self.answers.earlier = Earlier::Reading;
            effects.push(Effect::LoadHistory);
        }
    }

    /// Takes in what an earlier run kept, behind what has been answered since.
    pub(super) fn history_loaded(
        &mut self,
        result: Result<Answered, String>,
        effects: &mut Vec<Effect>,
    ) {
        // It may have been forgotten while it was being read.
        if self.answers.earlier != Earlier::Reading {
            return;
        }
        match result {
            Ok(earlier) => {
                for (command, old) in earlier {
                    let now = self.answers.by_command.entry(command).or_default();
                    for answer in old {
                        if !now.contains(&answer) {
                            now.push(answer);
                        }
                    }
                    now.truncate(ANSWERS);
                }
                self.answers.earlier = Earlier::Read;
                let answers = self.answers.by_command.clone();
                effects.push(Effect::RestoreAnswers { answers });
            }
            Err(error) => {
                self.answers.earlier = Earlier::Unreadable;
                let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
                for session in sessions {
                    let text = format!("cannot read the saved history: {error}");
                    effects.push(Effect::Message { session, text });
                }
            }
        }
    }

    /// Hands over what is to be written, if it is wanted and has changed.
    pub(super) fn keep_history(&mut self, effects: &mut Vec<Effect>) {
        let answers = &self.answers;
        if answers.earlier == Earlier::Read && answers.changed && self.saving_history() {
            self.answers.changed = false;
            let answers = self.answers.by_command.clone();
            effects.push(Effect::KeepHistory { answers });
        }
    }

    /// Forgets every answer, and has what was kept removed.
    pub(super) fn forget_history(&mut self, effects: &mut Vec<Effect>) {
        self.answers = Answers {
            earlier: Earlier::Read,
            ..Answers::default()
        };
        let answers = Answered::new();
        effects.push(Effect::KeepHistory { answers });
    }
}
