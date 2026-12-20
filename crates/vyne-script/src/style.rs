//! What Scheme says about themes and settings: the Rust under `define-theme`,
//! `define-setting` and the rest of `theme.scm`. See `docs/features/style.md`.

use std::collections::BTreeMap;
use std::sync::Arc;

use steel::rvals::SteelVal;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::{
    BufferMatch, Face, LOCAL_NAMES, LOCAL_SETTINGS, LocalChange, LocalKey, MATCHING_SETTING,
    Matching, Setting, StyleChange, Theme,
};

use crate::context::Context;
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

/// What one of Vyne's own settings may hold, besides being of its kind.
enum Takes {
    Any,
    Words(&'static [&'static str]),
    Range(i64, i64),
}

/// Vyne's own settings. One that is not here is a script's own: it holds anything of
/// its kind, and may differ by buffer. The ranges are those clients draw within.
const OWN: [(&str, Takes); 102] = {
    use Takes::{Any, Range, Words};
    [
        ("auto-pairs", Any),
        ("markdown-live", Any),
        ("smart-indent", Any),
        ("evil", Any),
        ("evil-leader", Any),
        ("evil-local-leader", Any),
        ("editing-state", Any),
        ("repeat-mode", Any),
        ("self-insert", Any),
        ("completion-documentation", Any),
        ("preview-server-changes", Any),
        ("semantic-highlighting", Any),
        ("border-width", Range(0, 16)),
        ("candidate-rows", Range(1, 100)),
        ("clipboard", Any),
        ("cursor-blink", Any),
        ("smooth-scrolling", Any),
        ("cursor-shape", Words(&["block", "bar", "underline"])),
        ("cursorline", Words(&["row", "text", "number", "off"])),
        ("cursorline-unfocused", Any),
        ("directory-view", Words(&["dired", "explorer"])),
        ("diagnostic-error-sign", Any),
        ("diagnostic-hint-sign", Any),
        ("diagnostic-info-sign", Any),
        ("diagnostic-warning-sign", Any),
        ("code-lenses", Any),
        ("git-indicators", Any),
        ("inlay-hints", Any),
        ("signature-help", Any),
        ("format-on-type", Any),
        ("completion", Any),
        ("completion-characters", Any),
        ("completion-icons", Any),
        ("read-only-libraries", Any),
        ("inline-diagnostics", Any),
        ("inline-diagnostics-lines", Words(&["all", "current"])),
        ("inline-diagnostics-style", Words(&["end", "under"])),
        ("documentation-at-cursor", Any),
        ("explorer-follow", Any),
        ("compile-shell", Any),
        ("font-fallbacks", Any),
        ("font-family", Any),
        ("font-features", Any),
        ("font-size", Range(6, 96)),
        ("font-style", Words(&["normal", "italic"])),
        ("font-weight", Range(100, 900)),
        ("history-order", Any),
        ("indent-guides", Range(0, 16)),
        ("interface-font-family", Any),
        ("interface-font-size", Range(0, 96)),
        ("keep-server-running", Any),
        ("start-screen", Any),
        ("language-servers", Any),
        ("ligatures", Any),
        ("line-height", Range(6, 200)),
        ("line-numbers", Words(&["absolute", "relative", "off"])),
        (
            "matching-style",
            Words(&["words", "prefix", "substring", "regexp", "flex"]),
        ),
        ("margin-width", Range(0, 16)),
        ("menu-row-height", Range(6, 200)),
        ("message-area-height", Range(0, 200)),
        ("popup-radius", Range(0, 64)),
        ("project-markers", Any),
        ("project-state-directory", Any),
        ("save-history", Any),
        ("save-workspaces", Any),
        ("session-restore", Words(&["ask", "always", "never"])),
        ("scroll-margin", Range(0, 1000)),
        ("show-whitespace", Any),
        ("spacing", Range(0, 64)),
        ("status-line", Any),
        ("status-line-height", Range(0, 200)),
        ("status-line-style", Words(&["nano", "classic"])),
        ("status-line-position", Words(&["auto", "top", "bottom"])),
        ("workspace-line", Any),
        ("workspace-label", Any),
        (
            "text-rendering",
            Words(&["", "system", "platform", "grayscale", "subpixel"]),
        ),
        ("text-scale", Range(-10, 10)),
        ("theme-dark", Any),
        ("theme-light", Any),
        ("title-bar", Any),
        ("scrollbar", Any),
        ("tab-line", Any),
        ("symbol-highlights", Any),
        ("tab-width", Range(1, 16)),
        ("fill-column", Range(1, 1000)),
        ("wrap", Any),
        ("wrap-keeps-indent", Any),
        ("fold-markers", Any),
        ("comment-string", Any),
        ("indent-unit", Any),
        ("grammar", Any),
        ("grammar-directory", Any),
        ("grammar-fetching", Any),
        ("prompt-position", Words(&["bottom", "top"])),
        ("which-key", Any),
        ("which-key-delay", Range(0, 10_000)),
        ("window-blur", Any),
        ("window-height", Range(0, 10_000)),
        ("window-limit", Range(1, 16)),
        ("window-opacity", Range(20, 100)),
        ("window-padding", Range(0, 64)),
        ("window-width", Range(0, 10_000)),
    ]
};

