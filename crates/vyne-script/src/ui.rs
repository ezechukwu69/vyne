//! Scheme values to the core's surface types. A tree is built in Scheme by the
//! constructors of `ui.scm` as `("%node" kind attributes children)`, where attributes
//! are lists of a name and a value; this reads it, checking what the core cannot.

use std::collections::BTreeMap;

use steel::rvals::SteelVal;
use vyne_core::ui::{Row, UiData, UiNode};

/// How deep a value may nest before it is refused, so that a cyclic one ends.
const DEPTH: usize = 40;

/// A Scheme value as data: flags, whole numbers, text (a symbol is the text of its
/// letters), lists and tables with text for keys.
pub(crate) fn data(value: &SteelVal) -> Result<UiData, String> {
    read(value, 0)
}

fn read(value: &SteelVal, depth: usize) -> Result<UiData, String> {
    if depth > DEPTH {
        return Err(format!("a value nests at most {DEPTH} deep"));
    }
    match value {
        SteelVal::BoolV(on) => Ok(UiData::Bool(*on)),
        SteelVal::IntV(n) => Ok(UiData::Integer(*n as i64)),
        SteelVal::StringV(text) => Ok(UiData::Text(text.to_string())),
        SteelVal::SymbolV(text) => Ok(UiData::Text(text.to_string())),
        SteelVal::ListV(list) => list
            .iter()
            .map(|item| read(item, depth + 1))
            .collect::<Result<_, _>>()
            .map(UiData::List),
        SteelVal::HashMapV(map) => {
            let mut pairs = Vec::new();
            for (key, item) in map.iter() {
                let (SteelVal::StringV(_) | SteelVal::SymbolV(_)) = key else {
                    return Err("a table in state has text or symbols for keys".to_owned());
                };
                let UiData::Text(key) = read(key, depth + 1)? else {
                    unreachable!("text reads as text")
                };
                pairs.push((key, read(item, depth + 1)?));
            }
            // A table has no order, so that its state compares equal.
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(UiData::Map(pairs))
        }
        _ => Err(format!(
            "{value} cannot be kept: use flags, whole numbers, text, lists and tables"
        )),
    }
}

/// A tree made by the constructors of `ui.scm`.
pub(crate) fn tree(value: &SteelVal) -> Result<UiNode, String> {
    node(value, 1)
}

fn node(value: &SteelVal, depth: usize) -> Result<UiNode, String> {
    // The core counts levels too; this only keeps a cycle from running on.
    if depth > vyne_core::ui::MAX_DEPTH {
        return Err(format!(
            "a surface nests at most {} elements deep",
            vyne_core::ui::MAX_DEPTH
        ));
    }
    let bad = || {
        "an element is made by text, column, row, framed, spacer, separator, canvas or image"
            .to_owned()
    };
    let SteelVal::ListV(parts) = value else {
        return Err(bad());
    };
    let parts: Vec<&SteelVal> = parts.iter().collect();
    let [
        SteelVal::StringV(mark),
        SteelVal::StringV(kind),
        SteelVal::ListV(attributes),
        SteelVal::ListV(children),
    ] = parts[..]
    else {
        return Err(bad());
    };
    if mark.as_str() != "%node" {
        return Err(bad());
    }
    let mut read_attributes = BTreeMap::new();
    for pair in attributes.iter() {
        let SteelVal::ListV(pair) = pair else {
            return Err(format!("an attribute of {kind} is a name and a value"));
        };
        let pair: Vec<&SteelVal> = pair.iter().collect();
        let [SteelVal::StringV(name), item] = pair[..] else {
            return Err(format!("an attribute of {kind} is a name and a value"));
        };
        read_attributes.insert(name.to_string(), read(item, 1)?);
    }
    let children = children
        .iter()
        .map(|child| node(child, depth + 1))
        .collect::<Result<_, _>>()?;
    Ok(UiNode {
        kind: kind.to_string(),
        attributes: read_attributes,
        children,
    })
}

