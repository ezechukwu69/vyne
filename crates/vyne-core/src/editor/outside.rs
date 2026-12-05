//! What a program using the server's API does to buffers and runs (M10). Its edits
//! are by an author of its own, so that they can be told apart and undone together.

use super::{Asked, Editor, Effect, SessionId, report};
use crate::buffer::{Origin, Transaction};
use crate::change::{ChangeSet, Edit};
use crate::history::Author;

/// The undo group all of one caller's edits are in: group 1 as `agent-undo!` numbers
/// them, past those of searches.
const GROUP: u64 = (1 << 62) | 1;

impl Editor {
    /// Replaces the one place `old` is read in the buffer named `buffer` with `new`,
    /// as `agent`. The user typing elsewhere meanwhile changes nothing of this.
    pub fn outside_edit(
        &mut self,
        agent: &str,
        buffer: &str,
        old: &str,
        new: &str,
    ) -> Result<Vec<Effect>, String> {
        let found = self
            .buffers
            .iter_mut()
            .find(|(_, open)| open.name == buffer);
        let Some((&id, open)) = found else {
            return Err(format!("no buffer is named {buffer}"));
        };
        if open.read_only {
            return Err(format!("{buffer} is read-only"));
        }
        let text = open.buffer.text().to_string();
        let mut places = text.match_indices(old).map(|(at, _)| at);
        let at = match (old.is_empty(), places.next(), places.next()) {
            (true, ..) if text.is_empty() => 0,
            (true, ..) => return Err("say what text to replace".to_owned()),
            (_, Some(at), None) => at,
            (_, None, _) => return Err(format!("the text to replace is not in {buffer}")),
            _ => return Err(format!("the text to replace is in {buffer} more than once")),
        };
        let edit = Edit::new(at..at + old.len(), new);
        let changes = ChangeSet::new(vec![edit]).map_err(|error| format!("{error:?}"))?;
        let origin = Origin::from(Author::Agent(agent.to_owned())).via("outside-edit");
        let mut transaction = Transaction::new(open.buffer.version(), changes, origin);
        transaction.group = Some(GROUP);
        let applied = open.buffer.apply(transaction);
        let applied = applied.map_err(|error| format!("{error:?}"))?;
        let mut effects = Vec::new();
        report(id, applied, &mut effects);
        self.outside_noted(agent, buffer, old, new, &mut effects);
        Ok(effects)
    }

    /// Writes an edit down in `*outside edits*`, for the user to look over.
    fn outside_noted(
        &mut self,
        agent: &str,
        buffer: &str,
        old: &str,
        new: &str,
        effects: &mut Vec<Effect>,
    ) {
        const NAME: &str = "*outside edits*";
        let found = self.buffers.iter().find(|(_, open)| open.name == NAME);
        let log = match found.map(|(&id, _)| id) {
            Some(id) => id,
            None => self.add_log(NAME),
        };
        let marked = |sign: char, text: &str| {
            let lines = text.lines().map(move |line| format!("{sign} {line}"));
            lines.collect::<Vec<_>>()
        };
        let mut said = vec![format!("== {agent} in {buffer}")];
        said.extend(marked('-', old));
        said.extend(marked('+', new));
        self.log_to(log, &said, effects);
    }

    /// Runs the command `then` in a session, with `data` for it to read.
    pub fn outside_command(
        &mut self,
        session: SessionId,
        then: &str,
        data: Vec<String>,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.run(session, then, Asked::About(&data), &mut effects);
        effects
    }
}
