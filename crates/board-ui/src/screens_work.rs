//! The Rules screen and the Deliverables screen with its tabs. Drawing only: what they
//! hold and what keys do is in `state::rules` and `state::work`.

use board_core::RuleStatus;
use gpui::{Div, ParentElement, Styled, div, prelude::*, px, rgb};

use crate::Palette;
use crate::screens::{page, row};
use crate::state::{
    DELIVERABLE_FIELDS, DELIVERABLE_HINTS, Mode, Pane, RULE_FIELDS, RuleEditor, RulesTab, Target,
    WorkTab,
};
use crate::views::{RuleView, format_allow, format_attempts};
use crate::window::{Board, heading, hint};

type Scroll = gpui::Stateful<Div>;

impl Board {
    /// The tabs of a screen; a click on one goes to it, as `]` pressed enough times does.
    fn tabs(&self, p: Palette, names: &[(&str, bool, usize)]) -> Div {
        let count = names.len();
        let at = names
            .iter()
            .position(|(_, current, _)| *current)
            .unwrap_or(0);
        div()
            .flex()
            .gap(px(16.))
            .pb(px(8.))
            .children(names.iter().enumerate().map(|(i, (name, current, n))| {
                let steps = (i + count - at) % count;
                div()
                    .id(("tab", i))
                    .cursor_pointer()
                    .on_click(self.act(move |board, _: &gpui::ClickEvent, _| {
                        for _ in 0..steps {
                            board.state.key(&crate::state::Key::new("]"));
                        }
                    }))
                    .text_size(p.t(13.))
                    .text_color(rgb(if *current { p.accent } else { p.muted }))
                    .child(format!("{name} {n}"))
            }))
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// One line of what a rule matches, for its row.
fn matches_line(rule: &RuleView) -> String {
    let r = &rule.rule;
    let mut parts = Vec::new();
    if let Some(stage) = r.stage {
        parts.push(format!("stage {}", stage.as_str()));
    }
    if !r.tags.is_empty() {
        parts.push(format!("tags {}", r.tags.join("+")));
    }
    if !r.files.is_empty() {
        parts.push(format!("files {}", r.files.join(" ")));
    }
    if let Some(kind) = &r.kind {
        parts.push(format!("kind {kind}"));
    }
    if !r.projects.is_empty() {
        parts.push(format!("projects {}", r.projects.join(" ")));
    }
    let attempts = format_attempts(r.attempt_min, r.attempt_max);
    if !attempts.is_empty() {
        parts.push(format!("attempt {attempts}"));
    }
    if parts.is_empty() {
        "every card".to_owned()
    } else {
        parts.join(" · ")
    }
}

impl Board {
    pub(crate) fn rules(&self, p: Palette) -> Scroll {
        let state = &self.state;
        if let Some(editor) = &state.rules.editor {
            return self.rule_form(p, editor);
        }
        let count = |tab: RulesTab| {
            state
                .rules
                .rows
                .iter()
                .filter(|r| tab_has(tab, r.status))
                .count()
        };
        let head = self.tabs(
            p,
            &RulesTab::ALL.map(|t| (t.label(), t == state.rules.tab, count(t))),
        );
        let mut out = page(p)
            .child(heading(
                p,
                &format!("Routing rules · {}", state.project_name()),
            ))
            .child(head);
        match state.rules.pane {
            Pane::Coverage => return self.coverage(p, out),
            Pane::Preview => {
                out = out.child(div().text_color(rgb(p.warning)).child("Preview"));
                for line in &state.rules.preview {
                    out = out.child(div().text_size(p.t(12.)).child(line.clone()));
                }
                return out.child(
                    div()
                        .pt(px(8.))
                        .flex()
                        .gap(px(14.))
                        .child(hint(p, "p", "another card"))
                        .child(hint(p, "Esc", "back")),
                );
            }
            Pane::List => {}
        }
        let shown = state.rules_shown();
        let suggested = state.rules.tab == RulesTab::Suggested;
        for (i, rule) in shown.iter().enumerate() {
            let chosen = state.list == i;
            let open = chosen && (state.rules.opened || !suggested);
            let line = self
                .pointed(row(p, chosen), "rule", i)
                .items_start()
                .child(div().w(px(24.)).flex_none().text_color(rgb(p.subtle)).child(format!("{}", i + 1)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().child(format!(
                            "{}{}",
                            rule.rule.name,
                            if rule.global { "  · every project" } else { "" }
                        )))
                        .child(div().text_size(p.t(12.)).text_color(rgb(p.muted)).child(matches_line(rule)))
                        .child(
                            div()
                                .text_size(p.t(12.))
                                .text_color(rgb(p.info))
                                .child(format!("→ {}", format_allow(&rule.rule.allow))),
                        )
                        .when(open, |d| {
                            d.child(div().text_size(p.t(12.)).text_color(rgb(p.muted)).child(format!(
                                "fallback {} · escalate on retry {} · max concurrent {} · approval {}",
                                on_off(rule.rule.fallback),
                                on_off(rule.rule.escalate_on_retry),
                                rule.rule.max_concurrent.map_or("any".to_owned(), |n| n.to_string()),
                                on_off(rule.rule.require_approval),
                            )))
                            .child(
                                div()
                                    .text_size(p.t(12.))
                                    .text_color(rgb(p.subtle))
                                    .child(format!("evidence: {}", rule.rule.evidence)),
                            )
                        }),
                )
                .child(div().text_size(p.t(12.)).text_color(rgb(p.subtle)).child(rule.author.clone()));
            out = out.child(line);
        }
        if shown.is_empty() {
            out = out.child(div().text_color(rgb(p.subtle)).child(match state.rules.tab {
                RulesTab::Active => "No active rules: n makes one, or Turn into rule (u) on a card.",
                RulesTab::Suggested => "Nothing suggested: the orchestrator proposes rules, and only you accept them.",
                RulesTab::Rejected => "Nothing rejected or turned off.",
            }));
        }
        out
    }

    fn rule_form(&self, p: Palette, editor: &RuleEditor) -> Scroll {
        let state = &self.state;
        let typing = match &state.mode {
            Mode::Typing(Target::RuleField(f), input) => Some((*f, input.0.clone())),
            _ => None,
        };
        let mut out = page(p).child(heading(
            p,
            if editor.id.is_some() {
                "Edit the rule"
            } else {
                "New rule"
            },
        ));
        for (i, name) in RULE_FIELDS.iter().enumerate() {
            let shown = match &typing {
                Some((f, text)) if *f == i => format!("{text}▌"),
                _ => editor.value(i),
            };
            let flips = RuleEditor::flips(i);
            out = out.child(
                self.pointed(row(p, editor.at == i), "field", i)
                    .child(
                        div()
                            .w(px(260.))
                            .flex_none()
                            .text_color(rgb(p.muted))
                            .child(*name),
                    )
                    .child(div().flex_1().min_w(px(0.)).child(shown))
                    .child(
                        div()
                            .text_size(p.t(12.))
                            .text_color(rgb(p.subtle))
                            .child(if flips { "RET changes" } else { "RET types" }),
                    ),
            );
        }
        out.child(
            div()
                .pt(px(8.))
                .flex()
                .gap(px(14.))
                .child(hint(p, "s", "save"))
                .child(hint(p, "Esc", "leave without saving")),
        )
    }

    fn coverage(&self, p: Palette, out: Scroll) -> Scroll {
        let Some(found) = &self.state.rules.coverage else {
            return out.child(div().text_color(rgb(p.subtle)).child("counting"));
        };
        let mut out = out.child(
            div()
                .text_color(rgb(p.warning))
                .child("Coverage of the open cards"),
        );
        for (stage, cards, covered) in &found.stages {
            out = out.child(div().child(format!(
                "{stage}: {covered} of {cards} open cards have a rule"
            )));
        }
        out = out.child(div().pt(px(8.)).child(heading(p, "Each rule decides")));
        for (id, name, wins) in &found.rules {
            out = out.child(
                div()
                    .text_size(p.t(12.))
                    .child(format!("#{id} {name}: {wins} cards")),
            );
        }
        out = out.child(div().pt(px(8.)).child(heading(p, "No rule covers")));
        for (id, stage, title) in &found.uncovered {
            out = out.child(
                div()
                    .text_size(p.t(12.))
                    .text_color(rgb(p.muted))
                    .child(format!("#{id} [{stage}] {title}")),
            );
        }
        if found.uncovered.is_empty() {
            out = out.child(
                div()
                    .text_size(p.t(12.))
                    .text_color(rgb(p.subtle))
                    .child("every open card is covered"),
            );
        }
        out.child(div().pt(px(8.)).child(hint(p, "Esc", "back")))
    }

    pub(crate) fn deliverables(&self, p: Palette) -> Scroll {
        let state = &self.state;
        let work = &state.work;
        if let Some(editor) = &work.editor {
            let typing = match &state.mode {
                Mode::Typing(Target::DeliverableField(f), input) => Some((*f, input.0.clone())),
                _ => None,
            };
            let mut out = page(p).child(heading(
                p,
                if editor.new {
                    "New deliverable"
                } else {
                    "Edit the deliverable"
                },
            ));
            for (i, name) in DELIVERABLE_FIELDS.iter().enumerate() {
                let (shown, face) = match &typing {
                    Some((f, text)) if *f == i => (format!("{text}▌"), p.text),
                    _ => match editor.value(i) {
                        empty if empty.is_empty() => (DELIVERABLE_HINTS[i].to_owned(), p.subtle),
                        value => (value, p.text),
                    },
                };
                out = out.child(
                    self.pointed(row(p, editor.at == i), "field", i)
                        .child(
                            div()
                                .w(px(180.))
                                .flex_none()
                                .text_color(rgb(p.muted))
                                .child(*name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_color(rgb(face))
                                .child(shown),
                        ),
                );
            }
            return out.child(
                div()
                    .pt(px(8.))
                    .flex()
                    .gap(px(14.))
                    .child(hint(p, "s", "save"))
                    .child(hint(p, "Esc", "leave without saving")),
            );
        }
        let counts = [
            work.data.deliverables.len(),
            work.data.plans.len(),
            work.data.candidates.len(),
        ];
        let head = self.tabs(
            p,
            &[
                (
                    WorkTab::ALL[0].label(),
                    work.tab == WorkTab::Deliverables,
                    counts[0],
                ),
                (
                    WorkTab::ALL[1].label(),
                    work.tab == WorkTab::Plans,
                    counts[1],
                ),
                (
                    WorkTab::ALL[2].label(),
                    work.tab == WorkTab::Import,
                    counts[2],
                ),
            ],
        );
        let out = page(p)
            .child(heading(
                p,
                &format!("Deliverables · {}", state.project_name()),
            ))
            .child(head);
        match work.tab {
            WorkTab::Deliverables => self.deliverable_list(p, out),
            WorkTab::Plans => self.plan_list(p, out),
            WorkTab::Import => self.import_list(p, out),
        }
    }

    fn deliverable_list(&self, p: Palette, mut out: Scroll) -> Scroll {
        let state = &self.state;
        for (i, d) in state.work.data.deliverables.iter().enumerate() {
            out = out.child(
                self.pointed(row(p, state.list == i), "deliverable", i)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().child(d.item.title.clone()))
                            .child(
                                div()
                                    .text_size(p.t(12.))
                                    .text_color(rgb(p.muted))
                                    .truncate()
                                    .child(if d.item.criteria.is_empty() {
                                        d.item.description.clone()
                                    } else {
                                        format!(
                                            "{} criteria · {}",
                                            d.item.criteria.len(),
                                            d.item.criteria.join("; ")
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w(px(120.))
                            .text_color(rgb(p.info))
                            .child(d.item.agent.clone().unwrap_or_default()),
                    )
                    .child(
                        div()
                            .text_color(rgb(if d.cards > 0 && d.cards == d.completed {
                                p.success
                            } else {
                                p.subtle
                            }))
                            .child(format!("{}/{} cards done", d.completed, d.cards)),
                    ),
            );
        }
        if state.work.data.deliverables.is_empty() {
            out = out.child(
                div()
                    .text_color(rgb(p.subtle))
                    .child("No deliverables: n adds one, or the orchestrator plans one."),
            );
        }
        out
    }

    fn plan_list(&self, p: Palette, mut out: Scroll) -> Scroll {
        let state = &self.state;
        let work = &state.work;
        let mut last = usize::MAX;
        for (row_at, (pi, ii)) in work.plan_rows().into_iter().enumerate() {
            let plan = &work.data.plans[pi];
            if pi != last {
                last = pi;
                out = out.child(
                    div()
                        .pt(px(8.))
                        .flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_color(rgb(p.keyword))
                                .child(plan.plan.title.clone()),
                        )
                        .child(
                            div()
                                .text_color(rgb(if plan.status == "proposed" {
                                    p.warning
                                } else {
                                    p.subtle
                                }))
                                .child(plan.status.clone()),
                        )
                        .child(
                            div()
                                .text_size(p.t(12.))
                                .text_color(rgb(p.subtle))
                                .child(plan.plan.criteria.join("; ")),
                        ),
                );
            }
            let item = &plan.plan.items[ii];
            let picked = work.picked.contains(&(plan.id, ii));
            out = out.child(
                self.pointed(row(p, state.list == row_at), "plan-row", row_at)
                    .child(div().w(px(20.)).child(if picked { "☑" } else { "☐" }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().child(item.title.clone()))
                            .child(div().text_size(p.t(12.)).text_color(rgb(p.muted)).child(
                                format!("{} {}", item.tags.join(" "), item.files.join(" ")),
                            )),
                    ),
            );
        }
        if work.data.plans.is_empty() {
            out = out.child(div().text_color(rgb(p.subtle)).child("No plans: the orchestrator proposes one when a deliverable is added. Nothing becomes a card until you approve it."));
        }
        out
    }

    fn import_list(&self, p: Palette, mut out: Scroll) -> Scroll {
        let state = &self.state;
        let work = &state.work;
        out = out.child(
            div()
                .flex()
                .gap(px(14.))
                .text_size(p.t(12.))
                .text_color(rgb(p.subtle))
                .child(format!("scan: {}", work.data.scan))
                .child(format!(
                    "bulk accept from {}%",
                    state.snapshot.import.threshold
                )),
        );
        let mut group = String::new();
        for (i, c) in work.data.candidates.iter().enumerate() {
            if c.group != group {
                group.clone_from(&c.group);
                out = out.child(div().pt(px(8.)).text_color(rgb(p.keyword)).child(
                    if group.is_empty() {
                        "(no group)".to_owned()
                    } else {
                        group.clone()
                    },
                ));
            }
            let chosen = state.list == i;
            let marked = work.marked.contains(&c.fingerprint);
            out = out.child(
                self.pointed(row(p, chosen), "candidate", i)
                    .items_start()
                    .child(div().w(px(20.)).child(if marked { "☑" } else { "☐" }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().child(c.title.clone()))
                            .child(div().text_size(p.t(12.)).text_color(rgb(p.muted)).child(
                                format!("{} · {} · {}", c.class, c.becomes, c.tags.join(" ")),
                            ))
                            .when(chosen, |d| {
                                d.children(c.sources.iter().map(|s| {
                                    div()
                                        .text_size(p.t(12.))
                                        .text_color(rgb(p.subtle))
                                        .child(format!("from {s}"))
                                }))
                                .when(
                                    !c.detail.is_empty(),
                                    |d| {
                                        d.child(
                                            div()
                                                .text_size(p.t(12.))
                                                .text_color(rgb(p.muted))
                                                .child(c.detail.clone()),
                                        )
                                    },
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_color(rgb(if c.confidence >= state.snapshot.import.threshold {
                                p.success
                            } else {
                                p.warning
                            }))
                            .child(format!("{}%", c.confidence)),
                    ),
            );
        }
        if work.data.candidates.is_empty() {
            out = out.child(div().text_color(rgb(p.subtle)).child("Nothing to review: s scans the project for planning docs, markers and skipped tests."));
        }
        out
    }
}

fn tab_has(tab: RulesTab, status: RuleStatus) -> bool {
    match tab {
        RulesTab::Active => status == RuleStatus::Active,
        RulesTab::Suggested => status == RuleStatus::Suggested,
        RulesTab::Rejected => matches!(status, RuleStatus::Rejected | RuleStatus::Disabled),
    }
}
