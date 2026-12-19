//! Surfaces: trees of elements that a plugin makes, which a window shows in place of
//! text. See `docs/m20-plugin-ui-plan.md`.
//!
//! The core owns these types and knows nothing of the wire: `vyne-server` turns a
//! [`UiNode`] into a protocol node. A surface is the content of a buffer that holds no
//! text, so panels, tabs and display rules apply to it unchanged.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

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
/// Rows of one model, and rows in one batch given for it.
pub const MAX_ROWS: usize = 1_000_000;
pub const MAX_BATCH: usize = 50_000;
/// Rows of a model sent to a client at once, around the cursor.
pub const PAGE: usize = 500;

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
        return Err(format!(
            "a surface has at most {MAX_TEXT} bytes of text, not {text}"
        ));
    }
    Ok(())
}

fn walk(node: &UiNode, depth: usize, elements: &mut usize, text: &mut usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("a surface nests at most {MAX_DEPTH} elements deep"));
    }
    *elements += 1;
    *text += node.kind.len();
    // What can have the keyboard, or is a picture, must say what it is to someone who
    // cannot see it.
    if (CONTROLS.contains(&node.kind.as_str())
        || matches!(
            node.kind.as_str(),
            "list" | "tree" | "table" | "canvas" | "image" | "browser"
        ))
        && !matches!(node.attributes.get("label"), Some(UiData::Text(label)) if !label.trim().is_empty())
    {
        return Err(format!(
            "a {} needs a label (the option 'label \"text\"), which is read out when it has the keyboard",
            node.kind
        ));
    }
    for (name, value) in &node.attributes {
        if value.has_map() {
            return Err(format!(
                "the attribute {name} of {} holds a table",
                node.kind
            ));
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
        return Err(format!(
            "a surface's state is at most {MAX_STATE} bytes, not {size}"
        ));
    }
    Ok(())
}

/// What a command asks of the surfaces. The buffer of an `Open` is made by the
/// command's [`crate::Action::SetText`] of the same name, which runs first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    Open {
        name: String,
        /// Who made it: a package, `user` or `vyne`.
        owner: String,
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
    /// A render of a surface failed, with this reason.
    Failed {
        name: String,
        why: String,
    },
    /// Draw on a buffer's text, as an owner's mark of a key.
    Decorate {
        buffer: String,
        decoration: crate::decorate::Decoration,
    },
    /// Take back the owner's marks of a buffer, of one key or all.
    Undecorate {
        buffer: String,
        owner: String,
        key: Option<String>,
    },
    /// Say a status item can be clicked (a label), or not (empty).
    SegmentAction {
        name: String,
        owner: String,
        label: String,
    },
    /// Take back everything of an owner that is not a surface.
    ForgetOwner {
        owner: String,
    },
    /// Narrow the rows of a model to those with this text in a cell (any case).
    Filter {
        name: String,
        model: String,
        text: String,
    },
    /// Show a surface at the cursor, or with an empty name none.
    Popup {
        name: String,
        /// Above the cursor's line where there is room, and not below.
        above: bool,
        /// How many characters before the cursor it begins.
        back: u32,
    },
    /// Put a model's cursor on a key ("" leaves it) and replace which of its nodes are
    /// open with these keys.
    View {
        name: String,
        model: String,
        cursor: String,
        open: Vec<String>,
    },
    /// Give the keyboard to the element that shows a model.
    Focus {
        name: String,
        model: String,
    },
    /// Sort a table's rows by a column, from zero.
    Sort {
        name: String,
        model: String,
        column: usize,
        descending: bool,
    },
    /// Send the component's handler this event every so many seconds while the surface
    /// is shown; none ends it.
    Every {
        name: String,
        seconds: Option<u64>,
        event: String,
        /// Whether it fires while no window shows the surface too.
        hidden: bool,
    },
    /// Fill a model of a surface with rows, or add to it.
    Rows {
        name: String,
        model: String,
        rows: Vec<Row>,
        add: bool,
    },
    /// Take rows, and what is under them, out of a model.
    RemoveRows {
        name: String,
        model: String,
        keys: Vec<String>,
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
    /// Rows for the lists and trees, by the name of the model.
    pub models: BTreeMap<String, Vec<Row>>,
    /// The row each model has the cursor on, by key.
    pub cursors: BTreeMap<String, String>,
    /// The tree nodes that are open, as a model and a key.
    pub open: BTreeSet<(String, String)>,
    /// The element with the keyboard, by its `id`.
    pub focus: Option<u64>,
    /// How many renders or updates in a row were refused. Three stop the surface.
    pub failures: u8,
    /// The column and direction each table is sorted by, and the text each model's rows
    /// are narrowed to. Neither calls Scheme.
    pub sorts: BTreeMap<String, (usize, bool)>,
    pub filters: BTreeMap<String, String>,
    /// An event to send the plugin on a schedule while the surface is shown.
    pub every: Option<Every>,
}

/// A timer of a surface.
#[derive(Clone, Debug)]
pub struct Every {
    pub period: Duration,
    pub event: String,
    pub last: Instant,
    /// Whether it fires while no window shows the surface too.
    pub hidden: bool,
}

/// The shortest period of a timer.
pub const LEAST_PERIOD: Duration = Duration::from_secs(1);

/// All the surfaces of an editor.
#[derive(Clone, Debug, Default)]
pub struct Surfaces {
    next: u64,
    list: BTreeMap<u64, Surface>,
    /// The surface shown at the cursor of the window with the keyboard, by name.
    popup: Option<(String, bool, u32)>,
}

