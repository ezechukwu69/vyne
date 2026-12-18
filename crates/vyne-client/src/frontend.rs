//! What the client does with what happens to it. It has no timers or threads of its
//! own but the connection's: whoever runs it passes on events, and calls
//! [`Frontend::tick`] when the [`Frontend::deadline`] comes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use vyne_protocol::{MAX_FRAME, Request, ServerMessage, TextWindow, WindowKind};

use crate::connection::{Connection, Incoming};
use crate::frame::find;
use crate::glide::{Glide, Position};
use crate::keys::{self, Pressed};
use crate::look::Palette;
use crate::model::Model;
use crate::status::one_line;

/// The most bytes pasted at once: what fits in a message, with room to spare.
pub const PASTE: usize = MAX_FRAME - 1024;

/// What the server asks of the clipboard, which only a renderer can reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clipboard {
    /// Put this on it.
    Write(String),
    /// Say what it holds, with [`Event::Clipboard`] and this number.
    Read(u64),
}

/// A top-level window the server asked a window process to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// A file to show, which is absolute.
    pub file: Option<String>,
    /// A session to attach it to; none is a new one.
    pub session: Option<u64>,
    pub kind: WindowKind,
}

/// Something that happened, as a renderer or its connection reports it.
#[derive(Debug)]
pub enum Event {
    /// The server said something.
    Server(Incoming),
    /// A key was pressed: see [`Pressed`] for what the parts mean.
    Key {
        key: String,
        typed: Option<String>,
        control: bool,
        meta: bool,
        shift: bool,
        /// The key is held and repeating.
        repeat: bool,
    },
    /// A key came up, by the same name as in its [`Event::Key`]. Only a terminal's
    /// program that asked hears of it.
    KeyUp { key: String },
    /// Text was entered, by an input method or by a terminal.
    Text(String),
    /// What an input method is composing, not yet entered, changed.
    Compose(String),
    /// What was being composed is entered as it stands.
    Unmark,
    /// Text was pasted.
    Paste(String),
    /// An image was pasted: its bytes and the extension of its format (`png`).
    PasteImage { bytes: Vec<u8>, extension: String },
    /// What the clipboard holds, if text, in answer to [`Clipboard::Read`] of this
    /// number.
    Clipboard { id: u64, text: Option<String> },
    /// Scrolling down by so many lines, or up if negative, in whole or in part.
    Scroll {
        /// The [`TextWindow::id`] of the window scrolled over, or without one the
        /// window with the focus.
        window: Option<u64>,
        lines: f32,
    },
    /// Scrolling by part of a line, as a trackpad's pixels do: the window starts in the
    /// middle of its first line, if it shows text. A terminal, which cannot, goes by
    /// whole lines as [`Event::Scroll`] does.
    ScrollBy { window: Option<u64>, lines: f32 },
    /// A wheel's lines, which are handed to the window over the next frames, in
    /// [`Frontend::glide`], where it can show part of a line.
    Glide { window: Option<u64>, lines: f32 },
    /// The window of this [`TextWindow::id`] was chosen, as with a click.
    Focus(u64),
    /// What is offered beside a line of this window was clicked.
    Lens { window: u64, line: u64 },
    /// The mark of a fold in the margin of this window was clicked: the cursor goes to
    /// the line and the fold there is opened or closed.
    Fold { window: u64, line: u64 },
    /// A place in the text of this window was clicked: the cursor goes there, or with
    /// `add` the place has one more, or loses the one on it. The line counts from
    /// zero, the column is in bytes of the buffer's line.
    Click {
        window: u64,
        line: u64,
        column: u64,
        add: bool,
    },
    /// What the mouse did over a terminal window after a click in it. The same thing
    /// at the same cell twice running is sent once.
    Mouse {
        window: u64,
        line: u64,
        column: u64,
        action: vyne_protocol::MouseAction,
    },
    /// The prompt's candidate at this place among those that match was chosen, as
    /// with a click. The text is the candidate's.
    Choose { number: u64, text: String },
    /// A window's tab for a buffer was clicked, to show it or to take it off.
    Tab {
        window: u64,
        buffer: u64,
        close: bool,
    },
    /// The workspace of this number was clicked in the bar of them.
    Workspace(u64),
    /// A segment of the status line, a tab line or the bar of workspaces that can be
    /// clicked, of this name, was.
    Segment(String),
    /// The right button was pressed: the context menu of the place with the focus opens.
    ContextMenu,
    /// There is room for this many lines of text.
    Resize(u32),
    /// The window of this [`TextWindow::id`] has room for this many columns of text,
    /// and takes the second many beside them.
    Columns(u64, u32, u32),
    /// The room the windows share is this many columns wide.
    Width(u32),
    /// How wide the fonts of faces that name a family are drawn.
    Advances(Vec<vyne_protocol::FontAdvances>),
    /// The division before this window, the first after it, was dragged to leave what
    /// is after it this many ten-thousandths.
    Divide(u64, u16),
    /// An edge of this floating window was dragged, to give it this many
    /// ten-thousandths of the room's width, or of its lines.
    Float(u64, Option<u16>, Option<u16>),
}

