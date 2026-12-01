//! The tab line of a window: the buffers it has shown, in the order they came to it,
//! less those taken off. See `docs/features/tabs.md`.

use std::collections::BTreeMap;
use std::path::Path;

use super::{Editor, Effect, SessionId};
use crate::{BufferId, Setting, Window, WindowId};

/// The setting that says whether windows have tab lines.
pub const TAB_LINE_SETTING: &str = "tab-line";

/// The lines of text a window gives up to its tab line.
pub const TAB_ROWS: usize = 2;

/// Something a command does to the tabs of the window with the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAction {
    /// Show the buffer of the tab this many to the right, going round at the ends.
    Step(isize),
    /// Move the tab shown this many places to the right, as far as the ends.
    Move(isize),
    /// Take the tab shown off the line, and show its neighbour. The buffer stays.
    Close,
    /// Move the tab shown to the next window, and go there with it.
    ToOtherWindow,
    /// Make a preview tab one that stays.
    Keep,
}

/// A tab of a window's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub buffer: BufferId,
    /// The buffer's name, or as much of its path as tells it from the others.
    pub label: String,
    pub modified: bool,
    /// Whether the next preview takes its place.
    pub preview: bool,
    /// Whether the window shows it.
    pub active: bool,
}

impl Editor {
    /// The tabs of a window, in order.
    pub fn tabs(&self, window: &Window) -> Vec<Tab> {
        let open = window.tabs.iter();
        let open: Vec<_> = open
            .filter_map(|id| Some((*id, self.buffers.get(id)?)))
            .collect();
        let named: Vec<(&str, Option<&Path>)> = open
            .iter()
            .map(|(_, open)| (open.name.as_str(), open.path.as_deref()))
            .collect();
        let labels = tab_labels(&named);
        let open = open.into_iter().zip(labels);
        open.map(|((id, open), label)| Tab {
            buffer: id,
            // What Scheme gave the buffer to read, if anything: see `define-tab-label!`.
            label: open.segment("tab-label").map_or(label, str::to_owned),
            modified: open.buffer.is_modified(),
            preview: window.preview == Some(id),
            active: window.buffer == id,
        })
        .collect()
    }

    /// Brings the tabs of a session's windows up to what they show and what there is.
    pub(super) fn settle_tabs(&mut self, session: SessionId) {
        let buffers = &self.buffers;
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let previewing = state.previewing.take();
        let modified = |id| {
            let open = buffers.get(&id);
            open.is_some_and(|open| open.buffer.is_modified())
        };
        for window in state.windows_mut() {
            window.tabs.retain(|id| buffers.contains_key(id));
            let shown = window.buffer;
            if !window.tabs.contains(&shown) {
                let mut at = window.tabs.len();
                if previewing == Some(shown) {
                    let old = window.preview.replace(shown);
                    let old = old.filter(|&old| !modified(old));
                    let place = |old| window.tabs.iter().position(|&tab| tab == old);
                    if let Some(old) = old.and_then(place) {
                        window.tabs.remove(old);
                        at = old;
                    }
                }
                window.tabs.insert(at, shown);
            }
            // One that has been typed in stays, and so does one that is gone.
            let tabs = &window.tabs;
            window
                .preview
                .take_if(|id| modified(*id) || !tabs.contains(id));
        }
    }

    pub(super) fn change_tabs(
        &mut self,
        session: SessionId,
        action: TabAction,
        effects: &mut Vec<Effect>,
    ) {
        // What the command itself showed is a tab by now.
        self.settle_tabs(session);
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let window = &mut state.window;
        let shown = window.buffer;
        let Some(at) = window.tabs.iter().position(|&tab| tab == shown) else {
            return;
        };
        let count = window.tabs.len();
        let refused = match action {
            TabAction::Keep => {
                window.preview.take_if(|id| *id == shown);
                None
            }
            TabAction::Move(by) => {
                let to = at.saturating_add_signed(by).min(count - 1);
                window.tabs.remove(at);
                window.tabs.insert(to, shown);
                None
            }
            TabAction::Step(by) => {
                // Within the count, so that the sum cannot overflow.
                let by = by.rem_euclid(count as isize) as usize;
                let to = window.tabs[(at + by) % count];
                self.show(session, to);
                None
            }
            TabAction::Close => self.close_tab(session, shown),
            TabAction::ToOtherWindow => {
                let here = window.id;
                let main = state.layout.windows();
                let from = main.iter().position(|&id| id == here);
                let next = from.map(|from| main[(from + 1) % main.len()]);
                match next.filter(|&next| next != here) {
                    None => Some("There is no other window to move the tab to"),
                    Some(next) => {
                        let refused = self.close_tab(session, shown);
                        if refused.is_none() {
                            self.focus_window(session, next);
                            self.show(session, shown);
                        }
                        refused
                    }
                }
            }
        };
        if let Some(text) = refused {
            let text = text.to_owned();
            effects.push(Effect::Message { session, text });
        }
    }

