//! The hooks that follow typing. They run beside it, over a snapshot, so that no key
//! waits for a script: see `docs/decisions/0013-hooks.md`.
//!
//! What they come to is applied here, in Rust. None of it sets `running`, which would
//! have keys wait.

use std::sync::Arc;

use super::{Editor, Effect, SessionId, offered, report};
use crate::BufferId;
use crate::ProjectAction;
use crate::buffer::{Origin, Transaction, Version};
use crate::history::Author;
use crate::modes::{
    BESIDE, CURSOR_MOVED_HOOK, DueHook, IDLE_HOOK, POST_COMMAND_HOOK, TEXT_CHANGED_HOOK,
};
use crate::script::{Action, ScriptCall, ScriptOutcome, Ticket};
use crate::status::STATUS_HOOK;
use crate::ui::UiAction;

/// How many runs in a row may fail before a hook is switched off.
const FAILURES: u8 = 3;

/// One hook in one session: at most one run going, and one owed.
#[derive(Clone, Debug, Default)]
pub(super) struct Beside {
    /// The run going, with the buffer it read and the version it read there.
    running: Option<(Ticket, BufferId, Version)>,
    /// The buffer another run is owed for, with what the hook is told.
    owed: Option<(BufferId, Vec<String>)>,
}

impl Editor {
    fn owe_beside(
        &mut self,
        session: SessionId,
        hook: &'static str,
        buffer: BufferId,
        data: Vec<String>,
    ) {
        if self.modes.is_hooked(hook) {
            self.beside.entry((hook, session)).or_default().owed = Some((buffer, data));
        }
    }

    /// Notes that a command a user asked for has finished. Several before the hook is
    /// free to run are one run, told of the last.
    pub(super) fn note_command(&mut self, session: SessionId, command: &str) {
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        // What is typed into a prompt is not yet anything done to a buffer.
        if state.prompt.is_none() {
            let buffer = state.window.buffer;
            let data = vec![command.to_owned()];
            self.owe_beside(session, POST_COMMAND_HOOK, buffer, data);
        }
    }

    /// Notes whether the text or the cursor a session looks at has changed since it
    /// was last looked at.
    pub(super) fn note_typing(&mut self, session: SessionId) {
        let wanted = |hook| self.modes.is_hooked(hook);
        let (changed, status) = (wanted(TEXT_CHANGED_HOOK), wanted(STATUS_HOOK));
        let (text, cursor) = (changed || status, wanted(CURSOR_MOVED_HOOK));
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let id = state.window.buffer;
        let Some(open) = self.buffers.get_mut(&id) else {
            return;
        };
        let mut owed = Vec::new();
        if text {
            let version = open.buffer.version();
            if open.seen.replace(version).is_some_and(|was| was != version) {
                if changed {
                    owed.push(TEXT_CHANGED_HOOK);
                }
                // What the status line says of the text is said again too, not only at a pause.
                if status {
                    owed.push(STATUS_HOOK);
                }
            }
        }
        if cursor && let Some(selection) = open.buffer.selection(state.window.view) {
            // The wheel moves the window's top and not the cursor: that is a move too.
            let top = open
                .buffer
                .selection(state.window.anchor)
                .map_or(0, |at| at.primary().head);
            let at = (id, selection.primary().head, top);
            if state.cursor_seen.replace(at).is_some_and(|was| was != at) {
                owed.push(CURSOR_MOVED_HOOK);
            }
        }
        for hook in owed {
            self.owe_beside(session, hook, id, Vec::new());
        }
    }

    /// Owes the idle hook to every session whose user has done something since the
    /// pause before.
    pub(super) fn owe_status(&mut self, session: SessionId) {
        if let Some(state) = self.sessions.get(&session) {
            let buffer = state.window.buffer;
            self.owe_beside(session, STATUS_HOOK, buffer, Vec::new());
        }
    }

