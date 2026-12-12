//! The window: all that touches GPUI.

// Linux has no web view yet: its pages show their address (M34).
#[cfg(feature = "board")]
mod board_look;
#[cfg_attr(not(target_os = "macos"), path = "app/no_browser.rs")]
mod browser;
mod panels;
mod surface;
mod terminal;
mod text;

#[cfg(feature = "capture")]
mod capture;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
#[cfg(feature = "board")]
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{
    App, AssetSource, Bounds, ClipboardItem, Context, EntityInputHandler, FocusHandle, Font,
    FontFallbacks, FontFeatures, FontStyle, FontWeight, Hsla, IntoElement, KeyDownEvent,
    KeyUpEvent, MouseButton, MouseMoveEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    SharedString, StrikethroughStyle, Task, TextRenderingMode, TextRun, TitlebarOptions,
    UTF16Selection, UnderlineStyle, Window, WindowAppearance, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, font, point, prelude::*, px, rgb, size,
};
use vyne_client::connection::{Connection, Incoming, capabilities};
use vyne_client::icons::Icon;
use vyne_client::look::{Look, Metrics, PLATFORM_FONT, Palette, Rendering};
use vyne_client::{Clipboard, Event, Frontend, Renderer, Window as Asked, status};
use vyne_protocol::{Attach, Request, ServerMessage, WindowKind};

use self::panels::{Drawing, Painter};
use self::terminal::TerminalArea;
use self::text::TextArea;
use crate::args::{Capture, Options};

#[cfg(test)]
mod tests;

/// The size of a window when it opens, in pixels.
const SIZE: (u32, u32) = (900, 600);
/// The height of the title bar, and where the window's buttons sit in it.
const TITLE: f32 = 28.;
/// The smallest size a setting can open a window at.
const SMALLEST: (f32, f32) = (300., 200.);
/// How long after a scroll by hand the views that come are the scroll's, not jumps.
const SCROLLED: Duration = Duration::from_millis(250);
/// How long the cursor stays lit, and then unlit, where it blinks.
const BLINK: Duration = Duration::from_millis(530);
const BUTTONS_AT: (f32, f32) = (9., 8.);

/// Opens a window on the server at `socket` and runs until it is left.
pub fn run(socket: &Path, options: Options) -> Result<(), String> {
    if options.capture.is_some() && !cfg!(feature = "capture") {
        return Err("built without the `capture` feature".to_owned());
    }
    let file = options
        .file
        .map(|file| {
            let path = std::path::absolute(&file).map_err(|error| error.to_string())?;
            path.into_os_string()
                .into_string()
                .map_err(|_| format!("{} is not UTF-8", file.display()))
        })
        .transpose()?;
    // Started from Finder the folder is the root of the disk, where nobody works.
    if std::env::current_dir().is_ok_and(|folder| folder == Path::new("/"))
        && let Some(home) = std::env::var_os("HOME")
    {
        // Sent with the greeting, as where this client was started.
        let _ = std::env::set_current_dir(home);
    }
    let greet = options.session.is_none() && file.is_none();
    let (mut connection, incoming) = connect(socket, options.session, file)?;
    if greet {
        start_screen(&mut connection);
    }
    let capture = options.capture;
    let socket = socket.to_owned();
    let application = gpui_platform::application().with_assets(Assets);
    open_links(&application, &socket);
    if capture.is_none() {
        watch_board(&socket);
    }
    application.run(move |cx: &mut App| {
        open(cx, connection, incoming, capture, socket);
    });
    Ok(())
}

/// Has this process tell the user when a card of the board needs them, with a link that
/// opens the card. A Board window starts the same watch; one watcher serves the process.
#[cfg(feature = "board")]
fn watch_board(socket: &Path) {
    board_ui::notify::watch(board_ipc::socket_beside(socket));
}

#[cfg(not(feature = "board"))]
fn watch_board(_: &Path) {}

/// Has a `vyne://board/...` link, which macOS hands to the running app as an event and not
/// as an argument, asked for of the window process, which may be this one, with the card it
/// names. A thread, as the callback has no way to wait.
fn open_links(application: &gpui::Application, socket: &Path) {
    let socket = socket.to_owned();
    application.on_open_urls(move |urls| {
        for link in urls
            .iter()
            .filter_map(|url| vyne_protocol::parse_board_link(url))
        {
            let (socket, kind) = (
                socket.clone(),
                WindowKind::Board {
                    project: link.project,
                    card: link.card,
                },
            );
            std::thread::spawn(move || vyne_server::request_window(&socket, None, None, kind));
        }
    });
}