/// Text in the faces it asks for: a string, or a list of spans, each a list of a string
/// and the name of a face, if it has one.
pub(crate) fn spans(value: &SteelVal) -> Result<Vec<(String, String)>, String> {
    let wrong = |value: &SteelVal| format!("{value} is not text, or a list of text and faces");
    let span = |value: &SteelVal| {
        let SteelVal::ListV(span) = value else {
            return Err(wrong(value));
        };
        let mut parts = span.iter();
        let text = match parts.next() {
            Some(SteelVal::StringV(text)) => text.to_string(),
            _ => return Err(wrong(value)),
        };
        let face = match parts.next() {
            Some(SteelVal::StringV(face) | SteelVal::SymbolV(face)) => face.to_string(),
            None => String::new(),
            Some(_) => return Err(wrong(value)),
        };
        Ok((text, face))
    };
    match value {
        SteelVal::StringV(text) => Ok(vec![(text.to_string(), String::new())]),
        SteelVal::ListV(spans) => spans.iter().map(span).collect(),
        other => Err(wrong(other)),
    }
}

/// Rows of a model, each a list of a key, the key of its parent (empty for none), the
/// text, an icon, whether it has children and a face (all but the first three optional), then the other cells of a table's row,
/// each text or a list of its text and its face.
pub(crate) fn rows(value: &SteelVal) -> Result<Vec<Row>, String> {
    let SteelVal::ListV(list) = value else {
        return Err("rows are a list of rows".to_owned());
    };
    let text = |value: Option<&SteelVal>| match value {
        Some(SteelVal::StringV(text)) => Ok(text.to_string()),
        Some(SteelVal::SymbolV(text)) => Ok(text.to_string()),
        None => Ok(String::new()),
        Some(other) => Err(format!("{other} is not text")),
    };
    // A cell: its text, and the face it asks for, if it is a list of the two; or a list of
    // such pairs, which is several spans in their own faces (the text is theirs joined).
    let cell = |value: &SteelVal| match value {
        SteelVal::ListV(spans)
            if spans
                .iter()
                .next()
                .is_some_and(|one| matches!(one, SteelVal::ListV(_))) =>
        {
            let spans = spans
                .iter()
                .map(|span| match span {
                    SteelVal::ListV(pair) if pair.len() == 2 => {
                        Ok((text(pair.iter().next())?, text(pair.iter().nth(1))?))
                    }
                    other => Err(format!("{other} is not a span: a list of text and a face")),
                })
                .collect::<Result<Vec<_>, String>>()?;
            let joined: String = spans.iter().map(|(text, _)| text.as_str()).collect();
            let face = spans
                .first()
                .map(|(_, face)| face.clone())
                .unwrap_or_default();
            Ok((joined, face, spans))
        }
        SteelVal::ListV(pair) if pair.len() == 2 => Ok((
            text(pair.iter().next())?,
            text(pair.iter().nth(1))?,
            Vec::new(),
        )),
        other => Ok((text(Some(other))?, String::new(), Vec::new())),
    };
    list.iter()
        .map(|row| {
            let SteelVal::ListV(parts) = row else {
                return Err("a row is a list: key parent text icon children face".to_owned());
            };
            let parts: Vec<&SteelVal> = parts.iter().collect();
            if parts.len() < 3 {
                return Err("a row is a list: key parent text icon children face".to_owned());
            }
            let parent = text(parts.get(1).copied())?;
            let cells = parts
                .iter()
                .skip(6)
                .map(|one| cell(one))
                .collect::<Result<Vec<_>, String>>()?;
            Ok(Row {
                key: text(parts.first().copied())?,
                parent: (!parent.is_empty()).then_some(parent),
                text: text(parts.get(2).copied())?,
                icon: text(parts.get(3).copied())?,
                children: matches!(parts.get(4), Some(SteelVal::BoolV(true))),
                face: text(parts.get(5).copied())?,
                cell_faces: cells.iter().map(|(_, face, _)| face.clone()).collect(),
                cell_spans: cells.iter().map(|(_, _, spans)| spans.clone()).collect(),
                cells: cells.into_iter().map(|(text, ..)| text).collect(),
            })
        })
        .collect()
}

/// A list of keys.
pub(crate) fn keys(value: &SteelVal) -> Result<Vec<String>, String> {
    let SteelVal::ListV(list) = value else {
        return Err("keys are a list of text".to_owned());
    };
    list.iter()
        .map(|key| match key {
            SteelVal::StringV(text) => Ok(text.to_string()),
            SteelVal::SymbolV(text) => Ok(text.to_string()),
            other => Err(format!("{other} is not a key")),
        })
        .collect()
}
