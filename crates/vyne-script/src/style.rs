//! What Scheme says about themes and settings: the Rust under `define-theme`,
//! `define-setting` and the rest of `theme.scm`. See `docs/features/style.md`.

use std::collections::BTreeMap;
use std::sync::Arc;

use steel::rvals::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{
    BufferMatch, Face, LOCAL_NAMES, LOCAL_SETTINGS, LocalChange, LocalKey, Setting, StyleChange,
    Theme,
};

use crate::runtime::{Declared, Shared, lock};

/// The most themes there may be.
const THEMES: usize = 100;
/// The most faces one theme may have.
const FACES: usize = 1000;
/// The longest name of a theme, face or setting, in bytes.
const NAME: usize = 100;
/// The longest text a setting may hold, in bytes.
const TEXT: usize = 1000;
/// The most settings there may be.
const SETTINGS: usize = 1000;

pub(crate) fn register(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%define-theme!",
        move |name: String, appearance: String, faces: Vec<Vec<String>>| {
            let theme = theme(name, &appearance, faces)?;
            let mut declared = lock(&theirs);
            if declared.themes.len() >= THEMES && !declared.themes.contains(&theme.name) {
                return Err(format!("there are {THEMES} themes, which is the most"));
            }
            declared.themes.insert(theme.name.clone());
            declared.face_names.extend(theme.faces.keys().cloned());
            declared.styles.push(StyleChange::Theme(theme));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%set-face!", move |name: String, parts: Vec<String>| {
        named("face", &name)?;
        let plain = parts.is_empty();
        let face = face(&name, parts)?;
        let mut declared = lock(&theirs);
        if plain {
            declared.faces.remove(&name);
        } else if declared.faces.len() >= FACES && !declared.faces.contains(&name) {
            return Err(format!("{FACES} faces can be set, which is the most"));
        } else {
            declared.faces.insert(name.clone());
            declared.face_names.insert(name.clone());
        }
        let face = (!plain).then_some(face);
        declared.styles.push(StyleChange::Face { name, face });
        Ok::<(), String>(())
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%define-face!", move |name: String, parts: Vec<String>| {
        named("face", &name)?;
        let face = face(&name, parts)?;
        let mut declared = lock(&theirs);
        if declared.face_names.len() >= FACES && !declared.face_names.contains(&name) {
            return Err(format!("there are {FACES} faces, which is the most"));
        }
        declared.face_names.insert(name.clone());
        declared
            .styles
            .push(StyleChange::DefaultFace { name, face });
        Ok::<(), String>(())
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%define-setting!", move |name: String, value: SteelVal| {
        let value = setting(&name, value)?;
        let mut declared = lock(&theirs);
        if declared.settings.len() >= SETTINGS && !declared.settings.contains_key(&name) {
            return Err(format!("there are {SETTINGS} settings, which is the most"));
        }
        change(&mut declared, name, value);
        Ok::<(), String>(())
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%set-setting!", move |name: String, value: SteelVal| {
        let value = setting(&name, value)?;
        let mut declared = lock(&theirs);
        suits(&declared, &name, &value)?;
        change(&mut declared, name, value);
        Ok::<(), String>(())
    });
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%set-local-setting!",
        move |kind: String, value: String, name: String, to: SteelVal| {
            let to = setting(&name, to)?;
            let (key, buffers) = local(kind, value, name)?;
            let mut declared = lock(&theirs);
            suits(&declared, &key.name, &to)?;
            if declared.local_keys.len() >= LOCAL_SETTINGS && !declared.local_keys.contains(&key) {
                return Err(format!(
                    "there are {LOCAL_SETTINGS} settings for buffers, which is the most"
                ));
            }
            declared.local_keys.insert(key.clone());
            declared.locals.push(LocalChange::Set {
                key,
                buffers,
                value: to,
            });
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn(
        "%unset-local-setting!",
        move |kind: String, value: String, name: String| {
            let (key, _) = local(kind, value, name)?;
            let mut declared = lock(&theirs);
            declared.local_keys.remove(&key);
            declared.locals.push(LocalChange::Unset(key));
            Ok::<(), String>(())
        },
    );
    let theirs = Arc::clone(declared);
    engine.register_fn("%setting", move |name: String| {
        match lock(&theirs).settings.get(&name) {
            Some(&Setting::Bool(value)) => Ok(SteelVal::BoolV(value)),
            Some(&Setting::Integer(value)) => isize::try_from(value)
                .map(SteelVal::IntV)
                .map_err(|_| format!("{name} is too large a number to read here")),
            Some(Setting::Text(value)) => Ok(SteelVal::StringV(value.as_str().into())),
            None => Err(format!("there is no setting {name}")),
        }
    });
}

