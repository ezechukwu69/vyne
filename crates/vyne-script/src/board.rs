//! The board's screens (M56) ask the board's engine through `%board-call`: a tool of the user's
//! (`board.` only, never an agent's or the master's), its arguments as a hash, and its answer
//! as Scheme data. The server sets the call; a test sets one over an engine of its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

use serde_json::{Map, Number, Value};
use steel::rvals::{IntoSteelVal, SteelVal};

type Call = Arc<dyn Fn(&str, Value) -> Result<Value, String> + Send + Sync>;

static CALL: RwLock<Option<Call>> = RwLock::new(None);
/// The mode line's count: masters and workers running, and what needs the user.
static SUMMARY: Mutex<[i64; 3]> = Mutex::new([0; 3]);
/// The goal a `vyne://board` link or `vyne board` asked for, until `board-open-link` takes it.
static LINK: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Sets the mode line's count, which the server's watcher keeps (`vyne-server`'s board.rs).
pub fn set_board_summary(masters: i64, workers: i64, need_you: i64) {
    *SUMMARY.lock().unwrap_or_else(|poison| poison.into_inner()) = [masters, workers, need_you];
}

/// The mode line's count: masters, workers and what needs the user.
pub(crate) fn board_summary() -> Vec<isize> {
    SUMMARY
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .iter()
        .map(|n| *n as isize)
        .collect()
}

/// The name the board gives a goal of this title.
pub(crate) fn board_slug(title: String) -> String {
    board_core::slug_of(&title)
}

/// Keeps what a link asked for: a project (its folder or its folder's name) and a goal, either
/// empty. The goal's project is found among the board's goals, and is empty if none matches.
///
/// shortcut: the board is read on the caller's thread, the server's; it is a read of a store
/// in this process, and a link is followed seldom.
pub fn set_board_link(project: String, goal: String) {
    let call = CALL
        .read()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone();
    let project = match call {
        Some(call) if !goal.is_empty() => call("board.goals", Value::Object(Default::default()))
            .ok()
            .and_then(|goals| linked(&goals, &project, &goal))
            .unwrap_or_default(),
        _ => project,
    };
    *LINK.lock().unwrap_or_else(|poison| poison.into_inner()) = Some((project, goal));
}

/// The project of the goal a link names, among the board's goals: the link's project is
/// the folder, its name, or empty for any.
fn linked(goals: &Value, project: &str, goal: &str) -> Option<String> {
    let folder = |path: &str| {
        Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    goals["goals"]
        .as_array()?
        .iter()
        .filter(|one| one["goal"] == goal)
        .filter_map(|one| one["project"].as_str())
        .find(|path| {
            project.is_empty()
                || *path == project
                || folder(path).is_some_and(|name| name == project.to_lowercase())
        })
        .map(str::to_owned)
}

/// What the last link asked for, once: a list of the project and the goal, or #f.
pub(crate) fn board_link_take() -> SteelVal {
    match LINK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .take()
    {
        Some((project, goal)) => SteelVal::ListV(
            vec![
                SteelVal::StringV(project.into()),
                SteelVal::StringV(goal.into()),
            ]
            .into(),
        ),
        None => SteelVal::BoolV(false),
    }
}

/// Sets what `%board-call` asks, over any set before.
pub fn set_board_call(call: impl Fn(&str, Value) -> Result<Value, String> + Send + Sync + 'static) {
    *CALL.write().unwrap_or_else(|poison| poison.into_inner()) = Some(Arc::new(call));
}

/// Calls one of the user's board tools and returns its answer as JSON text, which a task
/// hands to its command as it hands any string, for `board_read` there. It waits on the engine,
/// which may be merging a branch, so it is an error outside a task.
pub(crate) fn board_call(tool: String, args: HashMap<String, SteelVal>) -> Result<String, String> {
    if !tool.starts_with("board.") {
        return Err(format!("{tool} is not one of the user's board tools"));
    }
    if !crate::tasks::on_task() {
        return Err("%board-call waits on the board: call it in a task".to_owned());
    }
    let call = CALL
        .read()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
        .ok_or("the board is not running in this editor")?;
    let args = args
        .into_iter()
        .map(|(key, value)| Ok((key, to_json(&value)?)))
        .collect::<Result<Map<_, _>, String>>()?;
    Ok(call(&tool, Value::Object(args))?.to_string())
}

/// A board answer's JSON text as Scheme data.
pub(crate) fn board_read(text: String) -> Result<SteelVal, String> {
    to_scheme(serde_json::from_str(&text).map_err(|error| error.to_string())?)
}

/// Scheme data as JSON: strings, numbers, booleans, lists and hashes with string keys. `'null`
/// is JSON's null.
fn to_json(value: &SteelVal) -> Result<Value, String> {
    Ok(match value {
        SteelVal::StringV(text) => Value::String(text.to_string()),
        SteelVal::IntV(n) => Value::from(*n as i64),
        SteelVal::NumV(n) => Number::from_f64(*n).map_or(Value::Null, Value::Number),
        SteelVal::BoolV(yes) => Value::Bool(*yes),
        SteelVal::SymbolV(name) if name.as_str() == "null" => Value::Null,
        SteelVal::SymbolV(name) => Value::String(name.to_string()),
        SteelVal::ListV(items) => {
            Value::Array(items.iter().map(to_json).collect::<Result<_, _>>()?)
        }
        SteelVal::VectorV(items) => {
            Value::Array(items.iter().map(to_json).collect::<Result<_, _>>()?)
        }
        SteelVal::HashMapV(map) => Value::Object(
            map.iter()
                .map(|(key, value)| match key {
                    SteelVal::StringV(key) => Ok((key.to_string(), to_json(value)?)),
                    SteelVal::SymbolV(key) => Ok((key.to_string(), to_json(value)?)),
                    _ => Err("a board call's hash has strings for keys".to_owned()),
                })
                .collect::<Result<_, String>>()?,
        ),
        other => return Err(format!("a board call cannot send {other}")),
    })
}

/// JSON as Scheme data: an object is a hash with string keys, an array a list, and null `#f`.
fn to_scheme(value: Value) -> Result<SteelVal, String> {
    Ok(match value {
        Value::Null => SteelVal::BoolV(false),
        Value::Bool(yes) => SteelVal::BoolV(yes),
        Value::Number(n) => match n.as_i64() {
            Some(n) => SteelVal::IntV(n as isize),
            None => SteelVal::NumV(n.as_f64().unwrap_or_default()),
        },
        Value::String(text) => SteelVal::StringV(text.into()),
        Value::Array(items) => SteelVal::ListV(
            items
                .into_iter()
                .map(to_scheme)
                .collect::<Result<Vec<_>, _>>()?
                .into(),
        ),
        Value::Object(map) => map
            .into_iter()
            .map(|(key, value)| Ok((key, to_scheme(value)?)))
            .collect::<Result<HashMap<String, SteelVal>, String>>()?
            .into_steelval()
            .map_err(|error| error.to_string())?,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_link_finds_its_goal_by_the_folder_or_its_name() {
        let goals = serde_json::json!({"goals": [
            {"project": "/w/shop", "goal": "restore"},
            {"project": "/w/Tools", "goal": "restore"},
        ]});
        let found = |project: &str| linked(&goals, project, "restore");
        assert_eq!(found("/w/Tools").as_deref(), Some("/w/Tools"));
        assert_eq!(found("tools").as_deref(), Some("/w/Tools"));
        assert_eq!(found("").as_deref(), Some("/w/shop"));
        assert_eq!(found("other"), None);
        assert_eq!(linked(&goals, "shop", "gone"), None);
    }

    #[test]
    fn json_goes_to_scheme_and_back_and_only_the_users_tools_are_called() {
        let value = json!({"goals": [{"goal": "auth", "nodes": 2, "ratio": 0.5, "done": true,
                                      "master": null}]});
        let scheme = to_scheme(value).unwrap();
        let mut back = to_json(&scheme).unwrap();
        // null comes back as #f, which is false.
        back["goals"][0]["master"] = Value::Null;
        assert_eq!(
            back,
            json!({"goals": [{"goal": "auth", "nodes": 2, "ratio": 0.5, "done": true,
                              "master": null}]})
        );
        let refused = board_call("swarm_state".to_owned(), HashMap::new()).unwrap_err();
        assert!(refused.contains("not one of the user's"), "{refused}");
        let outside = board_call("board.goals".to_owned(), HashMap::new()).unwrap_err();
        assert!(outside.contains("in a task"), "{outside}");
    }
}