impl Surfaces {
    /// Every surface's name, model and the key of the row its cursor is on.
    pub fn cursor_keys(&self) -> Vec<(String, String, String)> {
        self.list
            .values()
            .flat_map(|s| {
                s.cursors
                    .iter()
                    .map(|(m, k)| (s.name.clone(), m.clone(), k.clone()))
            })
            .collect()
    }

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
        let mut tree = tree;
        number(&mut tree);
        keep_carets(&mut tree, self.by_name(name).map(|surface| &surface.tree));
        let id = match self.by_name(name).map(|surface| surface.id) {
            Some(id) => id,
            None => {
                let owned = self.list.values().filter(|surface| surface.owner == owner);
                if owned.count() >= MAX_SURFACES {
                    return Err(format!(
                        "{owner} has {MAX_SURFACES} surfaces, which is the most"
                    ));
                }
                self.next += 1;
                self.next
            }
        };
        let revision = self.list.get(&id).map_or(1, |surface| surface.revision + 1);
        // Opened again, it keeps its rows and where the user was, as defining a
        // component again keeps state.
        let before = self.list.remove(&id);
        let asked = before.as_ref().map_or_else(Vec::new, |b| asking(&b.tree));
        let mut surface = Surface {
            id,
            name: name.to_owned(),
            component: component.to_owned(),
            owner: owner.to_owned(),
            buffer,
            revision,
            tree,
            state,
            models: BTreeMap::new(),
            cursors: BTreeMap::new(),
            open: BTreeSet::new(),
            focus: None,
            failures: 0,
            sorts: BTreeMap::new(),
            filters: BTreeMap::new(),
            every: None,
        };
        if let Some(before) = before {
            surface.models = before.models;
            surface.cursors = before.cursors;
            surface.open = before.open;
            surface.focus = before.focus;
            surface.sorts = before.sorts;
            surface.filters = before.filters;
            surface.every = before.every;
        }
        surface.settle();
        surface.grant(&asked);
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
        let mut tree = tree;
        number(&mut tree);
        keep_carets(&mut tree, Some(&surface.tree));
        surface.state = state;
        surface.failures = 0;
        if surface.tree != tree {
            let asked = asking(&surface.tree);
            surface.tree = tree;
            surface.revision += 1;
            surface.settle();
            surface.grant(&asked);
        }
        Ok(())
    }

    /// Counts a refused render or update of a surface. The third in a row stops it: its
    /// tree becomes a box saying so, which takes no keys. Returns what to tell the user.
    pub fn failed(&mut self, name: &str, why: &str) -> String {
        let Some(surface) = self.list.values_mut().find(|surface| surface.name == name) else {
            return format!("{name}: {why}");
        };
        surface.failures = surface.failures.saturating_add(1);
        if surface.failures >= STOP_AFTER {
            surface.stop(&format!(
                "{name}: stopped after errors; the last was: {why}"
            ));
            return format!("{name} stopped after {STOP_AFTER} errors: {why}");
        }
        format!("{name}: {why}")
    }

    /// Stops the surfaces that are not Vyne's, after the script engine was rebuilt:
    /// what drew them is gone. Their state is kept, so that they resume if the plugin
    /// is loaded and opens them again. Returns their names.
    pub fn stop_foreign(&mut self) -> Vec<String> {
        let mut stopped = Vec::new();
        for surface in self
            .list
            .values_mut()
            .filter(|surface| surface.owner != "vyne")
        {
            let why = format!(
                "{}: stopped, the script runtime was restarted",
                surface.name
            );
            surface.stop(&why);
            stopped.push(surface.name.clone());
        }
        stopped
    }

    /// Ends the surface of a name, if there is one.
    pub fn close(&mut self, name: &str) -> Option<u64> {
        let id = self.by_name(name)?.id;
        self.list.remove(&id).map(|_| id)
    }

    pub fn by_name(&self, name: &str) -> Option<&Surface> {
        self.list.values().find(|surface| surface.name == name)
    }

    /// Shows the surface of a name at the cursor, or with an empty name takes it away.
    pub fn set_popup(&mut self, name: &str, above: bool, back: u32) {
        self.popup = (!name.is_empty()).then(|| (name.to_owned(), above, back));
    }

    /// The number of the surface shown at the cursor, if it is still open.
    pub fn popup(&self) -> Option<u64> {
        self.by_name(&self.popup.as_ref()?.0)
            .map(|surface| surface.id)
    }

    /// Whether the surface at the cursor goes above it, and how far back it begins.
    pub fn popup_place(&self) -> (bool, u32) {
        self.popup
            .as_ref()
            .map_or((false, 0), |(_, above, back)| (*above, *back))
    }

    pub fn get(&self, id: u64) -> Option<&Surface> {
        self.list.get(&id)
    }

    /// The first moment a timer falls due of a surface that `shown` says is on show, or
    /// of one whose timer fires hidden.
    pub fn next_due(&self, shown: impl Fn(BufferId) -> bool) -> Option<Instant> {
        self.list
            .values()
            .filter(|surface| {
                surface.every.as_ref().is_some_and(|every| every.hidden) || shown(surface.buffer)
            })
            .filter_map(Surface::due)
            .min()
    }

    /// The surfaces whose timers are due at `now` and on show, with their events,
    /// counting each from now.
    pub fn take_due(
        &mut self,
        now: Instant,
        shown: impl Fn(BufferId) -> bool,
    ) -> Vec<(u64, String)> {
        let mut due = Vec::new();
        let wanted = |surface: &&mut Surface| {
            surface.every.as_ref().is_some_and(|every| every.hidden) || shown(surface.buffer)
        };
        for surface in self.list.values_mut().filter(wanted) {
            if let Some(every) = surface.every.as_mut()
                && every.last + every.period <= now
            {
                every.last = now;
                due.push((surface.id, every.event.clone()));
            }
        }
        due
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Surface> {
        self.list.get_mut(&id)
    }

    pub fn by_name_mut(&mut self, name: &str) -> Option<&mut Surface> {
        self.list.values_mut().find(|surface| surface.name == name)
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

/// Gives every element an `id` attribute, counting from 1 in reading order, which is
/// how a client and a keypress name one.
/// The elements of a tree that ask for the keyboard, by id and by what they are (kind,
/// label and key), which stays the same when elements are added before them.
fn asking_ids(root: &UiNode) -> Vec<(u64, String)> {
    fn walk(node: &UiNode, into: &mut Vec<(u64, String)>) {
        if node.attributes.get("focus") == Some(&UiData::Bool(true))
            && let Some(UiData::Integer(id)) = node.attributes.get("id")
        {
            let text = |name: &str| match node.attributes.get(name) {
                Some(UiData::Text(text)) => text.clone(),
                _ => String::new(),
            };
            into.push((
                *id as u64,
                format!("{}\u{1f}{}\u{1f}{}", node.kind, text("label"), text("key")),
            ));
        }
        node.children.iter().for_each(|child| walk(child, into));
    }
    let mut found = Vec::new();
    walk(root, &mut found);
    found
}

fn asking(root: &UiNode) -> Vec<String> {
    asking_ids(root).into_iter().map(|(_, who)| who).collect()
}

pub fn number(root: &mut UiNode) {
    fn walk(node: &mut UiNode, next: &mut i64) {
        node.attributes.insert("id".into(), UiData::Integer(*next));
        *next += 1;
        for child in &mut node.children {
            walk(child, next);
        }
    }
    walk(root, &mut 1);
}

/// Gives each field of a new tree the caret it had in the old one when its text is still
/// the same, and otherwise puts the caret at the end of the text. A field is the old one of
/// its number, or, as what is before it may have grown, the old one of its label.
fn keep_carets(tree: &mut UiNode, old: Option<&UiNode>) {
    type Carets = (
        BTreeMap<i64, (i64, String)>,
        BTreeMap<String, (i64, String)>,
    );
    fn old_carets(node: &UiNode, into: &mut Carets) {
        if let (Some(UiData::Integer(id)), Some(UiData::Integer(caret)), Some(UiData::Text(v))) = (
            node.attributes.get("id"),
            node.attributes.get("caret"),
            node.attributes.get("value"),
        ) {
            into.0.insert(*id, (*caret, v.clone()));
            if let Some(UiData::Text(label)) = node.attributes.get("label") {
                into.1.insert(label.clone(), (*caret, v.clone()));
            }
        }
        node.children
            .iter()
            .for_each(|child| old_carets(child, into));
    }
    fn walk(node: &mut UiNode, old: &Carets) {
        if node.kind == "field" {
            let value = match node.attributes.get("value") {
                Some(UiData::Text(value)) => value.clone(),
                _ => String::new(),
            };
            let end = value.chars().count() as i64;
            let same = |found: Option<&(i64, String)>| {
                found
                    .filter(|(_, was)| *was == value)
                    .map(|(caret, _)| (*caret).clamp(0, end))
            };
            let kept = match (node.attributes.get("id"), node.attributes.get("label")) {
                (Some(UiData::Integer(id)), _) if old.0.contains_key(id) => same(old.0.get(id)),
                (_, Some(UiData::Text(label))) => same(old.1.get(label)),
                _ => None,
            };
            node.attributes
                .insert("caret".into(), UiData::Integer(kept.unwrap_or(end)));
        }
        node.children.iter_mut().for_each(|child| walk(child, old));
    }
    let mut carets = Carets::default();
    if let Some(old) = old {
        old_carets(old, &mut carets);
    }
    walk(tree, &carets);
}

/// A row of a model, which a list or tree shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    /// The key of the row this is under, for a tree. `None` for a root, and always for
    /// a list.
    pub parent: Option<String>,
    pub text: String,
    /// The name of a face, or empty for the usual.
    pub face: String,
    pub icon: String,
    /// The cells of a table after the first, which is `text`.
    pub cells: Vec<String>,
    /// The face of each of those cells (empty for the row's own), as far as it names them.
    pub cell_faces: Vec<String>,
    /// The spans of each of those cells that is drawn in several faces, as text and face
    /// (empty for a cell of one face); `cells` holds their text joined.
    pub cell_spans: Vec<Vec<(String, String)>>,
    /// Whether it has children, loaded or not: a tree marks it as one to open.
    pub children: bool,
}

/// A row as shown: the rows in order, with a tree's closed nodes' children left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown<'a> {
    pub row: &'a Row,
    pub depth: u32,
    pub open: bool,
}

/// The kinds of element that take keys of their own and hold no rows.
pub const CONTROLS: [&str; 5] = ["button", "toggle", "field", "choice", "link"];

/// The most bytes of a field's text.
pub const MAX_FIELD: usize = 4096;

/// What a key press or a click on an element asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Next,
    Previous,
    PageDown,
    PageUp,
    First,
    Last,
    Activate,
    /// Marks or switches the row or element.
    Toggle,
    Expand,
    Collapse,
    /// Sorts a table by the next column, and by the same one the other way round once
    /// the columns are done.
    Sort,
    NextElement,
    PreviousElement,
    /// A character typed into a field.
    Type(char),
    /// A character taken back from a field.
    Backspace,
    /// The character after the caret of a field taken away.
    Delete,
}

/// What an element did that a plugin may want to hear of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Happened {
    pub element: u64,
    /// `activate`, `expand`, `collapse`, `select` or `toggle`.
    pub event: String,
    /// The key of the row, or empty.
    pub key: String,
    /// What a control says: `true` or `false` for a toggle, the text of a field, the
    /// number of the option of a choice. Empty for the rest.
    pub value: String,
}

