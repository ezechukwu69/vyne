//! The screens: Workflow with its detail panel, Projects, Agents, Knowledge and Settings.
//! Drawing only: what a screen holds and what keys do is in `state`.

use board_core::{
    Attachment, AttachmentKind, Card, CardId, Knowledge, Origin, Section, Stage, Status, StepKind,
    StepStatus,
};
use gpui::{
    ClickEvent, Context, Div, ExternalPaths, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Render, Styled, Window, div, prelude::*, px, rgb,
};

use crate::Palette;

/// A div with an id, which is what scrolls.
type Scroll = gpui::Stateful<Div>;
use crate::model::{Column, LANES, Layout, ago, chip, focused_column, lane_label};
use crate::state::{Input, Mode, SettingRow, Target};
use crate::window::{Board, button, cap, heading, hint, label, status_face};

/// A card being dragged: which, from which column, and how it looks under the pointer.
#[derive(Clone)]
pub(crate) struct Dragged {
    card: CardId,
    col: usize,
    title: String,
    p: Palette,
}

impl Dragged {
    /// Whether dropping it on column `col` moves it: Drafts and Queued take any card, and
    /// a column of another status only its own cards (`State::drop_card` says why not).
    fn fits(&self, col: usize) -> bool {
        col == self.col || col == Column::Drafts.index() || col == Column::Queued.index()
    }
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        div()
            .w(px(220.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(p.accent))
            .bg(rgb(p.raised))
            .text_color(rgb(p.text))
            .opacity(0.9)
            .child(self.title.clone())
    }
}

/// The width of the detail panel.
const PANEL: f32 = 420.;

fn lane_face(p: Palette, stage: Stage) -> u32 {
    match stage {
        Stage::Plan => p.keyword,
        Stage::Build => p.info,
        Stage::Test => p.kind,
    }
}

fn column_face(p: Palette, column: Column) -> u32 {
    match column {
        Column::Drafts => p.key,
        Column::Queued => p.muted,
        Column::Waiting => p.subtle,
        Column::Ongoing => p.info,
        Column::NeedsYou => p.warning,
        Column::Completed => p.success,
        Column::Failed => p.error,
    }
}

/// A row of a list screen: the chosen one is raised and marked.
pub(crate) fn row(p: Palette, chosen: bool) -> Div {
    div()
        .min_h(p.r(34.))
        .px(px(12.))
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(if chosen { p.accent } else { p.bg }))
        .when(chosen, |d| d.bg(rgb(p.raised)))
}

pub(crate) fn page(p: Palette) -> Scroll {
    div()
        .id("page")
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(16.))
        .overflow_y_scroll()
        .text_color(rgb(p.text))
}

impl Board {
    pub(crate) fn screen(&self, p: Palette, cx: &mut Context<Self>) -> gpui::AnyElement {
        match self.state.screen {
            Section::Workflow => self.workflow(p, cx).into_any_element(),
            Section::Projects => self.projects(p).track_scroll(&self.page).into_any_element(),
            Section::Agents => self
                .agents(p, cx)
                .track_scroll(&self.page)
                .into_any_element(),
            Section::Knowledge => self
                .knowledge(p)
                .track_scroll(&self.page)
                .into_any_element(),
            Section::Settings => self.settings(p).track_scroll(&self.page).into_any_element(),
            Section::Rules => self.rules(p).track_scroll(&self.page).into_any_element(),
            Section::Deliverables => self
                .deliverables(p)
                .track_scroll(&self.page)
                .into_any_element(),
        }
    }

    // ---- Workflow ----

