//! Routing rules (M43) and the resolver that applies them: a pure function, no IO and no
//! clock. Precedence is card override > active project rules > active global rules > the
//! orchestrator (docs/board/CLAUDE.md, "Routing rules").
//!
//! A [`Rule`] matches on stage, tags, file globs, kind, project and attempt, and allows an
//! ordered list of `{agent, model}`. [`resolve`] walks the active rules in order and takes
//! the first match that names an agent with a live session. When a rule matches and none of
//! its agents is live (or all are at `max_concurrent`) the card waits for an agent, unless
//! the rule says `fallback`, which lets the next rule, and then the orchestrator, decide.

use serde::{Deserialize, Serialize};

use crate::{Allow, Stage};

/// Whose rule it is: a project's own, or the user's global one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Project,
    Global,
}

/// A rule's standing. Only `Active` rules route cards; only the user changes a status,
/// and an orchestrator's rule is born `Suggested`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Active,
    Suggested,
    Rejected,
    Disabled,
}

impl RuleStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleStatus::Active => "active",
            RuleStatus::Suggested => "suggested",
            RuleStatus::Rejected => "rejected",
            RuleStatus::Disabled => "disabled",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [
            RuleStatus::Active,
            RuleStatus::Suggested,
            RuleStatus::Rejected,
            RuleStatus::Disabled,
        ]
        .into_iter()
        .find(|status| status.as_str() == text)
    }
}

/// What a rule says. Every field but `name` and `allow` narrows the match, and an empty one
/// matches everything. The stored form of an orchestrator's suggestion (`RuleOutput`) is a
/// subset of this, so it reads as a `Rule` with the options off.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub stage: Option<Stage>,
    /// All of these must be among the card's tags (case ignored).
    pub tags: Vec<String>,
    /// Globs: one of them must match one of the card's files. `*` stays inside a path
    /// segment, `**` crosses them, and a pattern without `/` matches a file's name anywhere.
    pub files: Vec<String>,
    pub kind: Option<String>,
    /// Limits a global rule to these projects (ids or names); empty means every project.
    pub projects: Vec<String>,
    pub attempt_min: Option<u32>,
    pub attempt_max: Option<u32>,
    pub allow: Vec<Allow>,
    /// When no allowed agent is available, let the next rule and the orchestrator decide
    /// instead of waiting.
    pub fallback: bool,
    /// Each retry moves on to the next entry of `allow`.
    pub escalate_on_retry: bool,
    /// At most this many cards at once for one agent.
    pub max_concurrent: Option<u32>,
    /// The user approves each card's agent before it is given.
    pub require_approval: bool,
    /// What the orchestrator saw, for a suggestion.
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    #[error("a rule needs a name of 1 to 200 characters")]
    Name,
    #[error("a rule allows at least one agent, and at most 10")]
    Allow,
    #[error("{0:?} is not a name an agent or model can have")]
    Agent(String),
    #[error("the first attempt of a rule cannot come after its last")]
    Attempts,
    #[error("max concurrent is at least 1")]
    Concurrent,
    #[error("a rule holds at most 20 tags, files and projects each, of 512 characters")]
    Size,
}

fn plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || "._-:/+".contains(c))
}

impl Rule {
    pub fn check(&self) -> Result<(), RuleError> {
        if self.name.trim().is_empty() || self.name.chars().count() > 200 {
            return Err(RuleError::Name);
        }
        if self.allow.is_empty() || self.allow.len() > 10 {
            return Err(RuleError::Allow);
        }
        for allowed in &self.allow {
            for text in std::iter::once(&allowed.agent).chain(allowed.model.as_ref()) {
                if !plain(text) {
                    return Err(RuleError::Agent(text.clone()));
                }
            }
        }
        if let (Some(min), Some(max)) = (self.attempt_min, self.attempt_max)
            && min > max
        {
            return Err(RuleError::Attempts);
        }
        if self.max_concurrent == Some(0) {
            return Err(RuleError::Concurrent);
        }
        let big = |list: &[String]| list.len() > 20 || list.iter().any(|t| t.len() > 512);
        if big(&self.tags) || big(&self.files) || big(&self.projects) {
            return Err(RuleError::Size);
        }
        Ok(())
    }