/// How long a command runs before the message area says it is waited for. Most are
/// done at once, those of clicks and keys among them, and words that came and went
/// would flicker.
const SLOW: Duration = Duration::from_millis(250);

/// Text from a clipboard, which may end lines as other systems do.
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// A client's state, apart from how it is drawn.
pub struct Frontend {
    connection: Connection,
    model: Model,
    /// What an input method is composing, not yet entered.
    composing: String,
    /// The keys sent with their details that have not come up: how each came in, and
    /// the name and Shift it was sent with.
    held: BTreeMap<String, (String, bool)>,
    /// The lines of text the server was last told there are.
    rows: u32,
    /// The columns the server was last told each window has room for, and takes
    /// beside those.
    columns: BTreeMap<u64, (u32, u32)>,
    /// The columns it was last told the windows share.
    width: u32,
    advances: Vec<vyne_protocol::FontAdvances>,
    /// Scrolling not yet amounting to a line, and the window it is over.
    wheel: f32,
    scrolled: Option<u64>,
    /// Where the window being scrolled by parts of lines stands within its first line.
    position: Position,
    /// What a wheel has yet to scroll by, and the window it is over.
    gliding: Option<(Option<u64>, Glide)>,
    /// The last mouse event sent for a terminal, not to send it again.
    moused: Option<(u64, u64, u64, vyne_protocol::MouseAction)>,
    /// The keys of a sequence not yet complete, as last seen.
    prefix: String,
    /// Whether what can follow them is being shown.
    hinting: bool,
    /// When it is to be shown.
    deadline: Option<Instant>,
    /// When a command under way has been waited for long enough to say so.
    slow_at: Option<Instant>,
    /// Whether it has.
    slow: bool,
    /// What the server has asked of the clipboard and the renderer has not taken.
    clipboard: Vec<Clipboard>,
    /// Windows the server has asked for and the renderer has not taken.
    windows: Vec<Window>,
}

impl Frontend {
    pub fn new(connection: Connection) -> Self {
        Self {
            connection,
            model: Model::default(),
            composing: String::new(),
            held: BTreeMap::new(),
            rows: 0,
            columns: BTreeMap::new(),
            width: 0,
            advances: Vec::new(),
            wheel: 0.,
            scrolled: None,
            position: Position::default(),
            gliding: None,
            moused: None,
            prefix: String::new(),
            hinting: false,
            deadline: None,
            slow_at: None,
            slow: false,
            clipboard: Vec::new(),
            windows: Vec::new(),
        }
    }

