//! Loading a package into the engine, taking back what it declared, and making what
//! is loaded agree with the lockfile while Vyne runs. See `docs/features/packages.md`.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

use steel::rvals::{IntoSteelVal, SteelVal};
use steel::steel_vm::engine::Engine;
use vyne_core::{Binding, Definition, Key};

use crate::packages;
use crate::runtime::{Declared, check_package, lock, name_commands, run_code};
use crate::sources::{self, Code};

/// A package to be loaded.
pub(crate) struct Source {
    pub name: String,
    /// The file loaded; none for a package that comes with Vyne, which names it
    /// instead.
    pub entry: Option<PathBuf>,
    pub bundled: Option<&'static str>,
    pub code: String,
    pub requires: Vec<String>,
}

/// What is kept of a package that is loaded, to take it back by.
#[derive(Default)]
pub(crate) struct Loaded {
    /// Which commit's file was loaded: its path holds it.
    entry: Option<PathBuf>,
    /// Each command declared, with the one it replaced.
    commands: Vec<(Definition, Option<Definition>)>,
    /// Each key bound, with what it ran before, or nothing.
    keys: Vec<(Binding, String)>,
}

/// A binding's place: the keymap, and the keys written one way.
pub(crate) fn place(binding: &Binding) -> (Option<String>, String) {
    thread_local! {
        // Each key string is written one way once: places are asked for often.
        static WRITTEN: std::cell::RefCell<HashMap<String, String>> = Default::default();
    }
    let keys = WRITTEN.with_borrow_mut(|written| {
        let found = written.entry(binding.keys.clone()).or_insert_with(|| {
            Key::sequence(&binding.keys).map_or_else(
                |_| binding.keys.clone(),
                |keys| {
                    keys.iter()
                        .map(Key::to_string)
                        .collect::<Vec<_>>()
                        .join(" ")
                },
            )
        });
        found.clone()
    });
    (binding.keymap.clone(), keys)
}

/// The command of a name as declared before the first `upto` of those pending ones.
fn command_at(declared: &Declared, upto: usize, name: &str) -> Option<Definition> {
    let mut pending = declared.commands[..upto].iter().rev();
    let found = pending.find(|command| command.name == name);
    found.or_else(|| declared.told_commands.get(name)).cloned()
}

/// What a key ran before the first `upto` of the pending bindings, or nothing.
fn bound_at(declared: &Declared, upto: usize, at: &(Option<String>, String)) -> String {
    let mut pending = declared.bindings[..upto].iter().rev();
    let found = pending.find(|binding| place(binding) == *at);
    let found = found.map(|binding| &binding.command);
    found
        .or_else(|| declared.told_keys.get(at))
        .cloned()
        .unwrap_or_default()
}

/// Says which package is loading, for `define-command` and `add-hook!` to note what
/// it adds; `#f` when none is.
fn loading(engine: &mut Engine, name: Option<&str>) -> Result<(), String> {
    let given = match name {
        Some(name) => name.to_owned().into_steelval(),
        None => false.into_steelval(),
    };
    let given = vec![given.map_err(|error| error.to_string())?];
    let said = engine.call_function_by_name_with_args("%package-loading!", given);
    said.map(|_| ()).map_err(|error| error.to_string())
}

/// Loads a package's file. One that fails leaves no command, key or hook behind.
pub(crate) fn load(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    source: Source,
) -> Result<(), String> {
    let name = source.name;
    let defines = check_package(engine, declared, &name, &source.code)?;
    let (commands, keys) = {
        let mut declared = lock(declared);
        // Steel cannot undefine a name, so the package keeps its own for next time.
        let owned = declared.owned.entry(name.clone()).or_default();
        owned.extend(defines);
        declared.refused = Some(Vec::new());
        (declared.commands.len(), declared.bindings.len())
    };
    let path = source.entry.as_ref().and_then(|path| path.to_str());
    let found = source
        .bundled
        .map(|file| sources::definitions(&source.code, Code::Vyne(file)));
    loading(engine, Some(&name))?;
    let ran = run_code(engine, declared, source.code.clone(), path);
    let said = loading(engine, None);
    let named = ran.is_ok().then(|| name_commands(engine, declared));
    let result = {
        let mut declared = lock(declared);
        let refused = declared.refused.take().unwrap_or_default();
        let mut loaded = Loaded {
            entry: source.entry,
            ..Loaded::default()
        };
        for at in commands..declared.commands.len() {
            let command = declared.commands[at].clone();
            let before = command_at(&declared, at, &command.name);
            loaded.commands.push((command, before));
        }
        // One pass, not a search back for each key: Vyne's packages bind thousands.
        let mut latest: HashMap<(Option<String>, String), &str> = HashMap::new();
        for (at, binding) in declared.bindings.iter().enumerate() {
            let here = place(binding);
            if at >= keys {
                let before = latest.get(&here).map(|command| (*command).to_owned());
                let before = before.or_else(|| declared.told_keys.get(&here).cloned());
                loaded
                    .keys
                    .push((binding.clone(), before.unwrap_or_default()));
            }
            latest.insert(here, &binding.command);
        }
        // Of the commands just named, those under its own name: as the engine
        // starts, Vyne's are named here too.
        let prefix = format!("{name}-");
        let its = named.into_iter().flatten().filter(|named| {
            let mut commands = loaded.commands.iter();
            named.starts_with(&prefix) && commands.any(|(command, _)| command.name == *named)
        });
        let owned = declared.owned.entry(name.clone()).or_default();
        owned.extend(its);
        declared.loaded.insert(name.clone(), loaded);
        if let Some(found) = found {
            declared.sources.extend(found);
        }
        match ran {
            Err(error) => Err(error.to_string()),
            Ok(_) if !refused.is_empty() => Err(refused.join("; ")),
            Ok(_) => said,
        }
    };
    if result.is_err() {
        take_back(engine, declared, &name);
    }
    result
}