    pub(super) fn paused(&mut self) {
        let typed: Vec<(SessionId, BufferId)> = self
            .sessions
            .iter_mut()
            .filter_map(|(&session, state)| {
                std::mem::take(&mut state.typed).then_some((session, state.window.buffer))
            })
            .collect();
        for (session, buffer) in typed {
            self.owe_beside(session, IDLE_HOOK, buffer, Vec::new());
            self.owe_beside(session, STATUS_HOOK, buffer, Vec::new());
        }
    }

    /// Starts the runs a session is owed, one of each hook at a time.
    pub(super) fn settle_beside(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        for hook in BESIDE {
            let Some(entry) = self.beside.get_mut(&(hook, session)) else {
                continue;
            };
            if entry.running.is_some() {
                continue;
            }
            let Some((buffer, data)) = entry.owed.take() else {
                continue;
            };
            let Some(state) = self.sessions.get(&session) else {
                continue;
            };
            // Gone elsewhere, which owes the cursor's hook afresh.
            if state.window.buffer != buffer || !self.modes.is_hooked(hook) {
                continue;
            }
            let Some(open) = self.buffers.get(&buffer) else {
                continue;
            };
            let Some(selection) = open.buffer.selection(state.window.view) else {
                continue;
            };
            let layers = open.modes.layers();
            let layers = layers.filter_map(|mode| self.keymaps.get(mode));
            let (commands, others) = offered(&self.registry, layers.chain([&self.keymap]));
            self.next_ticket += 1;
            let ticket = Ticket(self.next_ticket);
            let snapshot = open.buffer.snapshot();
            let base = snapshot.version;
            let call = ScriptCall {
                ticket,
                session,
                command: hook.to_owned(),
                input: None,
                buffer,
                name: open.name.clone(),
                path: open.path.clone(),
                format: open.buffer.format(),
                snapshot,
                tree: open.tree().cloned(),
                folds: state.window.folds_of(open),
                made_folds: state.window.made_folds_of(open),
                selection: selection.clone(),
                buffers: self
                    .buffers
                    .values()
                    .map(|open| open.name.clone())
                    .collect(),
                commands,
                others,
                keymaps: Arc::clone(&self.keymaps),
                keys: crate::script::KeyLog::default(),
                code: None,
                hooks: vec![DueHook {
                    name: hook.to_owned(),
                    data,
                }],
                called: None,
                keep: None,
                modes: open.modes.clone(),
                answer: None,
                data: Vec::new(),
                states: self.buffer_states(),
                mark: open.buffer.selection(state.window.mark).cloned(),
                mark_active: state.window.mark_active,
                kills: state.kills.entries(),
                previous: None,
                prompt: None,
                argument: None,
                rows: state.window.rows,
                windows: self.window_states(session),
                locals: super::owned(self.locals.of(open)),
                workspaces: self.workspace_states(session),
                session_kept: !self.previous_session.is_empty(),
                folder: state.folder.clone(),
                diagnostics: self
                    .diagnostics(buffer)
                    .into_iter()
                    .map(std::borrow::Cow::into_owned)
                    .collect(),
                lenses: self
                    .lenses(buffer)
                    .into_iter()
                    .map(std::borrow::Cow::into_owned)
                    .collect(),
                served: self.languages.is_document(buffer),
                servers: self.languages.servers_of(buffer),
                server_choices: std::sync::Arc::clone(&self.languages.choice().lines),
                server_table: std::sync::Arc::clone(&self.languages.choice().servers),
                markers: open.markers(),
                git: self.git_file(buffer),
                comparison: self.git_comparison(buffer, hook == STATUS_HOOK),
                debug: self.debug_view(),
                cursors: std::sync::Arc::new(self.surfaces.cursor_keys()),
                focused: None,
                spans: crate::Spans::new(),
            };
            if let Some(entry) = self.beside.get_mut(&(hook, session)) {
                entry.running = Some((ticket, buffer, base));
                effects.push(Effect::RunBeside(Box::new(call)));
            }
        }
    }