    /// Whether the rule's conditions hold for `subject`.
    pub fn matches(&self, subject: &Subject) -> bool {
        self.stage.is_none_or(|stage| stage == subject.stage)
            && self.tags.iter().all(|tag| {
                subject
                    .tags
                    .iter()
                    .any(|have| have.eq_ignore_ascii_case(tag))
            })
            && (self.files.is_empty()
                || self
                    .files
                    .iter()
                    .any(|glob| subject.files.iter().any(|file| glob_match(glob, file))))
            && self
                .kind
                .as_deref()
                .is_none_or(|kind| subject.kind.as_deref() == Some(kind))
            && (self.projects.is_empty()
                || self
                    .projects
                    .iter()
                    .any(|p| subject.project_names.iter().any(|name| name == p)))
            && self.attempt_min.is_none_or(|min| subject.attempt >= min)
            && self.attempt_max.is_none_or(|max| subject.attempt <= max)
    }
}

/// What a card looks like to the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The names the card's project goes by: its id, its name.
    pub project_names: Vec<String>,
    pub stage: Stage,
    pub tags: Vec<String>,
    pub files: Vec<String>,
    pub kind: Option<String>,
    pub attempt: u32,
}

/// An active rule with its place: the slice given to [`resolve`] is in the user's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub scope: Scope,
    pub rule: Rule,
}

/// A session that is live now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub agent: String,
    pub model: Option<String>,
}

/// Who is there to take work: the live sessions, and how many cards each agent holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fleet {
    pub live: Vec<Live>,
    pub busy: Vec<(String, u32)>,
}

impl Fleet {
    fn busy(&self, agent: &str) -> u32 {
        self.busy
            .iter()
            .filter(|(name, _)| name == agent)
            .map(|(_, n)| *n)
            .sum()
    }