/// Whether there is a setting of this name that holds such a value.
fn suits(declared: &Declared, name: &str, value: &Setting) -> Result<(), String> {
    let Some(present) = declared.settings.get(name) else {
        return Err(format!("there is no setting {name}"));
    };
    let (wanted, given) = (kind(present), kind(value));
    if wanted != given {
        return Err(format!("{name} takes {wanted}, not {given}"));
    }
    Ok(())
}

/// What tells a setting's rule for some buffers from others, and which those are.
fn local(kind: String, value: String, name: String) -> Result<(LocalKey, BufferMatch), String> {
    if !LOCAL_NAMES.contains(&name.as_str()) {
        let those = LOCAL_NAMES.join(", ");
        return Err(format!(
            "{name} is the same in every buffer; those that can differ are {those}"
        ));
    }
    if !matches!(kind.as_str(), "name" | "mode" | "pattern") {
        return Err(format!(
            "a setting differs by buffer, mode or pattern, not {kind}"
        ));
    }
    let buffers = BufferMatch::written(&kind, &value)?;
    Ok((LocalKey { kind, value, name }, buffers))
}

/// Keeps a setting's value, and tells the core of it.
fn change(declared: &mut Declared, name: String, value: Setting) {
    declared.settings.insert(name.clone(), value.clone());
    declared.styles.push(StyleChange::Setting { name, value });
}

fn named(what: &str, name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.len() > NAME {
        return Err(format!("a {what} needs a name of 1 to {NAME} bytes"));
    }
    Ok(())
}

fn kind(setting: &Setting) -> &'static str {
    match setting {
        Setting::Bool(_) => "true or false",
        Setting::Integer(_) => "a whole number",
        Setting::Text(_) => "a string",
    }
}

fn setting(name: &str, value: SteelVal) -> Result<Setting, String> {
    named("setting", name)?;
    match value {
        SteelVal::BoolV(value) => Ok(Setting::Bool(value)),
        SteelVal::IntV(value) => Ok(Setting::Integer(value as i64)),
        SteelVal::StringV(value) if value.len() <= TEXT => Ok(Setting::Text(value.to_string())),
        SteelVal::StringV(_) => Err(format!("{name} takes at most {TEXT} bytes")),
        _ => Err(format!(
            "{name} takes true or false, a whole number or a string"
        )),
    }
}

/// A theme from faces written as lists: a name, then `"foreground"` or
/// `"background"` each followed by a colour, `"weight"` followed by a number, and any
/// of `"bold"`, `"italic"` and `"underline"`.
fn theme(name: String, appearance: &str, faces: Vec<Vec<String>>) -> Result<Theme, String> {
    named("theme", &name)?;
    let dark = match appearance {
        "dark" => true,
        "light" => false,
        other => {
            return Err(format!("a theme is \"light\" or \"dark\", not \"{other}\""));
        }
    };
    if faces.len() > FACES {
        return Err(format!("a theme has at most {FACES} faces"));
    }
    let mut read = BTreeMap::new();
    for parts in faces {
        let mut parts = parts.into_iter();
        let face_name = parts.next().unwrap_or_default();
        named("face", &face_name)?;
        let face = face(&face_name, parts.collect())?;
        if read.insert(face_name.clone(), face).is_some() {
            return Err(format!("face {face_name} is there twice"));
        }
    }
    Ok(Theme {
        name,
        dark,
        faces: read,
    })
}

/// A face from its attributes, as [`theme`] takes them.
fn face(name: &str, parts: Vec<String>) -> Result<Face, String> {
    let mut parts = parts.into_iter();
    let mut face = Face::default();
    while let Some(part) = parts.next() {
        match part.as_str() {
            "foreground" => face.foreground = Some(colour(name, parts.next())?),
            "background" => face.background = Some(colour(name, parts.next())?),
            "bold" => face.bold = true,
            "italic" => face.italic = true,
            "underline" => face.underline = true,
            "weight" => face.weight = Some(weight(name, parts.next())?),
            other => return Err(format!("face {name} cannot have \"{other}\"")),
        }
    }
    Ok(face)
}

/// A weight written as a number from 100 to 900.
fn weight(face: &str, written: Option<String>) -> Result<u16, String> {
    let written = written.unwrap_or_default();
    let number = written.parse().ok();
    number
        .filter(|weight| (100..=900).contains(weight))
        .ok_or_else(|| format!("face {face} needs a weight from 100 to 900, not \"{written}\""))
}

/// A colour written `#rrggbb`.
fn colour(face: &str, written: Option<String>) -> Result<u32, String> {
    let written = written.unwrap_or_default();
    written
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .ok_or_else(|| format!("face {face} needs a colour written #rrggbb, not \"{written}\""))
}