/// Connects a window to the server at `socket`, starting one if none is running, to
/// `session` or a new one, and has it show `file`.
fn connect(
    socket: &Path,
    session: Option<u64>,
    file: Option<String>,
) -> Result<(Connection, UnboundedReceiver<Incoming>), String> {
    // A server, if one is needed, is this program run again.
    let program =
        std::env::current_exe().map_err(|error| format!("cannot start a server: {error}"))?;
    let stream = vyne_server::connect_or_start(socket, &program)?;
    let attach = session.map_or(Attach::New, Attach::Session);
    let (send, incoming) = unbounded();
    // This process draws web pages, which a client that cannot is sent a line instead
    // of, and opens more windows when the server asks.
    let mut declared = capabilities();
    if cfg!(target_os = "macos") {
        declared.versions.insert("browser".to_owned(), 1);
    }
    declared.open_windows = true;
    // Lines are drawn as tall as their scaled faces: the terminal client does not.
    declared.scaled_faces = true;
    let mut connection = Connection::open(stream, attach, declared, move |message| {
        send.unbounded_send(message).is_ok()
    })
    .map_err(|error| error.to_string())?;
    if let Some(path) = file {
        connection.send(Request::Open { path });
    }
    Ok((connection, incoming))
}

/// A new window with no file begins on the start screen, if the setting says so.
fn start_screen(connection: &mut Connection) {
    connection.send(Request::Command {
        name: "start-screen-at-start".to_owned(),
    });
}

/// Says why a window was not opened, and leaves if there is no other to stay for.
fn unopened(cx: &App, why: &str) {
    eprintln!("vyne: cannot open a window: {why}");
    if cx.windows().is_empty() {
        std::process::exit(1);
    }
}

fn open(
    cx: &mut App,
    connection: Connection,
    incoming: UnboundedReceiver<Incoming>,
    capture: Option<Capture>,
    socket: PathBuf,
) {
    let (width, height) = capture
        .as_ref()
        .map_or(SIZE, |capture| (capture.width, capture.height));
    let bounds = Bounds::centered(None, size(px(width as f32), px(height as f32)), cx);
    // A window that is only drawn to a file is never seen, and takes no keys from
    // whoever is typing.
    let seen = capture.is_none();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Vyne".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(BUTTONS_AT.0), px(BUTTONS_AT.1))),
        }),
        focus: seen,
        show: seen,
        ..Default::default()
    };
    let dark = capture.as_ref().and_then(|capture| capture.dark);
    let opening = cx.open_window(options, move |window, cx| {
        let editor =
            cx.new(|cx| Editor::new(connection, incoming, dark, !seen, socket, window, cx));
        let focus = editor.read(cx).focus.clone();
        window.focus(&focus, cx);
        editor
    });
    // The process stays while any window is open, and leaves with the last.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let opened = opening.await;
        cx.update(|cx| match (opened, capture) {
            (Err(error), _) => unopened(cx, &error.to_string()),
            (Ok(_), None) => cx.activate(true),
            #[cfg(feature = "capture")]
            (Ok(window), Some(capture)) => capture::start(cx, window, capture),
            #[cfg(not(feature = "capture"))]
            (Ok(_), Some(_)) => {}
        });
    })
    .detach();
}

/// Opens the window the server asked this process for.
fn open_asked(cx: &mut App, asked: Asked, socket: PathBuf) {
    let opened = match asked.kind {
        WindowKind::Editor => {
            let greet = asked.session.is_none() && asked.file.is_none();
            connect(&socket, asked.session, asked.file).map(|(mut connection, incoming)| {
                if greet {
                    start_screen(&mut connection);
                }
                open(cx, connection, incoming, None, socket);
            })
        }
        WindowKind::Board { project, card } => open_board(cx, project, card, &socket),
        WindowKind::BoardDock { panel } => dock_board(cx, &panel, &socket),
    };
    if let Err(why) = opened {
        eprintln!("vyne: cannot open a window: {why}");
    }
}

/// What the Board's windows and panels ask of this process: to show the terminal an
/// agent runs in (through the server, which owns the terminals) and which ACP agents Vyne
/// can start.
#[cfg(feature = "board")]
fn board_options(
    project: Option<String>,
    card: Option<String>,
    socket: &Path,
) -> board_ui::Options {
    let server = socket.to_owned();
    let jump = move |session: &board_core::Session| {
        let tab = session.tab.clone().ok_or_else(|| {
            "this session did not say which terminal it runs in (was it started by Vyne?)"
                .to_owned()
        })?;
        vyne_server::request_terminal(&server, &tab).map(|()| format!("showing {tab}"))
    };
    let server = socket.to_owned();
    let start = move |agent: &str,
                      model: Option<&str>,
                      directory: &Path,
                      prompt: &str,
                      remote: Option<(&str, &str)>| {
        // shortcut: only agents whose command takes a first prompt as its argument, checked
        // for these two; add others once their command lines are checked.
        let (title, program) = match agent {
            "claude-code" => ("Claude Code", "claude"),
            "codex" => ("Codex", "codex"),
            other => return Err(format!("Vyne cannot start {other} on a card yet")),
        };
        if !directory.is_dir() {
            let shown = directory.display();
            return Err(format!("{shown} is not a folder on this computer"));
        }
        let args = vyne_server::agent_args(model, prompt);
        let Some((host, root)) = remote else {
            return vyne_server::request_agent_terminal(
                &server, title, program, args, directory, "", "",
            );
        };
        // On the Board's job thread: connecting and cloning do not hold up the window.
        let there = vyne_script::ready_remote_project(host, directory, root, &server)?;
        // The server holds the tunnel, so it outlives this window.
        let board = directory.display().to_string();
        let there = Path::new(&there);
        vyne_server::request_agent_terminal(&server, title, program, args, there, host, &board)
    };
    let acp = || {
        vyne_script::acp_listing()
            .into_iter()
            .map(|l| board_ui::AcpAgent {
                name: l.name,
                command: l.command,
                found: l.found,
                asked_v2: l.asked_v2,
                version: l.version,
            })
            .collect()
    };
    // Rows of the host as the Agents run on setting takes it, a name and what it is.
    let machines = || {
        vyne_script::remote_hosts()
            .into_iter()
            .filter_map(|mut row| {
                let what = row.pop()?;
                let name = row.pop()?;
                Some(board_ui::Machine {
                    host: row.pop()?,
                    name,
                    what,
                })
            })
            .collect()
    };
    board_ui::Options {
        host: Some(board_ui::Host {
            jump: Arc::new(jump),
            start: Arc::new(start),
            acp: Arc::new(acp),
            machines: Arc::new(machines),
        }),
        project: project.map(board_core::ProjectId),
        card: card
            .and_then(|card| card.parse().ok())
            .map(board_core::CardId),
        engine: board_ipc::socket_beside(socket),
    }
}

