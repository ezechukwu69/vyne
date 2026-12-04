//! What a server registers while it runs, and the files of a project it asks to hear of.
//!
//! A registration of a part of the protocol the editor takes is added to what the
//! server offers, and is taken away when the server drops it. One for
//! `workspace/didChangeWatchedFiles` starts following the project's files; any other
//! is accepted and left, as the editor has nothing to do for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::event::{EventKind, ModifyKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};
use serde_json::{Value, json};

use super::{Client, Hear, Heard, Out, glob, text};

/// How long files that change are waited for to stop changing, and the longest that
/// goes on for.
const QUIET: Duration = Duration::from_millis(100);
const LONGEST: Duration = Duration::from_secs(1);
/// What is not followed, within a project.
const IGNORED: [&str; 3] = [".git", "target", "node_modules"];
/// The kinds of change, as the protocol numbers them, and as bits of `kind`.
const CREATED: u8 = 1;
const CHANGED: u8 = 2;
const DELETED: u8 = 3;

/// The parts of the protocol that are about text documents or the workspace, each
/// with what a server says of it among its capabilities.
const CAPABILITIES: [(&str, &str); 28] = [
    ("textDocument/hover", "hoverProvider"),
    ("textDocument/completion", "completionProvider"),
    ("textDocument/signatureHelp", "signatureHelpProvider"),
    ("textDocument/definition", "definitionProvider"),
    ("textDocument/declaration", "declarationProvider"),
    ("textDocument/typeDefinition", "typeDefinitionProvider"),
    ("textDocument/implementation", "implementationProvider"),
    ("textDocument/references", "referencesProvider"),
    (
        "textDocument/documentHighlight",
        "documentHighlightProvider",
    ),
    ("textDocument/documentSymbol", "documentSymbolProvider"),
    ("textDocument/codeAction", "codeActionProvider"),
    ("textDocument/codeLens", "codeLensProvider"),
    ("textDocument/documentLink", "documentLinkProvider"),
    ("textDocument/formatting", "documentFormattingProvider"),
    (
        "textDocument/rangeFormatting",
        "documentRangeFormattingProvider",
    ),
    (
        "textDocument/onTypeFormatting",
        "documentOnTypeFormattingProvider",
    ),
    ("textDocument/rename", "renameProvider"),
    ("textDocument/foldingRange", "foldingRangeProvider"),
    ("textDocument/selectionRange", "selectionRangeProvider"),
    (
        "textDocument/linkedEditingRange",
        "linkedEditingRangeProvider",
    ),
    ("textDocument/callHierarchy", "callHierarchyProvider"),
    ("textDocument/typeHierarchy", "typeHierarchyProvider"),
    ("textDocument/moniker", "monikerProvider"),
    ("textDocument/inlayHint", "inlayHintProvider"),
    ("textDocument/semanticTokens", "semanticTokensProvider"),
    ("textDocument/diagnostic", "diagnosticProvider"),
    ("workspace/symbol", "workspaceSymbolProvider"),
    ("workspace/executeCommand", "executeCommandProvider"),
];

/// Says that what is announced may be registered later, and which files may be
/// followed.
pub(super) fn announce(documents: &mut Value, workspace: &mut Value) {
    for (method, _) in CAPABILITIES {
        let place = match method.strip_prefix("textDocument/") {
            Some(name) => &mut documents[name],
            None => &mut workspace[method.trim_start_matches("workspace/")],
        };
        if let Some(announced) = place.as_object_mut() {
            announced.insert("dynamicRegistration".to_owned(), true.into());
        }
    }
    workspace["didChangeWatchedFiles"] =
        json!({ "dynamicRegistration": true, "relativePatternSupport": true });
}

/// What a server has registered, and what follows the files for it.
#[derive(Default)]
pub(super) struct Registrations {
    all: BTreeMap<String, Registered>,
    /// What the server offered of a capability before any registration of it.
    offered: BTreeMap<&'static str, Value>,
    watching: Option<Watching>,
}