    fn workflow(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let layout = self.state.layout();
        let open = focused_column(&layout, self.state.focus);
        let lanes = LANES
            .iter()
            .enumerate()
            .map(|(lane, stage)| self.lane(p, &layout, lane, *stage, open));
        let board =
            div()
                .id("lanes")
                .track_scroll(&self.lanes)
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(16.))
                .overflow_scroll()
                .children(lanes)
                .when(
                    self.state.snapshot.cards.is_empty() && self.state.error.is_none(),
                    |d| {
                        d.child(div().text_color(rgb(p.subtle)).child(
                            "No cards yet: an agent or a plan adds them, and they appear here.",
                        ))
                    },
                );
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .child(board)
            .children(self.state.panel.as_ref().map(|_| self.panel(p, cx)))
    }

    fn lane(
        &self,
        p: Palette,
        layout: &Layout,
        lane: usize,
        stage: Stage,
        open: Option<(usize, usize)>,
    ) -> Div {
        let folded = self.state.folded[lane];
        let total: usize = layout[lane].iter().map(Vec::len).sum();
        let title = div()
            .id(("lane", lane))
            .cursor_pointer()
            .on_click(self.act(move |board, _: &ClickEvent, _| board.state.fold(lane)))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(p.t(12.))
            .child(div().text_color(rgb(lane_face(p, stage))).child(format!(
                "{} {}",
                if folded { "▸" } else { "▾" },
                lane_label(stage)
            )))
            .child(
                div()
                    .text_color(rgb(p.subtle))
                    .child(format!("{total} cards")),
            );
        let columns = Column::ALL.iter().enumerate().map(|(col, column)| {
            let cards = &layout[lane][col];
            // Drafts, like Completed and Failed, take little room while no lane holds one,
            // so that the columns of the lanes stay in line.
            let drafts = layout.iter().any(|l| !l[Column::Drafts.index()].is_empty());
            let expanded = (!column.collapses() || open == Some((lane, col)))
                && (*column != Column::Drafts || drafts);
            let head = div()
                .h(p.r(24.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(p.t(12.))
                .text_color(rgb(column_face(p, *column)))
                .child(column.symbol())
                .child(
                    div()
                        .truncate()
                        .child(format!("{} {}", column.label(), cards.len())),
                );
            let body = div().flex().flex_col().gap(px(8.)).when(expanded, |d| {
                d.children(
                    cards
                        .iter()
                        .filter_map(|id| self.state.snapshot.card(*id))
                        .map(|card| {
                            let focused = self.state.focus == Some(card.id);
                            self.card_in(p, card, focused, lane, col)
                        }),
                )
            });
            // Where a card dropped below the column's cards lands: a line shows it.
            let tail = div()
                .id(("tail", lane * Column::ALL.len() + col))
                .flex_1()
                .min_h(p.r(28.))
                .rounded(px(6.))
                .border_t_2()
                .border_color(rgb(p.bg))
                .drag_over::<Dragged>(move |style, dragged, _, _| {
                    let face = if dragged.fits(col) { p.accent } else { p.error };
                    style.border_color(rgb(face))
                });
            div()
                .id(("column", lane * Column::ALL.len() + col))
                .flex()
                .flex_col()
                .gap(px(6.))
                .min_w(px(0.))
                .rounded(px(8.))
                .when(expanded, |d| d.flex_1().min_w(px(150.)))
                .when(!expanded, |d| d.w(px(104.)).flex_none())
                .drag_over::<Dragged>(move |style, dragged, _, _| {
                    let face = if dragged.fits(col) {
                        p.diff_added
                    } else {
                        p.diff_removed
                    };
                    style.bg(rgb(face))
                })
                .on_drop(self.act(move |board, dragged: &Dragged, _| {
                    board.state.drop_card(dragged.card, lane, col, None);
                }))
                .child(head)
                .child(body)
                .child(tail)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(title)
            .when(!folded, |d| {
                d.child(div().flex().gap(px(10.)).children(columns))
            })
    }

    /// A card in column `col` of lane `lane`: a click focuses it, a double click opens it,
    /// a right click opens its menu, and it is dragged to move it. A card dropped on it
    /// lands just before it, where a line shows.
    fn card_in(&self, p: Palette, card: &Card, focused: bool, lane: usize, col: usize) -> Div {
        let id = card.id;
        let dragged = Dragged {
            card: id,
            col,
            title: card.title.clone(),
            p,
        };
        let face = self
            .card(p, card, focused)
            .id(("card", usize::try_from(id.0).unwrap_or(0)))
            .cursor_pointer()
            .on_click(self.act(move |board, event: &ClickEvent, _| {
                board.state.click_card(id);
                if event.click_count() >= 2 {
                    board.state.key(&crate::state::Key::new("enter"));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                self.act(move |board, _: &MouseDownEvent, cx| {
                    cx.stop_propagation();
                    board.state.click_card(id);
                    board.state.context_menu(Some(id));
                }),
            )
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()));
        // The line above the card, where a dropped card would land.
        div()
            .flex()
            .flex_col()
            .pt(px(3.))
            .border_t_2()
            .border_color(rgb(p.bg))
            .drag_over::<Dragged>(move |style, dragged, _, _| {
                let face = if dragged.fits(col) { p.accent } else { p.error };
                style.border_color(rgb(face))
            })
            .on_drop(self.act(move |board, dragged: &Dragged, cx| {
                cx.stop_propagation();
                board.state.drop_card(dragged.card, lane, col, Some(id));
            }))
            // Files from the Finder are attached to the card they are dropped on.
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(rgb(p.accent)))
            .on_drop(self.act(move |board, paths: &ExternalPaths, cx| {
                cx.stop_propagation();
                board.state.click_card(id);
                board.state.attach_paths(id, paths.paths());
            }))
            .child(face)
    }

    fn card(&self, p: Palette, card: &Card, focused: bool) -> Div {
        let chip = chip(&self.state.snapshot, card, self.state.now_ms);
        let needs = card.status == Status::NeedsYou;
        div()
            .flex()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(if focused { p.accent } else { p.border }))
            .bg(rgb(p.raised))
            .overflow_hidden()
            .when(needs, |d| {
                d.child(div().w(px(3.)).flex_none().bg(rgb(p.warning)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .px(px(10.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(p.t(12.))
                    .child(
                        div()
                            .text_size(p.t(13.))
                            .text_color(rgb(p.text))
                            .child(card.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .text_color(rgb(p.muted))
                            .child(
                                div()
                                    .truncate()
                                    .child(format!("{} {}", chip.origin, chip.agent)),
                            )
                            .when(chip.overlap > 0, |d| {
                                d.child(
                                    div().text_color(rgb(p.warning)).child(format!(
                                        "▲ shares files with {} card(s)",
                                        chip.overlap
                                    )),
                                )
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(status_face(p, card.status)))
                            .child(chip.line),
                    ),
            )
    }

    fn panel(&self, p: Palette, cx: &mut Context<Self>) -> Scroll {
        let state = &self.state;
        let Some(panel) = &state.panel else {
            return div().id("panel");
        };
        let Some(card) = state.snapshot.card(panel.card) else {
            return div().id("panel").w(px(PANEL));
        };
        let chip = chip(&state.snapshot, card, state.now_ms);
        let column = Column::of(card.status);
        let detail = panel.detail.as_ref();
        let steps = detail.map(|d| d.steps.as_slice()).unwrap_or_default();
        let typing = match &state.mode {
            Mode::Typing(Target::Answer, input) => Some(input.clone()),
            _ => None,
        };
        let open_question = detail.and_then(|d| d.open_question());
        let step_rows = steps.iter().map(|step| {
            let (mark, face) = match step.status {
                StepStatus::Done => ("✓", p.success),
                StepStatus::Running => ("⟳", p.info),
                StepStatus::Failed => ("✖", p.error),
            };
            let kind = match step.kind {
                StepKind::Edit => "edit",
                StepKind::Command => "command",
                StepKind::Test => "test",
                StepKind::Visual => "visual",
            };
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(p.t(12.))
                        .child(div().text_color(rgb(face)).child(mark))
                        .child(
                            div()
                                .w(px(56.))
                                .flex_none()
                                .text_color(rgb(p.muted))
                                .child(kind),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .child(step.title.clone()),
                        )
                        .child(
                            div()
                                .text_color(rgb(p.subtle))
                                .child(ago(state.now_ms, step.at_ms)),
                        ),
                )
                .children(step.screenshot.as_ref().map(|path| {
                    gpui::img(std::path::PathBuf::from(path))
                        .w(px(PANEL - 40.))
                        .h(px(190.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(rgb(p.border))
                }))
        });
        let answered = detail
            .into_iter()
            .flat_map(|d| d.questions.iter())
            .filter(|q| q.answer.is_some())
            .map(|q| {
                div()
                    .flex()
                    .flex_col()
                    .text_size(p.t(12.))
                    .child(
                        div()
                            .text_color(rgb(p.muted))
                            .child(format!("? {}", q.text)),
                    )
                    .child(
                        div()
                            .text_color(rgb(p.text))
                            .child(format!("→ {}", q.answer.clone().unwrap_or_default())),
                    )
            });
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .child(self.key_hint(p, "r", "retry"))
            .child(self.key_hint(p, "a", "reassign"))
            .child(self.key_hint(p, "p", "stage"))
            .child(self.key_hint(p, "u", "turn into rule"))
            .child(self.key_hint(p, "A", "attach"))
            .child(self.key_hint(p, "N", "needs"))
            .child(self.key_hint(p, "o", "runs on"))
            .child(self.key_hint(p, "m", "model"))
            .when(crate::state::startable(card.status), |d| {
                d.child(self.key_hint(p, "s", "start agent"))
            })
            .when(
                card.status == Status::NeedsYou && detail.is_some_and(|d| d.assignment.is_some()),
                |d| d.child(self.key_hint(p, "y", "approve the agent")),
            )
            .child(self.key_hint(p, "c", "cancel"))
            .when(open_question.is_some(), |d| {
                d.child(self.key_hint(p, "i", "answer"))
            });
        let terminal = state
            .holder_of(card.id)
            .filter(|s| s.origin == Origin::VyneTerminal)
            .map(|s| s.agent.clone());
        let jump = terminal.map(|agent| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(p.t(12.))
                        .text_color(rgb(p.muted))
                        .child(format!("{agent} runs in a Vyne terminal")),
                )
                .child(button(
                    p,
                    "jump-card",
                    "Jump to terminal (t)",
                    |board, cx| board.press("t", cx),
                    cx,
                ))
        });
        let card_id = card.id;
        div()
            .id("panel")
            .w(px(PANEL))
            .flex_none()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(rgb(p.raised)))
            .on_drop(self.act(move |board, paths: &ExternalPaths, _| {
                board.state.attach_paths(card_id, paths.paths());
            }))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .overflow_y_scroll()
            .bg(rgb(p.surface))
            .border_l_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(p.t(12.))
                    .child(div().text_color(rgb(column_face(p, column))).child(format!(
                        "{} · {} {}",
                        lane_label(card.stage),
                        column.symbol(),
                        column.label()
                    )))
                    .child(self.key_hint(p, "q", "close")),
            )
            .child(div().text_size(p.t(15.)).child(card.title.clone()))
            .when(!card.detail.is_empty(), |d| {
                d.child(div().text_color(rgb(p.muted)).child(card.detail.clone()))
            })
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(label(p, p.muted, format!("{} {}", chip.origin, chip.agent)))
                    .child(label(p, status_face(p, card.status), chip.line.clone())),
            )
            .when(open_question.is_some(), |d| {
                let text = open_question.map(|q| q.text.clone()).unwrap_or_default();
                let box_text = typing.clone().unwrap_or(Input::default()).0;
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .p(px(10.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(rgb(p.warning))
                        .child(
                            div()
                                .text_size(p.t(12.))
                                .text_color(rgb(p.warning))
                                .child(format!(
                                    "? {} asks · {} ago",
                                    card.assignee.as_deref().unwrap_or("an agent"),
                                    open_question
                                        .map_or(String::new(), |q| ago(state.now_ms, q.asked_ms))
                                )),
                        )
                        .child(div().child(text))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .h(p.r(30.))
                                .px(px(8.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(if typing.is_some() {
                                    p.accent
                                } else {
                                    p.border
                                }))
                                .bg(rgb(p.bg))
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .text_color(rgb(if typing.is_some() {
                                            p.text
                                        } else {
                                            p.subtle
                                        }))
                                        .child(if typing.is_some() {
                                            format!("{box_text}▌")
                                        } else {
                                            "press i to answer".to_owned()
                                        }),
                                )
                                .child(cap(p, "RET")),
                        ),
                )
            })
            .children(detail.and_then(|d| d.assignment.as_ref()).map(|found| {
                let source = match found.source {
                    board_core::AssignSource::Override => "your pick".to_owned(),
                    board_core::AssignSource::Rule(id) => format!("rule #{id}"),
                    board_core::AssignSource::Orchestrator => "the orchestrator".to_owned(),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(heading(p, "Why this agent?"))
                    .child(div().text_size(p.t(12.)).child(format!(
                        "{}{} by {source}{}",
                        found.agent,
                        found.model.as_ref().map(|m| format!(" · {m}")).unwrap_or_default(),
                        if found.source == board_core::AssignSource::Orchestrator {
                            format!(" ({}% sure)", found.confidence)
                        } else {
                            String::new()
                        }
                    )))
                    .when(!found.reason.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(p.t(12.))
                                .text_color(rgb(p.muted))
                                .child(found.reason.clone()),
                        )
                    })
            }))
            .child(self.attachments_view(
                p,
                detail.map(|d| d.attachments.as_slice()).unwrap_or_default(),
            ))
            .child(heading(p, "Steps"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(step_rows)
                    .when(steps.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(p.t(12.))
                                .text_color(rgb(p.subtle))
                                .child("no steps reported yet"),
                        )
                    }),
            )
            .children(answered.collect::<Vec<_>>())
            .children(
                detail
                    .and_then(|d| d.worktree.as_ref())
                    .map(|changes| changes_view(p, changes)),
            )
            .when(!card.files.is_empty(), |d| {
                d.child(heading(p, "Files"))
                    .children(card.files.iter().map(|f| {
                        div()
                            .text_size(p.t(12.))
                            .text_color(rgb(p.muted))
                            .child(f.clone())
                    }))
            })
            .when_some(
                detail
                    .and_then(|d| d.runs_on.clone())
                    .or_else(|| card.host.clone())
                    .filter(|host| !host.is_empty()),
                |d, host| {
                    d.child(heading(p, "Runs on")).child(
                        div()
                            .text_size(p.t(12.))
                            .text_color(rgb(p.muted))
                            .child(host),
                    )
                },
            )
            .when(!card.needs.is_empty(), |d| {
                let waiting = board_core::waiting_on(card, &state.snapshot.cards);
                let line = card
                    .needs
                    .iter()
                    .map(|id| {
                        let mark = if waiting.contains(id) {
                            "waiting"
                        } else {
                            "done"
                        };
                        format!("#{} ({mark})", id.0)
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                d.child(heading(p, "Needs")).child(
                    div()
                        .text_size(p.t(12.))
                        .text_color(rgb(p.muted))
                        .child(line),
                )
            })
            .children(jump)
            .child(actions)
    }

    /// What the user attached to the card, for its agent: pictures are shown, the rest are
    /// rows. A click on one opens it (a link in the browser, a file with its app); ✕
    /// removes it.
    fn attachments_view(&self, p: Palette, all: &[Attachment]) -> Div {
        let rows = all.iter().map(|found| {
            let id = found.id;
            let at = usize::try_from(id.0).unwrap_or(0);
            let (mark, face) = match found.kind {
                AttachmentKind::Image => ("▣", p.info),
                AttachmentKind::File => ("▤", p.muted),
                AttachmentKind::Text => ("¶", p.keyword),
                AttachmentKind::Link => ("↗", p.accent),
            };
            let (kind, body) = (found.kind, found.body.clone());
            let head = div()
                .id(("attachment", at))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(p.t(12.))
                .when(found.kind != AttachmentKind::Text, |d| d.cursor_pointer())
                .on_click(self.act(move |_, _: &ClickEvent, cx| match kind {
                    AttachmentKind::Link => cx.open_url(&body),
                    AttachmentKind::Image | AttachmentKind::File => {
                        cx.open_with_system(std::path::Path::new(&body));
                    }
                    AttachmentKind::Text => {}
                }))
                .child(div().text_color(rgb(face)).child(mark))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(found.title.clone()),
                )
                .child(
                    div()
                        .id(("detach", at))
                        .cursor_pointer()
                        .px(px(4.))
                        .text_color(rgb(p.subtle))
                        .child("✕")
                        .on_click(self.act(move |board, _: &ClickEvent, cx| {
                            cx.stop_propagation();
                            board.state.detach(id);
                        })),
                );
            let preview: Option<gpui::AnyElement> = match found.kind {
                AttachmentKind::Image => Some(
                    gpui::img(std::path::PathBuf::from(&found.body))
                        .w(px(PANEL - 40.))
                        .h(px(150.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(rgb(p.border))
                        .into_any_element(),
                ),
                AttachmentKind::Text => Some(
                    div()
                        .text_size(p.t(12.))
                        .text_color(rgb(p.muted))
                        .pl(px(18.))
                        .child(shown_text(&found.body))
                        .into_any_element(),
                ),
                _ => None,
            };
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(head)
                .children(preview)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(p, "Attachments"))
            .children(rows)
            .when(all.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(p.t(12.))
                        .text_color(rgb(p.subtle))
                        .child("none yet: press A, or drop files here"),
                )
            })
    }

    // ---- Projects ----

    fn projects(&self, p: Palette) -> Scroll {
        let state = &self.state;
        let counts = |id: Option<&board_core::ProjectId>| {
            let mine = state
                .snapshot
                .cards
                .iter()
                .filter(|c| id.is_none_or(|i| &c.project == i));
            let (all, needs) = mine.fold((0, 0), |(a, n), c| {
                (a + 1, n + usize::from(c.status == Status::NeedsYou))
            });
            format!("{all} cards · {needs} need you")
        };
        let all = self
            .pointed(row(p, state.list == 0), "project", 0)
            .child(div().w(px(220.)).child("All projects"))
            .child(div().text_color(rgb(p.subtle)).child(counts(None)));
        let rows = state
            .snapshot
            .projects
            .iter()
            .enumerate()
            .map(|(i, project)| {
                self.pointed(row(p, state.list == i + 1), "project", i + 1)
                    .child(
                        div()
                            .w(px(220.))
                            .text_color(rgb(if state.project.as_ref() == Some(&project.id) {
                                p.accent
                            } else {
                                p.text
                            }))
                            .child(project.name.clone()),
                    )
                    .child(
                        div()
                            .w(px(260.))
                            .truncate()
                            .text_color(rgb(p.muted))
                            .child(project.root.display().to_string()),
                    )
                    .child(
                        div()
                            .text_color(rgb(p.subtle))
                            .child(counts(Some(&project.id))),
                    )
            });
        page(p)
            .child(heading(p, "Projects"))
            .child(all)
            .children(rows)
            .when(state.snapshot.projects.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgb(p.subtle))
                        .child("Vyne knows no projects yet: press a to add a folder."),
                )
            })
    }

    // ---- Agents ----

    fn agents(&self, p: Palette, cx: &mut Context<Self>) -> Scroll {
        let state = &self.state;
        let mut page = page(p).child(heading(p, "Detected tools"));
        if let Some((slug, install, diff)) = &state.agents.diff {
            let lines = diff.lines().map(|line| {
                let (face, back) = match line.chars().next() {
                    Some('+') => (p.success, Some(p.diff_added)),
                    Some('-') => (p.error, Some(p.diff_removed)),
                    Some('@') => (p.info, None),
                    _ => (p.muted, None),
                };
                div()
                    .px(px(8.))
                    .font_family("Menlo")
                    .text_size(p.t(12.))
                    .text_color(rgb(face))
                    .when_some(back, |d, b| d.bg(rgb(b)))
                    .child(line.to_owned())
            });
            return page
                .child(div().text_color(rgb(p.warning)).child(format!(
                    "{} {slug}: this is what would be written",
                    if *install { "Connect" } else { "Disconnect" }
                )))
                .child(div().flex().flex_col().children(lines))
                .child(
                    div()
                        .flex()
                        .gap(px(14.))
                        .pt(px(8.))
                        .child(hint(p, "RET", "write it"))
                        .child(hint(p, "Esc", "leave it")),
                );
        }
        let rows = state.agents.rows.iter().enumerate().map(|(i, agent)| {
            let connected = agent.installed == "connected";
            self.pointed(row(p, state.list == i), "agent", i)
                .child(div().w(px(160.)).child(agent.name))
                .child(
                    // One line: what needs repair in full is in the diff Connect shows.
                    div()
                        .w(px(200.))
                        .truncate()
                        .text_color(rgb(if connected {
                            p.success
                        } else if agent.installed.starts_with("not") {
                            p.muted
                        } else {
                            p.warning
                        }))
                        .child(format!(
                            "{} {}",
                            if connected { "●" } else { "○" },
                            agent.installed
                        )),
                )
                .child(div().flex_1().truncate().text_color(rgb(p.subtle)).child(
                    if agent.found.is_empty() {
                        "not found on this machine".to_owned()
                    } else {
                        agent.found.join(", ")
                    },
                ))
        });
        page = page.children(rows);
        if state.agents.rows.is_empty() {
            page = page.child(div().text_color(rgb(p.subtle)).child("looking for agents"));
        }
        // The ACP agents Vyne starts itself: configured per session by Vyne's own client, not
        // by a file, so what there is to show is which version each was given.
        if !state.agents.acp.is_empty() {
            page = page
                .child(div().h(p.r(12.)))
                .child(heading(p, "ACP agents (Vyne's agent panel)"));
            for agent in &state.agents.acp {
                let version = match (agent.version, agent.asked_v2) {
                    (Some(v), _) => (format!("ACP v{v}"), p.success),
                    (None, true) => ("asks for v2".to_owned(), p.muted),
                    (None, false) => ("asks for v1".to_owned(), p.muted),
                };
                page = page.child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .px(px(12.))
                        .text_size(p.t(12.))
                        .child(div().w(px(140.)).child(agent.name.clone()))
                        .child(
                            div()
                                .w(px(120.))
                                .text_color(rgb(version.1))
                                .child(version.0),
                        )
                        .child(div().flex_1().truncate().text_color(rgb(p.subtle)).child(
                            if agent.found {
                                agent.command.clone()
                            } else {
                                format!("{} (not on the PATH)", agent.command)
                            },
                        )),
                );
            }
        }
        page = page
            .child(div().h(p.r(12.)))
            .child(heading(p, "Live sessions"));
        let first = state.agents.rows.len();
        let mut last_origin = None;
        for (i, session) in state.live_sessions().into_iter().enumerate() {
            if last_origin != Some(session.origin) {
                last_origin = Some(session.origin);
                let name = match session.origin {
                    Origin::VyneAcp => "Vyne agent panel",
                    Origin::VyneTerminal => "Vyne terminal",
                    _ => "External",
                };
                page = page.child(
                    div()
                        .pt(px(6.))
                        .text_size(p.t(12.))
                        .text_color(rgb(p.muted))
                        .child(name),
                );
            }
            let at = first + i;
            let jump = (session.origin == Origin::VyneTerminal).then(|| {
                button(
                    p,
                    ("jump", i),
                    "Jump to terminal (t)",
                    move |board, cx| board.press_at(at, "t", cx),
                    cx,
                )
            });
            page = page.child(
                self.pointed(row(p, state.list == at), "session", at)
                    .text_size(p.t(12.))
                    .child(div().w(px(140.)).child(session.agent.clone()))
                    .child(
                        div()
                            .w(px(120.))
                            .text_color(rgb(p.muted))
                            .child(session.model.clone().unwrap_or_default()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(rgb(p.subtle))
                            .child(session.cwd.clone()),
                    )
                    .child(div().text_color(rgb(p.subtle)).child(format!(
                        "heard {} ago",
                        ago(state.now_ms, session.heartbeat_ms)
                    )))
                    .children(jump),
            );
        }
        if state.snapshot.sessions.is_empty() {
            page = page.child(
                div()
                    .text_size(p.t(12.))
                    .text_color(rgb(p.subtle))
                    .child("no live sessions"),
            );
        }
        page
    }

    // ---- Knowledge ----

    fn knowledge(&self, p: Palette) -> Scroll {
        let state = &self.state;
        let typing = matches!(state.mode, Mode::Typing(Target::Knowledge, _));
        let query = div()
            .h(p.r(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(if typing { p.accent } else { p.border }))
            .bg(rgb(p.surface))
            .child(cap(p, "/"))
            .child(
                div()
                    .text_color(rgb(if state.knowledge.query.is_empty() {
                        p.subtle
                    } else {
                        p.text
                    }))
                    .child(if state.knowledge.query.is_empty() && !typing {
                        "search what the agents have learned".to_owned()
                    } else {
                        format!("{}{}", state.knowledge.query, if typing { "▌" } else { "" })
                    }),
            );
        let entries = state
            .knowledge
            .entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let chosen = state.list == i;
                let line = self.entry(p, entry, chosen, chosen && state.knowledge.expanded);
                self.pointed(line, "entry", i)
            });
        page(p)
            .child(heading(p, &format!("Knowledge · {}", state.project_name())))
            .child(query)
            .child(div().h(px(6.)))
            .children(entries)
            .when(state.knowledge.entries.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgb(p.subtle))
                        .child("nothing recorded yet, or nothing matches"),
                )
            })
    }

    fn entry(&self, p: Palette, entry: &Knowledge, chosen: bool, expanded: bool) -> Div {
        row(p, chosen)
            .items_start()
            .child(
                div()
                    .w(px(130.))
                    .flex_none()
                    .text_size(p.t(12.))
                    .text_color(rgb(p.keyword))
                    .child(format!("{:?}", entry.kind)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().child(entry.title.clone()))
                    .when(expanded, |d| {
                        d.child(div().text_color(rgb(p.muted)).child(entry.body.clone()))
                    })
                    .when(!entry.files.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(p.t(12.))
                                .text_color(rgb(p.subtle))
                                .child(entry.files.join("  ")),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(p.t(12.))
                    .text_color(rgb(p.subtle))
                    .child(format!("{:?}", entry.status)),
            )
    }

    // ---- Settings ----

    fn settings(&self, p: Palette) -> Scroll {
        let state = &self.state;
        let section = |text: &str| div().pt(px(10.)).child(heading(p, text));
        let value = |text: String, face: u32| div().text_color(rgb(face)).child(text);
        let mut page = page(p);
        for (i, setting) in state.settings_rows().iter().enumerate() {
            let heading_for = match setting {
                SettingRow::Flag("keep_background", _) => Some("Background sync"),
                SettingRow::Launchers => Some("Launcher entries"),
                SettingRow::Port => Some("HTTP MCP endpoint"),
                SettingRow::Flag("spawn_agents", _) => Some("Agents"),
                SettingRow::OrchEnabled => Some("Orchestrator"),
                SettingRow::ImportSource("planning_doc") => Some("Importing"),
                SettingRow::Remote(0) | SettingRow::AddRemote if i == self.first_remote_row() => {
                    Some("Remotes")
                }
                _ => None,
            };
            if let Some(text) = heading_for {
                page = page.child(section(text));
            }
            let line = self.pointed(row(p, state.list == i), "setting", i);
            page =
                page.child(match setting {
                    SettingRow::Flag(key, text) => {
                        let on = state.snapshot.flag(key);
                        line.child(div().flex_1().child(*text)).child(value(
                            if on {
                                "● on".to_owned()
                            } else {
                                "○ off".to_owned()
                            },
                            if on { p.success } else { p.muted },
                        ))
                    }
                    SettingRow::Launchers => line
                        .child(div().flex_1().child(
                            "Repair the launcher entries (Vyne Board.app, the vyne:// links)",
                        ))
                        .child(cap(p, "RET")),
                    SettingRow::Port => line
                        .child(
                            div()
                                .flex_1()
                                .child("Port of `vyne mcp --http`, on 127.0.0.1"),
                        )
                        .child(value(
                            state
                                .snapshot
                                .settings
                                .get("http_port")
                                .cloned()
                                .unwrap_or_default(),
                            p.text,
                        )),
                    SettingRow::MaxAgents => line
                        .child(div().flex_1().child(
                            "Agents at once: how many may hold cards; the rest wait, and s starts no more",
                        ))
                        .child(value(state.max_agents().to_string(), p.text)),
                    SettingRow::Model(agent) => line
                        .child(div().flex_1().child(format!(
                            "Model of {agent} when Vyne starts it, unless the card names one (m)"
                        )))
                        .child(value(
                            state
                                .default_model(agent)
                                .unwrap_or_else(|| "its default".to_owned()),
                            p.text,
                        )),
                    SettingRow::Text(key) => {
                        let (label, empty) = if *key == "agent_host" {
                            ("Agents run on: s starts a card's agent on this host over ssh", "this machine")
                        } else {
                            ("Projects there: the folder a project is cloned into on that host", "~")
                        };
                        let now = state.snapshot.settings.get(*key).filter(|v| !v.is_empty());
                        line.child(div().flex_1().child(label)).child(value(
                            now.cloned().unwrap_or_else(|| empty.to_owned()),
                            p.text,
                        ))
                    }
                    SettingRow::Rotate => line
                        .child(
                            div()
                                .flex_1()
                                .child("Rotate the endpoint's token (the file stays mode 0600)"),
                        )
                        .child(cap(p, "RET RET")),
                    SettingRow::Remote(n) => {
                        let remote = &state.snapshot.remotes[*n];
                        line.child(div().w(px(140.)).child(remote.name.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(rgb(p.muted))
                                    .child(crate::state::format_remote(remote)),
                            )
                            .child(hint(p, "x", "remove"))
                    }
                    SettingRow::AddRemote => {
                        line.child(div().text_color(rgb(p.muted)).child("+ Add a remote"))
                    }
                    SettingRow::OrchEnabled => {
                        let on = state.snapshot.orchestrator.enabled;
                        line.child(
                            div()
                                .flex_1()
                                .child("Let the orchestrator plan, group and assign"),
                        )
                        .child(value(
                            if on {
                                "● on".to_owned()
                            } else {
                                "○ off".to_owned()
                            },
                            if on { p.success } else { p.muted },
                        ))
                    }
                    SettingRow::OrchBackend => {
                        line.child(div().flex_1().child("Backend")).child(value(
                            format!("{:?}", state.snapshot.orchestrator.backend),
                            p.muted,
                        ))
                    }
                    SettingRow::OrchKey => {
                        let (text, face) = match state.api_key {
                            Some(true) => ("● in the keychain", p.success),
                            Some(false) => ("○ not set", p.muted),
                            None => ("…", p.muted),
                        };
                        line.child(
                            div()
                                .flex_1()
                                .child("DirectApi key (RET sets it, x removes it)"),
                        )
                        .child(value(text.to_owned(), face))
                    }
                    SettingRow::Orch(field) => line
                        .child(div().flex_1().child(orch_label(field)))
                        .child(value(shown(state.setting_text(field)), p.text)),
                    SettingRow::ImportSource(source) => {
                        let on = state.snapshot.import.scans(source);
                        line.child(
                            div()
                                .flex_1()
                                .child(format!("Scan {}", source.replace('_', " "))),
                        )
                        .child(value(
                            if on {
                                "● on".to_owned()
                            } else {
                                "○ off".to_owned()
                            },
                            if on { p.success } else { p.muted },
                        ))
                    }
                    SettingRow::ImportNumber(field) => line
                        .child(div().flex_1().child(if *field == "depth" {
                            "Commits of history to read (0 reads none)"
                        } else {
                            "Confidence from which bulk accept takes a candidate, in percent"
                        }))
                        .child(value(state.setting_text(field), p.text)),
                    SettingRow::ImportAuto => {
                        let on = state.snapshot.import.auto_accept;
                        line.child(
                            div()
                                .flex_1()
                                .child("Accept candidates above the threshold without review"),
                        )
                        .child(value(
                            if on {
                                "● on".to_owned()
                            } else {
                                "○ off".to_owned()
                            },
                            if on { p.warning } else { p.muted },
                        ))
                    }
                    SettingRow::ImportWriteBack => {
                        let on = state.snapshot.import.write_back;
                        line.child(
                            div().flex_1().child(
                                "Tick finished roadmap items in a new branch (never in place)",
                            ),
                        )
                        .child(value(
                            if on {
                                "● on".to_owned()
                            } else {
                                "○ off".to_owned()
                            },
                            if on { p.warning } else { p.muted },
                        ))
                    }
                });
        }
        page.child(div().pt(px(12.)).text_size(p.t(12.)).text_color(rgb(p.subtle)).child(
            "Start at login writes a login item when it is turned on and removes it when off. Keep running is read when the server starts. The orchestrator starts an agent only while it is on.",
        ))
    }

    fn first_remote_row(&self) -> usize {
        self.state
            .settings_rows()
            .iter()
            .position(|r| matches!(r, SettingRow::Remote(_) | SettingRow::AddRemote))
            .unwrap_or(0)
    }
}

fn orch_label(field: &str) -> &'static str {
    match field {
        "agent" => "Agent that plays the orchestrator (empty: the first one available)",
        "model" => "Model (empty: the agent's own)",
        "confidence" => "Below this confidence, in percent, an assignment goes to Needs You",
        "timeout" => "Seconds a call may take",
        "endpoint" => "DirectApi: the chat-completions URL (https)",
        "price_in" => "DirectApi: cost of a million input tokens, in millionths",
        "price_out" => "DirectApi: cost of a million output tokens, in millionths",
        "calls" => "Most calls a day (0: no calls)",
        _ => "Most cost a day, in millionths of the backend's currency",
    }
}