    /// Takes one thing that happened at `now`. `false` if it was a key the editor has
    /// no name for, which an input method may yet make something of.
    pub fn handle(&mut self, event: Event, now: Instant) -> bool {
        match event {
            Event::Server(incoming) => {
                if let Incoming::Message(message) = &incoming {
                    match message.as_ref() {
                        ServerMessage::SetClipboard { text } => {
                            self.clipboard.push(Clipboard::Write(text.clone()));
                        }
                        &ServerMessage::ReadClipboard { id } => {
                            self.clipboard.push(Clipboard::Read(id));
                        }
                        ServerMessage::OpenWindow {
                            path,
                            session,
                            kind,
                        } => {
                            self.windows.push(Window {
                                file: path.clone(),
                                session: *session,
                                kind: kind.clone(),
                            });
                        }
                        _ => {}
                    }
                }
                self.model.apply(incoming);
                if let Some(shown) = self.scrolled_window(self.scrolled) {
                    let offset = shown.offset;
                    self.position.seen(offset);
                }
                self.await_hints(now);
                self.await_command(now);
            }
            Event::Key {
                key,
                typed,
                control,
                meta,
                shift,
                repeat,
            } => {
                let flags = self.keyboard_flags();
                // Shift+Tab, which the editor has no name for from a terminal client.
                let (key, shift) = match key.as_str() {
                    "backtab" if flags != 0 => ("tab".to_owned(), true),
                    _ => (key, shift),
                };
                let raw = key.to_lowercase();
                let pressed = Pressed {
                    key: &key,
                    typed: typed.as_deref(),
                    control,
                    meta,
                    command: false,
                    // A terminal program under a keyboard protocol takes Shift itself.
                    shift: shift && flags == 0,
                };
                let Some(key) = keys::name(pressed) else {
                    return false;
                };
                if flags == 0 {
                    self.send(Request::Key { key });
                } else {
                    self.held.insert(raw, (key.clone(), shift));
                    let event = if repeat { 2 } else { 1 };
                    self.send(Request::TerminalKey { key, shift, event });
                }
            }
            Event::KeyUp { key } => {
                // Under flag 2; the name is the one that went down, whatever the
                // modifiers are by now.
                let Some((key, shift)) = self.held.remove(&key.to_lowercase()) else {
                    return false;
                };
                if self.keyboard_flags() & 2 == 0 {
                    return false;
                }
                self.send(Request::TerminalKey {
                    key,
                    shift,
                    event: 3,
                });
            }
            Event::Text(text) => self.enter(text),
            Event::Compose(text) => self.composing = one_line(&text),
            Event::Unmark => {
                let text = std::mem::take(&mut self.composing);
                if !text.is_empty() {
                    self.send(Request::Text { text });
                }
            }
            Event::Paste(text) => self.paste(&text),
            // Bytes go as numbers of up to two bytes each, so half a message is the most.
            Event::PasteImage { bytes, .. } if bytes.len() > PASTE / 2 => {
                self.model.error = Some("too big an image to paste".to_owned());
            }
            // A server older than pasted pictures would refuse the request it has no name for.
            Event::PasteImage { .. } if !self.connection.accepts("image") => {
                self.model.error = Some("this server takes no pasted pictures".to_owned());
            }
            Event::PasteImage { bytes, extension } => {
                self.send(Request::Image { bytes, extension });
            }
            Event::Clipboard { id, text } => {
                // Not the user going on, so an error stays in sight.
                let text = text
                    .filter(|text| text.len() <= PASTE)
                    .map(|text| lines(&text));
                self.connection.send(Request::Clipboard { id, text });
            }
            Event::Scroll { window, lines } => self.wheel_lines(window, lines),
            Event::ScrollBy { window, lines } => self.scroll_by(window, lines),
            Event::Glide { window, lines } => {
                if !self.by_parts(window) {
                    self.wheel_lines(window, lines);
                } else {
                    if self
                        .gliding
                        .as_ref()
                        .is_some_and(|(over, _)| *over != window)
                    {
                        self.gliding = None;
                    }
                    let (_, glide) = self.gliding.get_or_insert((window, Glide::new(now)));
                    glide.add(lines, now);
                }
            }
            Event::Focus(window) => {
                let focused = self.text_window().map(|focused| focused.id);
                if focused != Some(window) {
                    self.send(Request::Focus { window });
                }
            }
            Event::Lens { window, line } => self.send(Request::Lens { window, line }),
            Event::Fold { window, line } => {
                self.moused = None;
                self.send(Request::Click {
                    window,
                    line,
                    column: 0,
                    add: false,
                });
                self.send(Request::Command {
                    name: "toggle-fold".to_owned(),
                });
            }
            Event::Click {
                window,
                line,
                column,
                add,
            } => {
                self.moused = None;
                self.send(Request::Click {
                    window,
                    line,
                    column,
                    add,
                });
            }
            Event::Mouse {
                window,
                line,
                column,
                action,
            } => {
                let at = (window, line, column, action);
                if self.moused.replace(at) != Some(at) {
                    self.send(Request::Mouse {
                        window,
                        line,
                        column,
                        action,
                    });
                }
            }
            Event::Choose { number, text } => self.send(Request::Choose { number, text }),
            Event::Tab {
                window,
                buffer,
                close,
            } => self.send(Request::Tab {
                window,
                buffer,
                close,
            }),
            Event::Workspace(workspace) => {
                self.send(Request::SwitchWorkspace { workspace });
            }
            Event::ContextMenu => self.send(Request::Command {
                name: "context-menu".to_owned(),
            }),
            Event::Segment(name) => self.send(Request::Ui {
                window: 0,
                target: vyne_protocol::UiTarget::Segment { name },
                event: "click".to_owned(),
                value: None,
            }),
            Event::Columns(window, columns, margin) => {
                let fits = (columns, margin);
                if self.columns.insert(window, fits) != Some(fits) {
                    self.connection.send(Request::Columns {
                        window,
                        columns,
                        margin,
                    });
                }
            }
            Event::Advances(fonts) => {
                if fonts != self.advances {
                    self.advances.clone_from(&fonts);
                    self.connection.send(Request::Advances { fonts });
                }
            }
            Event::Width(columns) => {
                if columns != self.width {
                    self.width = columns;
                    self.connection.send(Request::Width { columns });
                }
            }
            Event::Divide(window, fine) => self.send(Request::Divide {
                window,
                // The nearest percent, for a server that knows no finer.
                share: ((u32::from(fine) + 50) / 100).clamp(1, 99) as u8,
                fine: Some(fine),
            }),
            Event::Float(window, width, height) => self.send(Request::Float {
                window,
                width,
                height,
            }),
            Event::Resize(rows) => {
                if rows != self.rows {
                    self.rows = rows;
                    // Not something the user asked for, so an error stays in sight.
                    self.connection.send(Request::Resize { rows });
                }
            }
        }
        true
    }