fn own(name: &str) -> Option<&'static Takes> {
    OWN.iter()
        .find_map(|(named, takes)| (*named == name).then_some(takes))
}

pub(crate) fn register(engine: &mut Engine, declared: &Shared<Declared>) {
    let theirs = Arc::clone(declared);
    engine.register_fn("%declare-matching-style!", move |name: String| {
        if name.trim().is_empty() || Matching::named(&name).is_some() {
            return Err(format!(
                "a matching style of your own needs a name that is none of Vyne's, not \"{name}\""
            ));
        }
        lock(&theirs).matching_styles.insert(name);
        Ok(())
    });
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
        let word = matches!(value, SteelVal::SymbolV(_));
        let value = setting(&name, value)?;
        let mut declared = lock(&theirs);
        if declared.settings.len() >= SETTINGS && !declared.settings.contains_key(&name) {
            return Err(format!("there are {SETTINGS} settings, which is the most"));
        }
        if word {
            declared.words.insert(name.clone());
        } else {
            declared.words.remove(&name);
        }
        change(&mut declared, name, value);
        Ok::<(), String>(())
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%set-setting!", move |name: String, value: SteelVal| {
        let value = setting(&name, value)?;
        let mut declared = lock(&theirs);
        suits(&declared, &name, &value)?;
        if let Err(why) = takes(&declared, &name, &value) {
            return refuse(&mut declared, why);
        }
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
            if let Err(why) = takes(&declared, &key.name, &to) {
                return refuse(&mut declared, why);
            }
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
        let declared = lock(&theirs);
        match declared.settings.get(&name) {
            Some(value) => read(&declared, &name, value),
            None => Err(format!("there is no setting {name}")),
        }
    });
    let theirs = Arc::clone(declared);
    engine.register_fn("%buffer-setting", move |cx: Context, name: String| {
        let own = cx.local_setting(&name)?;
        let declared = lock(&theirs);
        match own.as_ref().or_else(|| declared.settings.get(&name)) {
            Some(value) => read(&declared, &name, value),
            None => Err(format!("there is no setting {name}")),
        }
    });
}