#[cfg(feature = "board")]
fn open_board(
    cx: &mut App,
    project: Option<String>,
    card: Option<String>,
    socket: &Path,
) -> Result<(), String> {
    let opening = board_ui::open(cx, board_options(project, card, socket));
    cx.spawn(async move |cx| {
        if let Err(why) = opening.await {
            cx.update(|cx| unopened(cx, &why));
        }
    })
    .detach();
    Ok(())
}

/// Docks or takes away a panel of the Board in an editor window: the active one, else the
/// first there is.
#[cfg(feature = "board")]
fn dock_board(cx: &mut App, panel: &str, socket: &Path) -> Result<(), String> {
    let editors = || {
        cx.windows()
            .into_iter()
            .filter_map(|w| w.downcast::<Editor>())
    };
    let active = cx.active_window().and_then(|w| w.downcast::<Editor>());
    let Some(window) = active.or_else(|| editors().next()) else {
        return Err("no editor window is open to dock the panel in".to_owned());
    };
    let (panel, socket) = (panel.to_owned(), socket.to_owned());
    window
        .update(cx, |editor, window, cx| {
            editor.toggle_dock(&panel, &socket, window, cx)
        })
        .map_err(|error| error.to_string())
}

#[cfg(not(feature = "board"))]
fn dock_board(_: &mut App, _: &str, _: &Path) -> Result<(), String> {
    Err("the Board is off in this build (`--features board`)".to_owned())
}

#[cfg(not(feature = "board"))]
fn open_board(_: &mut App, _: Option<String>, _: Option<String>, _: &Path) -> Result<(), String> {
    Err("the Board is off in this build (`--features board`)".to_owned())
}

/// Runs a window process whose first window is a Board window: it is connected to the
/// server like any, so that it is asked for the windows that later `vyne` commands want,
/// and it leaves when the last window closes.
pub fn run_board(
    socket: &Path,
    project: Option<String>,
    card: Option<String>,
) -> Result<(), String> {
    let (connection, mut incoming) = connect(socket, None, None)?;
    let socket = socket.to_owned();
    let application = gpui_platform::application().with_assets(Assets);
    open_links(&application, &socket);
    application.run(move |cx: &mut App| {
        if let Err(why) = open_board(cx, project, card, &socket) {
            eprintln!("vyne: cannot open a window: {why}");
            std::process::exit(1);
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            // Held, so that the server keeps seeing a window process.
            let _connection = connection;
            // The Board draws as the editor does, and follows the style when it changes.
            #[cfg(feature = "board")]
            let fonts: HashSet<String> = cx.update(|cx| {
                let names = cx.text_system().all_font_names();
                names.iter().map(|name| name.to_lowercase()).collect()
            });
            while let Some(incoming) = incoming.next().await {
                #[cfg(feature = "board")]
                if let Incoming::Message(message) = &incoming
                    && let ServerMessage::Style(style) = &**message
                {
                    cx.update(|cx| board_look::follow(cx, style, None, &fonts));
                }
                if let Incoming::Message(message) = incoming
                    && let ServerMessage::OpenWindow {
                        path,
                        session,
                        kind,
                    } = *message
                {
                    let (socket, asked) = (
                        socket.clone(),
                        Asked {
                            file: path,
                            session,
                            kind,
                        },
                    );
                    cx.update(|cx| open_asked(cx, asked, socket));
                }
            }
        })
        .detach();
    });
    Ok(())
}

