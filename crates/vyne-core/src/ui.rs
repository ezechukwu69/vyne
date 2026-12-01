//! Surfaces: trees of elements that a plugin makes, which a window shows in place of
//! text. See `docs/m20-plugin-ui-plan.md`.
//!
//! The core owns these types and knows nothing of the wire: `vyne-server` turns a
//! [`UiNode`] into a protocol node. A surface is the content of a buffer that holds no
//! text, so panels, tabs and display rules apply to it unchanged.

use std::collections::BTreeMap;

use crate::BufferId;

/// Elements in a tree.
pub const MAX_ELEMENTS: usize = 5_000;
/// Levels of elements one inside another, root included. The wire's own cap.
pub const MAX_DEPTH: usize = 16;
/// Bytes of text in a tree, attributes included.
pub const MAX_TEXT: usize = 256 * 1024;
/// Bytes of a surface's state, as converted.
pub const MAX_STATE: usize = 1024 * 1024;
/// Surfaces one owner may have.
pub const MAX_SURFACES: usize = 64;

/// A value a plugin hands over: part of a tree's attributes or a surface's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiData {
    Bool(bool),
    Integer(i64),
    Text(String),
    List(Vec<UiData>),
    /// Pairs of a key and a value. Only state holds one: a tree's attributes cannot.
    Map(Vec<(String, UiData)>),
}

impl UiData {
    /// Bytes this takes, counting each text, number and flag once, for the limits.
    fn size(&self) -> usize {
        match self {
            Self::Bool(_) => 1,
            Self::Integer(_) => 8,
            Self::Text(text) => text.len(),
            Self::List(list) => list.iter().map(Self::size).sum::<usize>() + list.len(),
            Self::Map(pairs) => pairs.iter().map(|(k, v)| k.len() + v.size() + 1).sum(),
        }
    }

    fn has_map(&self) -> bool {
        match self {
            Self::Map(_) => true,
            Self::List(list) => list.iter().any(Self::has_map),
            _ => false,
        }
    }
}

/// An element: a kind, attributes and the elements inside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiNode {
    pub kind: String,
    pub attributes: BTreeMap<String, UiData>,
    pub children: Vec<UiNode>,
}

/// Checks a tree against the limits. The error says which and by how much.
pub fn check_tree(root: &UiNode) -> Result<(), String> {
    let (mut elements, mut text) = (0, 0);
    walk(root, 1, &mut elements, &mut text)?;
    if elements > MAX_ELEMENTS {
        return Err(format!(
            "a surface has at most {MAX_ELEMENTS} elements, not {elements}"
        ));
    }
    if text > MAX_TEXT {
        return Err(format!("a surface has at most {MAX_TEXT} bytes of text, not {text}"));
    }
    Ok(())
}

fn walk(node: &UiNode, depth: usize, elements: &mut usize, text: &mut usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("a surface nests at most {MAX_DEPTH} elements deep"));
    }
    *elements += 1;
    *text += node.kind.len();
    for (name, value) in &node.attributes {
        if value.has_map() {
            return Err(format!("the attribute {name} of {} holds a table", node.kind));
        }
        *text += name.len() + value.size();
    }
    for child in &node.children {
        // Stops early, so that a tree of millions is not walked to the end.
        if *elements > MAX_ELEMENTS || *text > MAX_TEXT {
            break;
        }
        walk(child, depth + 1, elements, text)?;
    }
    Ok(())
}

/// Checks a state against its limit.
pub fn check_state(state: &UiData) -> Result<(), String> {
    let size = state.size();
    if size > MAX_STATE {
        return Err(format!("a surface's state is at most {MAX_STATE} bytes, not {size}"));
    }
    Ok(())
}

/// What a command asks of the surfaces. The buffer of an `Open` is made by the
/// command's [`crate::Action::SetText`] of the same name, which runs first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    Open {
        name: String,
        component: String,
        state: UiData,
        tree: UiNode,
    },
    Update {
        name: String,
        state: UiData,
        tree: UiNode,
    },
    Close {
        name: String,
    },
}

/// One instance of a component: its state and the tree it last made.
#[derive(Clone, Debug)]
pub struct Surface {
    /// Tells it from the others for as long as it is open, and names it on the wire.
    pub id: u64,
    pub name: String,
    pub component: String,
    /// Who made it: a package, `user` or `vyne`.
    pub owner: String,
    /// The buffer that holds it, which holds no text but a line to say so.
    pub buffer: BufferId,
    /// Changes whenever the tree does.
    pub revision: u64,
    pub tree: UiNode,
    pub state: UiData,
}

/// All the surfaces of an editor.
#[derive(Clone, Debug, Default)]
pub struct Surfaces {
    next: u64,
    list: BTreeMap<u64, Surface>,
}

impl Surfaces {
    /// Opens the surface of a name, or replaces the one there, keeping its number.
    pub fn open(
        &mut self,
        owner: &str,
        name: &str,
        component: &str,
        buffer: BufferId,
        state: UiData,
        tree: UiNode,
    ) -> Result<u64, String> {
        check_tree(&tree)?;
        check_state(&state)?;
        let id = match self.by_name(name).map(|surface| surface.id) {
            Some(id) => id,
            None => {
                let owned = self.list.values().filter(|surface| surface.owner == owner);
                if owned.count() >= MAX_SURFACES {
                    return Err(format!("{owner} has {MAX_SURFACES} surfaces, which is the most"));
                }
                self.next += 1;
                self.next
            }
        };
        let revision = self.list.get(&id).map_or(1, |surface| surface.revision + 1);
        let surface = Surface {
            id,
            name: name.to_owned(),
            component: component.to_owned(),
            owner: owner.to_owned(),
            buffer,
            revision,
            tree,
            state,
        };
        self.list.insert(id, surface);
        Ok(id)
    }