/// What `press` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pressed {
    /// Whether the surface took the key, so that it goes no further.
    pub taken: bool,
    /// Whether what a client shows changed.
    pub changed: bool,
    pub happened: Option<Happened>,
}

/// The rows a client moves by for a page.
const PAGE_ROWS: usize = 10;

/// Refused renders or updates in a row that stop a surface.
pub const STOP_AFTER: u8 = 3;

impl Surface {
    /// Replaces the tree with a box that says why, and takes the keyboard from it: it
    /// takes no events until it is opened again.
    pub fn stop(&mut self, why: &str) {
        let mut text = UiNode {
            kind: "text".into(),
            ..UiNode::default()
        };
        text.attributes
            .insert("text".into(), UiData::Text(why.to_owned()));
        text.attributes
            .insert("face".into(), UiData::Text("ui-error".into()));
        let mut frame = UiNode {
            kind: "box".into(),
            children: vec![text],
            ..UiNode::default()
        };
        frame
            .attributes
            .insert("title".into(), UiData::Text(self.name.clone()));
        number(&mut frame);
        self.tree = frame;
        self.focus = None;
        self.revision += 1;
    }

    /// The elements that can have the keyboard: those that hold a model.
    fn focusable(&self) -> Vec<(u64, String, String)> {
        fn walk(node: &UiNode, into: &mut Vec<(u64, String, String)>) {
            if matches!(node.kind.as_str(), "list" | "tree" | "table")
                && let (Some(UiData::Integer(id)), Some(UiData::Text(model))) =
                    (node.attributes.get("id"), node.attributes.get("model"))
            {
                into.push((*id as u64, node.kind.clone(), model.clone()));
            }
            // A 'click-only button is for the mouse: it never takes the keyboard.
            if CONTROLS.contains(&node.kind.as_str())
                && node.attributes.get("click-only") != Some(&UiData::Bool(true))
                && let Some(UiData::Integer(id)) = node.attributes.get("id")
            {
                into.push((*id as u64, node.kind.clone(), String::new()));
            }
            node.children.iter().for_each(|child| walk(child, into));
        }
        let mut found = Vec::new();
        walk(&self.tree, &mut found);
        found
    }

    /// Keeps the focus on an element that is there, and gives the first one the
    /// keyboard when none has it.
    fn settle(&mut self) {
        let order = self.focusable();
        if !order.iter().any(|(id, ..)| Some(*id) == self.focus) {
            self.focus = order.first().map(|(id, ..)| *id);
        }
    }

    /// Gives the keyboard to an element that asks for it ('focus #t) and did not ask
    /// before, so asking again each render does not take it back after TAB away.
    fn grant(&mut self, before: &[String]) {
        let ids = self.focusable();
        if let Some(id) = asking_ids(&self.tree)
            .into_iter()
            .find(|(id, who)| !before.contains(who) && ids.iter().any(|f| f.0 == *id))
            .map(|(id, _)| id)
        {
            self.focus = Some(id);
        }
    }

    /// Gives the keyboard to the element that shows a model, or to the field or other
    /// control whose `'key` it is.
    pub fn focus_model(&mut self, model: &str) {
        let found = self.focusable().into_iter().find(|(id, kind, of)| {
            of == model
                || (CONTROLS.contains(&kind.as_str())
                    && matches!(self.attr(*id, "key"), Some(UiData::Text(key)) if key == model))
        });
        if let Some((id, ..)) = found {
            self.focus = Some(id);
            self.land();
            self.revision += 1;
        }
    }

    /// Puts the cursor of the focused list, tree or table on its first row, if it is on
    /// none that is shown.
    fn land(&mut self) {
        let Some((_, kind, model)) = self.focused() else {
            return;
        };
        let shown = self.shown(&kind, &model);
        if self.cursor_at(&shown, &model).is_some() {
            return;
        }
        if let Some(first) = shown.first().map(|one| one.row.key.clone()) {
            self.cursors.insert(model, first);
        }
    }

    /// Whether the root asks for a cursor wherever the keyboard is (`cursor-on-focus`).
    #[must_use]
    pub fn lands(&self) -> bool {
        let asked = self.tree.attributes.get("cursor-on-focus");
        matches!(asked, Some(UiData::Bool(true)))
    }

    /// What to say when the element that has the keyboard changes: its label, what it
    /// is, and where it stands (a toggle's setting, a field's text, a choice's option).
    #[must_use]
    pub fn announcement(&self) -> Option<String> {
        let (id, kind, _) = self.focused()?;
        let label = match self.attr(id, "label") {
            Some(UiData::Text(label)) => label.clone(),
            _ => String::new(),
        };
        let more = match kind.as_str() {
            "toggle" => {
                let on = matches!(self.attr(id, "checked"), Some(UiData::Bool(true)));
                format!(", {}", if on { "on" } else { "off" })
            }
            "field" => match self.attr(id, "value") {
                Some(UiData::Text(value)) if !value.is_empty() => format!(", {value}"),
                _ => ", empty".to_owned(),
            },
            "choice" => {
                let at = match self.attr(id, "selected") {
                    Some(UiData::Integer(n)) => usize::try_from(*n).unwrap_or(0),
                    _ => 0,
                };
                match self.attr(id, "options") {
                    Some(UiData::List(options)) => match options.get(at) {
                        Some(UiData::Text(option)) => format!(", {option}"),
                        _ => String::new(),
                    },
                    _ => String::new(),
                }
            }
            _ => String::new(),
        };
        let name = match kind.as_str() {
            "field" => "text field",
            "choice" => "choice",
            other => other,
        };
        Some(format!("{label}, {name}{more}"))
    }

    /// The kind of the element that has the keyboard, if one does.
    #[must_use]
    pub fn focused_kind(&self) -> Option<String> {
        self.focused().map(|(_, kind, _)| kind)
    }

