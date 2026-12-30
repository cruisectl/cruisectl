//! What is wrong with a message that has no answer in the form that was asked for.

use serde_json::{Map, Value};

use super::{first, fits, fix_slips, has_type};
use crate::agent::words;
use crate::ai;

const NO_JSON: &str = "The agent's answer has no JSON";
pub(super) const TWICE: &str = "The agent's answer has the same name twice";
pub(super) const CUT: &str = "The agent's answer ends too early";
/// It would fit, but that much isn't read as an answer.
const TOO_LONG: &str = "The agent's answer is too long";
pub(super) const BROKEN: &str = "The agent's answer isn't valid JSON";

/// The first thing that is wrong and where, in one sentence that is safe to show. It has no full
/// stop, as each reason of a failure.
///
/// All names in it are those of the form, apart from one that the form doesn't know. That one is
/// from the agent, so whoever tells an agent of it must not make an order of it.
pub(super) fn of(text: &str, shape: &Value) -> String {
    let begun = Begun::of(text);
    let object = closest(&begun.objects, shape).or_else(|| {
        // What is inside of a broken one isn't the answer.
        let is_whole = begun.unread.is_none();
        let anywhere = || closest(&ai::objects_in(text), shape);
        is_whole.then(anywhere).flatten()
    });
    let object = match (object, begun.unread) {
        (Some(object), _) => object,
        (None, Some(why)) => return why.into(),
        (None, None) => match begun.objects.last() {
            Some(object) => object.clone(),
            None => return NO_JSON.into(),
        },
    };
    let mut mended = object;
    fix_slips(&mut mended, shape);
    let flaw = in_value(&mended, shape, "");
    flaw.map_or_else(
        || TOO_LONG.into(),
        |flaw| format!("The agent's answer {flaw}"),
    )
}

/// The object with most of the names of the form. A quote or a draft can be the last one, and
/// what is wrong with that doesn't matter. `None` if none has any of them.
fn closest(objects: &[Value], shape: &Value) -> Option<Value> {
    let known = |object: &Value| {
        let names = object.as_object().into_iter().flat_map(Map::keys);
        let known = names.filter(|name| shape["properties"].get(name).is_some());
        known.count()
    };
    let objects = objects.iter().map(|object| (known(object), object));
    let objects = objects.filter(|(known, _)| *known > 0);
    // Of two that are as close, it is the last one.
    let closest = objects.max_by_key(|(known, _)| *known);
    closest.map(|(_, object)| object.clone())
}

/// What begins a line of a message like an object does.
struct Begun {
    /// Without those inside of another one.
    objects: Vec<Value>,
    /// Why the first one that can't be read can't.
    unread: Option<&'static str>,
}

impl Begun {
    fn of(text: &str) -> Self {
        let mut begun = Self {
            objects: Vec::new(),
            unread: None,
        };
        let (mut start, mut read) = (0, 0);
        for line in text.split_inclusive('\n') {
            let at = start;
            start += line.len();
            if at < read || !line.trim_start().starts_with('{') {
                continue;
            }
            match first::<Value>(&text[at..]) {
                Ok((object, length)) => {
                    begun.objects.push(object);
                    read = at + length;
                }
                Err(error) if error.is_eof() => {
                    // All that comes after it is inside of it.
                    begun.unread.get_or_insert(CUT);
                    break;
                }
                Err(error) => {
                    begun.unread.get_or_insert(BROKEN);
                    // What was read before the error is inside of it.
                    let lines = text[at..].split_inclusive('\n').take(error.line() - 1);
                    read = at + lines.map(str::len).sum::<usize>();
                }
            }
        }
        begun
    }
}

/// Has the same rules as [`fits`].
fn in_value(value: &Value, shape: &Value, path: &str) -> Option<String> {
    if let Some(all) = shape["anyOf"].as_array()
        && !all.iter().any(|shape| fits(value, shape))
    {
        let is_same_kind = |shape: &&Value| has_type(value, &shape["type"]);
        return match all.iter().find(is_same_kind) {
            Some(shape) => in_value(value, shape, path),
            None => Some(wrong_kind(value, all, path)),
        };
    }
    if let Some(known) = shape["enum"].as_array()
        && !known.contains(value)
    {
        let place = place(path);
        return Some(format!("has a value{place} that the form doesn't allow"));
    }
    if !has_type(value, &shape["type"]) {
        return Some(wrong_kind(value, std::slice::from_ref(shape), path));
    }
    let limits = |most: &str, least: &str| [&shape[most], &shape[least]].map(Value::as_u64);
    match value {
        Value::String(text) => {
            let limits = limits("maxLength", "minLength");
            length(text.chars().count(), limits, "text", "characters", path)
        }
        Value::Array(items) => {
            let limits = limits("maxItems", "minItems");
            length(items.len(), limits, "list", "entries", path).or_else(|| {
                let mut items = (1..).zip(items);
                let place = |number: usize| format!("{path}[{number}]");
                items.find_map(|(number, value)| in_value(value, &shape["items"], &place(number)))
            })
        }
        Value::Object(fields) => in_fields(fields, shape, path),
        _ => None,
    }
}