struct Editor {
    /// The number of the window's session.
    session: u64,
    /// What the client does; this draws it and tells it what happens.
    frontend: Frontend,
    focus: FocusHandle,
    /// The appearance asked for, in place of the system's.
    dark: Option<bool>,
    /// Where the text's cursor was last drawn, for an input method's own window.
    cursor: Option<Bounds<Pixels>>,
    /// Whether the window is only drawn to a file.
    unseen: bool,
    /// The families of the fonts installed, in lower case; empty until the list is made.
    fonts: HashSet<String>,
    /// How glyphs were last asked to be smoothed.
    rendering: Rendering,
    /// The widths measured of faces' families.
    advances: text::Advances,
    /// What waits for the client's next deadline, and when that is.
    timer: Option<(Instant, Task<()>)>,
    /// Times keys, if VYNE_KEY_TIMES names a file to write the times to.
    times: Option<KeyTimes>,
    /// Times frames, if VYNE_FRAME_TIMES names a file to write the times to.
    frames: Option<FrameTimes>,
    /// Whether the window has been given the size it is to open at.
    sized: bool,
    /// What shows through, and whether there is a title bar, as last asked for.
    framed: (WindowBackgroundAppearance, bool),
    /// Turns the cursor off and on, where it is to blink, and whether it is off now.
    blinking: Option<Task<()>>,
    unlit: bool,
    /// The division between windows being dragged, if one is.
    drag: Option<panels::Drag>,
    /// The web pages of the surfaces' browser elements.
    pages: browser::Pages,
    /// The text windows as last drawn, which a jump of the view slides away from.
    slides: HashMap<u64, text::Snap>,
    /// When a window was last scrolled by hand or by a wheel's easing, whose answers
    /// from the server are not jumps.
    scrolled_at: Option<Instant>,
    /// The server's socket, for the windows it asks this process to open.
    socket: PathBuf,
    /// A panel of the Board docked below the text (M39), and what hears it.
    #[cfg(feature = "board")]
    dock: Option<(board_ui::Dock, gpui::Subscription)>,
}

/// How tall a docked Board panel is, in pixels.
#[cfg(feature = "board")]
const DOCK: f32 = 300.;

/// For each key, the microseconds until the server's next view had come and until the
/// text was painted with it, a line each. The GPU and the screen come after.
struct KeyTimes {
    file: std::fs::File,
    pressed: Option<Instant>,
    answered: Option<u128>,
}

/// For each frame drawn, the microseconds spent building its element tree, preparing the
/// text (shaping its rows) and painting it, and how many rows there were, a line each.
struct FrameTimes {
    file: std::fs::File,
    render: u128,
    prepare: u128,
}

impl FrameTimes {
    fn wanted() -> Option<Self> {
        let path = std::env::var_os("VYNE_FRAME_TIMES")?;
        let file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(path);
        let file = file.map_err(|error| eprintln!("vyne-gui: VYNE_FRAME_TIMES: {error}"));
        Some(Self {
            file: file.ok()?,
            render: 0,
            prepare: 0,
        })
    }
}

impl KeyTimes {
    fn wanted() -> Option<Self> {
        let path = std::env::var_os("VYNE_KEY_TIMES")?;
        let file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(path);
        let file = file.map_err(|error| eprintln!("vyne-gui: VYNE_KEY_TIMES: {error}"));
        Some(Self {
            file: file.ok()?,
            pressed: None,
            answered: None,
        })
    }
}