    /// The text of the focused field, empty if the focus is on none.
    #[must_use]
    pub fn focused_value(&self) -> String {
        match self.focused() {
            Some((id, kind, _)) if kind == "field" => match self.attr(id, "value") {
                Some(UiData::Text(text)) => text.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    /// The model and kind of the focused element.
    fn focused(&self) -> Option<(u64, String, String)> {
        self.focusable()
            .into_iter()
            .find(|(id, ..)| Some(*id) == self.focus)
    }

    /// The rows of a model as they are shown, in order.
    pub fn shown(&self, kind: &str, model: &str) -> Vec<Shown<'_>> {
        let Some(rows) = self.models.get(model) else {
            return Vec::new();
        };
        if kind != "tree" {
            let wanted = self.filters.get(model).map(|text| text.to_lowercase());
            let mut shown: Vec<&Row> = rows
                .iter()
                .filter(|row| {
                    wanted.as_ref().is_none_or(|text| {
                        text.is_empty()
                            || std::iter::once(&row.text)
                                .chain(&row.cells)
                                .any(|cell| cell.to_lowercase().contains(text.as_str()))
                    })
                })
                .collect();
            if let Some(&(column, descending)) = self.sorts.get(model) {
                let cell = |row: &Row| -> String {
                    if column == 0 {
                        row.text.clone()
                    } else {
                        row.cells.get(column - 1).cloned().unwrap_or_default()
                    }
                };
                shown.sort_by(|a, b| {
                    let (a, b) = (cell(a), cell(b));
                    // Numbers by value, the rest by text.
                    let order = match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                        (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                        _ => a.to_lowercase().cmp(&b.to_lowercase()),
                    };
                    if descending { order.reverse() } else { order }
                });
            }
            // A table whose rows are marked as having children groups them: a heading row
            // (marked) and the rows under it (its key as their parent), each group sorted
            // and filtered by itself, and a heading with nothing left under it hidden
            // by a filter. Without marked rows a table is one list, as before.
            if kind == "table" && rows.iter().any(|row| row.children) {
                let filtered = self.filters.get(model).is_some_and(|text| !text.is_empty());
                let mut grouped: Vec<&Row> = Vec::new();
                for head in rows.iter().filter(|row| row.children) {
                    let under: Vec<&Row> = shown
                        .iter()
                        .copied()
                        .filter(|row| {
                            !row.children && row.parent.as_deref() == Some(head.key.as_str())
                        })
                        .collect();
                    if under.is_empty() && filtered {
                        continue;
                    }
                    grouped.push(head);
                    grouped.extend(under);
                }
                shown = grouped;
            }
            return shown
                .into_iter()
                .map(|row| Shown {
                    row,
                    depth: 0,
                    open: false,
                })
                .collect();
        }
        let mut children: BTreeMap<Option<&str>, Vec<&Row>> = BTreeMap::new();
        for row in rows {
            children.entry(row.parent.as_deref()).or_default().push(row);
        }
        let mut out = Vec::new();
        // A stack, so that a deep tree does not run the stack out.
        let mut stack: Vec<(&Row, u32)> = children
            .get(&None)
            .map(|roots| roots.iter().rev().map(|row| (*row, 0)).collect())
            .unwrap_or_default();
        while let Some((row, depth)) = stack.pop() {
            let open = row.children && self.open.contains(&(model.to_owned(), row.key.clone()));
            out.push(Shown { row, depth, open });
            if open && let Some(below) = children.get(&Some(row.key.as_str())) {
                stack.extend(below.iter().rev().map(|row| (*row, depth + 1)));
            }
            if out.len() >= MAX_ROWS {
                break;
            }
        }
        out
    }

    /// The text a model is narrowed to, or empty.
    pub fn filtered(&self, model: &str) -> &str {
        self.filters.get(model).map_or("", String::as_str)
    }

    /// The place of the cursor among the rows shown, if it is on one.
    pub fn cursor_at(&self, shown: &[Shown<'_>], model: &str) -> Option<usize> {
        let key = self.cursors.get(model)?;
        shown.iter().position(|one| &one.row.key == key)
    }

    /// Replaces the rows of a model, or with `add` adds to them, a row of the same key
    /// replacing the one there.
    pub fn set_rows(&mut self, model: &str, rows: Vec<Row>, add: bool) -> Result<(), String> {
        if rows.len() > MAX_BATCH {
            return Err(format!(
                "a batch of rows is at most {MAX_BATCH}, not {}",
                rows.len()
            ));
        }
        let held = self.models.entry(model.to_owned()).or_default();
        if !add {
            held.clear();
        }
        for row in rows {
            match held.iter_mut().find(|had| had.key == row.key) {
                Some(had) => *had = row,
                None => held.push(row),
            }
        }
        if held.len() > MAX_ROWS {
            held.truncate(MAX_ROWS);
            return Err(format!("a model holds at most {MAX_ROWS} rows"));
        }
        if self.lands() {
            self.land();
        }
        self.revision += 1;
        Ok(())
    }

    /// Takes the rows of these keys, and what is under them, out of a model.
    pub fn remove_rows(&mut self, model: &str, keys: &[String]) {
        let Some(held) = self.models.get_mut(model) else {
            return;
        };
        let mut gone: BTreeSet<String> = keys.iter().cloned().collect();
        loop {
            let before = gone.len();
            for row in held.iter() {
                if row
                    .parent
                    .as_ref()
                    .is_some_and(|parent| gone.contains(parent))
                {
                    gone.insert(row.key.clone());
                }
            }
            if gone.len() == before {
                break;
            }
        }
        held.retain(|row| !gone.contains(&row.key));
        self.revision += 1;
    }

    /// Does what a key asks of the focused element.
    pub fn press(&mut self, movement: Move) -> Pressed {
        let order = self.focusable();
        if order.is_empty() {
            return Pressed::default();
        }
        let at = order.iter().position(|(id, ..)| Some(*id) == self.focus);
        match movement {
            Move::NextElement | Move::PreviousElement => {
                let count = order.len();
                let to = match (movement, at) {
                    (Move::NextElement, Some(n)) => (n + 1) % count,
                    (_, Some(n)) => (n + count - 1) % count,
                    _ => 0,
                };
                self.focus = Some(order[to].0);
                if self.lands() {
                    self.land();
                }
                self.revision += 1;
                return Pressed {
                    taken: true,
                    changed: true,
                    happened: None,
                };
            }
            _ => {}
        }
        let Some((id, kind, model)) = self.focused() else {
            return Pressed::default();
        };
        // A field that names a list passes the keys that move and choose on to it.
        if kind == "field"
            && matches!(
                movement,
                Move::Next | Move::Previous | Move::PageDown | Move::PageUp | Move::Activate
            )
            && let Some(UiData::Text(model)) = self.attr(id, "list")
            && let Some((list, ..)) = order
                .iter()
                .find(|(_, kind, of)| !CONTROLS.contains(&kind.as_str()) && of == model)
            && let (list, model) = (*list, model.clone())
            && let Some(first) = self.shown("list", &model).first()
        {
            // With no row chosen yet, the first one is: RET takes it, and C-n goes on.
            let first = first.row.key.clone();
            if self
                .cursor_at(&self.shown("list", &model), &model)
                .is_none()
            {
                self.cursors.insert(model, first);
            }
            self.focus = Some(list);
            let pressed = self.press(movement);
            self.focus = Some(id);
            return pressed;
        }
        // Down and up (and C-n, C-p) go from a button to the next or the one before, as TAB
        // does: a column of buttons, as the start screen is, is gone through as a list.
        if matches!(kind.as_str(), "button" | "link" | "toggle") {
            match movement {
                Move::Next => return self.press(Move::NextElement),
                Move::Previous => return self.press(Move::PreviousElement),
                _ => {}
            }
        }
        if CONTROLS.contains(&kind.as_str()) {
            return self.control(id, &kind, movement);
        }
        if matches!(movement, Move::Type(_) | Move::Backspace) {
            return Pressed::default();
        }
        if movement == Move::Sort {
            if kind != "table" {
                return Pressed::default();
            }
            let columns = self.columns_of(id);
            let (column, descending) = self
                .sorts
                .get(&model)
                .copied()
                .unwrap_or((columns.saturating_sub(1), true));
            let next = if column + 1 < columns {
                (column + 1, false)
            } else if descending {
                (0, false)
            } else {
                (0, true)
            };
            // The first press sorts by the first column.
            let next = if self.sorts.contains_key(&model) {
                next
            } else {
                (0, false)
            };
            self.sorts.insert(model.clone(), next);
            self.revision += 1;
            let happened = Happened {
                element: id,
                event: "sort".into(),
                key: next.0.to_string(),
                value: String::new(),
            };
            return Pressed {
                taken: true,
                changed: true,
                happened: Some(happened),
            };
        }
        let (cursor, key, count, shown_open) = {
            let shown = self.shown(&kind, &model);
            let cursor = self.cursor_at(&shown, &model);
            let key = cursor.map(|n| shown[n].row.key.clone());
            let open = cursor.is_some_and(|n| shown[n].open);
            (cursor, key, shown.len(), open)
        };
        let target = |to: Option<usize>, this: &Self| -> Option<String> {
            let shown = this.shown(&kind, &model);
            to.and_then(|n| shown.get(n).map(|one| one.row.key.clone()))
        };
        let last = count.checked_sub(1);
        let (to, event): (Option<usize>, Option<&str>) = match movement {
            Move::Next => (
                Some(cursor.map_or(0, |n| (n + 1).min(count.saturating_sub(1)))),
                Some("select"),
            ),
            Move::Previous => (
                Some(cursor.map_or(0, |n| n.saturating_sub(1))),
                Some("select"),
            ),
            Move::PageDown => (
                Some(cursor.map_or(0, |n| (n + PAGE_ROWS).min(count.saturating_sub(1)))),
                Some("select"),
            ),
            Move::PageUp => (
                Some(cursor.map_or(0, |n| n.saturating_sub(PAGE_ROWS))),
                Some("select"),
            ),
            Move::First => (Some(0), Some("select")),
            Move::Last => (last, Some("select")),
            _ => (cursor, None),
        };
        if let Some(event) = event {
            let key = target(to, self);
            let changed = key.is_some() && key.as_ref() != self.cursors.get(&model);
            if let Some(key) = key {
                self.cursors.insert(model.clone(), key.clone());
                if changed {
                    self.revision += 1;
                }
                return Pressed {
                    taken: true,
                    changed,
                    happened: changed.then(|| Happened {
                        element: id,
                        event: event.to_owned(),
                        key,
                        value: String::new(),
                    }),
                };
            }
            return Pressed {
                taken: true,
                ..Pressed::default()
            };
        }
        let Some(key) = key else {
            return Pressed {
                taken: true,
                ..Pressed::default()
            };
        };
        let has_children = {
            let shown = self.shown(&kind, &model);
            cursor.is_some_and(|n| shown[n].row.children)
        };
        let happened = |event: &str| Happened {
            element: id,
            event: event.to_owned(),
            key: key.clone(),
            value: String::new(),
        };
        let opening = (model.clone(), key.clone());
        // A tree with `activate-opens` opens and closes on RET too.
        let opens = matches!(self.attr(id, "activate-opens"), Some(UiData::Bool(true)));
        let movement = match movement {
            Move::Activate if opens && kind == "tree" && has_children => Move::Toggle,
            other => other,
        };
        match movement {
            Move::Activate => Pressed {
                taken: true,
                changed: false,
                happened: Some(happened("activate")),
            },
            Move::Toggle if kind == "tree" && has_children => {
                let event = if shown_open { "collapse" } else { "expand" };
                if shown_open {
                    self.open.remove(&opening);
                } else {
                    self.open.insert(opening);
                }
                self.revision += 1;
                Pressed {
                    taken: true,
                    changed: true,
                    happened: Some(happened(event)),
                }
            }
            Move::Toggle => Pressed {
                taken: true,
                changed: false,
                happened: Some(happened("toggle")),
            },
            Move::Expand if kind == "tree" && has_children && !shown_open => {
                self.open.insert(opening);
                self.revision += 1;
                Pressed {
                    taken: true,
                    changed: true,
                    happened: Some(happened("expand")),
                }
            }
            Move::Collapse if kind == "tree" && shown_open => {
                self.open.remove(&opening);
                self.revision += 1;
                Pressed {
                    taken: true,
                    changed: true,
                    happened: Some(happened("collapse")),
                }
            }
            _ => Pressed {
                taken: true,
                ..Pressed::default()
            },
        }
    }

    /// What a client says of an element: a click on a row (`select` or `activate` with
    /// the key), or the like. Returns what to tell the plugin, as `press` does.
    pub fn clicked(&mut self, element: u64, event: &str, key: &str) -> Pressed {
        // A 'click-only button does what RET would and leaves the keyboard where it is.
        if self.kind_of(element) == Some("button")
            && self.attr(element, "click-only") == Some(&UiData::Bool(true))
        {
            return if event == "activate" {
                self.control(element, "button", Move::Activate)
            } else {
                Pressed::default()
            };
        }
        let Some((id, kind, model)) = self.focusable().into_iter().find(|(id, ..)| *id == element)
        else {
            return Pressed::default();
        };
        // A button, link or toggle clicked does what RET does to it; a field or choice
        // clicked takes the keyboard.
        if CONTROLS.contains(&kind.as_str()) {
            self.focus = Some(id);
            self.revision += 1;
            if event == "activate" && matches!(kind.as_str(), "button" | "link" | "toggle") {
                return self.control(id, &kind, Move::Activate);
            }
            return Pressed {
                taken: true,
                changed: true,
                happened: None,
            };
        }
        let known = self
            .shown(&kind, &model)
            .iter()
            .any(|one| one.row.key == key);
        if !known {
            return Pressed::default();
        }
        self.focus = Some(id);
        self.cursors.insert(model.clone(), key.to_owned());
        self.revision += 1;
        let happened = matches!(event, "activate" | "select").then(|| Happened {
            element: id,
            event: event.to_owned(),
            key: key.to_owned(),
            value: String::new(),
        });
        Pressed {
            taken: true,
            changed: true,
            happened,
        }
    }

    /// What a key does to a button, toggle, field or choice. A toggle, a choice and a
    /// field change at once in the stored tree too, so that keys typed faster than the
    /// plugin answers lose nothing; the plugin's next tree takes the place of that.
    fn control(&mut self, id: u64, kind: &str, movement: Move) -> Pressed {
        // A control may carry a key of its own, as the toggles of a selection do.
        let key = match self.attr(id, "key") {
            Some(UiData::Text(key)) => key.clone(),
            _ => String::new(),
        };
        let event = |name: &str, value: String| Happened {
            element: id,
            event: name.to_owned(),
            key: key.clone(),
            value,
        };
        let taken = |happened: Happened| Pressed {
            taken: true,
            changed: true,
            happened: Some(happened),
        };
        let text = |this: &Self, name: &str| match this.attr(id, name) {
            Some(UiData::Text(text)) => text.clone(),
            _ => String::new(),
        };
        match (kind, movement) {
            ("button", Move::Activate | Move::Toggle) => taken(event("activate", String::new())),
            // The value is where the link leads.
            ("link", Move::Activate | Move::Toggle) => {
                taken(event("activate", text(self, "target")))
            }
            ("toggle", Move::Activate | Move::Toggle) => {
                let on = !matches!(self.attr(id, "checked"), Some(UiData::Bool(true)));
                self.set_attr(id, "checked", UiData::Bool(on));
                taken(event("toggle", on.to_string()))
            }
            ("choice", Move::Next | Move::Previous | Move::Expand | Move::Collapse) => {
                let count = match self.attr(id, "options") {
                    Some(UiData::List(options)) => options.len(),
                    _ => 0,
                };
                if count == 0 {
                    return Pressed {
                        taken: true,
                        ..Pressed::default()
                    };
                }
                let at = match self.attr(id, "selected") {
                    Some(UiData::Integer(n)) => usize::try_from(*n).unwrap_or(0).min(count - 1),
                    _ => 0,
                };
                let forward = matches!(movement, Move::Next | Move::Expand);
                let to = if forward {
                    (at + 1) % count
                } else {
                    (at + count - 1) % count
                };
                self.set_attr(id, "selected", UiData::Integer(to as i64));
                taken(event("choose", to.to_string()))
            }
            ("field", movement) => {
                let value = text(self, "value");
                let rows = match self.attr(id, "rows") {
                    Some(UiData::Integer(rows)) => *rows,
                    _ => 1,
                };
                let mut chars: Vec<char> = value.chars().collect();
                let caret = match self.attr(id, "caret") {
                    Some(UiData::Integer(at)) => usize::try_from(*at).unwrap_or(0),
                    _ => chars.len(),
                }
                .min(chars.len());
                // A field of one row has no pages: the keys stay what they are elsewhere.
                if matches!(movement, Move::PageDown | Move::PageUp) && rows <= 1 {
                    return Pressed::default();
                }
                // A one-row field submits on RET and takes no line breaks.
                if movement == Move::Activate && rows <= 1 {
                    return taken(event("submit", value));
                }
                let start = chars[..caret]
                    .iter()
                    .rposition(|c| *c == '\n')
                    .map_or(0, |n| n + 1);
                let end = chars[caret..]
                    .iter()
                    .position(|c| *c == '\n')
                    .map_or(chars.len(), |n| caret + n);
                let mut to = caret;
                let mut edited = false;
                match movement {
                    Move::Type('\n') | Move::Activate if rows > 1 => {
                        edited = true;
                        chars.insert(caret, '\n');
                        to += 1;
                    }
                    Move::Type('\n') => {}
                    Move::Type(c) => {
                        edited = true;
                        chars.insert(caret, c);
                        to += 1;
                    }
                    Move::Backspace if caret > 0 => {
                        edited = true;
                        chars.remove(caret - 1);
                        to -= 1;
                    }
                    Move::Delete if caret < chars.len() => {
                        edited = true;
                        chars.remove(caret);
                    }
                    Move::Collapse => to = caret.saturating_sub(1),
                    Move::Expand => to = (caret + 1).min(chars.len()),
                    Move::First => to = start,
                    Move::Last => to = end,
                    // Up and down go by the line, keeping the column, in a field of rows.
                    Move::Previous if rows > 1 && start > 0 => {
                        let before = chars[..start - 1]
                            .iter()
                            .rposition(|c| *c == '\n')
                            .map_or(0, |n| n + 1);
                        to = (before + (caret - start)).min(start - 1);
                    }
                    Move::Next if rows > 1 && end < chars.len() => {
                        let after = chars[end + 1..]
                            .iter()
                            .position(|c| *c == '\n')
                            .map_or(chars.len(), |n| end + 1 + n);
                        to = (end + 1 + (caret - start)).min(after);
                    }
                    _ => {}
                }
                let text: String = chars.iter().collect();
                if edited && text.len() > value.len() && text.len() > MAX_FIELD {
                    return Pressed {
                        taken: true,
                        ..Pressed::default()
                    };
                }
                if to != caret || edited {
                    self.set_attr(id, "caret", UiData::Integer(to as i64));
                }
                if edited {
                    self.set_attr(id, "value", UiData::Text(text.clone()));
                    return taken(event("input", text));
                }
                Pressed {
                    taken: true,
                    changed: to != caret,
                    happened: None,
                }
            }
            _ => Pressed {
                taken: kind == "field",
                ..Pressed::default()
            },
        }
    }

    /// Puts text in the focused field at its caret, as typing it would: a field of one row
    /// takes its lines joined by spaces, as it takes no line break. Says nothing taken when
    /// the focus is on no field.
    pub fn paste(&mut self, text: &str) -> Pressed {
        let Some((id, ..)) = self.focused().filter(|(_, kind, _)| kind == "field") else {
            return Pressed::default();
        };
        let one_row = !matches!(self.attr(id, "rows"), Some(UiData::Integer(rows)) if *rows > 1);
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = if one_row {
            text.split('\n')
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            text
        };
        let value = match self.attr(id, "value") {
            Some(UiData::Text(value)) => value.clone(),
            _ => String::new(),
        };
        let mut chars: Vec<char> = value.chars().collect();
        let caret = match self.attr(id, "caret") {
            Some(UiData::Integer(at)) => usize::try_from(*at).unwrap_or(0),
            _ => chars.len(),
        }
        .min(chars.len());
        let pasted: Vec<char> = text.chars().collect();
        let to = caret + pasted.len();
        chars.splice(caret..caret, pasted);
        let value: String = chars.into_iter().collect();
        if text.is_empty() || value.len() > MAX_FIELD {
            return Pressed {
                taken: true,
                ..Pressed::default()
            };
        }
        let key = match self.attr(id, "key") {
            Some(UiData::Text(key)) => key.clone(),
            _ => String::new(),
        };
        self.set_attr(id, "caret", UiData::Integer(to as i64));
        self.set_attr(id, "value", UiData::Text(value.clone()));
        Pressed {
            taken: true,
            changed: true,
            happened: Some(Happened {
                element: id,
                event: "input".to_owned(),
                key,
                value,
            }),
        }
    }

    fn find(&self, id: u64) -> Option<&UiNode> {
        fn find(node: &UiNode, id: u64) -> Option<&UiNode> {
            if node.attributes.get("id") == Some(&UiData::Integer(id as i64)) {
                return Some(node);
            }
            node.children.iter().find_map(|child| find(child, id))
        }
        find(&self.tree, id)
    }

    /// An attribute of the element of this `id`.
    pub fn attr(&self, id: u64, name: &str) -> Option<&UiData> {
        self.find(id)?.attributes.get(name)
    }

    /// The kind of an element, by its `id`.
    pub fn kind_of(&self, id: u64) -> Option<&str> {
        self.find(id).map(|node| node.kind.as_str())
    }

    fn set_attr(&mut self, id: u64, name: &str, value: UiData) {
        fn find(node: &mut UiNode, id: u64) -> Option<&mut UiNode> {
            if node.attributes.get("id") == Some(&UiData::Integer(id as i64)) {
                return Some(node);
            }
            node.children.iter_mut().find_map(|child| find(child, id))
        }
        if let Some(node) = find(&mut self.tree, id) {
            node.attributes.insert(name.to_owned(), value);
            self.revision += 1;
        }
    }

    /// How many columns the table of this element has.
    fn columns_of(&self, element: u64) -> usize {
        fn find(node: &UiNode, id: u64) -> Option<&UiNode> {
            if node.attributes.get("id") == Some(&UiData::Integer(id as i64)) {
                return Some(node);
            }
            node.children.iter().find_map(|child| find(child, id))
        }
        match find(&self.tree, element).and_then(|node| node.attributes.get("columns")) {
            Some(UiData::List(columns)) => columns.len().max(1),
            _ => 1,
        }
    }

    /// Narrows a model's rows to those with this text in a cell, and keeps the cursor
    /// where it was if that row is still shown.
    pub fn set_filter(&mut self, model: &str, text: &str) {
        self.filters.insert(model.to_owned(), text.to_owned());
        self.revision += 1;
    }

    pub fn set_view(&mut self, model: &str, cursor: &str, open: &[String]) {
        self.open.retain(|(m, _)| m != model);
        self.open
            .extend(open.iter().map(|key| (model.to_owned(), key.clone())));
        if !cursor.is_empty() {
            self.cursors.insert(model.to_owned(), cursor.to_owned());
        }
        self.revision += 1;
    }

    pub fn set_sort(&mut self, model: &str, column: usize, descending: bool) {
        self.sorts.insert(model.to_owned(), (column, descending));
        self.revision += 1;
    }

    /// The moment the timer is next due, if there is one.
    pub fn due(&self) -> Option<Instant> {
        self.every.as_ref().map(|every| every.last + every.period)
    }

    /// The attribute of an element, by its `id`, that names what to run for an event.
    pub fn handler_of(&self, element: u64, event: &str) -> Option<String> {
        fn find(node: &UiNode, id: u64) -> Option<&UiNode> {
            if node.attributes.get("id") == Some(&UiData::Integer(id as i64)) {
                return Some(node);
            }
            node.children.iter().find_map(|child| find(child, id))
        }
        let node = find(&self.tree, element)?;
        match node.attributes.get(&format!("on-{event}")) {
            Some(UiData::Text(command)) => Some(command.clone()),
            _ => None,
        }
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
        node.attributes
            .insert("text".into(), UiData::Text(words.into()));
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
        node.attributes.insert(
            "bad".into(),
            UiData::Map(vec![("a".into(), UiData::Bool(true))]),
        );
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
        surfaces
            .update("one", UiData::Bool(false), text("b"))
            .unwrap();
        assert_eq!(surfaces.get(id).unwrap().revision, 3);
        // The same tree is not a new revision.
        surfaces
            .update("one", UiData::Bool(true), text("b"))
            .unwrap();
        assert_eq!(surfaces.get(id).unwrap().revision, 3);
        for n in 1..MAX_SURFACES {
            open(&mut surfaces, "user", &format!("s{n}")).unwrap();
        }
        assert!(open(&mut surfaces, "user", "last").is_err());
        assert!(open(&mut surfaces, "other", "last").is_ok());
        assert_eq!(surfaces.close("one"), Some(id));
        assert!(
            surfaces
                .update("one", UiData::Bool(true), text("c"))
                .is_err()
        );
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

    fn list_surface() -> Surfaces {
        let mut tree = UiNode {
            kind: "column".into(),
            ..UiNode::default()
        };
        let mut list = UiNode {
            kind: "tree".into(),
            ..UiNode::default()
        };
        list.attributes
            .insert("model".into(), UiData::Text("files".into()));
        list.attributes
            .insert("label".into(), UiData::Text("Files".into()));
        list.attributes
            .insert("on-activate".into(), UiData::Text("open-it".into()));
        tree.children.push(list);
        let mut surfaces = Surfaces::default();
        surfaces
            .open("user", "s", "c", BufferId(1), UiData::Bool(true), tree)
            .unwrap();
        let row = |key: &str, parent: Option<&str>, children: bool| Row {
            key: key.into(),
            parent: parent.map(Into::into),
            text: key.into(),
            face: String::new(),
            icon: String::new(),
            cells: Vec::new(),
            cell_faces: Vec::new(),
            cell_spans: Vec::new(),
            children,
        };
        let s = surfaces.by_name_mut("s").unwrap();
        s.set_rows(
            "files",
            vec![
                row("a", None, true),
                row("a/b", Some("a"), false),
                row("c", None, false),
            ],
            false,
        )
        .unwrap();
        surfaces
    }

    #[test]
    fn elements_are_numbered_and_the_first_list_has_the_keyboard() {
        let surfaces = list_surface();
        let s = surfaces.by_name("s").unwrap();
        assert_eq!(s.tree.attributes["id"], UiData::Integer(1));
        assert_eq!(s.focus, Some(2));
    }

    #[test]
    fn keys_move_the_cursor_and_open_nodes() {
        let mut surfaces = list_surface();
        let s = surfaces.by_name_mut("s").unwrap();
        let shown = |s: &Surface| {
            s.shown("tree", "files")
                .iter()
                .map(|r| r.row.key.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(s), ["a", "c"]);
        // The first move puts the cursor on the first row.
        s.press(Move::Next);
        assert_eq!(s.cursors["files"], "a");
        let opened = s.press(Move::Expand);
        assert_eq!(opened.happened.unwrap().event, "expand");
        assert_eq!(shown(s), ["a", "a/b", "c"]);
        s.press(Move::Next);
        assert_eq!(s.cursors["files"], "a/b");
        s.press(Move::Last);
        assert_eq!(s.cursors["files"], "c");
        let activated = s.press(Move::Activate).happened.unwrap();
        assert_eq!(
            (activated.event.as_str(), activated.key.as_str()),
            ("activate", "c")
        );
        assert_eq!(
            s.handler_of(activated.element, "activate").as_deref(),
            Some("open-it")
        );
        s.press(Move::First);
        s.press(Move::Collapse);
        assert_eq!(shown(s), ["a", "c"]);
    }

    #[test]
    fn rows_are_limited_and_removing_a_node_removes_what_is_under_it() {
        let mut surfaces = list_surface();
        let s = surfaces.by_name_mut("s").unwrap();
        let many = (0..=MAX_BATCH)
            .map(|n| Row {
                key: n.to_string(),
                parent: None,
                text: String::new(),
                face: String::new(),
                icon: String::new(),
                cells: Vec::new(),
                cell_faces: Vec::new(),
                cell_spans: Vec::new(),
                children: false,
            })
            .collect();
        assert!(s.set_rows("big", many, false).is_err());
        s.remove_rows("files", &["a".to_owned()]);
        assert_eq!(s.models["files"].len(), 1);
    }

    #[test]
    fn a_table_with_heading_rows_is_sorted_and_filtered_within_each_group() {
        let mut surfaces = list_surface();
        let s = surfaces.by_name_mut("s").unwrap();
        let row = |key: &str, parent: &str, text: &str, head: bool| Row {
            key: key.to_owned(),
            parent: (!parent.is_empty()).then(|| parent.to_owned()),
            text: text.to_owned(),
            face: String::new(),
            icon: String::new(),
            cells: Vec::new(),
            cell_faces: Vec::new(),
            cell_spans: Vec::new(),
            children: head,
        };
        let rows = vec![
            row("h:local", "", "Local", true),
            row("l:b", "h:local", "b", false),
            row("l:a", "h:local", "a", false),
            row("h:remote", "", "Remote", true),
            row("r:z", "h:remote", "z", false),
            row("r:y", "h:remote", "y", false),
        ];
        s.set_rows("branches", rows, false).unwrap();
        let keys = |s: &Surface| -> Vec<String> {
            s.shown("table", "branches")
                .iter()
                .map(|shown| shown.row.key.clone())
                .collect()
        };
        assert_eq!(keys(s), ["h:local", "l:b", "l:a", "h:remote", "r:z", "r:y"]);
        s.set_sort("branches", 0, false);
        assert_eq!(keys(s), ["h:local", "l:a", "l:b", "h:remote", "r:y", "r:z"]);
        s.set_filter("branches", "y");
        assert_eq!(keys(s), ["h:remote", "r:y"]);
    }

    #[test]
    fn a_click_puts_the_cursor_there_and_names_the_event() {
        let mut surfaces = list_surface();
        let s = surfaces.by_name_mut("s").unwrap();
        let made = s.clicked(2, "activate", "c");
        assert_eq!(s.cursors["files"], "c");
        assert_eq!(made.happened.unwrap().key, "c");
        // A key no row has is ignored.
        assert!(s.clicked(2, "activate", "nope").happened.is_none());
    }

    #[test]
    fn three_refused_renders_stop_a_surface_and_a_restart_stops_all_but_vynes() {
        let mut surfaces = list_surface();
        let id = surfaces.by_name("s").unwrap().id;
        assert!(surfaces.failed("s", "boom").contains("boom"));
        surfaces.failed("s", "boom");
        let said = surfaces.failed("s", "boom");
        assert!(said.contains("stopped after 3"));
        let s = surfaces.get(id).unwrap();
        assert_eq!(s.tree.kind, "box");
        assert_eq!(s.focus, None);
        // A stopped surface takes no key.
        assert!(!surfaces.get_mut(id).unwrap().press(Move::Next).taken);
        let mut surfaces = list_surface();
        surfaces
            .open(
                "vyne",
                "mine",
                "c",
                BufferId(2),
                UiData::Bool(true),
                text("a"),
            )
            .unwrap();
        assert_eq!(surfaces.stop_foreign(), ["s"]);
        assert_eq!(surfaces.by_name("mine").unwrap().tree.kind, "text");
        // Its state stays for when it is opened again.
        assert_eq!(surfaces.by_name("s").unwrap().state, UiData::Bool(true));
    }

    #[test]
    fn what_takes_the_keyboard_needs_a_label_and_says_where_focus_landed() {
        let button = |label: Option<&str>| {
            let mut node = UiNode {
                kind: "button".into(),
                ..UiNode::default()
            };
            if let Some(label) = label {
                node.attributes
                    .insert("label".into(), UiData::Text(label.into()));
            }
            node
        };
        assert!(
            check_tree(&button(None))
                .unwrap_err()
                .contains("needs a label")
        );
        assert!(check_tree(&button(Some("  "))).is_err());
        assert!(check_tree(&button(Some("Go"))).is_ok());
        let mut s = list_surface();
        assert_eq!(
            s.get_mut(1).unwrap().announcement().as_deref(),
            Some("Files, tree")
        );
    }

    #[test]
    fn a_field_that_asks_for_the_keyboard_has_it_once_not_each_render() {
        let node = |kind: &str, label: &str, focus: bool| {
            let mut node = UiNode {
                kind: kind.into(),
                ..UiNode::default()
            };
            node.attributes
                .insert("label".into(), UiData::Text(label.into()));
            if focus {
                node.attributes.insert("focus".into(), UiData::Bool(true));
            }
            node
        };
        let column = |children: Vec<UiNode>| UiNode {
            kind: "column".into(),
            children,
            ..UiNode::default()
        };
        let label = |s: &Surface| {
            let (id, ..) = s.focused().unwrap();
            s.attr(id, "label").cloned()
        };
        let mut surfaces = Surfaces::default();
        let first = column(vec![
            node("button", "Stop", false),
            node("field", "Message", true),
        ]);
        surfaces
            .open(
                "user",
                "s",
                "c",
                BufferId(1),
                UiData::Bool(true),
                first.clone(),
            )
            .unwrap();
        assert_eq!(
            label(surfaces.by_name("s").unwrap()),
            Some(UiData::Text("Message".into()))
        );
        // Moved away, it stays away while the field goes on asking, buttons added before it or not.
        let s = surfaces.by_name_mut("s").unwrap();
        s.focus = Some(s.focusable()[0].0);
        let more = column(vec![
            node("button", "Stop", false),
            node("button", "Undo", false),
            node("field", "Message", true),
        ]);
        surfaces.update("s", UiData::Bool(true), more).unwrap();
        assert_eq!(
            label(surfaces.by_name("s").unwrap()),
            Some(UiData::Text("Stop".into()))
        );
        // Down and up go from button to button, as TAB does.
        assert!(surfaces.by_name_mut("s").unwrap().press(Move::Next).taken);
        assert_eq!(
            label(surfaces.by_name("s").unwrap()),
            Some(UiData::Text("Undo".into()))
        );
        surfaces.by_name_mut("s").unwrap().press(Move::Previous);
        assert_eq!(
            label(surfaces.by_name("s").unwrap()),
            Some(UiData::Text("Stop".into()))
        );
        // A question that asks for it takes it, and the field has it again when that is gone.
        let asked = column(vec![
            node("button", "Allow", true),
            node("field", "Message", false),
        ]);
        surfaces.update("s", UiData::Bool(true), asked).unwrap();
        assert_eq!(
            label(surfaces.by_name("s").unwrap()),
            Some(UiData::Text("Allow".into()))
        );
        surfaces.update("s", UiData::Bool(true), first).unwrap();
        assert_eq!(
            label(surfaces.by_name("s").unwrap()),
            Some(UiData::Text("Message".into()))
        );
    }

    #[test]
    fn a_clicked_control_takes_the_keyboard_and_does_what_return_does() {
        let mut toggle = UiNode {
            kind: "toggle".into(),
            ..UiNode::default()
        };
        toggle
            .attributes
            .insert("label".into(), UiData::Text("Show".into()));
        let mut surfaces = Surfaces::default();
        surfaces
            .open("user", "s", "c", BufferId(1), UiData::Bool(true), toggle)
            .unwrap();
        let s = surfaces.by_name_mut("s").unwrap();
        let id = s.focusable()[0].0;
        let happened = s
            .clicked(id, "activate", "")
            .happened
            .expect("a click toggles");
        assert_eq!(
            (happened.event.as_str(), happened.value.as_str()),
            ("toggle", "true")
        );
        assert_eq!(s.focus, Some(id));
        // Another event is no press.
        assert!(s.clicked(id, "select", "").happened.is_none());
    }

    #[test]
    fn a_click_only_button_runs_on_a_click_and_leaves_the_keys_to_the_mode() {
        let mut row = UiNode {
            kind: "button".into(),
            ..UiNode::default()
        };
        for (name, value) in [
            ("label", UiData::Text("#3 Serializer".into())),
            ("key", UiData::Text("go:3".into())),
            ("click-only", UiData::Bool(true)),
        ] {
            row.attributes.insert(name.into(), value);
        }
        let mut surfaces = Surfaces::default();
        surfaces
            .open("user", "s", "c", BufferId(1), UiData::Bool(true), row)
            .unwrap();
        let s = surfaces.by_name_mut("s").unwrap();
        let Some(UiData::Integer(id)) = s.tree.attributes.get("id").cloned() else {
            panic!("the button has an id");
        };
        // Nothing has the keyboard, so RET, TAB and j/k are the mode's.
        assert_eq!(s.focus, None);
        assert!(!s.press(Move::Activate).taken);
        assert!(!s.press(Move::NextElement).taken);
        let happened = s
            .clicked(id as u64, "activate", "")
            .happened
            .expect("a click runs it");
        assert_eq!(
            (happened.event.as_str(), happened.key.as_str()),
            ("activate", "go:3")
        );
        assert_eq!(s.focus, None);
        assert!(s.clicked(id as u64, "select", "").happened.is_none());
    }

    #[test]
    fn a_link_gives_its_target_when_activated() {
        let mut link = UiNode {
            kind: "link".into(),
            ..UiNode::default()
        };
        link.attributes
            .insert("label".into(), UiData::Text("Guide".into()));
        link.attributes
            .insert("target".into(), UiData::Text("guide.md".into()));
        let mut surfaces = Surfaces::default();
        surfaces
            .open("user", "s", "c", BufferId(1), UiData::Bool(true), link)
            .unwrap();
        let s = surfaces.by_name_mut("s").unwrap();
        s.press(Move::NextElement);
        let happened = s
            .press(Move::Activate)
            .happened
            .expect("activating a link says so");
        assert_eq!(
            (happened.event.as_str(), happened.value.as_str()),
            ("activate", "guide.md")
        );
    }

    fn field_surface(rows: i64, value: &str) -> Surfaces {
        let mut field = UiNode {
            kind: "field".into(),
            ..UiNode::default()
        };
        field
            .attributes
            .insert("value".into(), UiData::Text(value.into()));
        field
            .attributes
            .insert("rows".into(), UiData::Integer(rows));
        field
            .attributes
            .insert("label".into(), UiData::Text("F".into()));
        let mut surfaces = Surfaces::default();
        surfaces
            .open("user", "s", "c", BufferId(1), UiData::Bool(true), field)
            .unwrap();
        surfaces
    }

    fn field_of(surfaces: &Surfaces) -> (String, i64) {
        let s = surfaces.by_name("s").unwrap();
        let text = match s.tree.attributes.get("value") {
            Some(UiData::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let caret = match s.tree.attributes.get("caret") {
            Some(UiData::Integer(caret)) => *caret,
            _ => -1,
        };
        (text, caret)
    }

    #[test]
    fn a_field_edits_at_its_caret() {
        let mut surfaces = field_surface(1, "ab");
        assert_eq!(field_of(&surfaces), ("ab".into(), 2));
        let s = surfaces.by_name_mut("s").unwrap();
        s.press(Move::Collapse);
        let typed = s.press(Move::Type('X'));
        assert_eq!(typed.happened.unwrap().value, "aXb");
        s.press(Move::Backspace);
        s.press(Move::First);
        s.press(Move::Delete);
        assert_eq!(field_of(&surfaces), ("b".into(), 0));
        // Moving the caret changes what is shown but says nothing of the text.
        let s = surfaces.by_name_mut("s").unwrap();
        let moved = s.press(Move::Expand);
        assert!(moved.changed && moved.happened.is_none());
        s.press(Move::Collapse);
        s.press(Move::Last);
        assert_eq!(field_of(&surfaces).1, 1);
    }

    #[test]
    fn a_field_of_rows_breaks_lines_and_moves_between_them() {
        let mut surfaces = field_surface(3, "abcd\nx\nlonger");
        let s = surfaces.by_name_mut("s").unwrap();
        // The caret is at the end of "longer" (column 6); up lands at the end of "x".
        s.press(Move::Previous);
        assert_eq!(field_of(&surfaces).1, 6);
        let s = surfaces.by_name_mut("s").unwrap();
        s.press(Move::Previous);
        assert_eq!(field_of(&surfaces).1, 1);
        let s = surfaces.by_name_mut("s").unwrap();
        s.press(Move::Next);
        s.press(Move::Next);
        assert_eq!(field_of(&surfaces).1, 8);
        let s = surfaces.by_name_mut("s").unwrap();
        s.press(Move::First);
        let first = field_of(&surfaces).1;
        assert_eq!(first, 7);
        let s = surfaces.by_name_mut("s").unwrap();
        let broke = s.press(Move::Activate);
        assert_eq!(broke.happened.unwrap().event, "input");
        assert_eq!(field_of(&surfaces).0, "abcd\nx\n\nlonger");
    }

    #[test]
    fn a_field_of_one_row_submits_on_return_and_takes_no_line_break() {
        let mut surfaces = field_surface(1, "go");
        let s = surfaces.by_name_mut("s").unwrap();
        assert!(s.press(Move::Type('\n')).happened.is_none());
        let submitted = s.press(Move::Activate).happened.unwrap();
        assert_eq!(
            (submitted.event.as_str(), submitted.value.as_str()),
            ("submit", "go")
        );
    }

    #[test]
    fn a_paste_goes_in_at_the_caret_with_its_lines_in_a_field_of_rows() {
        let mut surfaces = field_surface(3, "ad");
        let s = surfaces.by_name_mut("s").unwrap();
        s.press(Move::Collapse);
        let pasted = s.paste("b\r\nc");
        assert_eq!(pasted.happened.unwrap().value, "ab\ncd");
        assert_eq!(field_of(&surfaces), ("ab\ncd".into(), 4));
    }

    #[test]
    fn a_field_of_one_row_takes_a_paste_of_lines_joined() {
        let mut surfaces = field_surface(1, "x");
        let s = surfaces.by_name_mut("s").unwrap();
        s.paste("one\ntwo\n");
        assert_eq!(field_of(&surfaces), ("xone two".into(), 8));
    }

    #[test]
    fn a_caret_is_kept_when_the_text_is_rendered_again_and_clamped_when_it_changes() {
        let mut surfaces = field_surface(1, "abc");
        surfaces.by_name_mut("s").unwrap().press(Move::Collapse);
        let again = surfaces.by_name("s").unwrap().tree.clone();
        let mut fresh = again.clone();
        fresh.attributes.remove("caret");
        surfaces
            .update("s", UiData::Bool(true), fresh.clone())
            .unwrap();
        assert_eq!(field_of(&surfaces), ("abc".into(), 2));
        fresh
            .attributes
            .insert("value".into(), UiData::Text("a".into()));
        surfaces.update("s", UiData::Bool(true), fresh).unwrap();
        assert_eq!(field_of(&surfaces), ("a".into(), 1));
    }

    #[test]
    fn a_caret_is_kept_when_what_is_before_its_field_grows() {
        let mut surfaces = field_surface(1, "abc");
        surfaces.by_name_mut("s").unwrap().press(Move::Collapse);
        let mut field = surfaces.by_name("s").unwrap().tree.clone();
        field.attributes.remove("caret");
        field.attributes.remove("id");
        let mut button = UiNode {
            kind: "button".into(),
            ..UiNode::default()
        };
        button
            .attributes
            .insert("label".into(), UiData::Text("B".into()));
        let tree = UiNode {
            kind: "column".into(),
            children: vec![button, field],
            ..UiNode::default()
        };
        surfaces.update("s", UiData::Bool(true), tree).unwrap();
        let tree = &surfaces.by_name("s").unwrap().tree;
        assert_eq!(
            tree.children[1].attributes.get("caret"),
            Some(&UiData::Integer(2))
        );
    }

    #[test]
    fn the_page_keys_are_not_taken_by_a_field_of_one_row() {
        for (rows, taken) in [(1, false), (3, true)] {
            let mut surfaces = field_surface(rows, "abc");
            let pressed = surfaces.by_name_mut("s").unwrap().press(Move::PageDown);
            assert_eq!(pressed.taken, taken, "{rows} rows");
        }
    }
}
