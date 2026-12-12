//! The Board window itself: the frame (sidebar, header, message line, command menu), the
//! keyboard, and the polling and jobs that connect `State` to the engine. The screens are
//! drawn in `screens`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_core::{CardId, Section, Status};
use gpui::{
    AnyView, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, EventEmitter, FocusHandle,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, Render, ScrollHandle, Stateful,
    Subscription, Task, TitlebarOptions, WeakEntity, Window, WindowAppearance, WindowBounds,
    WindowOptions, div, point, prelude::*, px, rgb, size,
};

use crate::engine::{self, Link};
use crate::model::{ago, focused_column};
use crate::state::{Job, Key, Mode, Reply, State, Target, WorkTab};
use crate::{Host, Look, Options, Palette};

/// The size of the window when it opens, in pixels.
const SIZE: (f32, f32) = (1100., 700.);
/// The width of the sidebar, as the design says.
pub(crate) const SIDEBAR: f32 = 212.;
/// How often the engine is asked what changed.
const POLL: Duration = Duration::from_millis(1000);

pub(crate) struct Board {
    pub(crate) state: State,
    link: Link,
    host: Option<Host>,
    /// Which panel this is, when it is docked in an editor window instead of a window.
    pub(crate) dock: Option<DockKind>,
    focus: FocusHandle,
    /// Scrolls the lanes, so that the focused card is in view.
    pub(crate) lanes: ScrollHandle,
    /// Scrolls the page of a list screen, so that its chosen row is in view.
    pub(crate) page: ScrollHandle,
    /// Whether the chosen row of a list screen is to be brought into view when next drawn:
    /// after a key or a click, never after the wheel, which may leave it out of view.
    reveal: std::rc::Rc<std::cell::Cell<bool>>,
    /// This view, for the mouse's listeners, which drawing makes without a `Context`.
    this: WeakEntity<Board>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Opens a Board window, on a project and a card if they are named, and starts watching
/// the engine for cards that need the user.
pub fn open(cx: &mut App, options: Options) -> Task<Result<(), String>> {
    crate::notify::watch(options.engine.clone());
    let bounds = Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
    let window = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Vyne Board".into()),
            appears_transparent: false,
            traffic_light_position: Some(point(px(9.), px(8.))),
        }),
        ..Default::default()
    };
    let opening = cx.open_window(window, |window, cx| {
        let board = cx.new(|cx| Board::new(options, None, cx));
        let focus = board.read(cx).focus.clone();
        window.focus(&focus, cx);
        board
    });
    cx.spawn(async move |cx| {
        opening.await.map_err(|error| error.to_string())?;
        cx.update(|cx| cx.activate(true));
        Ok(())
    })
}

/// The panels of the Board that can be docked in Vyne's main window (M39): the lanes, the
/// cards that need the user, knowledge, the deliverables and the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockKind {
    Board,
    NeedsYou,
    Knowledge,
    Deliverables,
    Settings,
}

impl DockKind {
    pub const ALL: [DockKind; 5] = [
        DockKind::Board,
        DockKind::NeedsYou,
        DockKind::Knowledge,
        DockKind::Deliverables,
        DockKind::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DockKind::Board => "Board",
            DockKind::NeedsYou => "Needs You",
            DockKind::Knowledge => "Knowledge",
            DockKind::Deliverables => "Deliverables",
            DockKind::Settings => "Settings",
        }
    }

    /// The word `board-dock!` names it by.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "board" => Some(DockKind::Board),
            "needs-you" => Some(DockKind::NeedsYou),
            "knowledge" => Some(DockKind::Knowledge),
            "deliverables" => Some(DockKind::Deliverables),
            "settings" => Some(DockKind::Settings),
            _ => None,
        }
    }
}

/// What a docked panel tells its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEvent {
    /// The user pressed Esc with nothing to dismiss: give the keyboard back to the editor.
    Release,
    /// The user closed the panel.
    Close,
}

impl EventEmitter<DockEvent> for Board {}

/// A panel of the Board for a host to place in its own window. It polls the engine and
/// takes the keyboard when focused, as the Board window does.
pub struct Dock {
    view: Entity<Board>,
}

impl Dock {
    pub fn new(cx: &mut App, options: Options, kind: DockKind) -> Self {
        let view = cx.new(|cx| Board::new(options, Some(kind), cx));
        view.update(cx, |board, _| board.show_kind(kind));
        Self { view }
    }