enum Registered {
    /// Files to tell of.
    Files(Vec<Watcher>),
    /// A capability, with the options it was registered with.
    Capability(&'static str, Value),
    /// Something the editor does nothing for.
    Left,
}

/// A pattern of files, and the kinds of change to tell of.
struct Watcher {
    /// The folder a relative pattern is of, else none.
    base: Option<PathBuf>,
    pattern: String,
    kinds: u8,
}

impl Watcher {
    fn of(watcher: &Value) -> Option<Self> {
        let glob = &watcher["globPattern"];
        let (base, pattern) = match glob {
            Value::String(pattern) => (None, pattern.as_str()),
            _ => {
                let base = &glob["baseUri"];
                let uri = base.as_str().or_else(|| base["uri"].as_str())?;
                (Some(text::path(uri)?), glob["pattern"].as_str()?)
            }
        };
        let kinds = watcher["kind"].as_u64().unwrap_or(7) & 7;
        Some(Self {
            base,
            pattern: pattern.to_owned(),
            kinds: u8::try_from(kinds).ok()?,
        })
    }

    /// Whether this tells of a change of this kind to the file.
    fn tells(&self, root: &Path, file: &Path, kind: u8) -> bool {
        if self.kinds & (1 << (kind - 1)) == 0 {
            return false;
        }
        let fits = |relative: &Path| {
            let relative = relative.to_string_lossy();
            glob::matches(&self.pattern, &relative, false)
        };
        match &self.base {
            Some(base) => file.strip_prefix(base).is_ok_and(fits),
            // A plain pattern is taken to be of the project, or else of the file's
            // whole path.
            None => file.strip_prefix(root).is_ok_and(fits) || fits(file),
        }
    }
}

impl Client {
    /// Takes a server's `client/registerCapability` or `client/unregisterCapability`,
    /// and answers it.
    pub(super) fn registration(
        &mut self,
        id: &Value,
        method: &str,
        params: &Value,
        hear: &Hear,
    ) -> Option<Out> {
        let mut said = None;
        if method == "client/registerCapability" {
            let all = params["registrations"].as_array().into_iter().flatten();
            for one in all {
                said = said.or(self.register(one, hear));
            }
        } else {
            // The protocol spells it so.
            let all = params["unregisterations"].as_array().into_iter().flatten();
            for one in all {
                self.unregister(one["id"].as_str().unwrap_or_default());
            }
        }
        if let Some(link) = &mut self.link {
            link.send(&json!({ "jsonrpc": "2.0", "id": id, "result": null }));
        }
        said
    }

    fn register(&mut self, one: &Value, hear: &Hear) -> Option<Out> {
        let id = one["id"].as_str()?.to_owned();
        // One registered again under the same number replaces what was.
        self.unregister(&id);
        let method = one["method"].as_str()?;
        let options = &one["registerOptions"];
        let kept = if method == "workspace/didChangeWatchedFiles" {
            let all = options["watchers"].as_array().into_iter().flatten();
            Registered::Files(all.filter_map(Watcher::of).collect())
        } else if let Some((_, key)) = CAPABILITIES.iter().find(|(name, _)| *name == method) {
            if !self.offers.is_object() {
                self.offers = json!({});
            }
            let before = self.offers[*key].take();
            self.registrations.offered.entry(key).or_insert(before);
            let options = match options {
                Value::Object(_) => options.clone(),
                _ => json!({}),
            };
            self.offers[*key] = options.clone();
            self.settled();
            Registered::Capability(key, options)
        } else {
            Registered::Left
        };
        let files = matches!(kept, Registered::Files(_));
        self.registrations.all.insert(id, kept);
        if files && self.registrations.watching.is_none() {
            let link = self.link.as_ref()?.id;
            return match Watching::start(&self.root, link, hear) {
                Ok(watching) => {
                    self.registrations.watching = Some(watching);
                    None
                }
                Err(why) => {
                    let name = &self.server.name;
                    Some(Out::Say(format!(
                        "cannot follow the files for {name}: {why}"
                    )))
                }
            };
        }
        None
    }

    fn unregister(&mut self, id: &str) {
        let Some(gone) = self.registrations.all.remove(id) else {
            return;
        };
        if let Registered::Capability(key, _) = gone {
            // What is left registered of it stands, else what there was before.
            let left = self
                .registrations
                .all
                .values()
                .rev()
                .find_map(|one| match one {
                    Registered::Capability(other, options) if *other == key => {
                        Some(options.clone())
                    }
                    _ => None,
                });
            let left = match left {
                Some(options) => options,
                None => self.registrations.offered.remove(key).unwrap_or_default(),
            };
            match left {
                Value::Null => {
                    if let Some(offers) = self.offers.as_object_mut() {
                        offers.remove(key);
                    }
                }
                options => self.offers[key] = options,
            }
            self.settled();
        }
        let files = |one: &Registered| matches!(one, Registered::Files(_));
        if !self.registrations.all.values().any(files) {
            self.registrations.watching = None;
        }
    }