    /// Gives the surface of a name a new state and the tree it makes.
    pub fn update(&mut self, name: &str, state: UiData, tree: UiNode) -> Result<(), String> {
        check_tree(&tree)?;
        check_state(&state)?;
        let Some(surface) = self.list.values_mut().find(|surface| surface.name == name) else {
            return Err(format!("there is no surface named {name}"));
        };
        surface.state = state;
        if surface.tree != tree {
            surface.tree = tree;
            surface.revision += 1;
        }
        Ok(())
    }

    /// Ends the surface of a name, if there is one.
    pub fn close(&mut self, name: &str) -> Option<u64> {
        let id = self.by_name(name)?.id;
        self.list.remove(&id).map(|_| id)
    }

    pub fn by_name(&self, name: &str) -> Option<&Surface> {
        self.list.values().find(|surface| surface.name == name)
    }

    pub fn get(&self, id: u64) -> Option<&Surface> {
        self.list.get(&id)
    }

    /// The surface a buffer holds.
    pub fn of_buffer(&self, buffer: BufferId) -> Option<&Surface> {
        self.list.values().find(|surface| surface.buffer == buffer)
    }

    /// Ends the surfaces whose buffers `open` says are gone, giving their numbers.
    pub fn retain_buffers(&mut self, open: impl Fn(BufferId) -> bool) -> Vec<u64> {
        let gone: Vec<u64> = self
            .list
            .values()
            .filter(|surface| !open(surface.buffer))
            .map(|surface| surface.id)
            .collect();
        for id in &gone {
            self.list.remove(id);
        }
        gone
    }

    pub fn iter(&self) -> impl Iterator<Item = &Surface> {
        self.list.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &str) -> UiNode {
        let mut node = UiNode {
            kind: "text".into(),
            ..UiNode::default()
        };
        node.attributes.insert("text".into(), UiData::Text(words.into()));
        node
    }

    fn deep(levels: usize) -> UiNode {
        let mut node = text("x");
        for _ in 1..levels {
            node = UiNode {
                kind: "box".into(),
                attributes: BTreeMap::new(),
                children: vec![node],
            };
        }
        node
    }

    #[test]
    fn nesting_is_held_at_the_cap() {
        assert!(check_tree(&deep(MAX_DEPTH)).is_ok());
        assert!(check_tree(&deep(MAX_DEPTH + 1)).is_err());
    }

    #[test]
    fn elements_and_text_are_held() {
        let wide = |n| UiNode {
            kind: "column".into(),
            attributes: BTreeMap::new(),
            children: (0..n).map(|_| text("")).collect(),
        };
        assert!(check_tree(&wide(MAX_ELEMENTS - 1)).is_ok());
        assert!(check_tree(&wide(MAX_ELEMENTS)).is_err());
        assert!(check_tree(&text(&"a".repeat(MAX_TEXT - 10))).is_ok());
        assert!(check_tree(&text(&"a".repeat(MAX_TEXT))).is_err());
    }

    #[test]
    fn state_is_held() {
        assert!(check_state(&UiData::Text("a".repeat(MAX_STATE))).is_ok());
        assert!(check_state(&UiData::Text("a".repeat(MAX_STATE + 1))).is_err());
    }

    #[test]
    fn a_table_cannot_be_an_attribute() {
        let mut node = text("x");
        node.attributes
            .insert("bad".into(), UiData::Map(vec![("a".into(), UiData::Bool(true))]));
        assert!(check_tree(&node).is_err());
    }

    #[test]
    fn surfaces_keep_their_number_and_count_by_owner() {
        let mut surfaces = Surfaces::default();
        let open = |surfaces: &mut Surfaces, owner: &str, name: &str| {
            surfaces.open(owner, name, "c", BufferId(1), UiData::Bool(true), text("a"))
        };
        let id = open(&mut surfaces, "user", "one").unwrap();
        assert_eq!(open(&mut surfaces, "user", "one").unwrap(), id);
        assert_eq!(surfaces.get(id).unwrap().revision, 2);
        surfaces.update("one", UiData::Bool(false), text("b")).unwrap();
        assert_eq!(surfaces.get(id).unwrap().revision, 3);
        // The same tree is not a new revision.
        surfaces.update("one", UiData::Bool(true), text("b")).unwrap();
        assert_eq!(surfaces.get(id).unwrap().revision, 3);
        for n in 1..MAX_SURFACES {
            open(&mut surfaces, "user", &format!("s{n}")).unwrap();
        }
        assert!(open(&mut surfaces, "user", "last").is_err());
        assert!(open(&mut surfaces, "other", "last").is_ok());
        assert_eq!(surfaces.close("one"), Some(id));
        assert!(surfaces.update("one", UiData::Bool(true), text("c")).is_err());
    }

    #[test]
    fn a_surface_goes_with_its_buffer() {
        let mut surfaces = Surfaces::default();
        let id = surfaces
            .open("user", "a", "c", BufferId(7), UiData::Bool(true), text("a"))
            .unwrap();
        assert!(surfaces.retain_buffers(|b| b == BufferId(7)).is_empty());
        assert_eq!(surfaces.retain_buffers(|_| false), vec![id]);
        assert!(surfaces.get(id).is_none());
    }
}
