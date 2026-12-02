//! The Board window itself: the frame (sidebar, header, message line, command menu), the
//! keyboard, and the polling and jobs that connect `State` to the engine. The screens are
//! drawn in `screens`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_core::{Section, Status};
use gpui::{
    App, Bounds, Context, Div, FocusHandle, IntoElement, KeyDownEvent, Render, ScrollHandle,
    TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions, div, point,
    prelude::*, px, rgb, size,
};

use crate::engine::{self, Link};
use crate::model::{focused_column, ago};
use crate::state::{Job, Key, Mode, Reply, State, Target, WorkTab};
use crate::{DAY, NIGHT, Options, Palette};

/// The size of the window when it opens, in pixels.
const SIZE: (f32, f32) = (1100., 700.);
/// The width of the sidebar, as the design says.
pub(crate) const SIDEBAR: f32 = 212.;
/// How often the engine is asked what changed.
const POLL: Duration = Duration::from_millis(1000);

pub(crate) struct Board {
    pub(crate) state: State,
    link: Link,
    focus: FocusHandle,
    /// Scrolls the lanes, so that the focused card is in view.
    pub(crate) lanes: ScrollHandle,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Opens a Board window, on a project and a card if they are named, and starts watching
/// the engine for cards that need the user.
pub fn open(cx: &mut App, options: Options) -> Result<(), String> {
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
    cx.open_window(window, |window, cx| {
        cx.new(|cx| {
            let board = Board {
                state: State::new(options.project.map(|p| p.0), options.card),
                link: Link(options.engine),
                focus: cx.focus_handle(),
                lanes: ScrollHandle::new(),
            };
            window.focus(&board.focus, cx);
            board.poll(cx);
            board
        })
    })
    .map_err(|error| error.to_string())?;
    cx.activate(true);
    Ok(())
}

impl Board {
    /// Asks the engine what changed, now and then, for as long as the window lives.
    fn poll(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((link, after, first, refresh, card)) = this.update(cx, |board, _| {
                    board.state.now_ms = now_ms();
                    let (after, first, refresh, card) = board.state.next_poll();
                    (board.link.clone(), after, first, refresh, card)
                }) else {
                    return;
                };
                let found = cx
                    .background_executor()
                    .spawn(async move { engine::poll(&link, after, first, refresh, card) })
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
            let link = self.link.clone();
            let (project, working) = (self.state.project.clone(), working_dir(&self.state));
            cx.spawn(async move |this, cx| {
                let replies = cx
                    .background_executor()
                    .spawn(async move { execute(&link, job, project.is_some(), &working) })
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

    fn keep_focused_card_in_view(&self) {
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
        self.state.key(&key);
        self.after_change(cx);
    }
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
fn execute(link: &Link, job: Job, _scoped: bool, working: &std::path::Path) -> Vec<Reply> {
    let adapters = || {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let vyne = std::env::current_exe().unwrap_or_default();
        engine::adapters(&home, working, &vyne)
    };
    match job {
        Job::Call { tool, args, done } => {
            vec![Reply::Done(link.call(tool, args).map(|_| done))]
        }
        Job::Detail(card) => vec![Reply::Detail(card, engine::card_detail(link, card))],
        Job::Knowledge { project, query } => {
            vec![Reply::Knowledge(engine::knowledge(link, &project, &query))]
        }
        Job::Detect => vec![Reply::Agents(engine::agent_rows(&adapters()))],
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
            vec![Reply::Done(engine::export_knowledge(link, &project, format))]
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
    }
}

// ---- drawing ----

pub(crate) fn palette(window: &Window) -> Palette {
    match window.appearance() {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => NIGHT,
        _ => DAY,
    }
}

/// A key, drawn as a keycap, as the design does.
pub(crate) fn cap(p: Palette, key: &str) -> Div {
    div()
        .px(px(6.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.raised))
        .text_color(rgb(p.key))
        .text_size(px(12.))
        .child(key.to_owned())
}

/// A status label of the header, in the style of the editor's status line.
pub(crate) fn label(p: Palette, face: u32, text: String) -> Div {
    div()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.raised))
        .text_size(px(12.))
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
        .child(div().text_size(px(12.)).text_color(rgb(p.muted)).child(what.to_owned()))
}

pub(crate) fn heading(p: Palette, text: &str) -> Div {
    div()
        .text_size(px(11.))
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
            div()
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(6.))
                .text_size(px(13.))
                .text_color(rgb(if current { p.accent } else { p.muted }))
                .when(current, |row| row.bg(rgb(p.raised)))
                .child(cap(p, &(i + 1).to_string()))
                .child(div().flex_1().child(section.label()))
                .when(count > 0, |row| {
                    row.child(div().text_size(px(12.)).text_color(rgb(p.subtle)).child(count.to_string()))
                })
        });
        let projects = state.snapshot.projects.iter().take(8).map(|project| {
            let current = state.project.as_ref() == Some(&project.id);
            div()
                .px(px(10.))
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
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
                    .text_size(px(14.))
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
                div()
                    .px(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children(self.hints().into_iter().map(|(key, what)| hint(p, key, what))),
            )
    }

    /// The keys that matter on this screen, for the sidebar.
    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let mut all = match self.state.screen {
            Section::Workflow => vec![
                ("hjkl", "move"),
                ("RET", "open card"),
                ("/", "filter"),
                ("z", "fold lane"),
                ("q", "close panel"),
            ],
            Section::Projects => vec![("j k", "move"), ("RET", "open"), ("a", "add"), ("x", "forget")],
            Section::Agents => vec![("j k", "move"), ("c", "connect"), ("d", "disconnect"), ("g", "detect again")],
            Section::Knowledge => vec![("/", "search"), ("j k", "move"), ("RET", "show text"), ("e E", "export md json")],
            Section::Settings => vec![("j k", "move"), ("RET", "change"), ("x", "remove remote or key")],
            Section::Rules => vec![
                ("[ ]", "tab"),
                ("n", "new rule"),
                ("a r d", "accept reject off"),
                ("J K", "reorder"),
                ("p c", "preview coverage"),
                ("E I", "export import"),
            ],
            Section::Deliverables => match self.state.work.tab {
                WorkTab::Deliverables => vec![("[ ]", "tab"), ("n", "new"), ("e", "edit"), ("x", "remove")],
                WorkTab::Plans => vec![("[ ]", "tab"), ("SPC", "pick item"), ("a", "approve"), ("r", "reject")],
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
        let sessions = state.snapshot.sessions.len();
        let needs = state.snapshot.needs_you(state.project.as_ref());
        div()
            .h(px(44.))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(rgb(p.text))
                    .child(format!("{} ▾", state.project_name())),
            )
            .child(if state.snapshot.orchestrator.enabled {
                label(p, p.success, "Orchestrator on".to_owned())
            } else {
                label(p, p.subtle, "Orchestrator off".to_owned())
            })
            .child(label(
                p,
                if sessions > 0 { p.success } else { p.subtle },
                format!("● {sessions} {}", if sessions == 1 { "session" } else { "sessions" }),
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
    }

    /// The message line, which is also where a line is typed.
    fn footer(&self, p: Palette) -> Div {
        let state = &self.state;
        let (text, face) = match (&state.mode, &state.error) {
            (Mode::Typing(target, input), _) => (
                match target {
                    Target::ApiKey => format!("{} {}▌", prompt(*target), "•".repeat(input.0.chars().count())),
                    _ => format!("{} {}▌", prompt(*target), input.0),
                },
                p.warning,
            ),
            (_, Some(why)) => (format!("engine: {why}"), p.error),
            _ if !state.message.is_empty() => (state.message.clone(), p.text),
            _ => (String::new(), p.muted),
        };
        let synced = state
            .synced_ms
            .map_or("not synced".to_owned(), |at| format!("synced {} ago", ago(state.now_ms, at)));
        let counts = format!(
            "board: {} cards · {} sessions · {synced}",
            state.snapshot.cards.len(),
            state.snapshot.sessions.len()
        );
        div()
            .h(px(30.))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(16.))
            .border_t_1()
            .border_color(rgb(p.border))
            .text_size(px(12.))
            .child(div().flex_1().truncate().text_color(rgb(face)).child(text))
            .child(div().text_color(rgb(p.subtle)).child(counts))
    }

    /// The command menu, over the board's lower left, in the editor's style.
    fn menu(&self, p: Palette) -> Option<Div> {
        let Mode::Menu(menu) = &self.state.mode else {
            return None;
        };
        let visible = menu.visible();
        let rows = visible.iter().enumerate().take(10).map(|(row, item)| {
            let chosen = row == menu.selected;
            div()
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .text_size(px(13.))
                .text_color(rgb(if chosen { p.text } else { p.muted }))
                .when(chosen, |d| d.bg(rgb(p.menu_selected)))
                .child(menu.items[*item].clone())
        });
        Some(
            div()
                .absolute()
                .left(px(SIDEBAR + 16.))
                .bottom(px(38.))
                .w(px(420.))
                .flex()
                .flex_col()
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(p.border))
                .bg(rgb(p.surface))
                .child(
                    div()
                        .h(px(30.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .border_b_1()
                        .border_color(rgb(p.border))
                        .text_size(px(13.))
                        .child(div().text_color(rgb(p.warning)).child(menu.title.clone()))
                        .child(div().text_color(rgb(p.text)).child(format!("{}▌", menu.filter))),
                )
                .children(rows)
                .when(visible.is_empty(), |d| {
                    d.child(div().h(px(28.)).px(px(12.)).text_color(rgb(p.subtle)).child("nothing matches"))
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
        Target::Remote => "remote (name host [user=U] [port=N] [key=PATH] [jump=J]):",
        Target::AddProject => "add a project, its folder:",
        Target::Preview => "preview a card (stage= tags= files= kind= attempt=):",
        Target::RuleField(_) => "rule:",
        Target::DeliverableField(_) => "deliverable:",
        Target::ImportTitle => "new title:",
        Target::ImportSplit => "split into (titles separated by ;):",
        Target::Setting(_) => "setting:",
        Target::ApiKey => "API key (kept in the keychain, not shown):",
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(window);
        let screen = self.screen(p);
        div()
            .id("board")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|board, event: &KeyDownEvent, _, cx| board.on_key(event, cx)))
            .relative()
            .size_full()
            .flex()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .text_size(px(13.))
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
            .children(self.menu(p))
    }
}

/// The face of a card's status, for its chip and its line.
pub(crate) fn status_face(p: Palette, status: Status) -> u32 {
    match status {
        Status::Queued | Status::Assigned => p.muted,
        Status::WaitingForAgent => p.subtle,
        Status::Claimed => p.info,
        Status::NeedsYou => p.warning,
        Status::Completed => p.success,
        Status::Failed => p.error,
    }
}
