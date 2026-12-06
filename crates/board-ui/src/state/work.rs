//! The Deliverables screen with its three tabs (M39, M40 and M42): the deliverables and
//! their editor, the orchestrator's plans waiting for approval, and the import review of
//! what a scan found. Plus the settings rows of the orchestrator and of importing. Only the
//! user approves a plan or accepts a candidate: each is a command to the engine.

use std::collections::BTreeSet;

use board_core::{Deliverable, slug_of};
use serde_json::json;

use super::{Armed, Input, Job, Key, Mode, SettingRow, State, Target};
use crate::engine::Work;
use crate::views::{SOURCES, parse_list};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkTab {
    #[default]
    Deliverables,
    Plans,
    Import,
}

impl WorkTab {
    pub const ALL: [WorkTab; 3] = [WorkTab::Deliverables, WorkTab::Plans, WorkTab::Import];

    pub fn label(self) -> &'static str {
        match self {
            WorkTab::Deliverables => "Deliverables",
            WorkTab::Plans => "Plans",
            WorkTab::Import => "Import",
        }
    }
}

pub const FIELDS: [&str; 7] = [
    "Title",
    "Description",
    "Acceptance criteria (separated by ;)",
    "Tags (comma separated)",
    "Agent for every card (empty: by rules)",
    "Model",
    "Host for every card (empty: the setting; local: this machine)",
];

#[derive(Clone, Debug)]
pub struct DeliverableEditor {
    pub new: bool,
    pub item: Deliverable,
    pub at: usize,
}

impl DeliverableEditor {
    pub fn value(&self, field: usize) -> String {
        let d = &self.item;
        match field {
            0 => d.title.clone(),
            1 => d.description.clone(),
            2 => d.criteria.join("; "),
            3 => d.tags.join(", "),
            4 => d.agent.clone().unwrap_or_default(),
            5 => d.model.clone().unwrap_or_default(),
            _ => d.host.clone().unwrap_or_default(),
        }
    }