    /// Takes a tab off the line of the window with the focus, showing the one to its
    /// right, or else to its left, if it was shown. Returns why not, if not.
    fn close_tab(&mut self, session: SessionId, id: BufferId) -> Option<&'static str> {
        let state = self.sessions.get(&session)?;
        let tabs = &state.window.tabs;
        let at = tabs.iter().position(|&tab| tab == id)?;
        if state.window.buffer == id {
            let next = tabs.get(at + 1).or_else(|| tabs[..at].last());
            let Some(&next) = next else {
                return Some("This is the window's only tab");
            };
            self.show(session, next);
        }
        let state = self.sessions.get_mut(&session)?;
        state.window.tabs.retain(|&tab| tab != id);
        None
    }

    /// Shows or closes the tab a user clicked.
    pub(super) fn click_tab(
        &mut self,
        session: SessionId,
        window: WindowId,
        buffer: BufferId,
        close: bool,
        effects: &mut Vec<Effect>,
    ) {
        self.settle_tabs(session);
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        // As it is by now: the click may have waited.
        let there = state.windows().find(|found| found.id == window);
        if !there.is_some_and(|found| found.tabs.contains(&buffer)) {
            return;
        }
        self.focus_window(session, window);
        if !close {
            self.show(session, buffer);
        } else if let Some(text) = self.close_tab(session, buffer) {
            let text = text.to_owned();
            effects.push(Effect::Message { session, text });
        }
    }

    pub(super) fn tab_lines_wanted(&self) -> bool {
        self.style.setting(TAB_LINE_SETTING) != Some(&Setting::Bool(false))
    }
}

/// What to call each of some buffers on one line, by its name and the path of its
/// file: the file's name, with as many of the directories above it as it takes to
/// differ from the others of that name.
pub fn tab_labels(buffers: &[(&str, Option<&Path>)]) -> Vec<String> {
    // The parts of what each is of, the last first. A directory listed is named by its
    // path.
    let parts: Vec<Vec<&str>> = buffers
        .iter()
        .map(|&(name, path)| {
            let path = path.and_then(Path::to_str);
            let path = path.or_else(|| name.starts_with('/').then_some(name));
            match path {
                Some(path) => path.rsplit('/').filter(|part| !part.is_empty()).collect(),
                None => vec![name],
            }
        })
        .collect();
    let mut alike: BTreeMap<Option<&str>, Vec<usize>> = BTreeMap::new();
    for (at, parts) in parts.iter().enumerate() {
        alike.entry(parts.first().copied()).or_default().push(at);
    }
    let mut labels = vec![String::new(); buffers.len()];
    for those in alike.values() {
        for &at in those {
            let own = &parts[at];
            let differs = |&take: &usize| {
                those.iter().all(|&other| {
                    let theirs = &parts[other];
                    other == at || theirs.get(..take.min(theirs.len())) != Some(&own[..take])
                })
            };
            let take = (1..=own.len()).find(differs).unwrap_or(own.len());
            let mut label: Vec<&str> = own[..take].to_vec();
            label.reverse();
            labels[at] = match label.is_empty() {
                // The directory above all others.
                true => buffers[at].0.to_owned(),
                false => label.join("/"),
            };
            if buffers[at].0.ends_with('/') && !labels[at].ends_with('/') {
                labels[at].push('/');
            }
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_take_as_much_of_a_path_as_tells_them_apart() {
        let file = |path: &'static str| ("x", Some(Path::new(path)));
        let labels = tab_labels(&[
            file("/a/core/src/lib.rs"),
            file("/a/gui/src/lib.rs"),
            file("/a/gui/src/app.rs"),
            ("*scratch*", None),
            ("/a/gui/", None),
            file("/src/lib.rs"),
        ]);
        assert_eq!(
            labels,
            [
                "core/src/lib.rs",
                "gui/src/lib.rs",
                "app.rs",
                "*scratch*",
                "gui/",
                "src/lib.rs",
            ]
        );
    }
}