    /// Takes what the server now offers, and asks again of what it may now answer.
    fn settled(&mut self) {
        self.settle();
        for told in self.documents.values_mut() {
            told.lenses.soon();
            told.pull.soon();
            told.tokens.soon();
            told.hints.soon();
        }
    }

    /// Tells the server of the changes to files that it asked to hear of.
    pub(super) fn watched(&mut self, changes: &[(PathBuf, u8)]) {
        let watchers: Vec<&Watcher> = self
            .registrations
            .all
            .values()
            .filter_map(|one| match one {
                Registered::Files(watchers) => Some(watchers),
                _ => None,
            })
            .flatten()
            .collect();
        let told: Vec<Value> = changes
            .iter()
            .filter_map(|(relative, kind)| {
                let file = self.root.join(relative);
                let tells = watchers
                    .iter()
                    .any(|one| one.tells(&self.root, &file, *kind));
                tells.then(|| json!({ "uri": text::uri(&file), "type": kind }))
            })
            .collect();
        if let (false, Some(link)) = (told.is_empty(), &mut self.link) {
            link.notify(
                "workspace/didChangeWatchedFiles",
                json!({ "changes": told }),
            );
        }
    }
}

/// The following of a project's files, which ends as this is dropped.
pub(super) struct Watching(#[allow(dead_code)] Arc<Mutex<RecommendedWatcher>>);

/// The directories under one, itself first, without those of ignored names.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn directories(top: &Path) -> Vec<PathBuf> {
    let mut found = vec![top.to_owned()];
    let mut at = 0;
    while let Some(one) = found.get(at).cloned() {
        at += 1;
        let Ok(entries) = std::fs::read_dir(one) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let ignored = IGNORED.iter().any(|ignored| name == *ignored);
            // A link is not followed, as it may lead back to where it is.
            if !ignored && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                found.push(entry.path());
            }
        }
    }
    found
}

/// Follows a directory: all within it at once where the system does that, else each
/// directory in it that is not ignored, one by one.
fn follow(watcher: &mut RecommendedWatcher, top: &Path) -> Result<(), String> {
    let failed = |error: notify::Error| error.to_string();
    if cfg!(target_os = "macos") {
        return watcher.watch(top, RecursiveMode::Recursive).map_err(failed);
    }
    // A directory that goes before it is reached does not stop the rest.
    for one in directories(top) {
        let watched = watcher.watch(&one, RecursiveMode::NonRecursive);
        if one == top {
            watched.map_err(failed)?;
        }
    }
    Ok(())
}