impl Editor {
    fn new(
        connection: Connection,
        mut incoming: UnboundedReceiver<Incoming>,
        dark: Option<bool>,
        unseen: bool,
        socket: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(first) = incoming.next().await {
                // Whatever else has come is taken too, so that only the latest view
                // is drawn.
                let mut batch = vec![first];
                while let Ok(next) = incoming.try_recv() {
                    batch.push(next);
                }
                let shown = this.update_in(cx, |editor, window, cx| {
                    editor.receive(batch, window, cx);
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
        let (tell, mut said) = unbounded();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(posted) = said.next().await {
                if this
                    .update_in(cx, |editor, window, cx| {
                        editor.page_said(posted, window, cx)
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        // The list of fonts takes long to make: until it is made, all are taken to be installed.
        let system = cx.text_system().clone();
        cx.spawn(async move |this, cx| {
            let names = cx
                .background_executor()
                .spawn(async move { system.all_font_names() })
                .await;
            let fonts = names.iter().map(|name| name.to_lowercase()).collect();
            let _ = this.update(cx, |editor, cx| {
                editor.fonts = fonts;
                cx.notify();
            });
        })
        .detach();
        // The window's close button asks too, as C-x C-c does.
        let closing = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            closing
                .update(cx, |editor, _| !editor.ask_to_leave())
                .unwrap_or(true)
        });
        Self {
            session: connection.session(),
            frontend: Frontend::new(connection),
            focus: cx.focus_handle(),
            dark,
            cursor: None,
            unseen,
            socket,
            fonts: HashSet::new(),
            rendering: Rendering::default(),
            advances: text::Advances::default(),
            timer: None,
            times: KeyTimes::wanted(),
            frames: FrameTimes::wanted(),
            sized: unseen,
            framed: (WindowBackgroundAppearance::Opaque, true),
            blinking: None,
            unlit: false,
            drag: None,
            pages: browser::Pages::new(tell),
            slides: HashMap::new(),
            scrolled_at: None,
            #[cfg(feature = "board")]
            dock: None,
        }
    }

    /// `board-dock!`: shows this panel of the Board below the text and gives it the keyboard,
    /// or takes it away if it is the one shown. Esc in it gives the keyboard back.
    #[cfg(feature = "board")]
    fn toggle_dock(
        &mut self,
        panel: &str,
        socket: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = board_ui::DockKind::parse(panel) else {
            return;
        };
        match &self.dock {
            Some((dock, _)) if dock.kind(cx) == kind => {
                self.dock = None;
                window.focus(&self.focus, cx);
            }
            Some((dock, _)) => {
                dock.show(kind, cx);
                dock.focus(window, cx);
            }
            None => {
                let dock = board_ui::Dock::new(cx, board_options(None, None, socket), kind);
                let heard = dock.on_event(window, cx, |editor, event, window, cx| {
                    if event == board_ui::DockEvent::Close {
                        editor.dock = None;
                    }
                    window.focus(&editor.focus, cx);
                    cx.notify();
                });
                dock.focus(window, cx);
                self.dock = Some((dock, heard));
            }
        }
        cx.notify();
    }

    /// Tells the server what a web page did, to the window that shows its surface.
    fn page_said(&mut self, posted: browser::Posted, window: &mut Window, cx: &mut Context<Self>) {
        if posted.event == "key" {
            return self.page_key(&posted, window, cx);
        }
        let Some(window) = self
            .frontend
            .model()
            .view
            .as_ref()
            .and_then(|view| browser::window_showing(&view.root, posted.surface))
        else {
            return;
        };
        self.frontend.send(Request::Ui {
            window,
            target: vyne_protocol::UiTarget::Element {
                surface: posted.surface,
                element: posted.element,
            },
            event: posted.event.to_owned(),
            value: Some(vyne_protocol::Value::Text(posted.value)),
        });
    }

    /// A key the editor needs that a page kept from GPUI: it is the editor's, and the
    /// keyboard goes back to the window for the rest of a chord.
    fn page_key(&mut self, posted: &browser::Posted, window: &mut Window, cx: &mut Context<Self>) {
        self.pages
            .give_back_keyboard(posted.surface, posted.element);
        window.focus(&self.focus, cx);
        let mut parts = posted.value.splitn(3, ':');
        if let (Some(flags), Some(code), Some(key)) = (parts.next(), parts.next(), parts.next())
            && let Some(key) = vyne_client::keys::from_web(flags, code, key)
        {
            self.frontend.send(Request::Key { key });
            cx.notify();
        }
    }

    /// The text of the window with the keyboard has been painted.
    fn painted(&mut self, paint: Duration, rows: usize) {
        if let Some(frames) = &mut self.frames {
            let (render, prepare) = (frames.render, frames.prepare);
            let line = writeln!(
                frames.file,
                "{render} {prepare} {} {rows}",
                paint.as_micros()
            );
            if let Err(error) = line {
                eprintln!("vyne-gui: VYNE_FRAME_TIMES: {error}");
            }
            frames.prepare = 0;
        }
        let Some(times) = &mut self.times else {
            return;
        };
        if let Some(answered) = times.answered.take()
            && let Some(pressed) = times.pressed.take()
        {
            let painted = pressed.elapsed().as_micros();
            if let Err(error) = writeln!(times.file, "{answered} {painted}") {
                eprintln!("vyne-gui: VYNE_KEY_TIMES: {error}");
            }
        }
    }

    fn receive(&mut self, batch: Vec<Incoming>, window: &mut Window, cx: &mut Context<Self>) {
        for incoming in batch {
            let view = matches!(&incoming, Incoming::Message(message)
                if matches!(**message, ServerMessage::View(_)));
            if view && let Some(times) = &mut self.times {
                let since = times.pressed.map(|pressed| pressed.elapsed().as_micros());
                times.answered = times.answered.or(since);
            }
            self.frontend
                .handle(Event::Server(incoming), Instant::now());
        }
        // The Board's windows and panels in this process draw with this style too.
        #[cfg(feature = "board")]
        board_look::follow(cx, &self.frontend.model().style, self.dark, &self.fonts);
        self.reach_clipboard(cx);
        self.open_asked(cx);
        if let Some(why) = self.frontend.closed() {
            println!("{why}");
            if self.frontend.resumable() {
                let session = self.session;
                println!("session {session}; attach again with --session {session}");
            }
            window.remove_window();
        }
        if let Some(title) = self.frontend.title() {
            window.set_window_title(&title);
        }
        self.open_size(window);
        self.wait(cx);
        cx.notify();
    }

    /// Opens the windows the server has asked this process for.
    fn open_asked(&mut self, cx: &mut Context<Self>) {
        for asked in self.frontend.take_windows() {
            let socket = self.socket.clone();
            // Not while this window is being updated: opening one updates the others.
            cx.defer(move |cx| open_asked(cx, asked, socket));
        }
    }

    /// Starts or stops the cursor's blinking, as the window with the keyboard has it.
    fn blink(&mut self, metrics: &Metrics, window: &Window, cx: &mut Context<Self>) {
        let focused = self.frontend.text_window();
        let wanted = focused
            .is_some_and(|focused| metrics.clone().in_window(&focused.settings).cursor_blink);
        if !wanted || !self.active(window) || self.unseen {
            self.blinking = None;
            self.unlit = false;
            return;
        }
        if self.blinking.is_some() {
            return;
        }
        self.blinking = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let turned = this.update(cx, |editor, cx| {
                    editor.unlit = !editor.unlit;
                    cx.notify();
                });
                if turned.is_err() {
                    return;
                }
            }
        }));
    }