    pub fn kind(&self, cx: &App) -> DockKind {
        self.view.read(cx).dock.unwrap_or(DockKind::Board)
    }

    pub fn show(&self, kind: DockKind, cx: &mut App) {
        self.view.update(cx, |board, cx| {
            board.show_kind(kind);
            cx.notify();
        });
    }

    pub fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.view.read(cx).focus.clone();
        window.focus(&handle, cx);
    }

    /// Calls `f` when the panel asks to be released or closed.
    pub fn on_event<T: 'static>(
        &self,
        window: &mut Window,
        cx: &mut Context<T>,
        f: impl Fn(&mut T, DockEvent, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        cx.subscribe_in(
            &self.view,
            window,
            move |this, _, event: &DockEvent, window, cx| {
                f(this, *event, window, cx);
            },
        )
    }
}

impl Board {
    fn new(options: Options, dock: Option<DockKind>, cx: &mut Context<Self>) -> Self {
        let board = Board {
            state: State::new(options.project.map(|p| p.0), options.card),
            link: Link(options.engine),
            host: options.host,
            dock,
            focus: cx.focus_handle(),
            lanes: ScrollHandle::new(),
            page: ScrollHandle::new(),
            reveal: std::rc::Rc::default(),
            this: cx.weak_entity(),
        };
        board.poll(cx);
        board
    }

    /// Shows what a docked panel of this kind shows.
    fn show_kind(&mut self, kind: DockKind) {
        self.dock = Some(kind);
        match kind {
            DockKind::Board => self.state.show(Section::Workflow, false),
            DockKind::NeedsYou => self.state.show(Section::Workflow, true),
            DockKind::Knowledge => self.state.show(Section::Knowledge, false),
            DockKind::Deliverables => self.state.show(Section::Deliverables, false),
            DockKind::Settings => self.state.show(Section::Settings, false),
        }
    }

    /// What a click on a button does: the same as its key.
    pub(crate) fn press(&mut self, name: &str, cx: &mut Context<Self>) {
        self.state.now_ms = now_ms();
        self.state.key(&Key::new(name));
        self.after_change(cx);
    }