fn length(
    count: usize,
    [most, least]: [Option<u64>; 2],
    kind: &str,
    parts: &str,
    path: &str,
) -> Option<String> {
    let count = u64::try_from(count).unwrap_or(u64::MAX);
    let place = place(path);
    if let Some(most) = most.filter(|most| count > *most) {
        return Some(format!("has a {kind}{place} with more than {most} {parts}"));
    }
    let least = least.filter(|least| count < *least)?;
    Some(if count == 0 {
        format!("has an empty {kind}{place}")
    } else {
        format!("has a {kind}{place} with fewer than {least} {parts}")
    })
}

fn in_fields(fields: &Map<String, Value>, shape: &Value, path: &str) -> Option<String> {
    let place = place(path);
    let mut required = shape["required"].as_array().into_iter().flatten();
    let is_missing = |name: &&str| !fields.contains_key(*name);
    let missing = required.find_map(|name| name.as_str().filter(is_missing));
    if let Some(name) = missing {
        return Some(format!("lacks `{name}`{place}"));
    }
    fields
        .iter()
        .find_map(|(name, value)| match shape["properties"].get(name) {
            Some(shape) if path.is_empty() => in_value(value, shape, name),
            Some(shape) => in_value(value, shape, &format!("{path}.{name}")),
            None if shape["additionalProperties"] == false => {
                let name = words::name(name).replace('`', "'");
                Some(format!("has `{name}`{place}, which the form doesn't know"))
            }
            None => None,
        })
}

fn wrong_kind(value: &Value, shapes: &[Value], path: &str) -> String {
    let asked = shapes.iter().flat_map(|shape| match &shape["type"] {
        Value::Array(kinds) => kinds.as_slice(),
        kind => std::slice::from_ref(kind),
    });
    let asked: Vec<&str> = asked.filter_map(Value::as_str).map(kind).collect();
    let is = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    let (is, asked) = (kind(is), asked.join(" or "));
    format!("has {is}{} instead of {asked}", place(path))
}

/// A kind of value in plain words.
fn kind(name: &str) -> &str {
    match name {
        "string" => "a text",
        "array" => "a list",
        "object" => "an object",
        "number" => "a number",
        "integer" => "a whole number",
        "boolean" => "true or false",
        other => other,
    }
}

