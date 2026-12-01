//! Scheme values to the core's surface types. A tree is built in Scheme by the
//! constructors of `ui.scm` as `("%node" kind attributes children)`, where attributes
//! are lists of a name and a value; this reads it, checking what the core cannot.

use std::collections::BTreeMap;

use steel::rvals::SteelVal;
use vyne_core::ui::{UiData, UiNode};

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
        _ => Err(format!("{value} cannot be kept: use flags, whole numbers, text, lists and tables")),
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
    let bad = || "an element is made by text, column, row, framed, spacer, separator or canvas".to_owned();
    let SteelVal::ListV(parts) = value else {
        return Err(bad());
    };
    let parts: Vec<&SteelVal> = parts.iter().collect();
    let [SteelVal::StringV(mark), SteelVal::StringV(kind), SteelVal::ListV(attributes), SteelVal::ListV(children)] =
        parts[..]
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