    /// A listener for the mouse that runs `f` on the board, then whatever jobs it left.
    pub(crate) fn act<E>(
        &self,
        f: impl Fn(&mut Board, &E, &mut Context<Board>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let this = self.this.clone();
        move |event, _, cx| {
            this.update(cx, |board, cx| {
                board.state.now_ms = now_ms();
                f(board, event, cx);
                board.after_change(cx);
            })
            .ok();
        }
    }

    /// A row of a list made to answer the mouse: a click chooses it, a double click
    /// presses RET on it, and a right click opens the menu of what the keys do there.
    pub(crate) fn pointed(&self, el: Div, name: &'static str, at: usize) -> Stateful<Div> {
        let el = if at == self.state.list && self.reveal.get() {
            el.relative().child(self.reveal_here())
        } else {
            el
        };
        el.id((name, at))
            .cursor_pointer()
            .on_click(self.act(move |board, event: &ClickEvent, _| {
                board.state.point(at);
                if event.click_count() >= 2 {
                    board.state.key(&Key::new("enter"));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                self.act(move |board, _: &MouseDownEvent, cx| {
                    cx.stop_propagation();
                    board.state.point(at);
                    board.state.context_menu(None);
                }),
            )
    }

    /// Nothing to see, laid over the chosen row: where it is drawn, it scrolls the page just
    /// enough to show the row, once.
    fn reveal_here(&self) -> impl IntoElement {
        let (page, reveal) = (self.page.clone(), self.reveal.clone());
        gpui::canvas(
            move |row: Bounds<gpui::Pixels>, window, _| {
                if !reveal.replace(false) {
                    return;
                }
                let view = page.bounds();
                let mut offset = page.offset();
                if row.bottom() > view.bottom() {
                    offset.y -= row.bottom() - view.bottom();
                } else if row.top() < view.top() {
                    offset.y += view.top() - row.top();
                } else {
                    return;
                }
                page.set_offset(offset);
                window.refresh();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// A hint that is also a button: a click presses its key.
    pub(crate) fn key_hint(&self, p: Palette, key: &'static str, what: &str) -> Stateful<Div> {
        hint(p, key, what)
            .id(gpui::SharedString::from(format!("hint {key}")))
            .cursor_pointer()
            .on_click(self.act(move |board, _: &ClickEvent, _| board.state.key(&Key::new(key))))
    }

    /// What every click and right click in the window does first: the keys go to the
    /// board again, a click outside the menu closes it, and a right click on nothing else
    /// opens the menu of this screen's keys.
    fn root_mouse(&self, el: Stateful<Div>) -> Stateful<Div> {
        let focus = self.focus.clone();
        el.on_mouse_down(
            MouseButton::Left,
            self.act(move |board, _: &MouseDownEvent, _| {
                if matches!(board.state.mode, Mode::Menu(_)) {
                    board.state.key(&Key::new("escape"));
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            self.act(|board, _: &MouseDownEvent, _| board.state.context_menu(None)),
        )
        .on_any_mouse_down(move |_, window, cx| window.focus(&focus, cx))
    }

    /// A click on a row of a list: the row is chosen, then the key is pressed.
    pub(crate) fn press_at(&mut self, row: usize, name: &str, cx: &mut Context<Self>) {
        self.state.list = row;
        self.press(name, cx);
    }

    /// Asks the engine what changed, now and then, for as long as the window lives.
    fn poll(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((link, after, first, refresh, card, project)) =
                    this.update(cx, |board, _| {
                        board.state.now_ms = now_ms();
                        let (after, first, refresh, card) = board.state.next_poll();
                        let project = board.state.project.clone();
                        (board.link.clone(), after, first, refresh, card, project)
                    })
                else {
                    return;
                };
                let found = cx
                    .background_executor()
                    .spawn(async move {
                        engine::poll(&link, after, first, refresh, card, project.as_ref())
                    })
                    .await;
                let alive = this.update(cx, |board, cx| {
                    board.state.now_ms = now_ms();
                    board.state.apply(Reply::Polled(found));
                    board.after_change(cx);
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor().timer(POLL).await;
            }
        })
        .detach();
    }

    /// Runs the jobs the state left, off the UI thread, and gives their answers back.
    fn after_change(&mut self, cx: &mut Context<Self>) {
        self.keep_focused_card_in_view();
        for job in self.state.take_jobs() {
            if let Job::PickFiles(card) = job {
                self.pick_files(card, cx);
                continue;
            }
            let link = self.link.clone();
            let (project, working) = (self.state.project.clone(), working_dir(&self.state));
            let host = self.host.clone();
            cx.spawn(async move |this, cx| {
                let replies = cx
                    .background_executor()
                    .spawn(async move {
                        execute(&link, host.as_ref(), job, project.is_some(), &working)
                    })
                    .await;
                this.update(cx, |board, cx| {
                    board.state.now_ms = now_ms();
                    for reply in replies {
                        board.state.apply(reply);
                    }
                    board.after_change(cx);
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// The system's file picker: what is chosen is attached to `card`.
    fn pick_files(&self, card: CardId, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            this.update(cx, |board, cx| {
                board.state.attach_paths(card, &paths);
                board.after_change(cx);
            })
            .ok();
        })
        .detach();
    }

    fn keep_focused_card_in_view(&self) {
        self.reveal.set(true);
        if let Some((lane, _)) = focused_column(&self.state.layout(), self.state.focus) {
            self.lanes.scroll_to_item(lane);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        // Chords with Cmd are the system's.
        if stroke.modifiers.platform {
            return;
        }
        let key = Key {
            name: stroke.key.clone(),
            ctrl: stroke.modifiers.control,
            alt: stroke.modifiers.alt,
            text: stroke.key_char.clone(),
        };
        self.state.now_ms = now_ms();
        if self.dock.is_some() && matches!(self.state.mode, Mode::Normal) {
            let digit = key.text.as_deref().and_then(|t| t.parse::<usize>().ok());
            if let Some(kind) = digit
                .and_then(|n| n.checked_sub(1))
                .and_then(|i| DockKind::ALL.get(i))
            {
                self.show_kind(*kind);
                return self.after_change(cx);
            }
            if key.name == "escape"
                && self.state.panel.is_none()
                && self.state.agents.diff.is_none()
            {
                return cx.emit(DockEvent::Release);
            }
        }
        self.state.key(&key);
        self.after_change(cx);
    }
}

/// The sessions of the project shown, or all of them when all projects are.
fn shown_sessions(state: &State) -> usize {
    let project = state.project.as_ref();
    let sessions = state.snapshot.sessions.iter();
    sessions
        .filter(|s| project.is_none_or(|p| s.project.as_ref() == Some(p)))
        .count()
}

/// Where the Agents screen looks for project-scope configuration.
fn working_dir(state: &State) -> std::path::PathBuf {
    state
        .project
        .as_ref()
        .and_then(|id| state.snapshot.projects.iter().find(|p| &p.id == id))
        .map(|p| p.root.clone())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

/// Runs one job and returns its answers: the only place the window changes anything, and
/// each change is a command to the engine or a file the user was shown the diff of.
fn execute(
    link: &Link,
    host: Option<&Host>,
    job: Job,
    _scoped: bool,
    working: &std::path::Path,
) -> Vec<Reply> {
    let adapters = || {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let vyne =
            board_integrations::vyne_path(&home, std::env::current_exe().unwrap_or_default());
        engine::adapters(&home, working, &vyne)
    };
    match job {
        Job::Call { tool, args, done } => {
            vec![Reply::Done(link.call(tool, args).map(|_| done))]
        }
        Job::Detail(card) => vec![Reply::Detail(card, engine::card_detail(link, card))],
        Job::Machines(card) => {
            let machines = host.map(|h| (h.machines)()).unwrap_or_default();
            vec![Reply::Machines(card, machines)]
        }
        Job::Knowledge { project, query } => {
            vec![Reply::Knowledge(engine::knowledge(link, &project, &query))]
        }
        Job::Detect => {
            let mut replies = vec![Reply::Agents(engine::agent_rows(&adapters()))];
            if let Some(host) = host {
                replies.push(Reply::Acp((host.acp)()));
            }
            replies
        }
        Job::Jump(session) => vec![Reply::Done(match host {
            Some(host) => (host.jump)(&session),
            None => Err("this window has no Vyne editor to show the terminal in".to_owned()),
        })],
        Job::Start {
            agent,
            model,
            directory,
            prompt,
            remote,
        } => vec![Reply::Done(match host {
            Some(host) => {
                let remote = remote.as_ref().map(|(h, r)| (h.as_str(), r.as_str()));
                (host.start)(&agent, model.as_deref(), &directory, &prompt, remote)
            }
            None => Err("this window has no Vyne editor to start the agent in".to_owned()),
        })],
        Job::Diff { slug, install } => vec![Reply::Diff {
            slug,
            install,
            result: engine::diff(&adapters(), slug, install),
        }],
        Job::Apply { slug, install } => {
            let all = adapters();
            let word = if install { "connected" } else { "disconnected" };
            let done = engine::apply(&all, slug, install).map(|()| format!("{slug} {word}"));
            vec![Reply::Done(done), Reply::Agents(engine::agent_rows(&all))]
        }
        Job::Launchers => vec![Reply::Done(
            engine::run_vyne(&["launchers"]).map(|said| format!("launcher entries: {said}")),
        )],
        Job::RotateToken => vec![Reply::Done(engine::run_vyne(&["mcp", "--rotate-token"]))],
        Job::SetKey(key) => {
            let said = engine::set_key(&key).map(|()| "API key saved to the keychain".to_owned());
            vec![Reply::Done(said), Reply::Key(engine::key_set())]
        }
        Job::ClearKey => {
            let said = engine::clear_key().map(|()| "API key removed from the keychain".to_owned());
            vec![Reply::Done(said), Reply::Key(engine::key_set())]
        }
        Job::KeyStatus => vec![Reply::Key(engine::key_set())],
        Job::Export { project, format } => {
            vec![Reply::Done(engine::export_knowledge(
                link, &project, format,
            ))]
        }
        Job::Rules { project } => vec![Reply::Rules(engine::rules(link, &project))],
        Job::Coverage { project } => vec![Reply::Coverage(engine::coverage(link, &project))],
        Job::Preview { args, .. } => vec![Reply::Preview(engine::preview(link, args))],
        Job::RulesExport { project, path } => {
            vec![Reply::Done(engine::export_rules(link, &project, &path))]
        }
        Job::RulesImport { project, path } => {
            vec![Reply::Done(engine::import_rules(link, &project, &path))]
        }
        Job::RuleDraft(card) => vec![Reply::Draft(engine::draft(link, card))],
        Job::Work { project } => vec![Reply::Work(engine::work(link, &project))],
        // The window shows the picker itself, on its own thread: see `after_change`.
        Job::PickFiles(_) => Vec::new(),
    }
}

// ---- drawing ----

/// The look the host last set, from Vyne's settings.
struct Current(Look);

impl gpui::Global for Current {}

/// Has every Board window and panel draw with `look` from now on. Hosts call it whenever
/// Vyne's settings or theme change; a look like the last one changes nothing.
pub fn set_look(cx: &mut App, look: Look) {
    if cx
        .try_global::<Current>()
        .is_some_and(|current| current.0 == look)
    {
        return;
    }
    cx.set_global(Current(look));
    cx.refresh_windows();
}

fn look(cx: &App) -> Look {
    cx.try_global::<Current>()
        .map(|current| current.0.clone())
        .unwrap_or_default()
}

pub(crate) fn palette(window: &Window, cx: &App) -> Palette {
    let dark = matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    look(cx).palette(dark)
}

/// A key, drawn as a keycap, as the design does.
pub(crate) fn cap(p: Palette, key: &str) -> Div {
    div()
        .px(px(6.))
        .h(p.r(18.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.raised))
        .text_color(rgb(p.key))
        .text_size(p.t(12.))
        .child(key.to_owned())
}

/// A status label of the header, in the style of the editor's status line.
pub(crate) fn label(p: Palette, face: u32, text: String) -> Div {
    div()
        .h(p.r(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.raised))
        .text_size(p.t(12.))
        .text_color(rgb(face))
        .child(text)
}

/// A key and what it does, for the hints.
pub(crate) fn hint(p: Palette, key: &str, what: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(cap(p, key))
        .child(
            div()
                .text_size(p.t(12.))
                .text_color(rgb(p.muted))
                .child(what.to_owned()),
        )
}

/// A button: a click does what its key does.
pub(crate) fn button(
    p: Palette,
    id: impl Into<ElementId>,
    text: &str,
    on_click: impl Fn(&mut Board, &mut Context<Board>) + 'static,
    cx: &mut Context<Board>,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(p.r(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.raised))
        .text_size(p.t(12.))
        .text_color(rgb(p.accent))
        .cursor_pointer()
        .child(text.to_owned())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |board, _, _, cx| on_click(board, cx)),
        )
}

pub(crate) fn heading(p: Palette, text: &str) -> Div {
    div()
        .text_size(p.t(11.))
        .text_color(rgb(p.subtle))
        .child(text.to_uppercase())
}

impl Board {
    fn sidebar(&self, p: Palette) -> Div {
        let state = &self.state;
        let counts = |section: Section| match section {
            Section::Projects => state.snapshot.projects.len(),
            Section::Agents => state.snapshot.sessions.len(),
            Section::Workflow => state.snapshot.needs_you(state.project.as_ref()),
            _ => 0,
        };
        let screens = Section::ALL.iter().enumerate().map(|(i, section)| {
            let current = *section == state.screen;
            let count = counts(*section);
            let digit = (i + 1).to_string();
            div()
                .id(("screen", i))
                .cursor_pointer()
                .on_click(self.act(move |board, _: &ClickEvent, _| {
                    board.state.key(&Key::new(&digit));
                }))
                .h(p.r(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(6.))
                .text_size(p.t(13.))
                .text_color(rgb(if current { p.accent } else { p.muted }))
                .when(current, |row| row.bg(rgb(p.raised)))
                .child(cap(p, &(i + 1).to_string()))
                .child(div().flex_1().child(section.label()))
                .when(count > 0, |row| {
                    row.child(
                        div()
                            .text_size(p.t(12.))
                            .text_color(rgb(p.subtle))
                            .child(count.to_string()),
                    )
                })
        });
        let projects = state.snapshot.projects.iter().take(8).enumerate();
        let projects = projects.map(|(i, project)| {
            let current = state.project.as_ref() == Some(&project.id);
            // A click on the project shown shows all of them again.
            let id = (!current).then(|| project.id.clone());
            div()
                .id(("project", i))
                .cursor_pointer()
                .on_click(self.act(move |board, _: &ClickEvent, _| {
                    board.state.pick_project(id.clone());
                }))
                .px(px(10.))
                .h(p.r(24.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(p.t(13.))
                .text_color(rgb(if current { p.accent } else { p.muted }))
                .child(if current { "●" } else { "○" })
                .child(project.name.clone())
        });
        div()
            .w(px(SIDEBAR))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(8.))
            .bg(rgb(p.surface))
            .border_r_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .px(px(10.))
                    .pb(px(10.))
                    .text_size(p.t(14.))
                    .text_color(rgb(p.text))
                    .child("◆ Vyne Board"),
            )
            .child(div().px(px(10.)).child(heading(p, "Projects")))
            .children(projects)
            .child(div().h(px(8.)))
            .child(div().px(px(10.)).child(heading(p, "Screens")))
            .children(screens)
            .child(div().flex_1())
            .child(
                div().px(px(10.)).flex().flex_col().gap(px(4.)).children(
                    self.hints()
                        .into_iter()
                        .map(|(key, what)| hint(p, key, what)),
                ),
            )
    }

    /// The keys that matter on this screen, for the sidebar.
    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let mut all = match self.state.screen {
            Section::Workflow => vec![
                ("hjkl", "move"),
                ("HJKL", "move card"),
                ("n", "new draft"),
                ("RET", "open card"),
                ("t", "agent's terminal"),
                ("/", "filter"),
                ("z", "fold lane"),
                ("q", "close panel"),
            ],
            Section::Projects => vec![
                ("j k", "move"),
                ("RET", "open"),
                ("a", "add"),
                ("x", "forget"),
            ],
            Section::Agents => vec![
                ("j k", "move"),
                ("c", "connect"),
                ("d", "disconnect"),
                ("t", "jump to terminal"),
                ("g", "detect again"),
            ],
            Section::Knowledge => vec![
                ("/", "search"),
                ("j k", "move"),
                ("RET", "show text"),
                ("e E", "export md json"),
            ],
            Section::Settings => vec![
                ("j k", "move"),
                ("RET", "change"),
                ("x", "remove remote or key"),
            ],
            Section::Rules => vec![
                ("[ ]", "tab"),
                ("n", "new rule"),
                ("a r d", "accept reject off"),
                ("J K", "reorder"),
                ("p c", "preview coverage"),
                ("E I", "export import"),
            ],
            Section::Deliverables => match self.state.work.tab {
                WorkTab::Deliverables => {
                    vec![("[ ]", "tab"), ("n", "new"), ("e", "edit"), ("x", "remove")]
                }
                WorkTab::Plans => vec![
                    ("[ ]", "tab"),
                    ("SPC", "pick item"),
                    ("a", "approve"),
                    ("r", "reject"),
                ],
                WorkTab::Import => vec![
                    ("[ ]", "tab"),
                    ("s", "scan"),
                    ("a x", "accept reject"),
                    ("SPC m S", "mark merge split"),
                    ("A", "accept above"),
                ],
            },
        };
        all.push(("C-x p p", "project"));
        all.push(("P", "pause sync"));
        all
    }

    fn header(&self, p: Palette) -> Div {
        let state = &self.state;
        let sessions = shown_sessions(state);
        let needs = state.snapshot.needs_you(state.project.as_ref());
        div()
            .h(p.r(44.))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .id("project-menu")
                    .cursor_pointer()
                    .text_size(p.t(14.))
                    .text_color(rgb(p.text))
                    .child(format!("{} ▾", state.project_name()))
                    .on_click(self.act(|board, _: &ClickEvent, _| {
                        for key in [Key::ctrl("x"), Key::new("p"), Key::new("p")] {
                            board.state.key(&key);
                        }
                    })),
            )
            .child(if state.snapshot.orchestrator.enabled {
                label(p, p.success, "Orchestrator on".to_owned())
            } else {
                label(p, p.subtle, "Orchestrator off".to_owned())
            })
            .child(label(
                p,
                if sessions > 0 { p.success } else { p.subtle },
                format!(
                    "● {sessions} {}",
                    if sessions == 1 { "session" } else { "sessions" }
                ),
            ))
            .child(label(
                p,
                if needs > 0 { p.warning } else { p.subtle },
                format!("? {needs} need you"),
            ))
            .when(state.snapshot.paused, |row| {
                row.child(label(p, p.error, "⏸ sync paused".to_owned()))
            })
            .child(div().flex_1())
            .when(!state.filter.is_empty(), |row| {
                row.child(label(p, p.info, format!("filter: {}", state.filter)))
            })
            .child(
                label(p, p.accent, "⋯ Actions".to_owned())
                    .id("actions")
                    .cursor_pointer()
                    .on_click(self.act(|board, _: &ClickEvent, _| board.state.context_menu(None))),
            )
    }

    /// The message line, which is also where a line is typed.
    fn footer(&self, p: Palette) -> Div {
        let state = &self.state;
        let (text, face) = match (&state.mode, &state.error) {
            (Mode::Typing(target, input), _) => (
                match target {
                    Target::ApiKey => format!(
                        "{} {}▌",
                        prompt(*target),
                        "•".repeat(input.0.chars().count())
                    ),
                    _ => format!("{} {}▌", prompt(*target), input.0),
                },
                p.warning,
            ),
            (_, Some(why)) => (format!("engine: {why}"), p.error),
            _ if !state.message.is_empty() => (state.message.clone(), p.text),
            _ => (String::new(), p.muted),
        };
        let synced = state.synced_ms.map_or("not synced".to_owned(), |at| {
            format!("synced {} ago", ago(state.now_ms, at))
        });
        // The cards of the project shown only: another project's are none of its business.
        let shown = state.snapshot.cards.iter();
        let shown = shown.filter(|c| state.project.as_ref().is_none_or(|p| &c.project == p));
        let counts = format!(
            "board: {} cards · {} sessions · {synced}",
            shown.count(),
            shown_sessions(state)
        );
        div()
            .h(p.r(30.))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(16.))
            .border_t_1()
            .border_color(rgb(p.border))
            .text_size(p.t(12.))
            .child(div().flex_1().truncate().text_color(rgb(face)).child(text))
            .child(div().text_color(rgb(p.subtle)).child(counts))
    }

    /// The command menu, over the board's lower left, in the editor's style.
    /// It is as wide as its longest row, between 420 and the room right of it; a row
    /// longer than that ends in an ellipsis.
    fn menu(&self, p: Palette, window: &Window) -> Option<Stateful<Div>> {
        let Mode::Menu(menu) = &self.state.mode else {
            return None;
        };
        let room = (f32::from(window.viewport_size().width) - SIDEBAR - 32.).max(120.);
        let visible = menu.visible();
        // Ten rows show, those around the one chosen.
        let first = menu.selected.saturating_sub(9);
        let rows = visible
            .iter()
            .enumerate()
            .skip(first)
            .take(10)
            .map(|(row, item)| {
                let chosen = row == menu.selected;
                div()
                    .id(("menu-row", row))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(p.menu_selected)))
                    .on_click(self.act(move |board, _: &ClickEvent, _| board.state.choose_row(row)))
                    .h(p.r(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(p.t(13.))
                    .text_color(rgb(if chosen { p.text } else { p.muted }))
                    .when(chosen, |d| d.bg(rgb(p.menu_selected)))
                    .child(div().min_w_0().truncate().child(menu.items[*item].clone()))
            });
        Some(
            div()
                .id("menu")
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .absolute()
                .left(px(SIDEBAR + 16.))
                .bottom(px(38.))
                .min_w(px(room.min(420.)))
                .max_w(px(room))
                .flex()
                .flex_col()
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(p.border))
                .bg(rgb(p.surface))
                .child(
                    div()
                        .h(p.r(30.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .border_b_1()
                        .border_color(rgb(p.border))
                        .text_size(p.t(13.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(p.warning))
                                .child(menu.title.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(rgb(p.text))
                                .child(format!("{}▌", menu.filter)),
                        ),
                )
                .children(rows)
                .when(visible.is_empty(), |d| {
                    d.child(
                        div()
                            .h(p.r(28.))
                            .px(px(12.))
                            .text_color(rgb(p.subtle))
                            .child("nothing matches"),
                    )
                }),
        )
    }
}

/// What a typed line is for, as the message line says it.
fn prompt(target: Target) -> &'static str {
    match target {
        Target::Answer => "answer:",
        Target::Filter => "filter:",
        Target::Knowledge => "search knowledge:",
        Target::Port => "HTTP port:",
        Target::MaxAgents => "agents at once (1 to 20):",
        Target::Remote => "remote (name host [user=U] [port=N] [key=PATH] [jump=J]):",
        Target::AddProject => "add a project, its folder:",
        Target::Preview => "preview a card (stage= tags= files= kind= attempt=):",
        Target::RuleField(_) => "rule:",
        Target::DeliverableField(_) => "deliverable:",
        Target::ImportTitle => "new title:",
        Target::ImportSplit => "split into (titles separated by ;):",
        Target::Setting(_) => "setting:",
        Target::ApiKey => "API key (kept in the keychain, not shown):",
        Target::NewDraft(_) => "new draft, its title:",
        Target::AttachText(_) => "text to attach (the agent reads it with the card):",
        Target::AttachLink(_) => "link to attach (http or https):",
        Target::Needs(_) => "needs cards (numbers, blank for none):",
        Target::Host(_) => "run its agent on (a host; local; blank for the default):",
        Target::Model(_) => "model (blank for the agent's own default):",
        Target::Text("agent_host") => {
            "host (ssh:name, tailscale:name or user@name; blank for this machine):"
        }
        Target::Text(_) => "folder there that projects are cloned into (blank for ~):",
    }
}

impl Board {
    /// The strip of a docked panel: its tabs, how to leave it, and a close button.
    fn dock_tabs(&self, p: Palette, current: DockKind, cx: &mut Context<Self>) -> Div {
        let needs = self.state.snapshot.needs_you(self.state.project.as_ref());
        let tabs = DockKind::ALL.iter().enumerate().map(|(i, kind)| {
            let kind = *kind;
            let text = if kind == DockKind::NeedsYou && needs > 0 {
                format!("{} {} ({needs})", i + 1, kind.label())
            } else {
                format!("{} {}", i + 1, kind.label())
            };
            div()
                .id(("dock-tab", i))
                .h(p.r(24.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_size(p.t(12.))
                .cursor_pointer()
                .text_color(rgb(if kind == current {
                    p.accent
                } else if kind == DockKind::NeedsYou && needs > 0 {
                    p.warning
                } else {
                    p.muted
                }))
                .when(kind == current, |d| d.bg(rgb(p.raised)))
                .child(text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |board, _, _, cx| {
                        board.show_kind(kind);
                        cx.notify();
                    }),
                )
        });
        div()
            .h(p.r(30.))
            .flex_none()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .border_b_1()
            .border_color(rgb(p.border))
            .bg(rgb(p.surface))
            .children(tabs)
            .child(div().flex_1())
            .child(hint(p, "Esc", "back to the text"))
            .child(button(
                p,
                "dock-close",
                "× close",
                |_, cx| cx.emit(DockEvent::Close),
                cx,
            ))
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(window, cx);
        let look = look(cx);
        let screen = self.screen(p, cx);
        if let Some(kind) = self.dock {
            return self
                .root_mouse(div().id("board-dock"))
                .track_focus(&self.focus)
                .on_key_down(
                    cx.listener(|board, event: &KeyDownEvent, _, cx| board.on_key(event, cx)),
                )
                .when(!look.font.is_empty(), |d| d.font_family(look.font.clone()))
                .line_height(gpui::relative(look.line_ratio()))
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(p.bg))
                .text_color(rgb(p.text))
                .text_size(p.t(13.))
                .child(self.dock_tabs(p, kind, cx))
                .child(div().flex_1().min_h(px(0.)).flex().child(screen))
                .child(self.footer(p))
                .children(self.menu(p, window))
                .into_any_element();
        }
        self.root_mouse(div().id("board"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|board, event: &KeyDownEvent, _, cx| board.on_key(event, cx)))
            .when(!look.font.is_empty(), |d| d.font_family(look.font.clone()))
            .line_height(gpui::relative(look.line_ratio()))
            .relative()
            .size_full()
            .flex()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .text_size(p.t(13.))
            .child(self.sidebar(p))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.header(p))
                    .child(div().flex_1().min_h(px(0.)).flex().child(screen))
                    .child(self.footer(p)),
            )
            .children(self.menu(p, window))
            .into_any_element()
    }
}

/// The face of a card's status, for its chip and its line.
pub(crate) fn status_face(p: Palette, status: Status) -> u32 {
    match status {
        Status::Draft => p.subtle,
        Status::Queued | Status::Assigned => p.muted,
        Status::WaitingForAgent => p.subtle,
        Status::Claimed => p.info,
        Status::NeedsYou => p.warning,
        Status::Completed => p.success,
        Status::Failed => p.error,
    }
}