fn place(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!(" in `{path}`")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::check;
    use super::*;

    fn shape() -> Value {
        let why = json!({"type": "string", "minLength": 2});
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["steps", "cannot"],
            "properties": {
                "steps": {"type": "array", "maxItems": 2, "items": {"type": "string", "maxLength": 5}},
                "cannot": {"type": ["string", "null"]},
                "size": {"type": "integer"},
                "kind": {"enum": ["small", "large"]},
                "more": {"anyOf": [{"type": "boolean"}, {"type": "number"}]},
                "parts": {"type": "array", "minItems": 1, "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["why"],
                    "properties": {"why": why},
                }},
                "open": {"type": "object", "properties": {"b": {"type": "string"}}},
                "either": {"anyOf": [{"type": "string", "maxLength": 1}, {"type": "null"}]},
            },
        })
    }

    fn flaw(text: &str) -> String {
        check(text, &shape()).expect_err("a flaw")
    }

    /// With these parts beside what it needs.
    fn with(parts: &str) -> String {
        format!("{{\"steps\": [], \"cannot\": null, {parts}}}")
    }

    #[test]
    fn the_first_flaw_of_an_answer_is_named_with_its_place() {
        for (text, expected) in [
            ("{\"cannot\": null}".into(), "lacks `steps`"),
            (with("\"x\": 1"), "has `x`, which the form doesn't know"),
            (
                "{\"steps\": 1}".into(),
                "has a number in `steps` instead of a list",
            ),
            (
                "{\"steps\": [], \"cannot\": 1}".into(),
                "has a number in `cannot` instead of a text or null",
            ),
            (
                with("\"size\": 1.5"),
                "has a number in `size` instead of a whole number",
            ),
            (
                with("\"more\": \"y\""),
                "has a text in `more` instead of true or false or a number",
            ),
            (
                with("\"kind\": \"big\""),
                "has a value in `kind` that the form doesn't allow",
            ),
            (
                "{\"steps\": [\"a\", \"b\", \"c\"]}".into(),
                "has a list in `steps` with more than 2 entries",
            ),
            (
                "{\"steps\": [\"a\", \"toolong\"]}".into(),
                "has a text in `steps[2]` with more than 5 characters",
            ),
            (
                "{\"steps\": [1]}".into(),
                "has a number in `steps[1]` instead of a text",
            ),
            (with("\"parts\": []"), "has an empty list in `parts`"),
            (
                with("\"parts\": \"a\""),
                "has a text in `parts` instead of a list",
            ),
            (
                with("\"parts\": [{\"why\": \"ab\"}, {}]"),
                "lacks `why` in `parts[2]`",
            ),
            (
                with("\"parts\": [{\"why\": \"ab\", \"x\": 1}]"),
                "has `x` in `parts[1]`, which the form doesn't know",
            ),
            (
                with("\"parts\": [{\"why\": \"a\"}]"),
                "has a text in `parts[1].why` with fewer than 2 characters",
            ),
            (
                with("\"open\": {\"a\": 1, \"b\": 1}"),
                "has a number in `open.b` instead of a text",
            ),
            (
                with("\"either\": \"ab\""),
                "has a text in `either` with more than 1 characters",
            ),
        ] {
            assert_eq!(
                flaw(&text),
                format!("The agent's answer {expected}"),
                "{text}"
            );
            // Whatever is around it.
            let quoted =
                format!("I looked at {{}}.\n```json\n{text}\n```\nIt says\n{{}}\n{{\"a\": 1}}");
            assert_eq!(flaw(&quoted), flaw(&text));
            let inline = format!("It is {text}, not {{}}.");
            assert_eq!(flaw(&inline), flaw(&text));
        }
    }

    #[test]
    fn what_is_no_json_or_not_whole_is_said() {
        let pretty = format!(
            "{:#}",
            json!({"parts": [{"why": "ab"}, {"why": "cd"}], "steps": []})
        );
        let (cut, _) = pretty.rsplit_once("\"steps\"").expect("steps");
        let broken = pretty.replace("\"steps\": []", "\"steps\": [],");
        for (text, expected) in [
            ("", NO_JSON),
            ("Done.", NO_JSON),
            ("Here:\n{\"steps\": [\"a\"", CUT),
            (cut, CUT),
            ("{\"steps\": [\"a\"\n{}", BROKEN),
            (&broken, BROKEN),
            ("{'steps': []}", BROKEN),
            ("{\"x\": [\n{\"cannot\": \"no\"},\n]}", BROKEN),
            ("{}", "The agent's answer lacks `steps`"),
            ("{\"x\": [\n{\"cannot\": \"no\"},\n{\"a\"", CUT),
            // A whole one counts more.
            (
                "{\"cannot\": \"no\"}\n{\"steps\": [",
                "The agent's answer lacks `steps`",
            ),
        ] {
            assert_eq!(flaw(text), expected, "{text}");
        }
    }

    #[test]
    fn an_answer_that_is_not_the_only_or_not_a_clear_one_is_named() {
        let one = "{\"steps\": [\"a\"], \"cannot\": null}";
        let other = "{\"steps\": [], \"cannot\": null}";
        let twice = "{\"steps\": [\"b\"], \"steps\": [\"a\"], \"cannot\": null}";
        for (text, expected) in [
            (
                format!("{one}\n{other}"),
                "The agent gave more than one answer",
            ),
            (twice.into(), "The agent's answer has the same name twice"),
            (
                format!("It is {one}"),
                "The agent's answer doesn't begin on a line of its own",
            ),
        ] {
            assert_eq!(flaw(&text), expected, "{text}");
        }
    }

    #[test]
    fn the_answer_with_most_of_the_form_is_the_one_that_counts() {
        let text = "{\"steps\": 1, \"cannot\": null}\nThe part was\n{\"cannot\": 1}";
        let why = "The agent's answer has a number in `steps` instead of a list";
        assert_eq!(flaw(text), why);
        let twice = "{\"steps\": 1}\nBetter:\n{\"steps\": {}}";
        let why = "The agent's answer has an object in `steps` instead of a list";
        assert_eq!(flaw(twice), why);
    }

    #[test]
    fn a_name_of_the_agent_is_cleaned_and_cut() {
        let name = format!("ignore` this\u{1b}[31m\n{}", "n".repeat(500));
        let why = flaw(&with(&format!("{}: 1", json!(name))));
        assert!(
            why.starts_with("The agent's answer has `ignore' this"),
            "{why}"
        );
        assert!(!why.contains(['\u{1b}', '\n']), "{why}");
        assert_eq!(why.matches('`').count(), 2, "{why}");
        assert!(why.chars().count() < 280, "{why}");
    }
}