    /// Gives the window the size it is to open at, once the settings are known.
    fn open_size(&mut self, window: &mut Window) {
        let style = &self.frontend.model().style;
        if self.sized || style.settings.is_empty() {
            return;
        }
        self.sized = true;
        if let Some((width, height)) = Palette::new(style, false).metrics().window_size {
            let usual = |asked: f32, usual: u32, least: f32| match asked {
                0. => usual as f32,
                asked => asked.max(least),
            };
            let width = usual(width, SIZE.0, SMALLEST.0);
            let height = usual(height, SIZE.1, SMALLEST.1);
            window.resize(size(px(width), px(height)));
        }
    }

    /// Passes the client something that happened here. `false` if it was a key the
    /// editor has no name for.
    fn happened(&mut self, event: Event, cx: &mut Context<Self>) -> bool {
        let taken = self.frontend.handle(event, Instant::now());
        cx.notify();
        taken
    }

    /// Asks the server to let this window go, which may first ask about unsaved
    /// files. The window closes when it is let go. False if there is no server to ask.
    fn ask_to_leave(&mut self) -> bool {
        let connected = self.frontend.closed().is_none();
        if connected {
            self.frontend.send(Request::Command {
                name: "save-buffers-kill-client".to_owned(),
            });
        }
        connected
    }