/// Takes back the commands, keys and hooks a package added, unless something else
/// has replaced them since. Its functions, settings, modes and faces stay.
fn take_back(engine: &mut Engine, declared: &Mutex<Declared>, name: &str) {
    let given = name.to_owned().into_steelval();
    let undone = given
        .and_then(|name| engine.call_function_by_name_with_args("%package-take-back!", vec![name]));
    if let Err(error) = undone {
        eprintln!("vyne: the package {name} was not wholly taken back: {error}");
    }
    let mut declared = lock(declared);
    let Some(loaded) = declared.loaded.remove(name) else {
        return;
    };
    for (command, before) in loaded.commands.into_iter().rev() {
        let now = command_at(&declared, declared.commands.len(), &command.name);
        if now.as_ref() != Some(&command) {
            continue;
        }
        declared.commands.retain(|one| one.name != command.name);
        declared.told_commands.remove(&command.name);
        match before {
            Some(before) => declared.commands.push(before),
            None => declared.undefined.push(command.name),
        }
    }
    for (binding, before) in loaded.keys.into_iter().rev() {
        let now = bound_at(&declared, declared.bindings.len(), &place(&binding));
        if now == binding.command {
            declared.bindings.push(Binding {
                command: before,
                ..binding
            });
        }
    }
}

/// Runs a package's hook, such as `evil-load-hook`, with the command's context.
fn hook(engine: &mut Engine, context: &SteelVal, hook: String) -> Result<(), String> {
    let name = hook.into_steelval().map_err(|error| error.to_string())?;
    let given = vec![context.clone(), name];
    let ran = engine.call_function_by_name_with_args("run-hooks!", given);
    ran.map(|_| ()).map_err(|error| error.to_string())
}

/// Takes back the packages the lockfile no longer asks for as they are loaded, loads
/// those it now asks for, and says what could not be done. Nothing in safe start.
pub(crate) fn apply(
    engine: &mut Engine,
    declared: &Mutex<Declared>,
    context: &SteelVal,
) -> Vec<String> {
    let Some(packages) = lock(declared).packages.clone() else {
        return Vec::new();
    };
    if packages.safe {
        return Vec::new();
    }
    // A lockfile that cannot be read asks for nothing to change.
    if let Err(why) = packages::locked(&packages) {
        return vec![why];
    }
    let plan = packages::plan(&packages);
    let own = packages::bundled_to_load(Some(&packages)).map(|(name, _, file, code)| Source {
        name: name.to_owned(),
        entry: None,
        bundled: Some(file),
        code: code.to_owned(),
        requires: Vec::new(),
    });
    let fetched = plan.load.into_iter().map(|load| Source {
        name: load.name,
        entry: Some(load.entry),
        bundled: None,
        code: load.code,
        requires: load.requires,
    });
    let wanted: Vec<Source> = own.chain(fetched).collect();
    let leaving: Vec<String> = {
        let declared = lock(declared);
        let kept = |name: &str, entry: &Option<PathBuf>| {
            let mut wanted = wanted.iter();
            wanted.any(|one| one.name == name && one.entry == *entry)
        };
        let loaded = declared.loaded.iter();
        let gone = loaded.filter(|(name, loaded)| !kept(name, &loaded.entry));
        gone.map(|(name, _)| name.clone()).collect()
    };
    let mut problems = plan.problems;
    for name in leaving {
        // The surfaces it made go first, with its commands still there.
        if let Ok(given) = name.clone().into_steelval() {
            let _ = engine.call_function_by_name_with_args(
                "%ui-package-unload!",
                vec![context.clone(), given],
            );
        }
        // While its commands and functions are still there to tidy up with.
        if let Err(why) = hook(engine, context, format!("{name}-unload-hook")) {
            problems.push(format!("{name} did not tidy up: {why}"));
        }
        take_back(engine, declared, &name);
    }
    let mut failed = BTreeSet::new();
    for source in wanted {
        let name = source.name.clone();
        if lock(declared).loaded.contains_key(&name) {
            continue;
        }
        if let Some(needed) = source.requires.iter().find(|one| failed.contains(*one)) {
            problems.push(format!(
                "{name} was not loaded: it needs {needed}, which failed"
            ));
            failed.insert(name);
            continue;
        }
        match load(engine, declared, source) {
            Ok(()) => {
                if let Err(why) = hook(engine, context, format!("{name}-load-hook")) {
                    problems.push(format!("{name} did not start: {why}"));
                }
            }
            Err(why) => {
                problems.push(format!(
                    "{name} failed to load: {why} (M-x package-disable turns it off)"
                ));
                failed.insert(name);
            }
        }
    }
    if !plan.missing.is_empty() {
        problems.push(format!(
            "packages.lock names packages not installed here: {}. M-x package-sync fetches them",
            plan.missing.join(", ")
        ));
    }
    problems
}