    /// Sends what the user asked for.
    pub fn send(&mut self, request: Request) {
        self.model.error = None;
        self.connection.send(request);
    }

    /// Text entered. A single character with nothing being composed is a key press
    /// like any other; what was composed is entered as text.
    fn enter(&mut self, text: String) {
        let composed = !std::mem::take(&mut self.composing).is_empty();
        if text.is_empty() {
            return;
        }
        let pressed = Pressed {
            key: if text == " " { "space" } else { "" },
            typed: Some(&text),
            ..Pressed::default()
        };
        let request = match keys::name(pressed).filter(|_| !composed) {
            Some(key) => Request::Key { key },
            None => Request::Text { text },
        };
        self.send(request);
    }

    fn paste(&mut self, text: &str) {
        if text.len() > PASTE {
            self.model.error = Some("too much to paste at once".to_owned());
        } else if !text.is_empty() {
            let text = lines(text);
            self.send(Request::Text { text });
        }
    }

    /// The windows the server has asked for since last taken, for a client that
    /// declared `Capabilities::open_windows`.
    pub fn take_windows(&mut self) -> Vec<Window> {
        std::mem::take(&mut self.windows)
    }

    /// What the server has asked of the clipboard since last taken, in order.
    pub fn take_clipboard(&mut self) -> Vec<Clipboard> {
        std::mem::take(&mut self.clipboard)
    }

    /// Notes the keys of a sequence not yet complete, to show what can follow them
    /// after the delay. Once shown, it stays through further keys of the sequence.
    fn await_hints(&mut self, now: Instant) {
        let keys = self.model.view.as_ref().map_or("", |view| &view.keys);
        if keys == self.prefix {
            return;
        }
        self.prefix = keys.to_owned();
        if self.prefix.is_empty() {
            self.hinting = false;
            self.deadline = None;
        } else if !self.hinting {
            self.deadline = self.delay().map(|delay| now + delay);
        }
    }

    /// Notes since when a command has been waited for.
    fn await_command(&mut self, now: Instant) {
        let view = self.model.view.as_ref();
        if view.is_none_or(|view| view.running.is_none()) {
            self.slow_at = None;
            self.slow = false;
        } else if !self.slow && self.slow_at.is_none() {
            self.slow_at = Some(now + SLOW);
        }
    }

    /// How long after a prefix what can follow it is shown, if it is.
    fn delay(&self) -> Option<Duration> {
        // The sizes are the same in either appearance.
        let metrics = Palette::new(&self.model.style, false).metrics();
        metrics.which_key.map(Duration::from_millis)
    }