/// A setting's value as Scheme reads it.
fn read(declared: &Declared, name: &str, value: &Setting) -> Result<SteelVal, String> {
    match value {
        &Setting::Bool(value) => Ok(SteelVal::BoolV(value)),
        &Setting::Integer(value) => isize::try_from(value)
            .map(SteelVal::IntV)
            .map_err(|_| format!("{name} is too large a number to read here")),
        Setting::Text(value) if declared.words.contains(name) => {
            Ok(SteelVal::SymbolV(value.as_str().into()))
        }
        Setting::Text(value) => Ok(SteelVal::StringV(value.as_str().into())),
    }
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

/// Refuses a value: as an error, or while a file is read as something to say after it.
fn refuse(declared: &mut Declared, why: String) -> Result<(), String> {
    match &mut declared.refused {
        Some(refused) => {
            refused.push(why);
            Ok(())
        }
        None => Err(why),
    }
}

/// Whether one of Vyne's settings takes this value of its kind.
fn takes(declared: &Declared, name: &str, value: &Setting) -> Result<(), String> {
    match (own(name), value) {
        (_, Setting::Text(style))
            if name == MATCHING_SETTING && declared.matching_styles.contains(style) =>
        {
            Ok(())
        }
        (Some(Takes::Words(words)), Setting::Text(word)) if !words.contains(&word.as_str()) => {
            let words: Vec<&str> = words.iter().copied().filter(|w| !w.is_empty()).collect();
            let words = words.join(", ");
            Err(format!("{name} takes one of {words}, not \"{word}\""))
        }
        (Some(&Takes::Range(least, most)), &Setting::Integer(number))
            if !(least..=most).contains(&number) =>
        {
            Err(format!("{name} takes {least} to {most}, not {number}"))
        }
        _ => Ok(()),
    }
}

/// What tells a setting's rule for some buffers from others, and which those are.
fn local(kind: String, value: String, name: String) -> Result<(LocalKey, BufferMatch), String> {
    if own(&name).is_some() && !LOCAL_NAMES.contains(&name.as_str()) {
        let those = LOCAL_NAMES.join(", ");
        return Err(format!(
            "{name} is the same in every buffer; those of Vyne's that can differ are {those}"
        ));
    }
    if !matches!(kind.as_str(), "name" | "mode" | "pattern" | "under") {
        return Err(format!(
            "a setting differs by buffer, mode, pattern or directory, not {kind}"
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
        // A word, such as 'relative, is kept as the string of its letters.
        SteelVal::StringV(value) | SteelVal::SymbolV(value) if value.len() <= TEXT => {
            Ok(Setting::Text(value.to_string()))
        }
        SteelVal::StringV(_) | SteelVal::SymbolV(_) => {
            Err(format!("{name} takes at most {TEXT} bytes"))
        }
        _ => Err(format!(
            "{name} takes true or false, a whole number or a string"
        )),
    }
}

/// A theme from faces written as lists: a name, then `"foreground"` or
/// `"background"` each followed by a colour, `"weight"` followed by a number, `"scale"` followed by a number from 1.0 to 3.0, and any
/// of `"bold"`, `"italic"`, `"underline"` and `"strikethrough"`; and `"family"`
/// followed by the name of a font family.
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
            "strikethrough" => face.strikethrough = true,
            "weight" => face.weight = Some(weight(name, parts.next())?),
            "scale" => face.scale = Some(scale(name, parts.next())?),
            "family" => face.family = Some(family(name, parts.next())?),
            other => return Err(format!("face {name} cannot have \"{other}\"")),
        }
    }
    Ok(face)
}

/// A font family's name.
fn family(face: &str, written: Option<String>) -> Result<String, String> {
    let written = written.unwrap_or_default();
    let named = !written.trim().is_empty() && !written.chars().any(char::is_control);
    (named && written.len() <= 200)
        .then(|| written.clone())
        .ok_or_else(|| format!("face {face} needs a font family, not \"{written}\""))
}

/// A weight written as a number from 100 to 900.
fn weight(face: &str, written: Option<String>) -> Result<u16, String> {
    let written = written.unwrap_or_default();
    let number = written.parse().ok();
    number
        .filter(|weight| (100..=900).contains(weight))
        .ok_or_else(|| format!("face {face} needs a weight from 100 to 900, not \"{written}\""))
}

/// A scale written as a number from 1.0 to 3.0, kept in hundredths.
fn scale(face: &str, written: Option<String>) -> Result<u16, String> {
    let written = written.unwrap_or_default();
    written
        .parse::<f32>()
        .ok()
        .filter(|scale| (1.0..=3.0).contains(scale))
        .map(|scale| (scale * 100.0).round() as u16)
        .ok_or_else(|| format!("face {face} needs a scale from 1.0 to 3.0, not \"{written}\""))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_shipped_says_what_it_takes() {
        let shipped = [include_str!("theme.scm"), include_str!("start.scm")]
            .into_iter()
            .flat_map(str::lines)
            .filter_map(|line| line.strip_prefix("(define-setting '"))
            .map(|rest| rest.split(' ').next().unwrap_or_default());
        let mut count = 0;
        for name in shipped {
            assert!(own(name).is_some(), "{name} is missing from OWN");
            count += 1;
        }
        assert_eq!(count, OWN.len());
    }
}