    pub fn set(&mut self, field: usize, text: &str) {
        let text = text.trim();
        let some = || (!text.is_empty()).then(|| text.to_owned());
        let d = &mut self.item;
        match field {
            0 => d.title = text.to_owned(),
            1 => d.description = text.to_owned(),
            2 => d.criteria = parse_list(text, ';'),
            3 => d.tags = parse_list(text, ','),
            4 => d.agent = some(),
            5 => d.model = some(),
            _ => d.host = some(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct WorkView {
    pub tab: WorkTab,
    pub data: Work,
    pub editor: Option<DeliverableEditor>,
    /// Plan items picked for approval, as `(plan id, item)`.
    pub picked: BTreeSet<(i64, usize)>,
    /// Import candidates marked for a merge or a bulk choice, by fingerprint.
    pub marked: BTreeSet<String>,
}

impl WorkView {
    /// The plans' items as rows: `(plan, item)` positions in `data.plans`.
    pub fn plan_rows(&self) -> Vec<(usize, usize)> {
        self.data
            .plans
            .iter()
            .enumerate()
            .flat_map(|(p, plan)| (0..plan.plan.items.len()).map(move |i| (p, i)))
            .collect()
    }

    pub fn len(&self) -> usize {
        match self.tab {
            WorkTab::Deliverables => self.data.deliverables.len(),
            WorkTab::Plans => self.plan_rows().len(),
            WorkTab::Import => self.data.candidates.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl State {
    pub(super) fn fetch_work(&mut self) {
        if let Some(project) = self.working_project() {
            self.jobs.push(Job::Work { project });
        }
    }

    pub(super) fn work_arrived(&mut self, work: Work) {
        let live: BTreeSet<&str> = work
            .candidates
            .iter()
            .map(|c| c.fingerprint.as_str())
            .collect();
        self.work.marked.retain(|f| live.contains(f.as_str()));
        self.work
            .picked
            .retain(|(id, _)| work.plans.iter().any(|p| p.id == *id));
        self.work.data = work;
    }

    pub(super) fn work_key(&mut self, key: &Key, armed: Option<Armed>) {
        if self.work.editor.is_some() {
            return self.deliverable_editor_key(key);
        }
        if let Some(to) = self.tab_key(key, WorkTab::ALL.len(), self.work.tab as usize) {
            self.work.tab = WorkTab::ALL[to];
            self.list = 0;
            return;
        }
        if self.walk(key) {
            return;
        }
        match self.work.tab {
            WorkTab::Deliverables => self.deliverables_key(key, armed),
            WorkTab::Plans => self.plans_key(key, armed),
            WorkTab::Import => self.import_key(key, armed),
        }
    }

    // ---- Deliverables ----

    fn deliverables_key(&mut self, key: &Key, armed: Option<Armed>) {
        if key.is("n") {
            self.work.editor = Some(DeliverableEditor {
                new: true,
                item: Deliverable::default(),
                at: 0,
            });
            return;
        }
        let Some(chosen) = self.work.data.deliverables.get(self.list).cloned() else {
            return;
        };
        if key.name == "enter" || key.is("e") {
            self.work.editor = Some(DeliverableEditor {
                new: false,
                item: chosen.item,
                at: 0,
            });
        } else if key.is("x") {
            let slug = chosen.item.slug.clone();
            if armed == Some(Armed::RemoveDeliverable(slug.clone())) {
                self.project_call(
                    "board.remove_deliverable",
                    json!({ "slug": slug }),
                    format!("{} removed (its cards stay)", chosen.item.title),
                );
            } else {
                self.message = format!("press x again to remove {}", chosen.item.title);
                self.armed = Some(Armed::RemoveDeliverable(slug));
            }
        }
    }

    fn deliverable_editor_key(&mut self, key: &Key) {
        let Some(editor) = self.work.editor.as_mut() else {
            return;
        };
        let last = FIELDS.len() - 1;
        if key.name == "escape" || key.is("q") {
            self.work.editor = None;
        } else if key.is("j") || key.name == "down" {
            editor.at = (editor.at + 1).min(last);
        } else if key.is("k") || key.name == "up" {
            editor.at = editor.at.saturating_sub(1);
        } else if key.is("s") || (key.ctrl && key.name == "s") {
            self.save_deliverable();
        } else if key.name == "enter" || key.is("e") {
            let at = editor.at;
            let current = editor.value(at);
            self.mode = Mode::Typing(Target::DeliverableField(at), Input(current));
        }
    }

    fn save_deliverable(&mut self) {
        let Some(mut editor) = self.work.editor.clone() else {
            return;
        };
        if editor.new {
            editor.item.slug = slug_of(&editor.item.title);
        }
        if let Err(why) = editor.item.check() {
            self.message = why.to_string();
            return;
        }
        let done = format!("{} saved", editor.item.title);
        self.project_call(
            "board.set_deliverable",
            json!({ "deliverable": editor.item }),
            done,
        );
        self.work.editor = None;
    }

    pub(super) fn deliverable_field_entered(&mut self, field: usize, text: &str) {
        if let Some(editor) = self.work.editor.as_mut() {
            editor.set(field, text);
        }
    }

    // ---- Plans ----

    fn plans_key(&mut self, key: &Key, armed: Option<Armed>) {
        let rows = self.work.plan_rows();
        let Some(&(p, item)) = rows.get(self.list) else {
            return;
        };
        let plan = self.work.data.plans[p].clone();
        let proposed = plan.status == "proposed";
        if key.is(" ") || key.name == "space" {
            if !self.work.picked.remove(&(plan.id, item)) {
                self.work.picked.insert((plan.id, item));
            }
        } else if key.is("a") || key.is("A") {
            if !proposed {
                self.message = format!("this plan is already {}", plan.status);
                return;
            }
            let mut chosen: Vec<usize> = self
                .work
                .picked
                .iter()
                .filter(|(id, _)| *id == plan.id)
                .map(|(_, i)| *i)
                .collect();
            let all = chosen.is_empty() || key.is("A");
            if all {
                chosen = (0..plan.plan.items.len()).collect();
            }
            self.call(
                "board.approve_plan",
                json!({ "plan_id": plan.id, "items": chosen }),
                format!("{} cards made of {}", chosen.len(), plan.plan.title),
            );
        } else if key.is("r") {
            if !proposed {
                self.message = format!("this plan is already {}", plan.status);
            } else if armed == Some(Armed::RejectPlan(plan.id)) {
                self.call(
                    "board.reject_plan",
                    json!({ "plan_id": plan.id }),
                    format!("{} rejected", plan.plan.title),
                );
            } else {
                self.message = format!("press r again to reject the plan {}", plan.plan.title);
                self.armed = Some(Armed::RejectPlan(plan.id));
            }
        }
    }

    // ---- Import ----

    fn import_key(&mut self, key: &Key, armed: Option<Armed>) {
        let Some(project) = self.working_project() else {
            return;
        };
        let threshold = self.snapshot.import.threshold;
        if key.is("s") {
            self.call(
                "board.import_scan",
                json!({ "project": project }),
                "scanning: the candidates appear here as it finds them",
            );
            return;
        }
        if key.is("+") || key.is("-") {
            let mut settings = self.snapshot.import.clone();
            settings.threshold = if key.is("+") {
                (threshold + 5).min(100)
            } else {
                threshold.saturating_sub(5)
            };
            let done = format!("threshold {}%", settings.threshold);
            return self.call(
                "board.set_import_settings",
                json!({ "settings": settings, "project": self.project }),
                done,
            );
        }
        if key.is("A") {
            let n = self
                .work
                .data
                .candidates
                .iter()
                .filter(|c| c.confidence >= threshold)
                .count();
            if n == 0 {
                self.message = format!("nothing is at {threshold}% or more");
            } else if armed == Some(Armed::AcceptAbove) {
                self.call(
                    "board.import_accept_above",
                    json!({ "project": project, "threshold": threshold }),
                    format!("{n} accepted"),
                );
            } else {
                self.message =
                    format!("press A again to accept the {n} candidates at {threshold}% or more");
                self.armed = Some(Armed::AcceptAbove);
            }
            return;
        }
        let Some(chosen) = self.work.data.candidates.get(self.list).cloned() else {
            return;
        };
        // What a choice applies to: the marked ones, or else the one under the cursor.
        let named: Vec<String> = if self.work.marked.is_empty() {
            vec![chosen.fingerprint.clone()]
        } else {
            self.work
                .data
                .candidates
                .iter()
                .filter(|c| self.work.marked.contains(&c.fingerprint))
                .map(|c| c.fingerprint.clone())
                .collect()
        };
        if key.is(" ") || key.name == "space" {
            if !self.work.marked.remove(&chosen.fingerprint) {
                self.work.marked.insert(chosen.fingerprint);
            }
        } else if key.is("a") {
            self.call(
                "board.import_accept",
                json!({ "project": project, "fingerprints": named }),
                format!("{} accepted", named.len()),
            );
            self.work.marked.clear();
        } else if key.is("x") {
            self.call(
                "board.import_reject",
                json!({ "project": project, "fingerprints": named }),
                format!("{} rejected", named.len()),
            );
            self.work.marked.clear();
        } else if key.is("e") {
            self.mode = Mode::Typing(Target::ImportTitle, Input(chosen.title));
        } else if key.is("m") {
            if named.len() < 2 {
                self.message =
                    "mark at least two candidates with SPC, then m folds them into the first"
                        .to_owned();
            } else {
                self.call(
                    "board.import_merge",
                    json!({ "project": project, "fingerprints": named }),
                    format!("{} merged into one", named.len()),
                );
                self.work.marked.clear();
            }
        } else if key.is("S") {
            self.message = "the titles of the parts, separated by ;".to_owned();
            self.mode = Mode::Typing(Target::ImportSplit, Input::default());
        }
    }

    pub(super) fn import_title_entered(&mut self, text: &str) {
        let (Some(project), Some(chosen)) = (
            self.working_project(),
            self.work.data.candidates.get(self.list).cloned(),
        ) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.call(
            "board.import_edit",
            json!({ "project": project, "fingerprint": chosen.fingerprint, "title": text }),
            "retitled",
        );
    }

    pub(super) fn import_split_entered(&mut self, text: &str) {
        let (Some(project), Some(chosen)) = (
            self.working_project(),
            self.work.data.candidates.get(self.list).cloned(),
        ) else {
            return;
        };
        let titles = parse_list(text, ';');
        if titles.len() < 2 {
            self.message = "a split needs at least two titles, separated by ;".to_owned();
            self.mode = Mode::Typing(Target::ImportSplit, Input(text.to_owned()));
            return;
        }
        self.call(
            "board.import_split",
            json!({ "project": project, "fingerprint": chosen.fingerprint, "titles": titles }),
            "split",
        );
    }

    // ---- Settings of the orchestrator and of importing ----

    /// A change of the orchestrator's settings: the whole object goes to the engine.
    fn orchestrator_with(
        &mut self,
        change: impl FnOnce(&mut board_core::OrchestratorSettings),
        done: String,
    ) {
        let mut settings = self.snapshot.orchestrator.clone();
        change(&mut settings);
        self.call(
            "board.set_orchestrator_settings",
            json!({ "settings": settings, "project": self.project }),
            done,
        );
    }

    fn import_with(
        &mut self,
        change: impl FnOnce(&mut crate::views::ImportSettings),
        done: String,
    ) {
        let mut settings = self.snapshot.import.clone();
        change(&mut settings);
        self.call(
            "board.set_import_settings",
            json!({ "settings": settings, "project": self.project }),
            done,
        );
    }

    /// The text a setting starts with when it is edited.
    pub fn setting_text(&self, field: &str) -> String {
        let o = &self.snapshot.orchestrator;
        match field {
            "agent" => o.agent.clone().unwrap_or_default(),
            "model" => o.model.clone().unwrap_or_default(),
            "endpoint" => o.api_endpoint.clone().unwrap_or_default(),
            "price_in" => o.price_in_micros_per_mtok.to_string(),
            "price_out" => o.price_out_micros_per_mtok.to_string(),
            "confidence" => o.confidence_threshold.to_string(),
            "timeout" => o.timeout_secs.to_string(),
            "calls" => o.budget.max_calls_per_day.to_string(),
            "cost" => o.budget.max_cost_micros_per_day.to_string(),
            "depth" => self.snapshot.import.depth.to_string(),
            "threshold" => self.snapshot.import.threshold.to_string(),
            _ => String::new(),
        }
    }

    /// RET or SPC on a row of the orchestrator or import settings; whether it was one.
    pub(super) fn setting_row(&mut self, row: &SettingRow) -> bool {
        match row {
            SettingRow::OrchEnabled => {
                let on = !self.snapshot.orchestrator.enabled;
                self.orchestrator_with(
                    |s| s.enabled = on,
                    format!("orchestrator {}", if on { "on" } else { "off" }),
                );
            }
            SettingRow::OrchBackend => {
                use board_core::BackendKind::{DirectApi, VyneAcp};
                let next = if self.snapshot.orchestrator.backend == VyneAcp {
                    DirectApi
                } else {
                    VyneAcp
                };
                self.orchestrator_with(|s| s.backend = next, format!("backend: {next:?}"));
            }
            SettingRow::Orch(field) | SettingRow::ImportNumber(field) => {
                let text = self.setting_text(field);
                self.mode = Mode::Typing(Target::Setting(field), Input(text));
            }
            SettingRow::ImportSource(source) => {
                let source = *source;
                self.import_with(|s| s.toggle(source), format!("{source}: toggled"));
            }
            SettingRow::ImportAuto => {
                let on = !self.snapshot.import.auto_accept;
                self.import_with(
                    |s| s.auto_accept = on,
                    format!("auto-accept {}", if on { "on" } else { "off" }),
                );
            }
            SettingRow::ImportWriteBack => {
                let on = !self.snapshot.import.write_back;
                self.import_with(
                    |s| s.write_back = on,
                    format!("write-back {}", if on { "on" } else { "off" }),
                );
            }
            _ => return false,
        }
        true
    }

    pub(super) fn setting_entered(&mut self, field: &'static str, text: &str) {
        let Ok(n) = text.parse::<u64>() else {
            if matches!(field, "agent" | "model" | "endpoint") {
                let value = (!text.is_empty()).then(|| text.to_owned());
                let done = format!("{field}: {text}");
                match field {
                    "agent" => self.orchestrator_with(|s| s.agent = value, done),
                    "endpoint" => self.orchestrator_with(|s| s.api_endpoint = value, done),
                    _ => self.orchestrator_with(|s| s.model = value, done),
                }
            } else {
                self.message = format!("{text:?} is not a number");
                self.mode = Mode::Typing(Target::Setting(field), Input(text.to_owned()));
            }
            return;
        };
        let done = format!("{field}: {n}");
        match field {
            "confidence" if n <= 100 => {
                self.orchestrator_with(|s| s.confidence_threshold = n as u8, done)
            }
            "timeout" if n > 0 => self.orchestrator_with(|s| s.timeout_secs = n, done),
            "calls" => self.orchestrator_with(|s| s.budget.max_calls_per_day = n as u32, done),
            "cost" => self.orchestrator_with(|s| s.budget.max_cost_micros_per_day = n, done),
            "price_in" => self.orchestrator_with(|s| s.price_in_micros_per_mtok = n, done),
            "price_out" => self.orchestrator_with(|s| s.price_out_micros_per_mtok = n, done),
            "depth" => self.import_with(|s| s.depth = n as usize, done),
            "threshold" if n <= 100 => self.import_with(|s| s.threshold = n as u8, done),
            "agent" | "model" | "endpoint" => {
                let value = Some(text.to_owned());
                if field == "agent" {
                    self.orchestrator_with(|s| s.agent = value, done);
                } else {
                    self.orchestrator_with(|s| s.model = value, done);
                }
            }
            _ => {
                self.message = format!("{n} is out of range");
                self.mode = Mode::Typing(Target::Setting(field), Input(text.to_owned()));
            }
        }
    }

    /// The sources the import settings list, in the order they run.
    pub fn import_sources() -> [&'static str; 6] {
        SOURCES
    }
}