    /// A live session of the agent, of the model if one is asked for. A session that has
    /// not said its model cannot be told apart, so it counts.
    pub fn has(&self, allow: &Allow) -> bool {
        self.live.iter().any(|session| {
            session.agent == allow.agent
                && match (&allow.model, &session.model) {
                    (Some(wanted), Some(have)) => wanted == have,
                    _ => true,
                }
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Resolution {
    /// The user named the agent for this card.
    Override { allow: Allow },
    /// A rule names an agent that is live.
    Rule {
        id: i64,
        scope: Scope,
        name: String,
        allow: Allow,
        approval: bool,
    },
    /// A rule matches and nobody it allows is available: the card waits for an agent.
    Waiting {
        id: i64,
        scope: Scope,
        name: String,
        wanted: Allow,
        approval: bool,
    },
    /// No rule decides: the orchestrator may.
    Orchestrator,
}

/// The verdict, and every rule that matched on the way, in the order they were looked at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Resolved {
    pub resolution: Resolution,
    pub matched: Vec<i64>,
}

/// The first rule whose conditions hold, if any: what the coverage view asks.
pub fn first_match<'a>(subject: &Subject, rules: &'a [Entry]) -> Option<&'a Entry> {
    ordered(rules).find(|entry| entry.rule.matches(subject))
}

fn ordered(rules: &[Entry]) -> impl Iterator<Item = &Entry> {
    rules
        .iter()
        .filter(|e| e.scope == Scope::Project)
        .chain(rules.iter().filter(|e| e.scope == Scope::Global))
}

/// Decides who takes a card. `chosen` is the user's override of this card, if any.
pub fn resolve(
    subject: &Subject,
    chosen: Option<&Allow>,
    rules: &[Entry],
    fleet: &Fleet,
) -> Resolved {
    let mut matched = Vec::new();
    if let Some(allow) = chosen {
        return Resolved {
            resolution: Resolution::Override {
                allow: allow.clone(),
            },
            matched,
        };
    }
    for entry in ordered(rules) {
        let rule = &entry.rule;
        if rule.allow.is_empty() || !rule.matches(subject) {
            continue;
        }
        matched.push(entry.id);
        let start = if rule.escalate_on_retry {
            (subject.attempt as usize).min(rule.allow.len() - 1)
        } else {
            0
        };
        let candidates = &rule.allow[start..];
        let free = |allow: &&Allow| {
            fleet.has(allow)
                && rule
                    .max_concurrent
                    .is_none_or(|max| fleet.busy(&allow.agent) < max)
        };
        if let Some(found) = candidates.iter().find(free) {
            return Resolved {
                resolution: Resolution::Rule {
                    id: entry.id,
                    scope: entry.scope,
                    name: rule.name.clone(),
                    allow: found.clone(),
                    approval: rule.require_approval,
                },
                matched,
            };
        }
        if !rule.fallback {
            return Resolved {
                resolution: Resolution::Waiting {
                    id: entry.id,
                    scope: entry.scope,
                    name: rule.name.clone(),
                    wanted: candidates[0].clone(),
                    approval: rule.require_approval,
                },
                matched,
            };
        }
    }
    Resolved {
        resolution: Resolution::Orchestrator,
        matched,
    }
}

/// Whether `path` matches `glob`. Written for file paths: `**` matches any number of
/// segments, `*` and `?` stay inside one, and a glob with no `/` is tried on the file's
/// name alone.
pub fn glob_match(glob: &str, path: &str) -> bool {
    let path = path.trim_start_matches("./");
    if !glob.contains('/') {
        let name = path.rsplit('/').next().unwrap_or(path);
        return segment(glob.as_bytes(), name.as_bytes());
    }
    let globs: Vec<&str> = glob.trim_start_matches("./").split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    segments(&globs, &parts)
}

fn segments(globs: &[&str], parts: &[&str]) -> bool {
    match globs.split_first() {
        None => parts.is_empty(),
        Some((&"**", rest)) => (0..=parts.len()).any(|skip| segments(rest, &parts[skip..])),
        Some((glob, rest)) => parts.split_first().is_some_and(|(part, more)| {
            segment(glob.as_bytes(), part.as_bytes()) && segments(rest, more)
        }),
    }
}

fn segment(glob: &[u8], text: &[u8]) -> bool {
    match glob.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|skip| segment(rest, &text[skip..])),
        Some((b'?', rest)) => text
            .split_first()
            .is_some_and(|(_, more)| segment(rest, more)),
        Some((c, rest)) => text
            .split_first()
            .is_some_and(|(t, more)| t == c && segment(rest, more)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(agent: &str, model: Option<&str>) -> Allow {
        Allow {
            agent: agent.to_owned(),
            model: model.map(str::to_owned),
        }
    }

    fn subject() -> Subject {
        Subject {
            project_names: vec!["/p".into(), "p".into()],
            stage: Stage::Build,
            tags: vec!["ui".into()],
            files: vec!["crates/board-ui/src/state.rs".into()],
            kind: Some("feature".into()),
            attempt: 0,
        }
    }

    fn rule(name: &str, allowed: &[(&str, Option<&str>)]) -> Rule {
        Rule {
            name: name.to_owned(),
            allow: allowed.iter().map(|(a, m)| allow(a, *m)).collect(),
            ..Rule::default()
        }
    }

    fn entry(id: i64, scope: Scope, rule: Rule) -> Entry {
        Entry { id, scope, rule }
    }

    fn fleet(live: &[(&str, Option<&str>)], busy: &[(&str, u32)]) -> Fleet {
        Fleet {
            live: live
                .iter()
                .map(|(agent, model)| Live {
                    agent: (*agent).to_owned(),
                    model: model.map(str::to_owned),
                })
                .collect(),
            busy: busy.iter().map(|(a, n)| ((*a).to_owned(), *n)).collect(),
        }
    }

    /// What a case expects.
    #[derive(Debug, PartialEq)]
    enum Want {
        Override(&'static str),
        Rule(i64, &'static str),
        Waiting(i64, &'static str),
        Orchestrator,
    }

    fn seen(resolved: &Resolved) -> Want {
        let leak = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
        match &resolved.resolution {
            Resolution::Override { allow } => Want::Override(leak(&allow.agent)),
            Resolution::Rule { id, allow, .. } => Want::Rule(*id, leak(&allow.agent)),
            Resolution::Waiting { id, wanted, .. } => Want::Waiting(*id, leak(&wanted.agent)),
            Resolution::Orchestrator => Want::Orchestrator,
        }
    }

    type Case = (
        &'static str,
        Option<Allow>,
        Vec<Entry>,
        Fleet,
        Subject,
        Want,
    );

    #[test]
    fn the_resolver_follows_the_precedence_and_the_options() {
        let live = fleet(&[("claude-code", Some("opus")), ("codex", None)], &[]);
        let both = fleet(
            &[("claude-code", None), ("codex", None)],
            &[("claude-code", 1)],
        );
        let full = fleet(
            &[("claude-code", None), ("codex", None)],
            &[("claude-code", 2), ("codex", 1)],
        );
        let mut falls = rule("r", &[("goose", None)]);
        falls.fallback = true;
        let mut capped = rule("r", &[("claude-code", None), ("codex", None)]);
        capped.max_concurrent = Some(1);
        let mut climbs = rule("r", &[("codex", None), ("claude-code", None)]);
        climbs.escalate_on_retry = true;
        let attempt = |n: u32| Subject {
            attempt: n,
            ..subject()
        };
        let one = |scope: Scope, rule: Rule| vec![entry(1, scope, rule)];
        let with = |change: &dyn Fn(&mut Rule)| {
            let mut r = rule("r", &[("codex", None)]);
            change(&mut r);
            r
        };
        let cases: Vec<Case> = vec![
            (
                "no rules: the orchestrator",
                None,
                vec![],
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "a card override beats every rule",
                Some(allow("aider", None)),
                one(Scope::Project, rule("r", &[("codex", None)])),
                live.clone(),
                subject(),
                Want::Override("aider"),
            ),
            (
                "a project rule beats a global rule listed first",
                None,
                vec![
                    entry(1, Scope::Global, rule("g", &[("codex", None)])),
                    entry(2, Scope::Project, rule("p", &[("claude-code", None)])),
                ],
                live.clone(),
                subject(),
                Want::Rule(2, "claude-code"),
            ),
            (
                "rules are tried in order",
                None,
                vec![
                    entry(1, Scope::Project, rule("a", &[("codex", None)])),
                    entry(2, Scope::Project, rule("b", &[("claude-code", None)])),
                ],
                live.clone(),
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "the first live agent of the allow list is taken",
                None,
                one(
                    Scope::Project,
                    rule("r", &[("goose", None), ("codex", None)]),
                ),
                live.clone(),
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "no live session of an allowed agent: the card waits",
                None,
                one(Scope::Project, rule("r", &[("goose", None)])),
                live.clone(),
                subject(),
                Want::Waiting(1, "goose"),
            ),
            (
                "fallback passes to the next rule",
                None,
                vec![
                    entry(1, Scope::Project, falls.clone()),
                    entry(2, Scope::Global, rule("g", &[("codex", None)])),
                ],
                live.clone(),
                subject(),
                Want::Rule(2, "codex"),
            ),
            (
                "fallback with nothing after it is the orchestrator's",
                None,
                one(Scope::Project, falls),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "a model the live session does not run is not a match",
                None,
                one(Scope::Project, rule("r", &[("claude-code", Some("haiku"))])),
                live.clone(),
                subject(),
                Want::Waiting(1, "claude-code"),
            ),
            (
                "a session that reports no model matches a model",
                None,
                one(Scope::Project, rule("r", &[("codex", Some("gpt"))])),
                live.clone(),
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "max concurrent moves on to the next agent",
                None,
                one(Scope::Project, capped.clone()),
                both,
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "all at max concurrent: wait",
                None,
                one(Scope::Project, capped),
                full,
                subject(),
                Want::Waiting(1, "claude-code"),
            ),
            (
                "escalate on retry starts at the next entry",
                None,
                one(Scope::Project, climbs.clone()),
                live.clone(),
                attempt(1),
                Want::Rule(1, "claude-code"),
            ),
            (
                "escalation stops at the last entry",
                None,
                one(Scope::Project, climbs),
                live.clone(),
                attempt(9),
                Want::Rule(1, "claude-code"),
            ),
            (
                "another stage does not match",
                None,
                one(Scope::Project, with(&|r| r.stage = Some(Stage::Test))),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "tags match with case ignored",
                None,
                one(Scope::Project, with(&|r| r.tags = vec!["UI".into()])),
                live.clone(),
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "every tag of the rule must be on the card",
                None,
                one(
                    Scope::Project,
                    with(&|r| r.tags = vec!["ui".into(), "db".into()]),
                ),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "a file glob matches",
                None,
                one(
                    Scope::Project,
                    with(&|r| r.files = vec!["crates/board-ui/**".into()]),
                ),
                live.clone(),
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "a file glob that matches nothing",
                None,
                one(Scope::Project, with(&|r| r.files = vec!["docs/**".into()])),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "another kind does not match",
                None,
                one(Scope::Project, with(&|r| r.kind = Some("fix".into()))),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "a global rule for another project does not match",
                None,
                one(Scope::Global, with(&|r| r.projects = vec!["other".into()])),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "a global rule for this project matches by name",
                None,
                one(Scope::Global, with(&|r| r.projects = vec!["p".into()])),
                live.clone(),
                subject(),
                Want::Rule(1, "codex"),
            ),
            (
                "a rule for later attempts does not match the first",
                None,
                one(Scope::Project, with(&|r| r.attempt_min = Some(2))),
                live.clone(),
                subject(),
                Want::Orchestrator,
            ),
            (
                "and matches the second retry",
                None,
                one(Scope::Project, with(&|r| r.attempt_min = Some(2))),
                live,
                attempt(2),
                Want::Rule(1, "codex"),
            ),
        ];
        for (what, chosen, rules, fleet, subject, want) in cases {
            let got = resolve(&subject, chosen.as_ref(), &rules, &fleet);
            assert_eq!(seen(&got), want, "{what}");
        }
    }

    #[test]
    fn the_matched_rules_are_listed_for_the_preview() {
        let mut falls = rule("a", &[("goose", None)]);
        falls.fallback = true;
        let rules = [
            entry(7, Scope::Global, rule("g", &[("codex", None)])),
            entry(3, Scope::Project, falls),
        ];
        let got = resolve(&subject(), None, &rules, &fleet(&[("codex", None)], &[]));
        assert_eq!(got.matched, [3, 7]);
        assert_eq!(first_match(&subject(), &rules).map(|e| e.id), Some(3));
    }

    #[test]
    fn approval_is_carried_to_the_verdict() {
        let mut careful = rule("r", &[("codex", None)]);
        careful.require_approval = true;
        let got = resolve(
            &subject(),
            None,
            &[entry(1, Scope::Project, careful)],
            &fleet(&[("codex", None)], &[]),
        );
        assert!(matches!(
            got.resolution,
            Resolution::Rule { approval: true, .. }
        ));
    }

    #[test]
    fn globs_match_paths_the_way_gitignore_does_roughly() {
        for (glob, path, yes) in [
            ("*.rs", "crates/a/src/lib.rs", true),
            ("*.rs", "crates/a/src/lib.toml", false),
            ("src/*.rs", "src/lib.rs", true),
            ("src/*.rs", "src/a/lib.rs", false),
            ("src/**/*.rs", "src/a/b/lib.rs", true),
            ("src/**/*.rs", "src/lib.rs", true),
            ("**/tests/**", "crates/x/tests/it.rs", true),
            ("docs/?.md", "docs/a.md", true),
            ("docs/?.md", "docs/ab.md", false),
            ("./src/*.rs", "src/lib.rs", true),
            ("Cargo.toml", "crates/x/Cargo.toml", true),
        ] {
            assert_eq!(glob_match(glob, path), yes, "{glob} on {path}");
        }
    }

    #[test]
    fn a_rule_is_checked_and_an_orchestrator_suggestion_reads_as_one() {
        let ok = rule("fine", &[("codex", Some("gpt-5"))]);
        assert_eq!(ok.check(), Ok(()));
        let broken = |change: &dyn Fn(&mut Rule)| {
            let mut r = ok.clone();
            change(&mut r);
            r.check()
        };
        assert_eq!(broken(&|r| r.allow.clear()), Err(RuleError::Allow));
        assert_eq!(broken(&|r| r.name = " ".into()), Err(RuleError::Name));
        assert_eq!(
            broken(&|r| r.allow[0].agent = "a b".into()),
            Err(RuleError::Agent("a b".into()))
        );
        assert_eq!(
            broken(&|r| {
                r.attempt_min = Some(3);
                r.attempt_max = Some(1);
            }),
            Err(RuleError::Attempts)
        );
        assert_eq!(
            broken(&|r| r.max_concurrent = Some(0)),
            Err(RuleError::Concurrent)
        );
        let suggestion = r#"{"name":"n","stage":"test","tags":["a"],"files":[],"kind":null,
            "allow":[{"agent":"codex"}],"evidence":"seen"}"#;
        let read: Rule = serde_json::from_str(suggestion).unwrap();
        assert_eq!(read.stage, Some(Stage::Test));
        assert!(!read.fallback && read.max_concurrent.is_none());
    }
}