/// The start of an attached text, as the panel shows it: four lines at most.
fn shown_text(text: &str) -> String {
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(5)
        .collect();
    let more = lines.len() > 4;
    lines.truncate(4);
    let mut shown: String = lines.join("\n").chars().take(400).collect();
    if more || text.chars().count() > 400 {
        shown.push_str(" …");
    }
    shown
}

fn shown(text: String) -> String {
    if text.is_empty() {
        "(none)".to_owned()
    } else {
        text
    }
}

/// The most diff lines the panel draws; the rest is in the worktree.
const DIFF_LINES: usize = 200;

/// A deliverable's changes in the panel: its branch, commits, files and the diff.
fn changes_view(p: Palette, changes: &board_core::Changes) -> Div {
    let line_face = |line: &str| match line.chars().next() {
        Some('+') if !line.starts_with("+++") => p.success,
        Some('-') if !line.starts_with("---") => p.error,
        Some('@') => p.info,
        _ => p.muted,
    };
    let total = changes.diff.lines().count();
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(heading(p, "Changes"))
        .child(
            div()
                .text_size(p.t(12.))
                .text_color(rgb(p.muted))
                .child(format!(
                    "{} on {} · {} commit{} · {} file{}",
                    changes.branch,
                    changes.base,
                    changes.commits.len(),
                    plural(changes.commits.len()),
                    changes.files.len(),
                    plural(changes.files.len()),
                )),
        )
        .children(changes.commits.iter().take(5).map(|c| {
            div().text_size(p.t(12.)).truncate().child(format!(
                "{} {}",
                c.sha.chars().take(7).collect::<String>(),
                c.subject
            ))
        }))
        .children(changes.files.iter().map(|f| {
            div()
                .text_size(p.t(12.))
                .text_color(rgb(p.muted))
                .child(f.clone())
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .font_family("monospace")
                .text_size(p.t(11.))
                .children(
                    changes
                        .diff
                        .lines()
                        .take(DIFF_LINES)
                        .map(|line| {
                            div()
                                .text_color(rgb(line_face(line)))
                                .child(line.to_owned())
                        })
                        .collect::<Vec<_>>(),
                ),
        )
        .when(total > DIFF_LINES || changes.truncated, |d| {
            d.child(
                div()
                    .text_size(p.t(12.))
                    .text_color(rgb(p.subtle))
                    .child("diff cut: see the worktree"),
            )
        })
}
