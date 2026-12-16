//! The parts of the status line, the tab line and the workspace bar. Scripts declare
//! them and the core keeps the text that theirs last came to, so that drawing never
//! waits for a script.

/// The hook whose procedures set the text of segments. It runs beside typing.
pub const STATUS_HOOK: &str = "status-hook";

/// The most segments there may be: every one is kept, and drawn, per window. Vyne
/// declares about thirty of them itself.
pub const SEGMENTS: usize = 128;

/// The most characters of a segment's text that are kept.
const TEXT: usize = 200;

/// The setting that says how the status line looks, `nano` or `classic`, and the first of
/// those, which it is when nothing is said.
pub const STYLE_SETTING: &str = "status-line-style";
pub const USUAL_STYLE: &str = "nano";

/// The line a segment stands on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SegmentLine {
    /// The line under a window's text.
    #[default]
    Status,
    /// The line of tabs above a window.
    Tab,
    /// The bar of workspaces.
    Workspace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// What tells it from the others, on whichever line.
    pub name: String,
    pub line: SegmentLine,
    /// Whether it stands at the right end of the line.
    pub right: bool,
    /// How soon it is shortened or left out where there is too little room: the
    /// higher the number, the sooner.
    pub priority: u8,
    /// The status line style it stands in, where it is one of Vyne's own that has no
    /// place in the other. A script's segment stands in both.
    pub only: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SegmentChange {
    /// Declares a segment, in the place of any of its name.
    Add(Segment),
    Remove(String),
    /// Keeps the segment of a name to one style: see [`Segment::only`].
    Only(String, String),
}

impl SegmentChange {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Add(segment) => &segment.name,
            Self::Remove(name) | Self::Only(name, _) => name,
        }
    }
}

pub(crate) fn apply(segments: &mut Vec<Segment>, change: SegmentChange) {
    match change {
        SegmentChange::Only(name, style) => {
            if let Some(one) = segments.iter_mut().find(|one| one.name == name) {
                one.only = Some(style);
            }
        }
        SegmentChange::Add(new) => match segments.iter().position(|old| old.name == new.name) {
            Some(at) => segments[at] = new,
            None if segments.len() < SEGMENTS => segments.push(new),
            None => {}
        },
        SegmentChange::Remove(name) => segments.retain(|old| old.name != name),
    }
}

/// A segment's text as it is kept: on one line and not too long.
pub(crate) fn text(text: &str) -> String {
    let shown = text.chars().take(TEXT);
    shown
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// What a segment was last given to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    pub text: String,
    /// The text cut where its face changes, each stretch with its face, which is empty
    /// for the segment's own. There are none if all of it is in that.
    pub spans: Vec<(String, String)>,
}

impl Said {
    pub(crate) fn new(spans: &[(String, String)]) -> Self {
        let mut room = TEXT;
        let mut kept: Vec<(String, String)> = Vec::new();
        for (said, face) in spans {
            let said: String = text(said).chars().take(room).collect();
            room -= said.chars().count();
            if !said.is_empty() {
                kept.push((said, face.clone()));
            }
        }
        let text = kept.iter().map(|(said, _)| said.as_str()).collect();
        if kept.iter().all(|(_, face)| face.is_empty()) {
            kept.clear();
        }
        Self { text, spans: kept }
    }
}
