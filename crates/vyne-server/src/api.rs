//! Everything Vyne gives Scheme, listed for AI agents and other programs: what
//! `vyne api` prints. It is asked of a script runtime of its own, which reads no init
//! file. See `docs/site/agents.md`.

use std::collections::BTreeMap;
use std::io;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use vyne_core::{Editor, HOOKS, INPUT_MODES, Key, ModeKind, Setting, exit_hook, mode_hook};
use vyne_script::Runtime;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

/// How to configure and extend Vyne, as the documentation says it.
const GUIDE: &str = include_str!("../../../docs/site/agents.md");

/// How long the collecting code may run.
const PATIENCE: Duration = Duration::from_secs(60);

/// The theme whose faces are listed.
const THEME: &str = "vyne-night";

/// Has the runtime say what each setting is, which only Scheme knows.
const COLLECT: &str = "(for-each (lambda (name)
  (%api-setting! name (symbol? (setting name)) (or (setting-documentation name) \"\")))
  (hash-keys->list %setting-descriptions))";

/// One thing there is, of a kind such as a function or a face.
struct Entry {
    kind: &'static str,
    name: String,
    /// What else is known of it, in the order it is shown.
    about: Vec<(&'static str, String)>,
}

impl Entry {
    fn said(&self, what: &str) -> Option<&str> {
        let found = self.about.iter().find(|(name, _)| *name == what);
        found.map(|(_, text)| text.as_str())
    }

    /// Whether a word asked for is in its name, or is its kind or category.
    fn matches(&self, word: &str) -> bool {
        let word = word.to_lowercase();
        self.name.to_lowercase().contains(&word)
            || self.kind == word
            || self.said("category") == Some(word.as_str())
    }
}

/// Each setting's name, with whether it holds a word and what it is.
type Settings = Arc<Mutex<BTreeMap<String, (bool, String)>>>;

fn entries() -> io::Result<Vec<Entry>> {
    let settings = Settings::default();
    let theirs = Arc::clone(&settings);
    let (sender, reports) = mpsc::channel();
    let mut runtime = Runtime::spawn_with(
        move |engine| {
            let settings = Arc::clone(&theirs);
            engine.register_fn(
                "%api-setting!",
                move |name: String, word: bool, about: String| {
                    let mut settings = settings.lock().unwrap_or_else(PoisonError::into_inner);
                    settings.insert(name, (word, about));
                },
            );
        },
        move |event| {
            let _ = sender.send(event);
        },
    )?;
    let (done, collected) = mpsc::channel();
    runtime.evaluate(COLLECT.to_owned(), move |result| {
        let _ = done.send(result);
    });
    collected
        .recv_timeout(PATIENCE)
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    let mut editor = Editor::new();
    for event in reports.try_iter() {
        editor.handle(event);
    }
    let settings = settings.lock().unwrap_or_else(PoisonError::into_inner);
    let mut entries = Vec::new();
    for function in runtime.documentation() {
        if function.category == "internal" || function.name.starts_with('%') {
            continue;
        }
        let call = format!("{} {}", function.name, function.arguments);
        let returned = vyne_script::returns(&function.name).unwrap_or_default();
        entries.push(Entry {
            kind: "function",
            name: function.name,
            about: vec![
                ("category", function.category),
                ("call", format!("({})", call.trim_end())),
                ("returns", returned),
                ("description", function.description),
                ("example", function.example),
            ],
        });
    }
    // The keys of each command, and of each mode.
    let (mut keys, mut in_mode) = (BTreeMap::new(), BTreeMap::new());
    let maps = std::iter::once((None, editor.keymap()))
        .chain(editor.keymaps().map(|(name, map)| (Some(name), map)));
    for (map, bindings) in maps {
        for (sequence, command) in bindings.bindings() {
            let written: Vec<String> = sequence.iter().map(Key::to_string).collect();
            let mut written = written.join(" ");
            if let Some(map) = map {
                let line = format!("{written} {command}");
                in_mode
                    .entry(map.to_owned())
                    .or_insert_with(Vec::new)
                    .push(line);
                written = format!("{written} (in {map})");
            }
            keys.entry(command.to_owned())
                .or_insert_with(Vec::new)
                .push(written);
        }
    }
    for command in editor.registry().iter() {
        if command.name.starts_with('%') {
            continue;
        }
        let mut bound: Vec<String> = keys.remove(&command.name).unwrap_or_default();
        bound.sort();
        let by_name = if command.interactive { "yes" } else { "no" };
        entries.push(Entry {
            kind: "command",
            name: command.name.clone(),
            about: vec![
                ("category", command.category.clone()),
                ("keys", bound.join(", ")),
                ("offered by M-x", by_name.to_owned()),
                ("description", command.description.clone()),
                ("example", command.example.clone()),
            ],
        });
    }
    for (name, value) in editor.style().settings() {
        let (word, about) = settings.get(name).cloned().unwrap_or_default();
        let value = match value {
            Setting::Bool(true) => "#t".to_owned(),
            Setting::Bool(false) => "#f".to_owned(),
            Setting::Integer(value) => value.to_string(),
            Setting::Text(value) if word => format!("'{value}"),
            Setting::Text(value) => format!("{value:?}"),
        };
        entries.push(Entry {
            kind: "setting",
            name: name.to_owned(),
            about: vec![("default", value), ("description", about)],
        });
    }
    if let Some(theme) = editor.style().theme(THEME) {
        for (name, face) in &theme.faces {
            let mut look = Vec::new();
            for (part, colour) in [
                ("foreground", face.foreground),
                ("background", face.background),
            ] {
                if let Some(colour) = colour {
                    look.push(format!("{part} #{colour:06x}"));
                }
            }
            for (part, on) in [
                ("bold", face.bold),
                ("italic", face.italic),
                ("underline", face.underline),
                ("strikethrough", face.strikethrough),
            ] {
                if on {
                    look.push(part.to_owned());
                }
            }
            let look = format!("in {THEME}: {}", look.join(", "));
            entries.push(Entry {
                kind: "face",
                name: name.clone(),
                about: vec![("description", look)],
            });
        }
    }
    for mode in editor.modes().iter() {
        let kind = match mode.kind {
            ModeKind::Major => "major",
            ModeKind::Minor => "minor",
            ModeKind::Input => "input",
        };
        let mut bound = in_mode.remove(&mode.name).unwrap_or_default();
        bound.sort();
        entries.push(Entry {
            kind: "mode",
            name: mode.name.clone(),
            about: vec![
                ("sort", kind.to_owned()),
                ("keys", bound.join(", ")),
                ("description", mode.description.clone()),
            ],
        });
    }
    let of_modes = std::iter::once("<mode>")
        .chain(INPUT_MODES)
        .flat_map(|mode| [mode_hook(mode), exit_hook(mode)]);
    for name in HOOKS.map(str::to_owned).into_iter().chain(of_modes) {
        entries.push(Entry {
            kind: "hook",
            name,
            about: vec![(
                "description",
                "Run by Vyne: see add-hook! for when.".to_owned(),
            )],
        });
    }
    entries.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    Ok(entries)
}

/// The first sentence of a text.
fn first_sentence(text: &str) -> &str {
    text.find(". ").map_or(text, |end| &text[..=end])
}

/// Everything about one entry, as text.
fn page(entry: &Entry) -> String {
    let mut page = format!("## {} ({})\n\n", entry.name, entry.kind);
    for (what, text) in &entry.about {
        if text.is_empty() {
            continue;
        }
        if text.contains('\n') || *what == "example" {
            page += &format!("{what}:\n\n```\n{text}\n```\n\n");
        } else {
            page += &format!("{what}: {text}\n\n");
        }
    }
    page
}

/// What `vyne api` prints: with no words the guide and a line for every name, with
/// words all about the names they match, and as JSON all about either. Words that
/// match nothing are an error.
pub fn describe(words: &[String], as_json: bool) -> io::Result<String> {
    let mut entries = entries()?;
    if !words.is_empty() {
        entries.retain(|entry| words.iter().any(|word| entry.matches(word)));
        if entries.is_empty() {
            let words = words.join(" ");
            return Err(io::Error::other(format!("nothing matches {words}")));
        }
    }
    if as_json {
        let listed: Vec<Value> = entries
            .iter()
            .map(|entry| {
                let mut object = serde_json::Map::new();
                object.insert("kind".to_owned(), json!(entry.kind));
                object.insert("name".to_owned(), json!(entry.name));
                for (what, text) in entry.about.iter().filter(|(_, text)| !text.is_empty()) {
                    object.insert((*what).to_owned(), json!(text));
                }
                Value::Object(object)
            })
            .collect();
        let all = if words.is_empty() {
            json!({ "version": env!("CARGO_PKG_VERSION"), "guide": GUIDE, "entries": listed })
        } else {
            json!({ "version": env!("CARGO_PKG_VERSION"), "entries": listed })
        };
        return serde_json::to_string_pretty(&all).map_err(io::Error::other);
    }
    if !words.is_empty() {
        return Ok(entries.iter().map(page).collect());
    }
    let mut text = format!("{GUIDE}\n# Everything there is\n");
    let mut kind = "";
    for entry in &entries {
        if entry.kind != kind {
            kind = entry.kind;
            text += &format!("\n## {kind}s\n\n");
        }
        let line = match kind {
            "setting" => format!(
                "{} = {} — {}",
                entry.name,
                entry.said("default").unwrap_or_default(),
                entry.said("description").unwrap_or_default()
            ),
            "hook" => entry.name.clone(),
            _ => {
                let about = entry.said("description").unwrap_or_default();
                format!("{} — {}", entry.name, first_sentence(about))
            }
        };
        text += &format!("- {line}\n");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(words: &[&str], as_json: bool) -> String {
        let words: Vec<String> = words.iter().map(|&word| word.to_owned()).collect();
        describe(&words, as_json).unwrap()
    }

    #[test]
    fn every_kind_of_thing_is_listed_and_described() {
        let all: Value = serde_json::from_str(&asked(&[], true)).unwrap();
        let entries = all["entries"].as_array().unwrap();
        let found = |kind: &str, name: &str| {
            entries
                .iter()
                .find(|entry| entry["kind"] == kind && entry["name"] == name)
                .unwrap_or_else(|| panic!("no {kind} {name}"))
        };
        assert!(found("function", "set-setting!")["example"].is_string());
        assert_eq!(found("command", "save-buffer-anyway")["keys"], "C-x M-s");
        assert_eq!(found("setting", "line-numbers")["default"], "'absolute");
        assert_eq!(found("setting", "font-family")["default"], "\"\"");
        found("face", "current-line");
        assert_eq!(found("mode", "scheme-mode")["sort"], "major");
        found("hook", "file-saved-hook");
        assert_eq!(found("function", "buffer-name")["returns"], "string");
        assert!(found("function", "message!").get("returns").is_none());
        // A function said to return something is said to return what.
        let unsaid: Vec<_> = entries
            .iter()
            .filter(|entry| entry["kind"] == "function")
            .filter(|entry| entry["description"].as_str().unwrap().starts_with("Return"))
            .filter(|entry| !entry["returns"].is_string())
            .map(|entry| entry["name"].clone())
            .collect();
        assert!(unsaid.is_empty(), "{unsaid:?}");
        for entry in entries {
            assert_ne!(entry["description"], "", "{}", entry["name"]);
        }
        let text = asked(&[], false);
        assert!(text.starts_with("# For AI agents"));
        assert!(text.contains("\n- set-face! — "), "{text}");
    }

    #[test]
    fn words_choose_what_is_described() {
        let text = asked(&["set-face!"], false);
        assert!(text.starts_with("## set-face! (function)"), "{text}");
        assert!(!text.contains("# For AI agents"));
        assert!(describe(&["no-such-thing".to_owned()], false).is_err());
    }

    #[test]
    fn the_guide_s_examples_run() {
        let mut runtime = Runtime::spawn(|_| {}).unwrap();
        for block in GUIDE.split("```scheme\n").skip(1) {
            let code = block.split_once("```").unwrap().0.to_owned();
            let (done, ran) = mpsc::channel();
            runtime.evaluate(code.clone(), move |result| {
                let _ = done.send(result);
            });
            let result = ran.recv_timeout(PATIENCE).unwrap();
            assert_eq!(result, Ok(()), "{code}");
        }
    }
}