impl Watching {
    fn start(root: &Path, link: u64, hear: &Hear) -> Result<Self, String> {
        // Events name files by their real paths.
        let real = root.canonicalize().map_err(|error| error.to_string())?;
        let (send, events) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            let _ = send.send(event);
        })
        .map_err(|error| error.to_string())?;
        follow(&mut watcher, &real)?;
        let watcher = Arc::new(Mutex::new(watcher));
        // Not held by the thread, which would keep the watcher, and itself, alive.
        let held = Arc::downgrade(&watcher);
        let hear = hear.clone();
        thread::Builder::new()
            .name("vyne-lsp-watch".to_owned())
            .spawn(move || {
                // It ends as the watcher, which holds the sender, is dropped.
                while let Ok(first) = events.recv() {
                    let mut seen = Seen::default();
                    seen.take(&real, first);
                    let until = Instant::now() + LONGEST;
                    while let Ok(event) = events.recv_timeout(QUIET) {
                        seen.take(&real, event);
                        if Instant::now() >= until {
                            break;
                        }
                    }
                    let changes = seen.changes(&real);
                    // Directories made since are followed too.
                    for (relative, kind) in &changes {
                        let made = real.join(relative);
                        if *kind == CREATED
                            && made.is_dir()
                            && let Some(watcher) = held.upgrade()
                            && let Ok(mut watcher) = watcher.lock()
                        {
                            let _ = follow(&mut watcher, &made);
                        }
                    }
                    if !changes.is_empty() {
                        hear(Heard::Watched { link, changes });
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self(watcher))
    }
}

/// What happened to each file, in a pause of changes.
#[derive(Default)]
struct Seen(BTreeMap<PathBuf, (bool, bool)>);

impl Seen {
    fn take(&mut self, root: &Path, event: notify::Result<notify::Event>) {
        let Ok(event) = event else { return };
        let made = match event.kind {
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)) => true,
            EventKind::Modify(_) | EventKind::Remove(_) => false,
            _ => return,
        };
        let removed = matches!(event.kind, EventKind::Remove(_));
        for path in event.paths {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let named =
                |one: &std::path::Component| IGNORED.iter().any(|name| one.as_os_str() == *name);
            if relative.as_os_str().is_empty() || relative.components().any(|one| named(&one)) {
                continue;
            }
            let seen = self.0.entry(relative.to_owned()).or_default();
            seen.0 |= made;
            seen.1 |= removed;
        }
    }

    /// What each file is told to have done: gone if it is not there, made if it was
    /// made or renamed to, changed otherwise.
    fn changes(self, root: &Path) -> Vec<(PathBuf, u8)> {
        let kind = |relative: &PathBuf, (made, _): (bool, bool)| match (
            root.join(relative).symlink_metadata().is_ok(),
            made,
        ) {
            (false, _) => DELETED,
            (true, true) => CREATED,
            (true, false) => CHANGED,
        };
        self.0
            .into_iter()
            .map(|(relative, seen)| {
                let kind = kind(&relative, seen);
                (relative, kind)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watcher(written: &str) -> Watcher {
        Watcher::of(&serde_json::from_str(written).unwrap()).unwrap()
    }

    #[test]
    fn patterns_are_of_the_project_or_of_a_folder_and_name_kinds() {
        let root = Path::new("/p");
        let plain = watcher(r#"{ "globPattern": "**/*.{rs,toml}" }"#);
        assert!(plain.tells(root, Path::new("/p/src/a.rs"), CREATED));
        assert!(plain.tells(root, Path::new("/p/Cargo.toml"), DELETED));
        assert!(!plain.tells(root, Path::new("/p/a.py"), CHANGED));
        let whole = watcher(r#"{ "globPattern": "/p/x/*.rs" }"#);
        assert!(whole.tells(root, Path::new("/p/x/a.rs"), CHANGED));
        let based = watcher(
            r#"{ "globPattern": { "baseUri": { "uri": "file:///p/src", "name": "s" },
                                  "pattern": "*.rs" }, "kind": 5 }"#,
        );
        assert!(based.tells(root, Path::new("/p/src/a.rs"), CREATED));
        assert!(based.tells(root, Path::new("/p/src/a.rs"), DELETED));
        assert!(!based.tells(root, Path::new("/p/src/a.rs"), CHANGED));
        assert!(!based.tells(root, Path::new("/p/a.rs"), CREATED));
        let named = watcher(r#"{ "globPattern": { "baseUri": "file:///p", "pattern": "a/**" } }"#);
        assert!(named.tells(root, Path::new("/p/a/b/c"), CHANGED));
    }

    #[test]
    fn the_walk_for_directories_skips_what_is_ignored() {
        let top = std::env::temp_dir().join(format!("vyne-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for dir in [
            "src/a",
            "target/debug",
            ".git/objects",
            "web/node_modules/x",
            "web/ui",
        ] {
            std::fs::create_dir_all(top.join(dir)).unwrap();
        }
        std::fs::write(top.join("src/file"), "").unwrap();
        let mut found: Vec<_> = directories(&top)
            .iter()
            .map(|one| one.strip_prefix(&top).unwrap().display().to_string())
            .collect();
        found.sort();
        assert_eq!(found, ["", "src", "src/a", "web", "web/ui"]);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn what_is_ignored_is_not_seen() {
        let root = Path::new("/r");
        let event = |kind, path: &str| notify::Event::new(kind).add_path(PathBuf::from(path));
        let mut seen = Seen::default();
        let create = EventKind::Create(notify::event::CreateKind::File);
        for path in ["/r/target/a", "/r/.git/b", "/r/x/node_modules/c", "/r"] {
            seen.take(root, Ok(event(create, path)));
        }
        assert!(seen.0.is_empty());
        seen.take(root, Ok(event(create, "/r/src/a")));
        // Not there on disk, so it is told as gone.
        assert_eq!(seen.changes(root), vec![(PathBuf::from("src/a"), DELETED)]);
    }
}
