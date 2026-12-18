//! Surfaces on the wire: the core's trees turned into protocol nodes, and which of them
//! a client is sent. See `docs/m20-plugin-ui-plan.md` section 6.

use std::collections::{BTreeMap, BTreeSet};

use vyne_core::Editor;
use vyne_core::ui::{Surface, UiData, UiNode};
use vyne_protocol::{Capabilities, Element, Node, ServerMessage, View};

use crate::outbox::Outbox;

/// The version of every kind of element a surface holds, until one changes.
const VERSION: u32 = 1;

fn value(data: &UiData) -> vyne_protocol::Value {
    use vyne_protocol::Value;
    match data {
        UiData::Bool(on) => Value::Bool(*on),
        UiData::Integer(n) => Value::Integer(*n),
        UiData::Text(text) => Value::Text(text.clone()),
        UiData::List(list) => Value::List(list.iter().map(value).collect()),
        // The core refuses a table in a tree, so only state holds one, which is not sent.
        UiData::Map(pairs) => Value::List(
            pairs
                .iter()
                .map(|(key, data)| Value::List(vec![Value::Text(key.clone()), value(data)]))
                .collect(),
        ),
    }
}

/// A picture or web page for a client that did not declare it: one line saying what it
/// is, as a text element, so that the surface still tells what it holds.
fn described(tree: &UiNode) -> Node {
    let word = |name: &str| match tree.attributes.get(name) {
        Some(UiData::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let text = if tree.kind == "browser" {
        format!("[web page: {}] {}", word("label"), word("url"))
    } else {
        format!("[picture: {}]", word("label"))
    };
    Node {
        kind: "text".to_owned(),
        version: VERSION,
        attributes: BTreeMap::from([("text".to_owned(), vyne_protocol::Value::Text(text))]),
        children: Vec::new(),
    }
}

fn node(tree: &UiNode, capabilities: &Capabilities) -> Node {
    if matches!(tree.kind.as_str(), "image" | "browser") && !capabilities.draws(&tree.kind, VERSION)
    {
        return described(tree);
    }
    // A canvas's child is its 'otherwise: what a client that draws cells is sent in its
    // place, and one that paints shapes (canvas 2) is not sent at all.
    if tree.kind == "canvas"
        && let Some(otherwise) = tree.children.first()
    {
        if !capabilities.draws("canvas", 2) {
            return node(otherwise, capabilities);
        }
        return Node {
            children: Vec::new(),
            ..node(
                &UiNode {
                    children: Vec::new(),
                    ..tree.clone()
                },
                capabilities,
            )
        };
    }
    Node {
        kind: tree.kind.clone(),
        version: VERSION,
        attributes: tree
            .attributes
            .iter()
            .map(|(name, data)| (name.clone(), value(data)))
            .collect(),
        children: tree
            .children
            .iter()
            .map(|child| Element::Node(node(child, capabilities)))
            .collect(),
    }
}

/// A row's text with the part the model is narrowed to standing out, or nothing where
/// it is not in it. Only a match that lower-casing leaves in place is marked.
fn matched(text: &str, face: &str, filter: &str) -> Vec<(String, String)> {
    let found = (!filter.is_empty())
        .then(|| text.to_ascii_lowercase().find(&filter.to_ascii_lowercase()))
        .flatten();
    let Some(at) = found else {
        return Vec::new();
    };
    let end = at + filter.len();
    [
        (&text[..at], face),
        (&text[at..end], "accent"),
        (&text[end..], face),
    ]
    .into_iter()
    .filter(|(part, _)| !part.is_empty())
    .map(|(part, face)| (part.to_owned(), face.to_owned()))
    .collect()
}

/// The rows in sight of each list and tree of a surface: those around the cursor.
fn pages(surface: &Surface) -> Vec<vyne_protocol::ModelPage> {
    fn walk<'a>(node: &'a UiNode, into: &mut Vec<&'a UiNode>) {
        if matches!(node.kind.as_str(), "list" | "tree" | "table") {
            into.push(node);
        }
        node.children.iter().for_each(|child| walk(child, into));
    }
    let mut elements = Vec::new();
    walk(&surface.tree, &mut elements);
    let mut pages = Vec::new();
    for element in elements {
        let (Some(UiData::Integer(id)), Some(UiData::Text(model))) = (
            element.attributes.get("id"),
            element.attributes.get("model"),
        ) else {
            continue;
        };
        let shown = surface.shown(&element.kind, model);
        let cursor = surface.cursor_at(&shown, model);
        // A page either side of the cursor, so a client can scroll a little unaided.
        let middle = cursor.unwrap_or(0);
        let first = middle.saturating_sub(vyne_core::ui::PAGE / 2);
        let last = (first + vyne_core::ui::PAGE).min(shown.len());
        let rows = shown[first.min(last)..last]
            .iter()
            .map(|one| (one, surface.filtered(model)))
            .map(|(one, filter)| vyne_protocol::ModelRow {
                key: one.row.key.clone(),
                depth: one.depth,
                children: one.row.children,
                open: one.open,
                icon: one.row.icon.clone(),
                cells: std::iter::once(&one.row.text)
                    .chain(&one.row.cells)
                    .enumerate()
                    .map(|(n, text)| vyne_protocol::Cell {
                        text: text.clone(),
                        face: if n == 0 {
                            one.row.face.clone()
                        } else {
                            one.row.cell_faces.get(n - 1).cloned().unwrap_or_default()
                        },
                        spans: if n == 0 {
                            matched(text, &one.row.face, filter)
                        } else {
                            one.row.cell_spans.get(n - 1).cloned().unwrap_or_default()
                        },
                    })
                    .collect(),
            })
            .collect();
        pages.push(vyne_protocol::ModelPage {
            element: *id as u64,
            first: first as u64,
            total: shown.len() as u64,
            // With `cursor-on-focus`, the one row shown as chosen says where the
            // keyboard is.
            cursor: cursor
                .filter(|_| !surface.lands() || surface.focus == Some(*id as u64))
                .map(|n| n as u64),
            sort: surface.sorts.get(model).map(|&(column, _)| column as u32),
            descending: surface.sorts.get(model).is_some_and(|&(_, down)| down),
            rows,
        });
    }
    pages
}

/// What a client is told of a surface.
pub fn message(surface: &Surface, capabilities: &Capabilities) -> vyne_protocol::Surface {
    vyne_protocol::Surface {
        id: surface.id,
        revision: surface.revision,
        root: node(&surface.tree, capabilities),
        focus: surface.focus,
        pages: pages(surface),
    }
}

/// The surfaces the windows of a view show.
fn named(element: &Element, into: &mut BTreeSet<u64>) {
    match element {
        Element::Window(window) => {
            into.extend(window.surface);
            into.extend(window.popup.as_ref().and_then(|popup| popup.surface));
        }
        Element::Node(node) => node.children.iter().for_each(|child| named(child, into)),
    }
}

fn unname(element: &mut Element) {
    match element {
        Element::Window(window) => {
            window.surface = None;
            // What is not rows is no popup to a client that draws none.
            if window
                .popup
                .as_ref()
                .is_some_and(|popup| popup.surface.is_some())
            {
                window.popup = None;
            }
        }
        Element::Node(node) => node.children.iter_mut().for_each(unname),
    }
}

/// What a connection has been sent of surfaces: the revision of each.
#[derive(Debug, Default)]
pub struct Sent(BTreeMap<u64, u64>);

impl Sent {
    /// Sends the surfaces a view names that the client has not got at their latest, and
    /// forgets those it no longer names, before the view goes. A client that did not
    /// declare `surface` is sent none, and the view does not name them.
    pub fn before(
        &mut self,
        editor: &Editor,
        capabilities: &Capabilities,
        now: &mut View,
        outbox: &Outbox,
    ) {
        if !capabilities.draws("surface", VERSION) {
            unname(&mut now.root);
            return;
        }
        let mut wanted = BTreeSet::new();
        named(&now.root, &mut wanted);
        for id in &wanted {
            let Some(surface) = editor.surfaces().get(*id) else {
                continue;
            };
            if self.0.get(id) != Some(&surface.revision) {
                outbox.push(ServerMessage::Surface(Box::new(message(
                    surface,
                    capabilities,
                ))));
                self.0.insert(*id, surface.revision);
            }
        }
        let gone: Vec<u64> = self
            .0
            .keys()
            .filter(|id| !wanted.contains(id))
            .copied()
            .collect();
        for id in gone {
            self.0.remove(&id);
            outbox.push(ServerMessage::Dropped { surface: id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_goes_over_as_nodes() {
        let mut tree = UiNode {
            kind: "column".into(),
            ..UiNode::default()
        };
        let mut text = UiNode {
            kind: "text".into(),
            ..UiNode::default()
        };
        text.attributes
            .insert("text".into(), UiData::Text("hi".into()));
        tree.children.push(text);
        let sent = node(&tree, &Capabilities::default());
        assert_eq!(sent.kind, "column");
        let Element::Node(child) = &sent.children[0] else {
            panic!("a node")
        };
        assert_eq!(
            child.attributes["text"],
            vyne_protocol::Value::Text("hi".into())
        );
    }

    #[test]
    fn a_canvas_with_an_otherwise_sends_it_to_a_client_that_draws_cells() {
        let lines = UiNode {
            kind: "text".into(),
            ..UiNode::default()
        };
        let mut drawing = UiNode {
            kind: "canvas".into(),
            children: vec![lines],
            ..UiNode::default()
        };
        drawing
            .attributes
            .insert("label".into(), UiData::Text("graph".into()));
        assert_eq!(node(&drawing, &Capabilities::default()).kind, "text");
        let window = Capabilities {
            versions: BTreeMap::from([("canvas".to_owned(), 2)]),
            ..Capabilities::default()
        };
        let sent = node(&drawing, &window);
        assert_eq!(sent.kind, "canvas");
        assert!(sent.children.is_empty());
    }

    #[test]
    fn a_client_that_cannot_draw_pictures_is_sent_a_line() {
        let mut picture = UiNode {
            kind: "image".into(),
            ..UiNode::default()
        };
        picture
            .attributes
            .insert("label".into(), UiData::Text("logo".into()));
        let plain = node(&picture, &Capabilities::default());
        assert_eq!(plain.kind, "text");
        assert_eq!(
            plain.attributes["text"],
            vyne_protocol::Value::Text("[picture: logo]".into())
        );
        let drawing = Capabilities {
            versions: BTreeMap::from([("image".to_owned(), 1)]),
            ..Capabilities::default()
        };
        assert_eq!(node(&picture, &drawing).kind, "image");
        let mut page = UiNode {
            kind: "browser".into(),
            ..UiNode::default()
        };
        page.attributes
            .insert("label".into(), UiData::Text("docs".into()));
        page.attributes
            .insert("url".into(), UiData::Text("https://a.test/".into()));
        assert_eq!(
            node(&page, &drawing).attributes["text"],
            vyne_protocol::Value::Text("[web page: docs] https://a.test/".into())
        );
    }
}
