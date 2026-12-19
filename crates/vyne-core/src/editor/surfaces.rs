//! Surfaces in the editor: what a command's requests about them do, and where a view
//! finds them. The tree and its limits are in [`crate::ui`].

use super::{Asked, Editor, Effect};
use crate::format::FileFormat;
use crate::key::{Key, KeyCode};
use crate::text::Text;
use crate::ui::{Happened, Move, Pressed, Surface, Surfaces, UiAction, UiData, UiNode};
use crate::{BufferId, SessionId};

/// How long the command of a surface's event may run before it is stopped.
pub const EVENT_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Extensions of the files shown as pictures, as `vyne_client::image::EXTENSIONS`.
/// Events a web page element sends, which only a handler that the script names receives.
const BROWSER_EVENTS: [&str; 4] = ["message", "navigated", "title", "link"];
/// The most bytes of what a page says that reach Scheme.
const BROWSER_VALUE: usize = 64 * 1024;
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Whether a file is shown as a picture, going by its extension.
pub(super) fn is_picture(path: &std::path::Path) -> bool {
    // A picture is read from this machine's disk, so one on another is not.
    if crate::remote::Name::of(path).is_some() {
        return false;
    }
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| {
        PICTURES
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

impl Editor {
    /// Shows a picture file in the window the session asked for, in a surface of its own
    /// that holds one `image` element. Nothing of the file is read here: the clients
    /// check its size and load it, so that a huge file never goes into the editor.
    pub(super) fn open_picture(
        &mut self,
        session: SessionId,
        path: &std::path::Path,
        effects: &mut Vec<Effect>,
    ) {
        self.forget_waiting(session);
        let Some(shown) = path.to_str() else {
            let text = format!("cannot open {}: its name is not text", path.display());
            effects.push(Effect::Message { session, text });
            return;
        };
        let known = self.surfaces.iter().find(|surface| {
            surface.owner == "vyne"
                && surface.component == "image"
                && surface.tree.attributes.get("path") == Some(&UiData::Text(shown.to_owned()))
        });
        if let Some(buffer) = known.map(|surface| surface.buffer)
            && self.buffers.contains_key(&buffer)
        {
            return self.display_opened(session, buffer, effects);
        }
        let name = super::visit::file_name(path);
        let line = format!("{name} is a picture");
        let id = self.add_buffer(
            &name,
            None,
            Text::from(line.as_str()),
            FileFormat::default(),
        );
        let open = self.buffers.get_mut(&id).expect("it was just added");
        open.read_only = true;
        let name = open.name.clone();
        effects.push(Effect::Opened {
            buffer: id,
            snapshot: open.buffer.snapshot(),
        });
        let mut tree = UiNode {
            kind: "image".to_owned(),
            ..UiNode::default()
        };
        let attributes = [
            ("path", UiData::Text(shown.to_owned())),
            ("label", UiData::Text(format!("Picture {name}"))),
            // More rows than a window has: it is given what room there is.
            ("rows", UiData::Integer(1000)),
            ("caption", UiData::Bool(true)),
        ];
        tree.attributes
            .extend(attributes.map(|(key, data)| (key.to_owned(), data)));
        let opened = self
            .surfaces
            .open("vyne", &name, "image", id, UiData::Bool(false), tree);
        if let Err(why) = opened {
            effects.push(Effect::Message { session, text: why });
            return;
        }
        self.display_opened(session, id, effects);
    }

    /// Does what a command asked of a surface. An `Open` comes after the command's
    /// text of the same name, which made the buffer that holds the surface.
    pub(super) fn apply_surface(&mut self, action: UiAction) -> Result<(), String> {
        // A surface whose buffer was killed is over.
        let buffers = &self.buffers;
        self.surfaces.retain_buffers(|id| buffers.contains_key(&id));
        self.decorations
            .retain_buffers(|id| buffers.contains_key(&id));
        match action {
            UiAction::Open {
                name,
                owner,
                component,
                state,
                tree,
            } => {
                let found = self.buffers.iter().find(|(_, open)| open.name == name);
                let Some((&buffer, _)) = found else {
                    return Err(format!("there is no buffer named {name} to hold a surface"));
                };
                let opened = self
                    .surfaces
                    .open(&owner, &name, &component, buffer, state, tree);
                opened
                    .map(drop)
                    .map_err(|why| self.surfaces.failed(&name, &why))
            }
            UiAction::Update { name, state, tree } => {
                let updated = self.surfaces.update(&name, state, tree);
                updated.map_err(|why| self.surfaces.failed(&name, &why))
            }
            UiAction::Popup { name, above, back } => {
                self.surfaces.set_popup(&name, above, back);
                Ok(())
            }
            UiAction::Failed { name, why } => Err(self.surfaces.failed(&name, &why)),
            UiAction::Close { name } => {
                self.surfaces.close(&name);
                Ok(())
            }
            UiAction::Rows {
                name,
                model,
                rows,
                add,
            } => match self.surfaces.by_name_mut(&name) {
                Some(surface) => surface.set_rows(&model, rows, add),
                None => Err(format!("there is no surface named {name}")),
            },
            UiAction::Decorate {
                buffer,
                mut decoration,
            } => {
                let found = self.buffers.iter().find(|(_, open)| open.name == buffer);
                let Some((&id, open)) = found else {
                    return Err(format!("there is no buffer named {buffer}"));
                };
                let text = open.buffer.text();
                let start =
                    text.line_range(decoration.line.min(text.line_count().saturating_sub(1)));
                decoration.anchor = start.start;
                self.decorations.add(id, decoration)
            }
            UiAction::Undecorate { buffer, owner, key } => {
                let found = self.buffers.iter().find(|(_, open)| open.name == buffer);
                if let Some((&id, _)) = found {
                    self.decorations.remove(id, &owner, key.as_deref());
                }
                Ok(())
            }
            UiAction::SegmentAction { name, owner, label } => {
                self.decorations.set_action(name, owner, label)
            }
            UiAction::ForgetOwner { owner } => {
                self.decorations.remove_owner(&owner);
                Ok(())
            }
            UiAction::Filter { name, model, text } => {
                if let Some(surface) = self.surfaces.by_name_mut(&name) {
                    surface.set_filter(&model, &text);
                }
                Ok(())
            }
            UiAction::View {
                name,
                model,
                cursor,
                open,
            } => {
                if let Some(surface) = self.surfaces.by_name_mut(&name) {
                    surface.set_view(&model, &cursor, &open);
                }
                Ok(())
            }
            UiAction::Focus { name, model } => {
                if let Some(surface) = self.surfaces.by_name_mut(&name) {
                    surface.focus_model(&model);
                }
                Ok(())
            }
            UiAction::Sort {
                name,
                model,
                column,
                descending,
            } => {
                if let Some(surface) = self.surfaces.by_name_mut(&name) {
                    surface.set_sort(&model, column, descending);
                }
                Ok(())
            }
            UiAction::Every {
                name,
                seconds,
                event,
                hidden,
            } => {
                if let Some(surface) = self.surfaces.by_name_mut(&name) {
                    surface.every = seconds.map(|seconds| crate::ui::Every {
                        period: std::time::Duration::from_secs(seconds)
                            .max(crate::ui::LEAST_PERIOD),
                        event,
                        last: std::time::Instant::now(),
                        hidden,
                    });
                }
                Ok(())
            }
            UiAction::RemoveRows { name, model, keys } => {
                if let Some(surface) = self.surfaces.by_name_mut(&name) {
                    surface.remove_rows(&model, &keys);
                }
                Ok(())
            }
        }
    }

    /// The surfaces there are.
    #[must_use]
    pub fn surfaces(&self) -> &Surfaces {
        &self.surfaces
    }

    /// When the next timer of a surface that is shown falls due, or an event's command
    /// that is running goes over its time.
    #[must_use]
    pub fn surface_due(&self) -> Option<std::time::Instant> {
        let shown = self.shown_buffers();
        let limits = self
            .sessions
            .values()
            .filter_map(|state| state.running.as_ref())
            .filter(|running| running.limited)
            .map(|running| running.started + EVENT_LIMIT);
        self.surfaces
            .next_due(|buffer| shown.contains(&buffer))
            .into_iter()
            .chain(limits)
            .min()
    }

    /// Stops the commands of surface events that began before `now` less the limit:
    /// the session is told, and the surface counts it as a failure.
    pub fn surface_overdue(&mut self, now: std::time::Instant, effects: &mut Vec<Effect>) {
        let late: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|(_, state)| {
                state.running.as_ref().is_some_and(|running| {
                    running.limited && now.saturating_duration_since(running.started) >= EVENT_LIMIT
                })
            })
            .map(|(&session, _)| session)
            .collect();
        for session in late {
            if self.quit_script(session, effects) {
                effects.push(Effect::Message {
                    session,
                    text: "a surface's event took too long and was stopped".to_owned(),
                });
            }
        }
    }

    /// The buffers some window of a session shows, with the keyboard or not: a surface a
    /// command put beside the one the user is in is on show too.
    fn shown_buffers(&self) -> std::collections::BTreeSet<BufferId> {
        self.sessions
            .values()
            .flat_map(|state| state.windows().map(|window| window.buffer))
            .collect()
    }

    /// Sends each due timer's event to the component, as a session that shows it.
    pub(super) fn surface_tick(&mut self, effects: &mut Vec<Effect>) {
        self.surface_overdue(std::time::Instant::now(), effects);
        let shown = self.shown_buffers();
        let due = self
            .surfaces
            .take_due(std::time::Instant::now(), |buffer| shown.contains(&buffer));
        for (id, event) in due {
            let Some(buffer) = self.surfaces.get(id).map(|surface| surface.buffer) else {
                continue;
            };
            // It runs in the session showing it that last had a key, or in the first
            // session if no window shows it.
            let showing =
                |state: &&super::Session| state.windows().any(|window| window.buffer == buffer);
            let Some(session) = (self.sessions.iter().rev())
                .filter(|(_, state)| showing(state))
                .max_by_key(|(_, state)| state.keyed)
                .or_else(|| self.sessions.iter().next())
                .map(|(&session, _)| session)
            else {
                continue;
            };
            // A command that is running has its outcome taken as the one running: a
            // tick starting another would leave that outcome unclaimed and lost. In a
            // prompt, menu or search it would run on the prompt's buffer. It is tried again
            // shortly: waiting a whole period, a timer due with a shorter one would wait
            // behind it for ever.
            if self
                .sessions
                .get(&session)
                .is_some_and(|state| !state.free())
            {
                if let Some(every) = self.surfaces.get_mut(id).and_then(|s| s.every.as_mut()) {
                    let again = std::time::Instant::now() + std::time::Duration::from_millis(100);
                    every.last = again.checked_sub(every.period).unwrap_or(every.last);
                }
                continue;
            }
            let happened = Happened {
                element: 0,
                event,
                key: String::new(),
                value: String::new(),
            };
            self.surface_happened(session, id, happened, effects);
        }
    }

    /// Has decorations follow the edits of this round, those of the debugger apart,
    /// which have their own.
    pub(super) fn follow_decorations(&mut self, effects: &[Effect]) {
        for effect in effects {
            if let Effect::Changed { buffer, applied } = effect
                && let Some(open) = self.buffers.get(buffer)
            {
                let text = open.buffer.text();
                self.decorations
                    .follow(*buffer, &applied.changes, text, "debug");
            }
        }
        let changed: std::collections::BTreeSet<BufferId> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Changed { buffer, .. } => Some(*buffer),
                _ => None,
            })
            .collect();
        for buffer in changed {
            if let Some(open) = self.buffers.get(&buffer) {
                self.decorations.fit(buffer, open.buffer.text().len());
            }
        }
        self.decorations.settled();
    }

    /// What plugins draw on a buffer's text.
    #[must_use]
    pub fn decorations(&self, buffer: BufferId) -> &[crate::decorate::Decoration] {
        self.decorations.of(buffer)
    }

    /// What decorations have to say of where a session's cursor is: the first hover
    /// content whose bytes hold it.
    #[must_use]
    pub fn decoration_hover(&self, session: SessionId) -> Option<crate::markdown::Rendered> {
        let (buffer, _, head) = self.cursor_place(session)?;
        // What turns off a language server's hover turns this off too.
        let wanted = self.setting_in(buffer, crate::hints::HINT_SETTING);
        if wanted == Some(&crate::Setting::Bool(false)) {
            return None;
        }
        let said = self.decorations(buffer).iter().find(|one| {
            matches!(one.kind, crate::decorate::Kind::Hover { start, end }
                if (start..end).contains(&head))
        })?;
        Some(crate::markdown::render(&said.text)).filter(|said| !said.text.is_empty())
    }

    /// The accessible name of a status item that can be clicked, if it can be.
    #[must_use]
    pub fn segment_action(&self, name: &str) -> Option<&str> {
        self.decorations.action(name)
    }

    /// The surface a buffer holds, if it holds one.
    #[must_use]
    pub fn surface_of(&self, buffer: BufferId) -> Option<&Surface> {
        self.surfaces.of_buffer(buffer)
    }

    /// Whether the surface the session's window shows has this attribute on its root.
    pub(super) fn surface_wants(&self, session: SessionId, attribute: &str) -> bool {
        self.sessions
            .get(&session)
            .and_then(|state| self.surfaces.of_buffer(state.window.buffer))
            .is_some_and(|surface| surface.tree.attributes.contains_key(attribute))
    }

    /// What a key does to the surface the session's window shows, if it shows one that
    /// takes it. Keys that mean something else (`C-x`, `M-x`, `C-g`) are not taken, so
    /// the window commands work as in any window.
    pub(super) fn surface_key(
        &mut self,
        session: SessionId,
        key: Key,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(buffer) = self.sessions.get(&session).map(|state| state.window.buffer) else {
            return false;
        };
        let Some(id) = self.surfaces.of_buffer(buffer).map(|surface| surface.id) else {
            return false;
        };
        let plain = !key.control && !key.meta;
        if plain
            && let KeyCode::Char(c) = key.code
            && self.zoom_picture(id, c)
        {
            return true;
        }
        let typing = self
            .surfaces
            .get(id)
            .and_then(Surface::focused_kind)
            .as_deref()
            == Some("field");
        // S-RET on a surface that names a `newline-key` is that activation.
        if key.code == KeyCode::ShiftEnter
            && let Some(UiData::Text(newline)) = self
                .surfaces
                .get(id)
                .and_then(|surface| surface.tree.attributes.get("newline-key"))
        {
            let happened = Happened {
                element: 0,
                event: "activate".to_owned(),
                key: newline.clone(),
                value: String::new(),
            };
            let pressed = Pressed {
                taken: true,
                changed: false,
                happened: Some(happened),
            };
            return self.surface_pressed(session, id, pressed, effects);
        }
        // A surface whose root has `tab-key` takes TAB as that activation instead of moving
        // between its controls (the agent panel folds a step with it).
        if key
            == (Key {
                code: KeyCode::Tab,
                control: false,
                meta: false,
            })
            && let Some(UiData::Text(tab_key)) = self
                .surfaces
                .get(id)
                .and_then(|surface| surface.tree.attributes.get("tab-key"))
        {
            let happened = Happened {
                element: 0,
                event: "activate".to_owned(),
                key: tab_key.clone(),
                value: String::new(),
            };
            let pressed = Pressed {
                taken: true,
                changed: false,
                happened: Some(happened),
            };
            return self.surface_pressed(session, id, pressed, effects);
        }
        // With `empty-keys` on the root, those plain keys are the surface's while the focused field is
        // empty (the agent panel's p and e while a plan runs).
        if typing
            && plain
            && let KeyCode::Char(c) = key.code
            && let Some(surface) = self.surfaces.get(id)
            && let Some(UiData::Text(keys)) = surface.tree.attributes.get("empty-keys")
            && keys.contains(c)
            && surface.focused_kind().as_deref() == Some("field")
            && surface.focused_value().is_empty()
        {
            let happened = Happened {
                element: 0,
                event: "activate".to_owned(),
                key: format!("quick:{c}"),
                value: String::new(),
            };
            let pressed = Pressed {
                taken: true,
                changed: false,
                happened: Some(happened),
            };
            return self.surface_pressed(session, id, pressed, effects);
        }
        // C-y in a field yanks into it, whatever a mode makes of C-y (Evil scrolls with it).
        if typing
            && key
                == (Key {
                    code: KeyCode::Char('y'),
                    control: true,
                    meta: false,
                })
            && self.registry.get("yank").is_some()
        {
            self.run(session, "yank", Asked::Nothing, effects);
            return true;
        }
        let movement = match key {
            // A field takes what is typed, so that no key that means more elsewhere
            // is lost to it but the plain ones.
            Key {
                code: KeyCode::Char(c),
                ..
            } if typing && plain => Move::Type(c),
            Key {
                code: KeyCode::Backspace,
                ..
            } if typing => Move::Backspace,
            // A field also has its line break (S-RET when the surface has no `newline-key`,
            // and C-j), the key that takes the next character, and the line's ends.
            Key {
                code: KeyCode::ShiftEnter,
                ..
            } if typing => Move::Type('\n'),
            Key {
                code: KeyCode::Delete,
                ..
            } if typing => Move::Delete,
            Key {
                code: KeyCode::Char('d'),
                control: true,
                meta: false,
            } if typing => Move::Delete,
            Key {
                code: KeyCode::Char('j'),
                control: true,
                meta: false,
            } if typing => Move::Type('\n'),
            Key {
                code: KeyCode::Char('a'),
                control: true,
                meta: false,
            } if typing => Move::First,
            Key {
                code: KeyCode::Char('e'),
                control: true,
                meta: false,
            } if typing => Move::Last,
            Key {
                code: KeyCode::Tab,
                control: false,
                meta: false,
            } => Move::NextElement,
            Key {
                code: KeyCode::Tab,
                control: false,
                meta: true,
            } => Move::PreviousElement,
            Key {
                code: KeyCode::Down,
                ..
            } => Move::Next,
            Key {
                code: KeyCode::Up, ..
            } => Move::Previous,
            Key {
                code: KeyCode::PageDown,
                ..
            } => Move::PageDown,
            Key {
                code: KeyCode::PageUp,
                ..
            } => Move::PageUp,
            Key {
                code: KeyCode::Home,
                ..
            } => Move::First,
            Key {
                code: KeyCode::End, ..
            } => Move::Last,
            Key {
                code: KeyCode::Right,
                ..
            } => Move::Expand,
            Key {
                code: KeyCode::Left,
                ..
            } => Move::Collapse,
            Key {
                code: KeyCode::Enter,
                ..
            } if plain => Move::Activate,
            Key {
                code: KeyCode::Char(' '),
                ..
            } if plain => Move::Toggle,
            Key {
                code: KeyCode::Char('n'),
                control: true,
                meta: false,
            } => Move::Next,
            Key {
                code: KeyCode::Char('p'),
                control: true,
                meta: false,
            } => Move::Previous,
            Key {
                code: KeyCode::Char('v'),
                control: true,
                meta: false,
            } => Move::PageDown,
            Key {
                code: KeyCode::Char('v'),
                control: false,
                meta: true,
            } => Move::PageUp,
            Key {
                code: KeyCode::Char('<'),
                control: false,
                meta: true,
            } => Move::First,
            Key {
                code: KeyCode::Char('>'),
                control: false,
                meta: true,
            } => Move::Last,
            Key {
                code: KeyCode::Char('f'),
                control: true,
                meta: false,
            } => Move::Expand,
            Key {
                code: KeyCode::Char('b'),
                control: true,
                meta: false,
            } => Move::Collapse,
            Key {
                code: KeyCode::Char('s'),
                ..
            } if plain => Move::Sort,
            _ => return false,
        };
        let Some(surface) = self.surfaces.get_mut(id) else {
            return false;
        };
        let pressed = surface.press(movement);
        // Moving between elements says where it landed, so that nothing needs seeing.
        if matches!(movement, Move::NextElement | Move::PreviousElement)
            && let Some(text) = self.surfaces.get(id).and_then(Surface::announcement)
        {
            effects.push(Effect::Message { session, text });
        }
        self.surface_pressed(session, id, pressed, effects)
    }

    /// Puts pasted text in the focused field of the surface the session's window shows,
    /// and says whether there was one to take it. A prompt open takes its own paste.
    pub(super) fn surface_paste(
        &mut self,
        session: SessionId,
        text: &str,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(buffer) = self
            .sessions
            .get(&session)
            .filter(|state| state.prompt.is_none())
            .map(|state| state.window.buffer)
        else {
            return false;
        };
        let Some(surface) = self.surfaces.of_buffer(buffer).map(|surface| surface.id) else {
            return false;
        };
        let Some(pressed) = self.surfaces.get_mut(surface).map(|s| s.paste(text)) else {
            return false;
        };
        pressed.taken && self.surface_pressed(session, surface, pressed, effects)
    }

    /// Gives a pasted image to the surface the session's window shows, when its root names
    /// a command `on-paste-image`: that command runs with the image's path for the value.
    pub(super) fn surface_image(
        &mut self,
        session: SessionId,
        path: String,
        effects: &mut Vec<Effect>,
    ) {
        let surface = self
            .sessions
            .get(&session)
            .filter(|state| state.prompt.is_none())
            .and_then(|state| self.surfaces.of_buffer(state.window.buffer));
        let taker = surface.and_then(|surface| match surface.tree.attributes.get("id") {
            Some(UiData::Integer(root)) => {
                let root = u64::try_from(*root).ok()?;
                surface
                    .handler_of(root, "paste-image")
                    .map(|_| (surface.id, root))
            }
            _ => None,
        });
        let Some((id, root)) = taker else {
            let text = "Nothing here takes a pasted image".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        };
        let happened = Happened {
            element: root,
            event: "paste-image".to_owned(),
            key: String::new(),
            value: path,
        };
        self.surface_happened(session, id, happened, effects);
    }

    /// What the zoom keys do to a picture: `+` and `-` take the next size, `0` fits the window
    /// and `1` shows it at its own size. The zoom is a percent in the surface's `zoom`, 0 for a fit.
    fn zoom_picture(&mut self, id: u64, key: char) -> bool {
        const STEPS: [i64; 9] = [10, 25, 50, 75, 100, 150, 200, 400, 800];
        let Some(surface) = self.surfaces.get(id) else {
            return false;
        };
        if surface.owner != "vyne" || surface.component != "image" {
            return false;
        }
        let now = match surface.tree.attributes.get("zoom") {
            Some(UiData::Integer(percent)) if *percent > 0 => *percent,
            _ => 0,
        };
        // A fit counts as the size it is: the next step up or down from the usual one.
        let from = if now == 0 { 100 } else { now };
        let next = match key {
            '+' | '=' => STEPS
                .iter()
                .copied()
                .find(|step| *step > from)
                .unwrap_or(from),
            '-' => STEPS
                .iter()
                .rev()
                .copied()
                .find(|step| *step < from)
                .unwrap_or(from),
            '0' => 0,
            '1' => 100,
            _ => return false,
        };
        let (name, state, mut tree) = (
            surface.name.clone(),
            surface.state.clone(),
            surface.tree.clone(),
        );
        tree.attributes
            .insert("zoom".to_owned(), UiData::Integer(next));
        self.surfaces.update(&name, state, tree).is_ok()
    }

    /// Tells a plugin what happened to an element and says whether the key was taken.
    fn surface_pressed(
        &mut self,
        session: SessionId,
        id: u64,
        pressed: Pressed,
        effects: &mut Vec<Effect>,
    ) -> bool {
        if let Some(happened) = pressed.happened {
            self.surface_happened(session, id, happened, effects);
        }
        pressed.taken
    }

    /// Gives the wheel over a window to the surface it shows, when its root has `wheel`: its
    /// component's handler gets the event `wheel`, with how many lines, less than 0 for up.
    pub(super) fn surface_scroll(
        &mut self,
        session: SessionId,
        window: Option<super::WindowId>,
        lines: i64,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let mut taken = false;
        let mut scroll = |editor: &mut Self| {
            if !editor.surface_wants(session, "wheel") {
                return;
            }
            let id = editor
                .sessions
                .get(&session)
                .and_then(|state| editor.surfaces.of_buffer(state.window.buffer))
                .map(|surface| surface.id);
            if let Some(id) = id {
                taken = true;
                let happened = Happened {
                    element: 0,
                    event: "wheel".to_owned(),
                    key: String::new(),
                    value: lines.to_string(),
                };
                editor.surface_happened(session, id, happened, effects);
            }
        };
        match window {
            Some(window) => self.in_window(session, window, scroll),
            None => scroll(self),
        }
        taken
    }

    /// Something a client says of an element: a click on a row, or what a web page did.
    pub(super) fn surface_used(
        &mut self,
        session: SessionId,
        id: u64,
        element: u64,
        event: &str,
        key: &str,
        effects: &mut Vec<Effect>,
    ) {
        let Some(surface) = self.surfaces.get_mut(id) else {
            return;
        };
        // What a web page did, whose value comes where a row's key would.
        if surface.kind_of(element) == Some("browser") && BROWSER_EVENTS.contains(&event) {
            let happened = Happened {
                element,
                event: event.to_owned(),
                key: match surface.attr(element, "key") {
                    Some(UiData::Text(own)) => own.clone(),
                    _ => String::new(),
                },
                value: key.to_owned(),
            };
            self.surface_happened(session, id, happened, effects);
            return;
        }
        let pressed = surface.clicked(element, event, key);
        self.surface_pressed(session, id, pressed, effects);
    }

    /// Runs what the element names for the event, or the component's handler.
    fn surface_happened(
        &mut self,
        session: SessionId,
        id: u64,
        happened: Happened,
        effects: &mut Vec<Effect>,
    ) {
        let Some(surface) = self.surfaces.get(id) else {
            return;
        };
        let named = surface.handler_of(happened.element, &happened.event);
        let told = [
            surface.name.clone(),
            happened.key,
            happened.event.clone(),
            happened.value,
        ];
        let before = self.next_ticket;
        match named {
            Some(_)
                if told[3].len() > BROWSER_VALUE && BROWSER_EVENTS.contains(&told[2].as_str()) => {}
            Some(command) => self.run(session, &command, Asked::About(&told), effects),
            // Selecting is too frequent to run a handler for unless one is asked for.
            None if happened.event == "select" => {}
            // What a web page sends is untrusted: only a handler the script named gets it,
            // and never an unbounded value.
            None if BROWSER_EVENTS.contains(&happened.event.as_str()) => {}
            None => self.run(session, "ui-event", Asked::About(&told), effects),
        }
        // Only a script this began has the limit, not one that was running already.
        if self.next_ticket > before
            && let Some(running) = self
                .sessions
                .get_mut(&session)
                .and_then(|s| s.running.as_mut())
        {
            running.limited = true;
        }
    }
}
