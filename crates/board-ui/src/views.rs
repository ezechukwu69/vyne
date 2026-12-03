//! What the Rules and Deliverables screens show, as plain data read from the engine's
//! answers (M43, and the screens M39, M40 and M42 left open). No GPUI and no IO.

use board_core::{Allow, Deliverable, PlanOutput, Rule, RuleStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A rule as the engine keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct RuleView {
    pub id: i64,
    /// A rule of every project, not of this one.
    pub global: bool,
    pub author: String,
    pub status: RuleStatus,
    pub rule: Rule,
}

pub fn parse_rules(value: &Value) -> Result<Vec<RuleView>, String> {
    let mut out = Vec::new();
    for row in value["rules"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let status = row["status"]
            .as_str()
            .and_then(RuleStatus::parse)
            .ok_or("a rule has no status")?;
        out.push(RuleView {
            id: row["id"].as_i64().ok_or("a rule has no id")?,
            global: row["scope"] == "global",
            author: row["author"].as_str().unwrap_or("user").to_owned(),
            status,
            rule: serde_json::from_value(row["rule"].clone()).map_err(|e| format!("rule: {e}"))?,
        });
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeliverableView {
    pub item: Deliverable,
    pub cards: u32,
    pub completed: u32,
}

pub fn parse_deliverables(value: &Value) -> Result<Vec<DeliverableView>, String> {
    let mut out = Vec::new();
    for row in value["deliverables"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        out.push(DeliverableView {
            item: serde_json::from_value(row.clone()).map_err(|e| format!("deliverable: {e}"))?,
            cards: row["cards"].as_u64().unwrap_or(0) as u32,
            completed: row["completed"].as_u64().unwrap_or(0) as u32,
        });
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanView {
    pub id: i64,
    /// `proposed`, `approved` or `rejected`.
    pub status: String,
    pub plan: PlanOutput,
    pub cards: Vec<i64>,
}

pub fn parse_plans(value: &Value) -> Result<Vec<PlanView>, String> {
    let mut out = Vec::new();
    for row in value["plans"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        out.push(PlanView {
            id: row["id"].as_i64().ok_or("a plan has no id")?,
            status: row["status"].as_str().unwrap_or("").to_owned(),
            plan: serde_json::from_value(row["plan"].clone()).map_err(|e| format!("plan: {e}"))?,
            cards: row["cards"]
                .as_array()
                .map(|all| all.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default(),
        });
    }
    Ok(out)
}

/// One import candidate, for the review tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateView {
    pub fingerprint: String,
    pub state: String,
    /// `todo`, `in_progress` or `done`.
    pub class: String,
    /// What it becomes: `card (build)` or `knowledge (decision)`.
    pub becomes: String,
    pub title: String,
    pub detail: String,
    /// The heading or module it belongs to: the proposed deliverable's name.
    pub group: String,
    pub confidence: u8,
    pub tags: Vec<String>,
    /// Where it was found, one line each: `file:line · headings`, a branch, a commit.
    pub sources: Vec<String>,
}

pub fn parse_candidates(value: &Value) -> Vec<CandidateView> {
    let mut out = Vec::new();
    for row in value["candidates"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let c = &row["candidate"];
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let becomes = match c["target"]["type"].as_str() {
            Some("card") => format!("card ({})", text(&c["target"]["stage"])),
            Some("knowledge") => format!("knowledge ({})", text(&c["target"]["kind"])),
            _ => "item".to_owned(),
        };
        let sources = c["provenance"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(source_line)
            .collect();
        out.push(CandidateView {
            fingerprint: text(&row["fingerprint"]),
            state: text(&row["state"]),
            class: text(&c["class"]),
            becomes,
            title: text(&c["title"]),
            detail: text(&c["detail"]),
            group: text(&c["group"]),
            confidence: c["confidence"].as_u64().unwrap_or(0).min(100) as u8,
            tags: c["tags"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter_map(|t| t.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            sources,
        });
    }
    out
}

fn source_line(from: &Value) -> String {
    let mut parts = Vec::new();
    match (from["file"].as_str(), from["line"].as_u64()) {
        (Some(file), Some(line)) => parts.push(format!("{file}:{line}")),
        (Some(file), None) => parts.push(file.to_owned()),
        _ => {}
    }
    if let Some(headings) = from["headings"].as_array() {
        let path: Vec<&str> = headings.iter().filter_map(Value::as_str).collect();
        if !path.is_empty() {
            parts.push(path.join(" > "));
        }
    }
    for (key, word) in [
        ("branch", "branch"),
        ("commit", "commit"),
        ("worktree", "worktree"),
    ] {
        if let Some(found) = from[key].as_str() {
            parts.push(format!("{word} {found}"));
        }
    }
    parts.join(" · ")
}

/// The import settings, as `board.import_settings` keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    /// Which sources to scan; empty means all.
    pub sources: Vec<String>,
    pub depth: usize,
    pub threshold: u8,
    pub auto_accept: bool,
    pub write_back: bool,
}

impl Default for ImportSettings {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            depth: 200,
            threshold: 80,
            auto_accept: false,
            write_back: false,
        }
    }
}

/// The scanners, by the names the settings use, in the order they run.
pub const SOURCES: [&str; 6] = [
    "planning_doc",
    "agent_plan",
    "code_marker",
    "skipped_test",
    "branch",
    "history",
];

impl ImportSettings {
    pub fn scans(&self, source: &str) -> bool {
        self.sources.is_empty() || self.sources.iter().any(|s| s == source)
    }

    /// Turns one source on or off. Every source on is the empty list, which the engine reads
    /// as "all", and the last one cannot be turned off.
    pub fn toggle(&mut self, source: &str) {
        let mut now: Vec<String> = SOURCES
            .iter()
            .filter(|s| self.scans(s))
            .map(|s| (*s).to_owned())
            .collect();
        if now.iter().any(|s| s == source) {
            if now.len() > 1 {
                now.retain(|s| s != source);
            }
        } else {
            now.push(source.to_owned());
        }
        now.sort_by_key(|s| SOURCES.iter().position(|k| k == s));
        self.sources = if now.len() == SOURCES.len() {
            Vec::new()
        } else {
            now
        };
    }
}

/// How well the active rules cover the open cards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    /// `(stage, open cards, covered)`.
    pub stages: Vec<(String, u64, u64)>,
    /// `(card id, stage, title)`.
    pub uncovered: Vec<(i64, String, String)>,
    /// `(rule id, name, cards it decides)`.
    pub rules: Vec<(i64, String, u64)>,
}

pub fn parse_coverage(value: &Value) -> Coverage {
    let stages = ["plan", "build", "test"]
        .iter()
        .map(|s| {
            (
                (*s).to_owned(),
                value["stages"][s]["cards"].as_u64().unwrap_or(0),
                value["stages"][s]["covered"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    let list = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    Coverage {
        stages,
        uncovered: list("uncovered")
            .iter()
            .map(|c| {
                (
                    c["id"].as_i64().unwrap_or(0),
                    c["stage"].as_str().unwrap_or("").to_owned(),
                    c["title"].as_str().unwrap_or("").to_owned(),
                )
            })
            .collect(),
        rules: list("rules")
            .iter()
            .map(|r| {
                (
                    r["id"].as_i64().unwrap_or(0),
                    r["name"].as_str().unwrap_or("").to_owned(),
                    r["wins"].as_u64().unwrap_or(0),
                )
            })
            .collect(),
    }
}

/// What the preview says in a few lines.
pub fn parse_preview(value: &Value) -> Vec<String> {
    let said = &value["resolution"];
    let agent = |allow: &Value| {
        let model = allow["model"]
            .as_str()
            .map(|m| format!(" · {m}"))
            .unwrap_or_default();
        format!("{}{model}", allow["agent"].as_str().unwrap_or("?"))
    };
    let mut lines = vec![match said["by"].as_str() {
        Some("rule") => format!(
            "rule {:?} wins: the card goes to {}{}",
            said["name"].as_str().unwrap_or(""),
            agent(&said["allow"]),
            if said["approval"] == true {
                ", after you approve it"
            } else {
                ""
            }
        ),
        Some("waiting") => format!(
            "rule {:?} wins, but {} is not there: the card waits for an agent",
            said["name"].as_str().unwrap_or(""),
            agent(&said["wanted"])
        ),
        Some("override") => format!("the card's own agent, {}", agent(&said["allow"])),
        _ => "no rule covers it: the orchestrator would pick (if it is on)".to_owned(),
    }];
    for rule in value["matched"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        lines.push(format!(
            "  looked at {:?} (#{})",
            rule["name"].as_str().unwrap_or(""),
            rule["id"]
        ));
    }
    lines
}

/// `agent[:model] ...`, the way a rule's allow list is typed.
pub fn format_allow(allow: &[Allow]) -> String {
    allow
        .iter()
        .map(|a| match &a.model {
            Some(model) => format!("{}:{model}", a.agent),
            None => a.agent.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_allow(text: &str) -> Vec<Allow> {
    text.split_whitespace()
        .map(|word| match word.split_once(':') {
            Some((agent, model)) if !model.is_empty() => Allow {
                agent: agent.to_owned(),
                model: Some(model.to_owned()),
            },
            _ => Allow {
                agent: word.trim_end_matches(':').to_owned(),
                model: None,
            },
        })
        .collect()
}

/// `a, b, c` to a list.
pub fn parse_list(text: &str, separator: char) -> Vec<String> {
    text.split(separator)
        .map(|item| item.trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect()
}

/// `2`, `1-3`, `2-` or `-3` to the first and last attempt a rule is for.
pub fn parse_attempts(text: &str) -> Result<(Option<u32>, Option<u32>), String> {
    let text = text.trim();
    let number = |part: &str| -> Result<Option<u32>, String> {
        if part.trim().is_empty() {
            Ok(None)
        } else {
            part.trim()
                .parse()
                .map(Some)
                .map_err(|_| format!("{part:?} is not an attempt number"))
        }
    };
    match text.split_once('-') {
        None => number(text).map(|n| (n, n)),
        Some((from, to)) => Ok((number(from)?, number(to)?)),
    }
}

pub fn format_attempts(min: Option<u32>, max: Option<u32>) -> String {
    match (min, max) {
        (None, None) => String::new(),
        (Some(a), Some(b)) if a == b => a.to_string(),
        (a, b) => format!(
            "{}-{}",
            a.map(|n| n.to_string()).unwrap_or_default(),
            b.map(|n| n.to_string()).unwrap_or_default()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn allow_lists_attempts_and_import_sources_read_and_write_back() {
        let allow = parse_allow("codex:gpt-5 claude-code");
        assert_eq!(format_allow(&allow), "codex:gpt-5 claude-code");
        assert_eq!(allow[1].model, None);
        for (text, want) in [
            ("", (None, None)),
            ("2", (Some(2), Some(2))),
            ("1-3", (Some(1), Some(3))),
            ("2-", (Some(2), None)),
            ("-3", (None, Some(3))),
        ] {
            assert_eq!(parse_attempts(text), Ok(want), "{text}");
            assert_eq!(parse_attempts(&format_attempts(want.0, want.1)), Ok(want));
        }
        assert!(parse_attempts("x").is_err());

        let mut settings = ImportSettings::default();
        assert!(settings.scans("history"));
        settings.toggle("history");
        assert!(!settings.scans("history") && settings.scans("branch"));
        settings.toggle("history");
        assert!(settings.sources.is_empty(), "all on is the empty list");
        for source in &SOURCES[1..] {
            settings.toggle(source);
        }
        settings.toggle("planning_doc");
        assert_eq!(settings.sources, ["planning_doc"], "the last one stays on");
    }

    #[test]
    fn the_engines_answers_are_read() {
        let rules = parse_rules(&json!({ "rules": [{
            "id": 4, "scope": "global", "author": "orchestrator", "status": "suggested",
            "rule": { "name": "n", "allow": [{ "agent": "codex" }] },
        }] }))
        .unwrap();
        assert!(rules[0].global && rules[0].status == RuleStatus::Suggested);
        let found = parse_candidates(&json!({ "candidates": [{
            "fingerprint": "f", "state": "pending",
            "candidate": {
                "class": "todo", "title": "T", "detail": "d", "group": "G", "confidence": 90,
                "target": { "type": "card", "stage": "build" },
                "provenance": [{ "file": "PLAN.md", "line": 3, "headings": ["A", "B"] },
                               { "branch": "x" }],
            },
        }] }));
        assert_eq!(found[0].becomes, "card (build)");
        assert_eq!(found[0].sources, ["PLAN.md:3 · A > B", "branch x"]);
        let lines = parse_preview(&json!({
            "resolution": { "by": "waiting", "name": "r", "wanted": { "agent": "goose" } },
            "matched": [{ "id": 1, "name": "r" }],
        }));
        assert!(lines[0].contains("goose is not there"), "{lines:?}");
    }
}