    /// When [`Frontend::tick`] next has something to do.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline.into_iter().chain(self.slow_at).min()
    }

    /// Does what was due by `now`. Whether that changed what is to be drawn.
    pub fn tick(&mut self, now: Instant) -> bool {
        let hints = self.deadline.is_some_and(|deadline| deadline <= now);
        if hints {
            self.deadline = None;
            self.hinting = true;
        }
        let slow = self.slow_at.is_some_and(|at| at <= now);
        if slow {
            self.slow_at = None;
            self.slow = true;
        }
        hints || slow
    }

    /// The Kitty keyboard flags of the terminal with the keyboard; 0 for any other window.
    fn keyboard_flags(&self) -> u8 {
        let window = self
            .model
            .view
            .as_ref()
            .and_then(|view| view.root.focused_window());
        window
            .and_then(|window| window.terminal.as_ref())
            .map_or(0, |terminal| terminal.keyboard)
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    /// What an input method is composing.
    pub fn composing(&self) -> &str {
        &self.composing
    }

    /// Whether what can follow a prefix is to be shown.
    pub(crate) fn hinting(&self) -> bool {
        self.hinting
    }

    /// Whether to say that a command is waited for.
    pub(crate) fn slow(&self) -> bool {
        self.slow
    }

    /// Why there is no connection any more, once there is none.
    pub fn closed(&self) -> Option<&str> {
        self.model.closed.as_deref()
    }

    /// Whether the session can be attached to again, once closed.
    pub fn resumable(&self) -> bool {
        self.model.resumable
    }

    /// The text window with the focus.
    pub fn text_window(&self) -> Option<&TextWindow> {
        self.model.view.as_ref()?.root.focused_window()
    }

    /// What the window or terminal is called: the buffer's name, marked if it has
    /// unsaved changes.
    pub fn title(&self) -> Option<String> {
        let shown = self.text_window()?;
        let modified = if shown.modified { " ●" } else { "" };
        Some(format!("{}{modified} — Vyne", shown.name))
    }

    /// The text window a scroll over `window` is for: that one, or the one with the focus.
    fn scrolled_window(&self, window: Option<u64>) -> Option<&TextWindow> {
        let root = &self.model.view.as_ref()?.root;
        match window {
            Some(id) => find(root, id),
            None => root.focused_window(),
        }
    }

    /// Whether the window a scroll is over can start in the middle of a line: text can,
    /// a terminal or a surface cannot.
    fn by_parts(&self, window: Option<u64>) -> bool {
        self.scrolled_window(window)
            .is_some_and(|shown| shown.terminal.is_none() && shown.surface.is_none())
    }

    /// Scrolls by whole lines, keeping what is left over for the next.
    fn wheel_lines(&mut self, window: Option<u64>, lines: f32) {
        // What was left over was meant for the window it was over.
        if window != self.scrolled {
            self.scrolled = window;
            self.wheel = 0.;
        }
        self.wheel += lines;
        let lines = self.wheel.trunc();
        if lines != 0. {
            self.wheel -= lines;
            self.send(Request::Scroll {
                lines: lines as i64,
                offset: 0,
                window,
            });
        }
    }

    /// Scrolls by `lines` and what is part of a line, as far as the window can.
    fn scroll_by(&mut self, window: Option<u64>, lines: f32) {
        if !self.by_parts(window) {
            return self.wheel_lines(window, lines);
        }
        if window != self.scrolled {
            self.scrolled = window;
            self.position = Position::default();
        }
        let shown = self.scrolled_window(window).map_or(0, |shown| shown.offset);
        if let Some((lines, offset)) = self.position.push(shown, lines) {
            self.send(Request::Scroll {
                lines,
                offset,
                window,
            });
        }
    }

    /// Hands a wheel's lines to the window as far as `now` has eased them. Whether
    /// there are more, for which the renderer is to ask again on its next frame.
    pub fn glide(&mut self, now: Instant) -> bool {
        let Some((window, glide)) = &mut self.gliding else {
            return false;
        };
        let (window, lines) = (*window, glide.step(now));
        let more = glide.active();
        if !more {
            self.gliding = None;
        }
        self.scroll_by(window, lines);
        more
    }

    /// The number of the last request sent.
    pub fn sent(&self) -> u64 {
        self.connection.sent()
    }

    /// Whether everything sent has had its effect, as far as can be known.
    pub fn settled(&self) -> bool {
        self.model.view.is_some() && self.model.settled(self.sent())
    }
}