    /// Cmd-Q: every window leaves, each as its own close button would. This one is
    /// in the middle of an update, so it is not among those gone through.
    fn quit_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle();
        let others = cx.windows().into_iter().filter(|one| *one != here);
        let others: Vec<_> = others.collect();
        cx.defer(move |cx| {
            for one in others {
                match one.downcast::<Self>() {
                    Some(editor) => {
                        let _ = editor.update(cx, |editor, window, _| {
                            if !editor.ask_to_leave() {
                                window.remove_window();
                            }
                        });
                    }
                    None => {
                        let _ = one.update(cx, |_, window, _| window.remove_window());
                    }
                }
            }
        });
        // Last, so that it is the one asked if the server would go with it.
        if !self.ask_to_leave() {
            window.remove_window();
        }
    }

    /// Sees to it that the client is told when its next deadline comes.
    fn wait(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.frontend.deadline() else {
            self.timer = None;
            return;
        };
        if self.timer.as_ref().is_some_and(|(set, _)| *set == at) {
            return;
        }
        let delay = at.saturating_duration_since(Instant::now());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            // The window may have closed meanwhile.
            let _ = this.update(cx, |editor, cx| {
                if editor.frontend.tick(at) {
                    cx.notify();
                }
                // Something else may be due later.
                editor.wait(cx);
            });
        });
        self.timer = Some((at, task));
    }

    fn dark(&self, window: &Window) -> bool {
        self.dark.unwrap_or(matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ))
    }

    /// Does what the server has asked of the system's clipboard. A window drawn only
    /// to a file leaves it alone, and says it holds nothing.
    fn reach_clipboard(&mut self, cx: &mut Context<Self>) {
        for asked in self.frontend.take_clipboard() {
            match asked {
                Clipboard::Write(_) if self.unseen => {}
                Clipboard::Write(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                Clipboard::Read(id) => {
                    let item = (!self.unseen).then(|| cx.read_from_clipboard()).flatten();
                    let text = item.and_then(|item| item.text());
                    self.happened(Event::Clipboard { id, text }, cx);
                }
            }
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.happened(Event::Paste(text), cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.platform {
            // The system's own keys, which are not the editor's.
            match keystroke.key.as_str() {
                "q" => self.quit_all(window, cx),
                "w" => {
                    if !self.ask_to_leave() {
                        window.remove_window();
                    }
                }
                "v" => self.paste(cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        let key = Event::Key {
            key: keystroke.key.clone(),
            typed: keystroke.key_char.clone(),
            control: modifiers.control,
            meta: modifiers.alt,
            shift: modifiers.shift,
            repeat: event.is_held,
        };
        // The cursor holds still, and lit, while keys come.
        self.blinking = None;
        self.unlit = false;
        let now = Instant::now();
        // A key with no name is left to the input method.
        if self.happened(key, cx) {
            if let Some(times) = &mut self.times {
                times.pressed.get_or_insert(now);
            }
            cx.stop_propagation();
        }
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.clone();
        self.happened(Event::KeyUp { key }, cx);
    }

    /// Moves the division being dragged to where the pointer is, if the button is
    /// still held.
    fn drag_to(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        let moved = self.drag.as_mut().and_then(|drag| {
            let (window, share) = drag.to(event.position)?;
            Some(drag.event(window, share))
        });
        if let Some(moved) = moved {
            self.happened(moved, cx);
        }
    }

    /// Scrolls the window `over`, or without one the window with the focus.
    fn scroll(
        &mut self,
        over: Option<u64>,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = &self.frontend.model().style;
        let metrics = Palette::new(style, self.dark(window)).metrics();
        let smooth = metrics.smooth_scrolling && !cx.reduce_motion();
        let scrolled = match (event.delta, smooth) {
            // A trackpad's pixels move the text by the pixel.
            (ScrollDelta::Pixels(pixels), true) => Event::ScrollBy {
                window: over,
                lines: -pixels.y.as_f32() / metrics.line_height,
            },
            // A wheel's lines ease in over the next frames, which `render` asks for.
            (ScrollDelta::Lines(lines), true) => Event::Glide {
                window: over,
                lines: -lines.y,
            },
            (ScrollDelta::Pixels(pixels), false) => Event::Scroll {
                window: over,
                lines: -pixels.y.as_f32() / metrics.line_height,
            },
            (ScrollDelta::Lines(lines), false) => Event::Scroll {
                window: over,
                lines: -lines.y,
            },
        };
        self.scrolled_at = Some(Instant::now());
        self.happened(scrolled, cx);
    }

    /// How tall a line of text is, in pixels.
    #[cfg(feature = "capture")]
    fn line_height(&self, window: &Window) -> f32 {
        let style = &self.frontend.model().style;
        Palette::new(style, self.dark(window)).metrics().line_height
    }

    /// Whether a window was scrolled by hand just now, so that the views the server sends
    /// are the scroll's own and not a jump.
    fn quiet(&self, now: Instant) -> bool {
        let lately = |at: Instant| now.saturating_duration_since(at) < SCROLLED;
        self.scrolled_at.is_some_and(lately)
    }

    /// The sizes and fonts in force, with fonts that are not installed replaced, and
    /// the names of those.
    fn metrics(&self, palette: Palette<'_>) -> (Metrics, Vec<String>) {
        let mut metrics = palette.metrics();
        let mut missing = Vec::new();
        for family in [&mut metrics.font, &mut metrics.interface_font] {
            if !installed(&self.fonts, family) {
                missing.push(std::mem::replace(family, PLATFORM_FONT.to_owned()));
            }
        }
        metrics.fallbacks.retain(|family| {
            let found = installed(&self.fonts, family);
            if !found {
                missing.push(family.clone());
            }
            found
        });
        missing.sort_unstable();
        missing.dedup();
        (metrics, missing)
    }

    /// Whether the window has the keyboard. One drawn only to a file is drawn as
    /// though it had.
    fn active(&self, window: &Window) -> bool {
        self.unseen || window.is_window_active()
    }

    /// How long until the client has something to do of itself, if it has.
    #[cfg(feature = "capture")]
    fn due(&self) -> Option<std::time::Duration> {
        let at = self.frontend.deadline()?;
        Some(at.saturating_duration_since(Instant::now()))
    }
}

/// Whether a font family is one of those installed. A name beginning with a full
/// stop is the system's own. Of an empty list, which is one not yet made, all are.
fn installed(fonts: &HashSet<String>, family: &str) -> bool {
    family.starts_with('.') || fonts.is_empty() || fonts.contains(&family.to_lowercase())
}

/// The drawings of the icons.
struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::load(path).map(|drawing| Cow::Borrowed(drawing.as_bytes())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Prints the families of the fonts installed, which are what the font settings
/// take, and leaves.
pub fn list_fonts() {
    gpui_platform::headless().run(|cx: &mut App| {
        let mut names = cx.text_system().all_font_names();
        names.sort_unstable();
        names.dedup();
        let mut out = std::io::stdout().lock();
        for name in names {
            // Whoever reads may stop before the end.
            if writeln!(out, "{name}").is_err() {
                break;
            }
        }
        std::process::exit(0);
    });
}

/// Text that stays on one line.
fn one_line(text: &str) -> SharedString {
    status::one_line(text).into()
}

fn editor_font(metrics: &Metrics, family: &str) -> Font {
    let mut font = font(SharedString::from(family.to_owned()));
    // Those read from the settings are tags already: none is left out here.
    let features = metrics.features.iter();
    let features = features.filter_map(|(tag, value)| Some((tag.parse().ok()?, *value)));
    font.features = FontFeatures::new(features);
    font.weight = FontWeight(metrics.weight);
    if metrics.italic {
        font.style = FontStyle::Italic;
    }
    if !metrics.fallbacks.is_empty() {
        font.fallbacks = Some(FontFallbacks::from_fonts(metrics.fallbacks.clone()));
    }
    font
}

fn text_run(len: usize, font: &Font, look: Look) -> TextRun {
    let color: Hsla = rgb(look.foreground).into();
    let mut font = font.clone();
    if let Some(weight) = look.weight {
        font.weight = FontWeight(f32::from(weight));
    } else if look.bold {
        // Bolder than the weight in force, whatever that is.
        font.weight = FontWeight((font.weight.0 + 300.).min(900.));
    }
    if look.italic {
        font.style = FontStyle::Italic;
    }
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: look.underline.then_some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.),
            wavy: false,
        }),
        strikethrough: look.strikethrough.then_some(StrikethroughStyle {
            color: Some(color),
            thickness: px(1.),
        }),
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let began = Instant::now();
        let dark = self.dark(window);
        let style = &self.frontend.model().style;
        let (metrics, missing) = self.metrics(Palette::new(style, dark));
        if self.rendering != metrics.rendering {
            self.rendering = metrics.rendering;
            cx.set_text_rendering_mode(match metrics.rendering {
                Rendering::Platform => TextRenderingMode::PlatformDefault,
                Rendering::Grayscale => TextRenderingMode::Grayscale,
                Rendering::Subpixel => TextRenderingMode::Subpixel,
            });
        }
        let background = match (metrics.opacity < 1., metrics.blur) {
            (false, _) => WindowBackgroundAppearance::Opaque,
            (true, false) => WindowBackgroundAppearance::Transparent,
            (true, true) => WindowBackgroundAppearance::Blurred,
        };
        if self.framed != (background, metrics.title_bar) {
            self.framed = (background, metrics.title_bar);
            window.set_background_appearance(background);
            // Without a title bar, its buttons are put out of sight (macOS draws them).
            #[cfg(target_os = "macos")]
            let across = if metrics.title_bar {
                BUTTONS_AT.0
            } else {
                -200.
            };
            #[cfg(target_os = "macos")]
            window.set_traffic_light_position(point(px(across), px(BUTTONS_AT.1)));
        }
        self.blink(&metrics, window, cx);
        // A wheel's lines go on being handed to the window a frame at a time.
        if self.frontend.glide(Instant::now()) {
            self.scrolled_at = Some(Instant::now());
            window.request_animation_frame();
        }
        self.pages.sync(&self.frontend.model().surfaces, window, cx);
        let viewport = window.viewport_size();
        let view = self.frontend.model().view.as_ref();
        let workspaces = view.is_some_and(|view| !view.workspaces.is_empty());
        #[cfg(feature = "board")]
        let docked = self.dock.as_ref().map(|(dock, _)| dock.view());
        #[cfg(feature = "board")]
        let viewport = if docked.is_some() {
            gpui::Size {
                height: (viewport.height - px(DOCK)).max(px(100.)),
                ..viewport
            }
        } else {
            viewport
        };
        let keys = view.map_or(0, |view| view.key_row.len());
        let rows = panels::rows_that_fit(&metrics, viewport.height, workspaces, keys);
        self.frontend.handle(Event::Resize(rows), Instant::now());
        let palette = Palette::new(&self.frontend.model().style, dark);
        let font = editor_font(&metrics, &metrics.interface_font);
        let themes = palette.missing_themes();
        let size = px(metrics.interface_size);
        let plain = text_run(1, &font, palette.look([]));
        let zero = window
            .text_system()
            .shape_line("0".into(), size, &[plain], None);
        let mut painter = Painter {
            drawing: Drawing {
                palette,
                metrics: &metrics,
                font: &font,
                cell: zero.width.max(px(1.)),
                width: viewport.width,
                height: viewport.height,
            },
            editor: cx.entity(),
            surfaces: self.frontend.model().surfaces.clone(),
            pages: &self.pages,
            cursor: self.cursor,
            missing,
            themes,
            workspaces,
            keys,
        };
        let frame = self.frontend.frame(painter.space(), painter.notices());
        let drawn = painter.draw(&self.frontend, frame);
        if let Some(frames) = &mut self.frames {
            frames.render = began.elapsed().as_micros();
        }
        let editor = drawn
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_mouse_move(cx.listener(Self::drag_to))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|editor, _, _, _| editor.drag = None),
            )
            .on_scroll(cx.listener(|editor, event, window, cx| {
                editor.scroll(None, event, window, cx);
            }));
        #[cfg(feature = "board")]
        if let Some(docked) = docked {
            return gpui::div()
                .size_full()
                .flex()
                .flex_col()
                .child(editor.flex_none().h(viewport.height))
                .child(gpui::div().flex_none().h(px(DOCK)).w_full().child(docked))
                .into_any_element();
        }
        editor.into_any_element()
    }
}

/// Text from an input method, which the client sorts into key presses and text.
impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.frontend.composing().encode_utf16().collect();
        let start = range.start.min(units.len());
        let end = range.end.clamp(start, units.len());
        adjusted.replace(start..end);
        Some(String::from_utf16_lossy(&units[start..end]))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.frontend.composing().encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let end = self.frontend.composing().encode_utf16().count();
        (end > 0).then_some(0..end)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.happened(Event::Unmark, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.happened(Event::Text(text.to_owned()), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.happened(Event::Compose(text.to_owned()), cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.cursor
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
