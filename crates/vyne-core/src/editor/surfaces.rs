//! Surfaces in the editor: what a command's requests about them do, and where a view
//! finds them. The tree and its limits are in [`crate::ui`].

use super::Editor;
use crate::BufferId;
use crate::ui::{Surface, Surfaces, UiAction};

/// Who owns what a plugin makes until owners are told apart (plan section 10).
const OWNER: &str = "user";

impl Editor {
    /// Does what a command asked of a surface. An `Open` comes after the command's
    /// text of the same name, which made the buffer that holds the surface.
    pub(super) fn apply_surface(&mut self, action: UiAction) -> Result<(), String> {
        // A surface whose buffer was killed is over.
        let buffers = &self.buffers;
        self.surfaces.retain_buffers(|id| buffers.contains_key(&id));
        match action {
            UiAction::Open {
                name,
                component,
                state,
                tree,
            } => {
                let found = self.buffers.iter().find(|(_, open)| open.name == name);
                let Some((&buffer, _)) = found else {
                    return Err(format!("there is no buffer named {name} to hold a surface"));
                };
                self.surfaces
                    .open(OWNER, &name, &component, buffer, state, tree)
                    .map(drop)
            }
            UiAction::Update { name, state, tree } => self.surfaces.update(&name, state, tree),
            UiAction::Close { name } => {
                self.surfaces.close(&name);
                Ok(())
            }
        }
    }

    /// The surfaces there are.
    #[must_use]
    pub fn surfaces(&self) -> &Surfaces {
        &self.surfaces
    }

    /// The surface a buffer holds, if it holds one.
    #[must_use]
    pub fn surface_of(&self, buffer: BufferId) -> Option<&Surface> {
        self.surfaces.of_buffer(buffer)
    }
}
