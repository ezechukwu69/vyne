//! The Rules screen (M43): tabs for Active, Suggested and Rejected rules, a form editor,
//! a preview of which rule would win, a coverage view, "Turn into rule" from a card, and
//! JSON import and export. Every action has a key; only the user accepts, rejects or
//! reorders a rule, and each is a command to the engine.

use board_core::{Rule, RuleStatus, Stage};
use serde_json::json;

use super::{Armed, Input, Job, Key, Mode, State, Target};
use crate::views::{
    Coverage, RuleView, format_allow, format_attempts, parse_allow, parse_attempts, parse_list,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RulesTab {
    #[default]
    Active,
    Suggested,
    Rejected,
}

impl RulesTab {
    pub const ALL: [RulesTab; 3] = [RulesTab::Active, RulesTab::Suggested, RulesTab::Rejected];

    pub fn label(self) -> &'static str {
        match self {
            RulesTab::Active => "Active",
            RulesTab::Suggested => "Suggested",
            RulesTab::Rejected => "Rejected",
        }
    }

    /// Rejected holds the rules the user turned off, too.
    fn holds(self, status: RuleStatus) -> bool {
        match self {
            RulesTab::Active => status == RuleStatus::Active,
            RulesTab::Suggested => status == RuleStatus::Suggested,
            RulesTab::Rejected => matches!(status, RuleStatus::Rejected | RuleStatus::Disabled),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    List,
    Coverage,
    Preview,
}

/// The form: one rule being made or changed.
#[derive(Clone, Debug)]
pub struct RuleEditor {
    /// The rule being changed, or none for a new one.
    pub id: Option<i64>,
    /// Whether a new rule is for every project. It cannot change once saved.
    pub global: bool,
    pub rule: Rule,
    pub at: usize,
}

pub const FIELDS: [&str; 13] = [
    "Name",
    "Applies to",
    "Stage",
    "Tags (all, comma separated)",
    "Files (globs, comma separated)",
    "Kind (feature, fix or test)",
    "Projects (global rules only)",
    "Attempts (2, 1-3, 2-)",
    "Allow, in order (agent[:model] ...)",
    "Fallback to the next rule",
    "Escalate on retry",
    "Max concurrent per agent",
    "Require approval",
];

const NAME: usize = 0;
const SCOPE: usize = 1;
const STAGE: usize = 2;
const TAGS: usize = 3;
const FILES: usize = 4;
const KIND: usize = 5;
const PROJECTS: usize = 6;
const ATTEMPTS: usize = 7;
const ALLOW: usize = 8;
const FALLBACK: usize = 9;
const ESCALATE: usize = 10;
const CONCURRENT: usize = 11;
const APPROVAL: usize = 12;

impl RuleEditor {
    pub fn new(rule: Rule) -> Self {
        Self {
            id: None,
            global: false,
            rule,
            at: 0,
        }
    }

    /// Whether the field is a choice or a switch, which a key flips, and not a line.
    pub fn flips(field: usize) -> bool {
        matches!(field, SCOPE | STAGE | FALLBACK | ESCALATE | APPROVAL)
    }

    pub fn value(&self, field: usize) -> String {
        let r = &self.rule;
        let yes = |on: bool| if on { "on" } else { "off" }.to_owned();
        match field {
            NAME => r.name.clone(),
            SCOPE => if self.global {
                "every project"
            } else {
                "this project"
            }
            .to_owned(),
            STAGE => r.stage.map_or("any", Stage::as_str).to_owned(),
            TAGS => r.tags.join(", "),
            FILES => r.files.join(", "),
            KIND => r.kind.clone().unwrap_or_default(),
            PROJECTS => r.projects.join(", "),
            ATTEMPTS => format_attempts(r.attempt_min, r.attempt_max),
            ALLOW => format_allow(&r.allow),
            FALLBACK => yes(r.fallback),
            ESCALATE => yes(r.escalate_on_retry),
            CONCURRENT => r.max_concurrent.map(|n| n.to_string()).unwrap_or_default(),
            _ => yes(r.require_approval),
        }
    }

    /// Changes a choice or a switch.
    pub fn flip(&mut self, field: usize) {
        let r = &mut self.rule;
        match field {
            SCOPE if self.id.is_none() => self.global = !self.global,
            STAGE => {
                r.stage = match r.stage {
                    None => Some(Stage::Plan),
                    Some(Stage::Plan) => Some(Stage::Build),
                    Some(Stage::Build) => Some(Stage::Test),
                    Some(Stage::Test) => None,
                };
            }
            FALLBACK => r.fallback = !r.fallback,
            ESCALATE => r.escalate_on_retry = !r.escalate_on_retry,
            APPROVAL => r.require_approval = !r.require_approval,
            _ => {}
        }
    }

    /// Sets a line field from what was typed.
    pub fn set(&mut self, field: usize, text: &str) -> Result<(), String> {
        let text = text.trim();
        let r = &mut self.rule;
        match field {
            NAME => r.name = text.to_owned(),
            TAGS => r.tags = parse_list(text, ','),
            FILES => r.files = parse_list(text, ','),
            KIND => r.kind = (!text.is_empty()).then(|| text.to_owned()),
            PROJECTS => r.projects = parse_list(text, ','),
            ATTEMPTS => (r.attempt_min, r.attempt_max) = parse_attempts(text)?,
            ALLOW => r.allow = parse_allow(text),
            CONCURRENT => {
                r.max_concurrent = if text.is_empty() {
                    None
                } else {
                    Some(
                        text.parse()
                            .map_err(|_| format!("{text:?} is not a number"))?,
                    )
                };
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct RulesView {
    pub tab: RulesTab,
    pub rows: Vec<RuleView>,
    pub pane: Pane,
    pub editor: Option<RuleEditor>,
    pub coverage: Option<Coverage>,
    /// What the preview said, line by line.
    pub preview: Vec<String>,
    /// Whether the chosen rule shows its evidence and options.
    pub opened: bool,
}

impl State {
    /// The rules of the tab being shown, in the user's order.
    pub fn rules_shown(&self) -> Vec<&RuleView> {
        self.rules
            .rows
            .iter()
            .filter(|row| self.rules.tab.holds(row.status))
            .collect()
    }

    fn chosen_rule(&self) -> Option<RuleView> {
        self.rules_shown().get(self.list).map(|r| (*r).clone())
    }

    pub(super) fn fetch_rules(&mut self) {
        if let Some(project) = self.working_project() {
            if self.rules.pane == Pane::Coverage {
                self.jobs.push(Job::Coverage {
                    project: project.clone(),
                });
            }
            self.jobs.push(Job::Rules { project });
        }
    }

    /// The scope a new rule is saved under: `*` is every project.
    fn rule_owner(&self, global: bool) -> Option<String> {
        if global {
            Some(board_core_global().to_owned())
        } else {
            self.working_project()
        }
    }

    fn set_rule_status(&mut self, rule: &RuleView, status: RuleStatus, done: &str) {
        self.call(
            "board.set_rule_status",
            json!({ "rule_id": rule.id, "status": status.as_str() }),
            format!("{}: {done}", rule.rule.name),
        );
    }

    pub(super) fn rules_key(&mut self, key: &Key, armed: Option<Armed>) {
        if self.rules.editor.is_some() {
            return self.rule_editor_key(key);
        }
        if self.rules.pane != Pane::List {
            if key.name == "escape" || key.is("q") {
                self.rules.pane = Pane::List;
            } else if key.is("p") && self.rules.pane == Pane::Preview {
                self.mode = Mode::Typing(Target::Preview, Input::default());
            }
            return;
        }
        if let Some(to) = self.tab_key(key, RulesTab::ALL.len(), self.rules.tab as usize) {
            self.rules.tab = RulesTab::ALL[to];
            self.list = 0;
            self.rules.opened = false;
            return;
        }
        if self.walk(key) {
            self.rules.opened = false;
            return;
        }
        let tab = self.rules.tab;
        let chosen = self.chosen_rule();
        if key.is("n") {
            self.rules.editor = Some(RuleEditor::new(Rule::default()));
            self.message = "fill the form: j k move, RET edits, s saves, Esc leaves".to_owned();
        } else if key.is("p") {
            self.mode = Mode::Typing(Target::Preview, Input::default());
            self.message =
                "describe a card: stage=build tags=ui,db files=src/a.rs kind=fix attempt=1"
                    .to_owned();
        } else if key.is("c") {
            if let Some(project) = self.working_project() {
                self.rules.pane = Pane::Coverage;
                self.jobs.push(Job::Coverage { project });
            }
        } else if key.is("E") || key.is("I") {
            self.rules_file(key.is("E"));
        } else if let Some(rule) = chosen {
            self.rule_action(key, armed, tab, rule);
        }
    }

    fn rule_action(&mut self, key: &Key, armed: Option<Armed>, tab: RulesTab, rule: RuleView) {
        if key.name == "enter" || key.is("o") {
            if tab == RulesTab::Suggested {
                self.rules.opened = !self.rules.opened;
            } else {
                self.edit_rule(&rule);
            }
        } else if key.is("e") {
            self.edit_rule(&rule);
        } else if key.is("a") && tab != RulesTab::Active {
            self.set_rule_status(&rule, RuleStatus::Active, "accepted, now active");
        } else if key.is("r") && tab == RulesTab::Suggested {
            self.set_rule_status(&rule, RuleStatus::Rejected, "rejected");
        } else if key.is("d") && tab == RulesTab::Active {
            self.set_rule_status(&rule, RuleStatus::Disabled, "turned off");
        } else if key.is("s") && tab == RulesTab::Rejected && rule.author == "orchestrator" {
            self.set_rule_status(&rule, RuleStatus::Suggested, "back to the suggestions");
        } else if key.is("x") {
            if armed == Some(Armed::DeleteRule(rule.id)) {
                self.call(
                    "board.delete_rule",
                    json!({ "rule_id": rule.id }),
                    format!("rule {} deleted", rule.rule.name),
                );
                self.list = self.list.saturating_sub(1);
            } else {
                self.message = format!("press x again to delete {}", rule.rule.name);
                self.armed = Some(Armed::DeleteRule(rule.id));
            }
        } else if key.is("J") || (key.alt && key.name == "j") {
            self.move_rule(&rule, 1);
        } else if key.is("K") || (key.alt && key.name == "k") {
            self.move_rule(&rule, -1);
        }
    }

    fn move_rule(&mut self, rule: &RuleView, by: i64) {
        let last = self.rules_shown().len().saturating_sub(1);
        let at = self.list;
        if (by < 0 && at == 0) || (by > 0 && at >= last) {
            return;
        }
        self.call(
            "board.move_rule",
            json!({ "rule_id": rule.id, "by": by }),
            format!(
                "{} moved {}",
                rule.rule.name,
                if by < 0 { "up" } else { "down" }
            ),
        );
        self.list = if by < 0 { at - 1 } else { at + 1 };
    }

    fn edit_rule(&mut self, rule: &RuleView) {
        self.rules.editor = Some(RuleEditor {
            id: Some(rule.id),
            global: rule.global,
            rule: rule.rule.clone(),
            at: 0,
        });
        self.message = "j k move, RET edits, s saves, Esc leaves".to_owned();
    }

    /// Export (`E`) writes the project's rules to `.vyne/board-rules.json` in its folder,
    /// and import (`I`) reads that file back: the file is the JSON the commands take.
    fn rules_file(&mut self, export: bool) {
        let (Some(project), Some(root)) = (self.working_project(), self.project_root()) else {
            self.message = "choose a project first".to_owned();
            return;
        };
        let path = root.join(".vyne").join("board-rules.json");
        self.jobs.push(if export {
            Job::RulesExport { project, path }
        } else {
            Job::RulesImport { project, path }
        });
    }

    fn rule_editor_key(&mut self, key: &Key) {
        let Some(editor) = self.rules.editor.as_mut() else {
            return;
        };
        let last = FIELDS.len() - 1;
        if key.name == "escape" || key.is("q") {
            self.rules.editor = None;
            self.message.clear();
        } else if key.is("j") || key.name == "down" || (key.ctrl && key.name == "n") {
            editor.at = (editor.at + 1).min(last);
        } else if key.is("k") || key.name == "up" || (key.ctrl && key.name == "p") {
            editor.at = editor.at.saturating_sub(1);
        } else if key.is("s") || (key.ctrl && key.name == "s") {
            self.save_rule();
        } else if key.name == "enter" || key.is("e") || key.is(" ") || key.name == "space" {
            if RuleEditor::flips(editor.at) {
                editor.flip(editor.at);
            } else if key.name != "space" && !key.is(" ") {
                let at = editor.at;
                let current = editor.value(at);
                self.mode = Mode::Typing(Target::RuleField(at), Input(current));
            }
        }
    }

    fn save_rule(&mut self) {
        let Some(editor) = self.rules.editor.clone() else {
            return;
        };
        if let Err(why) = editor.rule.check() {
            self.message = why.to_string();
            return;
        }
        let done = format!("rule {} saved", editor.rule.name);
        match editor.id {
            Some(id) => self.call(
                "board.edit_rule",
                json!({ "rule_id": id, "rule": editor.rule }),
                done,
            ),
            None => {
                let Some(project) = self.rule_owner(editor.global) else {
                    self.message = "choose a project first".to_owned();
                    return;
                };
                self.call(
                    "board.add_rule",
                    json!({ "project": project, "rule": editor.rule }),
                    done,
                );
            }
        }
        self.rules.editor = None;
    }

    /// A line typed into one field of the form.
    pub(super) fn rule_field_entered(&mut self, field: usize, text: &str) {
        let Some(editor) = self.rules.editor.as_mut() else {
            return;
        };
        match editor.set(field, text) {
            Ok(()) => self.message.clear(),
            Err(why) => {
                self.message = why;
                self.mode = Mode::Typing(Target::RuleField(field), Input(text.to_owned()));
            }
        }
    }

    /// The preview's line: `stage=build tags=ui,db files=a.rs kind=fix attempt=1`.
    pub(super) fn preview_entered(&mut self, text: &str) {
        let Some(project) = self.working_project() else {
            return;
        };
        let mut args = json!({ "project": project, "stage": "build" });
        for word in text.split_whitespace() {
            let Some((name, value)) = word.split_once('=') else {
                self.message = format!("{word}: say stage=, tags=, files=, kind= or attempt=");
                self.mode = Mode::Typing(Target::Preview, Input(text.to_owned()));
                return;
            };
            match name {
                "stage" if Stage::parse(value).is_some() => args["stage"] = json!(value),
                "tags" => args["tags"] = json!(parse_list(value, ',')),
                "files" => args["files"] = json!(parse_list(value, ',')),
                "kind" => args["kind"] = json!(value),
                "attempt" if value.parse::<u32>().is_ok() => {
                    args["attempt"] = json!(value.parse::<u32>().unwrap_or(0));
                }
                _ => {
                    self.message = format!("{word}: not understood");
                    self.mode = Mode::Typing(Target::Preview, Input(text.to_owned()));
                    return;
                }
            }
        }
        self.rules.pane = Pane::Preview;
        self.jobs.push(Job::Preview { project, args });
    }

    /// "Turn into rule" (`u` on a card): the engine drafts a rule of the card, and the form
    /// opens on it.
    pub(super) fn draft_arrived(&mut self, rule: Rule) {
        self.screen = board_core::Section::Rules;
        self.list = 0;
        self.rules.pane = Pane::List;
        self.rules.tab = RulesTab::Active;
        self.rules.editor = Some(RuleEditor::new(rule));
        self.fetch_rules();
        self.message = "a rule of this card: change what you like, then s to save".to_owned();
    }
}

fn board_core_global() -> &'static str {
    "*"
}