    /// Takes in what a run beside typing came to, if the ticket is one's. Only its
    /// edits, messages and segments of the status line are kept, the edits only if the
    /// text is as it read it.
    pub(super) fn beside_done(
        &mut self,
        ticket: Ticket,
        result: &Result<ScriptOutcome, String>,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let found = self.beside.iter_mut().find_map(|(&key, entry)| {
            let running = entry.running.take_if(|running| running.0 == ticket)?;
            Some((key, running))
        });
        let Some(((hook, session), (_, buffer, base))) = found else {
            return false;
        };
        let failed = match result {
            Err(error) => Some(error.clone()),
            Ok(outcome) => {
                for text in outcome.messages.clone() {
                    effects.push(Effect::Message { session, text });
                }
                // What linters found on a pause is kept too: it changes no text. So are
                // marks on the text, such as misspellings, while it is as the run read it.
                let segments = |action| {
                    matches!(
                        action,
                        &Action::SetSegment { .. }
                            | &Action::SetKeyRow(_)
                            | &Action::Project(ProjectAction::Linted { .. })
                            | &Action::Ui(UiAction::Decorate { .. } | UiAction::Undecorate { .. })
                    )
                };
                if outcome.actions.iter().all(segments) {
                    None
                } else {
                    Some("it asked for what only a command may".to_owned())
                }
            }
        };
        if let Some(error) = failed {
            let failures = self.failures.entry(hook).or_default();
            *failures += 1;
            if *failures >= FAILURES {
                self.failures.remove(hook);
                self.modes.unhook(hook);
                self.beside.retain(|key, _| key.0 != hook);
                let text = format!("turned off {hook}: {error}");
                effects.push(Effect::Message { session, text });
            }
            return true;
        }
        self.failures.remove(hook);
        let Ok(outcome) = result else {
            return true;
        };
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return true;
        };
        // Sessions on one buffer each run the hook over it: what a run that read it
        // earlier says does not undo what a later one said.
        let latest = open.said.entry(hook).or_insert(ticket);
        if *latest <= ticket {
            *latest = ticket;
            for action in &outcome.actions {
                match action {
                    Action::SetSegment { name, spans } => open.set_segment(name, spans),
                    Action::SetKeyRow(keys) => open.set_key_row(keys),
                    _ => {}
                }
            }
        }
        for action in &outcome.actions {
            if let Action::Project(ProjectAction::Linted {
                buffer,
                version,
                source,
                found,
            }) = action
            {
                self.linted(*buffer, *version, source.clone(), found.clone());
            }
        }
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return true;
        };
        // Marks are placed by the bytes the run read: they are dropped once it has moved on.
        if open.buffer.version() == base {
            for action in &outcome.actions {
                if let Action::Ui(ui @ (UiAction::Decorate { .. } | UiAction::Undecorate { .. })) =
                    action
                {
                    let _ = self.apply_surface(ui.clone());
                }
            }
        }
        let Some(open) = self.buffers.get_mut(&buffer) else {
            return true;
        };
        // The text has moved on, or is not the user's to change.
        if outcome.changes.is_empty() || open.read_only || open.buffer.version() != base {
            return true;
        }
        let origin = Origin::from(Author::Task(hook.to_owned()));
        let transaction = Transaction::new(base, outcome.changes.clone(), origin);
        match open.buffer.apply(transaction) {
            Ok(applied) => {
                // What a hook did itself sets off neither hook.
                open.seen = Some(open.buffer.version());
                for state in self.sessions.values_mut() {
                    if state.window.buffer == buffer
                        && let Some(selection) = open.buffer.selection(state.window.view)
                    {
                        let top = open
                            .buffer
                            .selection(state.window.anchor)
                            .map_or(0, |at| at.primary().head);
                        state.cursor_seen = Some((buffer, selection.primary().head, top));
                    }
                }
                if !open.private {
                    report(buffer, applied, effects);
                }
            }
            Err(error) => {
                let text = format!("{hook} did nothing: {error}");
                effects.push(Effect::Message { session, text });
            }
        }
        true
    }
}
