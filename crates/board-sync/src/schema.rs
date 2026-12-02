//! The part of JSON Schema that the orchestrator's schemas use, checked by hand so that no
//! validator crate comes in: `type` (object, array, string, integer, number, boolean),
//! `enum`, `required`, `properties`, `additionalProperties: false`, `items`, `minLength`,
//! `maxLength`, `minItems`, `maxItems`, `minimum` and `maximum`. Any other keyword is
//! ignored, so a schema must not rely on one. The message names the path of what is wrong,
//! as an agent can act on it.

use serde_json::Value;

/// Whether `value` fits `schema`; the error says where it does not.
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    check(schema, value, "$")
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn limit(schema: &Value, key: &str) -> Option<i64> {
    schema.get(key).and_then(Value::as_i64)
}

fn check(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    if let Some(wanted) = schema.get("type").and_then(Value::as_str) {
        let found = kind(value);
        // An integer is a number too.
        if wanted != found && !(wanted == "number" && found == "integer") {
            return Err(format!("{path}: expected {wanted}, found {found}"));
        }
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(value)
    {
        return Err(format!(
            "{path}: not one of {}",
            Value::Array(options.clone())
        ));
    }
    match value {
        Value::String(text) => {
            let length = i64::try_from(text.chars().count()).unwrap_or(i64::MAX);
            if limit(schema, "minLength").is_some_and(|least| length < least) {
                return Err(format!(
                    "{path}: shorter than {} characters",
                    limit(schema, "minLength").unwrap_or(0)
                ));
            }
            if limit(schema, "maxLength").is_some_and(|most| length > most) {
                return Err(format!(
                    "{path}: longer than {} characters",
                    limit(schema, "maxLength").unwrap_or(0)
                ));
            }
        }
        Value::Number(number) => {
            let at = number.as_f64().unwrap_or(f64::NAN);
            if schema
                .get("minimum")
                .and_then(Value::as_f64)
                .is_some_and(|least| at < least)
            {
                return Err(format!("{path}: below the minimum"));
            }
            if schema
                .get("maximum")
                .and_then(Value::as_f64)
                .is_some_and(|most| at > most)
            {
                return Err(format!("{path}: above the maximum"));
            }
        }
        Value::Array(items) => {
            let count = i64::try_from(items.len()).unwrap_or(i64::MAX);
            if limit(schema, "minItems").is_some_and(|least| count < least) {
                return Err(format!(
                    "{path}: fewer than {} items",
                    limit(schema, "minItems").unwrap_or(0)
                ));
            }
            if limit(schema, "maxItems").is_some_and(|most| count > most) {
                return Err(format!(
                    "{path}: more than {} items",
                    limit(schema, "maxItems").unwrap_or(0)
                ));
            }
            if let Some(each) = schema.get("items") {
                for (at, item) in items.iter().enumerate() {
                    check(each, item, &format!("{path}[{at}]"))?;
                }
            }
        }
        Value::Object(fields) => {
            if let Some(required) = schema.get("required").and_then(Value::as_array) {
                for name in required.iter().filter_map(Value::as_str) {
                    if !fields.contains_key(name) {
                        return Err(format!("{path}: missing {name}"));
                    }
                }
            }
            let known = schema.get("properties").and_then(Value::as_object);
            for (name, field) in fields {
                match known.and_then(|known| known.get(name)) {
                    Some(inner) => check(inner, field, &format!("{path}.{name}"))?,
                    None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                        return Err(format!("{path}: unexpected field {name}"));
                    }
                    None => {}
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_core::{assign_schema, group_schema, plan_schema, rule_schema};
    use serde_json::json;

    fn plan() -> Value {
        json!({ "title": "T", "items": [{ "title": "one" }] })
    }

    fn assign() -> Value {
        json!({ "card_id": 3, "agent": "a", "reason": "r", "confidence": 80 })
    }

    fn rule() -> Value {
        json!({ "name": "n", "allow": [{ "agent": "a" }], "evidence": "e" })
    }

    fn group() -> Value {
        json!({ "groups": [{ "name": "g", "items": [{ "fingerprint": "f", "class": "done" }] }] })
    }

    #[test]
    fn answers_are_accepted_or_refused_with_the_path_of_what_is_wrong() {
        let long = "x".repeat(201);
        let cases: Vec<(&str, Value, Value, Option<&str>)> = vec![
            ("a plan", plan_schema(), plan(), None),
            (
                "a plan with no items",
                plan_schema(),
                json!({"title": "T", "items": []}),
                Some("$.items: fewer than 1"),
            ),
            (
                "a plan with no title",
                plan_schema(),
                json!({"items": [{"title": "a"}]}),
                Some("missing title"),
            ),
            (
                "a long title",
                plan_schema(),
                json!({"title": long, "items": [{"title": "a"}]}),
                Some("$.title: longer"),
            ),
            (
                "an item of the wrong type",
                plan_schema(),
                json!({"title": "T", "items": ["a"]}),
                Some("$.items[0]: expected object"),
            ),
            (
                "an unknown field",
                plan_schema(),
                json!({"title": "T", "items": [{"title": "a"}], "x": 1}),
                Some("unexpected field x"),
            ),
            (
                "not an object",
                plan_schema(),
                json!([1]),
                Some("expected object"),
            ),
            ("an assignment", assign_schema(), assign(), None),
            (
                "a fractional confidence",
                assign_schema(),
                json!({"card_id": 3, "agent": "a", "reason": "r", "confidence": 80.5}),
                Some("expected integer"),
            ),
            (
                "a confidence over 100",
                assign_schema(),
                json!({"card_id": 3, "agent": "a", "reason": "r", "confidence": 101}),
                Some("above the maximum"),
            ),
            (
                "a negative confidence",
                assign_schema(),
                json!({"card_id": 3, "agent": "a", "reason": "r", "confidence": -1}),
                Some("below the minimum"),
            ),
            (
                "a card id as text",
                assign_schema(),
                json!({"card_id": "3", "agent": "a", "reason": "r", "confidence": 1}),
                Some("$.card_id: expected integer"),
            ),
            (
                "no reason",
                assign_schema(),
                json!({"card_id": 3, "agent": "a", "confidence": 1}),
                Some("missing reason"),
            ),
            (
                "too many alternatives",
                assign_schema(),
                json!({"card_id": 3, "agent": "a", "reason": "r", "confidence": 1, "alternatives": vec![json!({"agent": "b"}); 6]}),
                Some("more than 5"),
            ),
            ("a rule", rule_schema(), rule(), None),
            (
                "a rule of an unknown stage",
                rule_schema(),
                json!({"name": "n", "stage": "ship", "allow": [{"agent": "a"}], "evidence": "e"}),
                Some("$.stage: not one of"),
            ),
            (
                "a rule that allows nobody",
                rule_schema(),
                json!({"name": "n", "allow": [], "evidence": "e"}),
                Some("fewer than 1"),
            ),
            (
                "a rule that says it is active",
                rule_schema(),
                json!({"name": "n", "status": "active", "allow": [{"agent": "a"}], "evidence": "e"}),
                Some("unexpected field status"),
            ),
            ("a grouping", group_schema(), group(), None),
            (
                "a grouping of an unknown class",
                group_schema(),
                json!({"groups": [{"name": "g", "items": [{"fingerprint": "f", "class": "maybe"}]}]}),
                Some("not one of"),
            ),
        ];
        for (what, schema, value, wrong) in cases {
            let found = validate(&schema, &value);
            match wrong {
                None => assert_eq!(found, Ok(()), "{what}"),
                Some(part) => {
                    let message = found.expect_err(what);
                    assert!(message.contains(part), "{what}: {message}");
                }
            }
        }
    }
}
