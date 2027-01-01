//! Asks for an answer in a form, and finds it in what the agent said last. For programs that
//! can't check the form, or not each of ours.

mod again;
mod flaw;

use std::collections::HashSet;
use std::fmt;

use serde::de::{
    Deserialize, DeserializeOwned, Deserializer, Error, MapAccess, SeqAccess, Visitor,
};
use serde_json::{Map, Value, de::Deserializer as Stream};

use self::again::flaw_of_next;
use crate::agent::words::shown;
use crate::ai;
use crate::domain::must_say::is_marked;

/// For the task of the agent.
pub(super) fn ask_for(shape: &Value) -> String {
    format!(
        "# Answer\n\nYour last message has to be one JSON object that fits this JSON Schema, and \
         nothing else:\n{shape}"
    )
}

/// The JSON object in the text that has this form, safe to show.
///
/// Small slips of the form are mended first, see [`mend`]. Words may come before and after the
/// answer. An agent can also try out an answer first, or quote one, such as from a repo. So if
/// more than one object has the form, there is none, unless they are the same. The one has to
/// begin a line, and has no name twice: only the last of the two would be read, and nobody
/// would hear of the other one. It is none either if the agent answers once more after it and
/// that can't be read, see [`flaw_of_next`].
///
/// If there is none, it is the first thing that is wrong, in one sentence that is safe to show.
pub(super) fn check(text: &str, shape: &Value) -> Result<Value, String> {
    let mut fitting = ai::objects_in(text)
        .into_iter()
        .filter_map(|object| Some((mend(&object, shape)?, object)));
    let Some((answer, first)) = fitting.next() else {
        return Err(flaw::of(text, shape));
    };
    let mut raw = vec![first];
    for (other, object) in fitting {
        if other != answer {
            return Err("The agent gave more than one answer".into());
        }
        raw.push(object);
    }
    let end = last_end(text, &raw)?;
    match flaw_of_next(&text[end..], &answer, shape) {
        Some(flaw) => Err(flaw),
        None => Ok(shown(&answer)),
    }
}

/// The object with the form, if it has it after the slips that don't matter: a part that may be
/// `null` and is left out is `null`, unless the form marks it, see [`must_say`]. A single text
/// where a list of texts is asked for is a list of it.
fn mend(object: &Value, shape: &Value) -> Option<Value> {
    let mut mended = object.clone();
    fix_slips(&mut mended, shape);
    fits(&mended, shape).then_some(mended)
}

fn fix_slips(value: &mut Value, shape: &Value) {
    if let Some(branches) = shape["anyOf"].as_array() {
        let fitting = branches.iter().find_map(|branch| {
            let mut mended = value.clone();
            fix_slips(&mut mended, branch);
            fits(&mended, branch).then_some(mended)
        });
        if let Some(mended) = fitting {
            *value = mended;
        }
    }
    match value {
        Value::String(text) if is_list_of_texts(shape) => {
            *value = Value::Array(vec![Value::String(std::mem::take(text))]);
        }
        Value::Array(items) => {
            for item in items {
                fix_slips(item, &shape["items"]);
            }
        }
        Value::Object(fields) => {
            let required = shape["required"].as_array().into_iter().flatten();
            for name in required.filter_map(Value::as_str) {
                let part = &shape["properties"][name];
                if !fields.contains_key(name) && may_be_null(part) && !is_marked(part) {
                    fields.insert(name.into(), Value::Null);
                }
            }
            for (name, field) in fields {
                fix_slips(field, &shape["properties"][name.as_str()]);
            }
        }
        _ => {}
    }
}

fn may_be_null(shape: &Value) -> bool {
    has_type(&Value::Null, &shape["type"]) && !shape["type"].is_null()
}

fn is_list_of_texts(shape: &Value) -> bool {
    has_type(&Value::Array(vec![]), &shape["type"])
        && !has_type(&Value::String(String::new()), &shape["type"])
        && shape["items"]["type"] == "string"
}

/// Where the last of these objects ends in the text, if it begins a line there. Otherwise it is
/// what is wrong, also if one of them has a name twice.
fn last_end(text: &str, objects: &[Value]) -> Result<usize, &'static str> {
    let mut start = 0;
    let mut end = None;
    for line in text.split_inclusive('\n') {
        let (at, rest) = (start, &text[start..]);
        start += line.len();
        if !line.trim_start().starts_with('{') {
            continue;
        }
        let Ok((object, length)) = first::<Value>(rest) else {
            continue;
        };
        if objects.contains(&object) {
            first::<Unambiguous>(rest).map_err(|_| flaw::TWICE)?;
            end = Some(at + length);
        }
    }
    end.ok_or("The agent's answer doesn't begin on a line of its own")
}

/// What the text begins with, whatever comes after it, and how long that is.
fn first<T: DeserializeOwned>(text: &str) -> Result<(T, usize), serde_json::Error> {
    let mut values = Stream::from_str(text).into_iter();
    let value = values
        .next()
        .unwrap_or_else(|| Err(Error::custom("nothing")))?;
    Ok((value, values.byte_offset()))
}

/// The last message as a list of the parts of its answer, for somebody who reads it. The answer
/// can have another form than `shape`, which was asked for. `None` if there is no whole one, or
/// if nothing is in it.
pub(super) fn in_words(text: &str, shape: &Value) -> Option<String> {
    let mut names = HashSet::new();
    add_names(&mut names, shape);
    let text = text.trim_end();
    let inside = text.strip_suffix(FENCE);
    let body = inside.unwrap_or(text);
    let mut start = 0;
    for line in body.split_inclusive('\n') {
        let (before, rest) = body.split_at(start);
        start += line.len();
        // Of two parts with the same name, only one would be left.
        if !line.starts_with('{') || serde_json::from_str::<Unambiguous>(rest).is_err() {
            continue;
        }
        let Ok(Value::Object(parts)) = serde_json::from_str(rest) else {
            continue;
        };
        let before = before.trim_end();
        let before = if inside.is_some() {
            without_fence(before).trim_end()
        } else {
            before
        };
        let gap = if before.is_empty() { "" } else { "\n\n" };
        let mut list = String::new();
        list_parts(&mut list, &parts, &names, 0);
        return (!list.is_empty()).then(|| format!("{before}{gap}{}", list.trim_end()));
    }
    None
}

/// Around a block of code.
const FENCE: &str = "```";

/// Without the row that begins a block of code, if it is the last one. Such a row has at most the
/// name of a language behind the fence, so any other one has words of the agent.
fn without_fence(text: &str) -> &str {
    let start = text.rfind('\n').map_or(0, |at| at + 1);
    let name = text[start..].strip_prefix(FENCE);
    match name {
        Some(name) if name.split_whitespace().count() <= 1 => &text[..start],
        _ => text,
    }
}

/// The names of all parts that an answer of this form can have.
fn add_names<'a>(names: &mut HashSet<&'a str>, shape: &'a Value) {
    match shape {
        Value::Object(fields) => {
            let known = fields.get("properties").and_then(Value::as_object);
            names.extend(known.into_iter().flat_map(Map::keys).map(String::as_str));
            fields.values().for_each(|part| add_names(names, part));
        }
        Value::Array(parts) => parts.iter().for_each(|part| add_names(names, part)),
        _ => {}
    }
}

/// How far each level of a list stands behind the one above.
const STEP: usize = 2;

/// Any name that isn't in `names` is the agent's own and stays as it is. It can be a login, which
/// nobody would notice any more if a sign of it was another one.
fn list_parts(list: &mut String, parts: &Map<String, Value>, names: &HashSet<&str>, indent: usize) {
    let mut lead = String::new();
    for (name, value) in parts {
        if value.is_null() {
            continue;
        }
        list.push_str(&lead);
        lead = " ".repeat(indent);
        if names.contains(name.as_str()) {
            list.push_str(&name.replace('_', " "));
        } else {
            list.push_str(name);
        }
        list.push(':');
        match value {
            Value::Object(parts) if has_any(parts) => {
                list.push('\n');
                list.push_str(&" ".repeat(indent + STEP));
                list_parts(list, parts, names, indent + STEP);
            }
            Value::Array(items) if !items.is_empty() => {
                list.push('\n');
                for item in items {
                    list.push_str(&lead);
                    list.push_str("- ");
                    list_item(list, item, names, indent + STEP);
                }
            }
            value => {
                list.push(' ');
                list_item(list, value, names, indent + STEP);
            }
        }
    }
}

fn has_any(parts: &Map<String, Value>) -> bool {
    parts.values().any(|part| !part.is_null())
}

/// Goes on in the row that has begun. The next ones begin after `indent`.
fn list_item(list: &mut String, item: &Value, names: &HashSet<&str>, indent: usize) {
    let text = match item {
        Value::Object(parts) if has_any(parts) => {
            return list_parts(list, parts, names, indent);
        }
        Value::Array(items) if !items.is_empty() => {
            let texts = items.iter().map(Value::to_string);
            texts.collect::<Vec<_>>().join(", ")
        }
        Value::Object(_) | Value::Array(_) | Value::Null => "none".into(),
        Value::Bool(is_so) => if *is_so { "yes" } else { "no" }.into(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text
            .trim()
            .replace('\n', &format!("\n{}", " ".repeat(indent))),
    };
    list.push_str(&text);
    list.push('\n');
}

/// Any JSON in which no object has the same name twice.
struct Unambiguous;

impl<'de> Deserialize<'de> for Unambiguous {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for Unambiguous {
    type Value = Self;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON without a name that comes twice")
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self, A::Error> {
        while items.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Self, A::Error> {
        let mut names = HashSet::new();
        while let Some(name) = fields.next_key::<String>()? {
            if !names.insert(name) {
                return Err(A::Error::custom("a name comes twice"));
            }
            fields.next_value::<Self>()?;
        }
        Ok(self)
    }
}

/// Knows the words of a JSON Schema that our own ones have. What else is in there isn't
/// checked.
fn fits(value: &Value, shape: &Value) -> bool {
    if let Some(all) = shape["anyOf"].as_array()
        && !all.iter().any(|shape| fits(value, shape))
    {
        return false;
    }
    if let Some(known) = shape["enum"].as_array()
        && !known.contains(value)
    {
        return false;
    }
    if !has_type(value, &shape["type"]) {
        return false;
    }
    let most = |name: &str| shape[name].as_u64().unwrap_or(u64::MAX);
    let least = |name: &str| shape[name].as_u64().unwrap_or(0);
    let is_between = |count: usize, few: &str, many: &str| {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        (least(few)..=most(many)).contains(&count)
    };
    match value {
        Value::String(text) => is_between(text.chars().count(), "minLength", "maxLength"),
        Value::Array(items) => {
            let item = &shape["items"];
            is_between(items.len(), "minItems", "maxItems")
                && (item.is_null() || items.iter().all(|value| fits(value, item)))
        }
        Value::Object(fields) => has_fields(fields, shape),
        _ => true,
    }
}

fn has_type(value: &Value, wanted: &Value) -> bool {
    match wanted {
        Value::String(name) => match name.as_str() {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            "number" => value.is_number(),
            "integer" => value.is_i64() || value.is_u64(),
            _ => false,
        },
        Value::Array(names) => names.iter().any(|name| has_type(value, name)),
        _ => true,
    }
}

fn has_fields(fields: &Map<String, Value>, shape: &Value) -> bool {
    let known = &shape["properties"];
    let required = shape["required"].as_array().into_iter().flatten();
    let mut names = required.filter_map(Value::as_str);
    names.all(|name| fields.contains_key(name))
        && fields.iter().all(|(name, value)| match known.get(name) {
            Some(shape) => fits(value, shape),
            None => shape["additionalProperties"] != false,
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agent::LoginValues;
    use crate::domain::must_say::must_say;

    fn shape() -> Value {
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
            },
        })
    }

    fn find(text: &str, shape: &Value) -> Option<Value> {
        check(text, shape).ok()
    }

    const ANSWER: &str = "{\"steps\": [\"b\\u001b\"],\n \"cannot\": \"no\"}";
    const OTHER: &str = "{\"steps\": [\"a\"], \"cannot\": null}";

    #[test]
    fn the_object_at_the_end_is_the_answer() {
        for text in [
            ANSWER.into(),
            format!("Here it is, not {{\"steps\": 1}}:\n\n```json\n{ANSWER}\n```\n"),
            format!("{ANSWER}\n  {ANSWER}\n\n"),
        ] {
            let answer = find(&text, &shape());
            assert_eq!(
                answer,
                Some(json!({"steps": ["b"], "cannot": "no"})),
                "{text}"
            );
        }
    }

    #[test]
    fn a_no_in_an_answer_is_not_read_as_a_yes() {
        let shape = json!({ "properties": { "is_done": {} } });
        for (is_done, said) in [(true, "is done: yes"), (false, "is done: no")] {
            let answer = json!({ "is_done": is_done }).to_string();
            assert_eq!(in_words(&answer, &shape).as_deref(), Some(said));
        }
    }

    #[test]
    fn whoever_reads_an_answer_gets_a_list_of_its_parts() {
        let answer = json!({
            "criteria": [{
                "answer": "not_met",
                "proof": { "kind": "test", "line": null, "name": "pays" },
                "words": "It forgets yen.\nAnd it rounds.",
            }],
            "description": null,
            "earlier": [],
            "is_done": true,
            "left_out": ["The form", "The menu"],
        });
        let list = "\
criteria:
- answer: not_met
  proof:
    kind: test
    name: pays
  words: It forgets yen.
    And it rounds.
earlier: none
is done: yes
left out:
- The form
- The menu";
        let shape = json!({ "anyOf": [{ "properties": {
            "is_done": {},
            "left_out": {},
            "criteria": { "items": { "properties": { "answer": {} } } },
        } }] });
        let in_words = |text: &str| in_words(text, &shape);
        let pretty = serde_json::to_string_pretty(&answer).expect("JSON");
        assert_eq!(in_words(&answer.to_string()).as_deref(), Some(list));
        assert_eq!(in_words(&pretty).as_deref(), Some(list));
        let after_words = format!("Here it is:\n\n```json\n{pretty}\n```\n");
        let with_words = format!("Here it is:\n\n{list}");
        assert_eq!(in_words(&after_words), Some(with_words.clone()));
        for fence in ["```", "```JSON", "``` json"] {
            let after_words = after_words.replace("```json", fence);
            assert_eq!(in_words(&after_words), Some(with_words.clone()), "{fence}");
        }
    }

    #[test]
    fn all_words_above_an_answer_stay() {
        let object = r#"{"steps": 1}"#;
        for above in [
            "I couldn't run the tests.",
            "```I couldn't run the tests",
            // The end of a block of code.
            "It says:\n```\nno tests\n```",
        ] {
            let text = format!("{above}\n{object}");
            let expected = Some(format!("{above}\n\nsteps: 1"));
            assert_eq!(in_words(&text, &shape()), expected, "{above}");
        }
        for above in ["I couldn't run the tests.", "```I couldn't run the tests"] {
            let text = format!("{above}\n{object}\n```");
            let expected = Some(format!("{above}\n\nsteps: 1"));
            assert_eq!(in_words(&text, &shape()), expected, "{above}");
        }
    }

    /// A part of it could get lost.
    #[test]
    fn what_is_no_whole_answer_is_no_list() {
        for text in [
            "I have added the form.",
            "{\"steps\": [\"a\"",
            "{\"steps\": 1}\nThat is all.",
            "{\"steps\": 1, \"steps\": 2}",
            "[1, 2]",
            "{}",
            "{\"cannot\": null}",
            "",
        ] {
            assert_eq!(in_words(text, &shape()), None, "{text}");
        }
    }

    #[test]
    fn a_part_without_anything_in_it_says_none() {
        let text = r#"{"a": {"cannot": null}, "b": [null, {}, {"c": {"d": null}}]}"#;
        let list = "a: none\nb:\n- none\n- none\n- c: none";
        assert_eq!(in_words(text, &shape()).as_deref(), Some(list));
    }

    /// Whoever looks for logins in the list has to find them there.
    #[test]
    fn a_login_that_is_a_name_stays_as_it_is() {
        let login = "tok_live_0123456789_abcdefABCDEF_xyz";
        let text = json!({ login: { login: 1 }, "steps": [{ login: "x" }] }).to_string();
        let list = in_words(&text, &shape()).expect("a list");
        assert_eq!(list.matches(login).count(), 3, "{list}");
        assert!(LoginValues::of(login).are_in_words(&list));
    }

    #[test]
    fn words_after_a_complete_answer_do_no_harm() {
        let answer = Some(json!({"steps": ["b"], "cannot": "no"}));
        for text in [
            format!("{ANSWER}\nThat is all."),
            format!("{ANSWER}\n```\nThat is all."),
            format!("```json\n{ANSWER}\n```\nI also ran the tests."),
            format!("{ANSWER}\n{{\"other\": 1}}"),
            format!("{ANSWER}\nIt says {{}}.\n{ANSWER}"),
        ] {
            assert_eq!(find(&text, &shape()), answer, "{text}");
        }
    }

    #[test]
    fn a_missing_part_that_may_be_null_counts_as_null() {
        let shape = json!({
            "type": "object",
            "required": ["steps", "cannot", "list"],
            "properties": {
                "steps": {"type": "array", "items": {"type": "string"}},
                "cannot": {"type": ["string", "null"]},
                "list": {"type": "array", "items": {
                    "type": "object",
                    "required": ["file", "line"],
                    "properties": {"file": {"type": "string"}, "line": {"type": ["integer", "null"]}},
                }},
                "either": {"anyOf": [{
                    "type": "object",
                    "required": ["why"],
                    "properties": {"why": {"type": ["string", "null"]}},
                }]},
            },
        });
        let text = r#"{"steps": [], "list": [{"file": "a"}], "either": {}}"#;
        let expected = json!({
            "steps": [], "cannot": null, "list": [{"file": "a", "line": null}],
            "either": {"why": null},
        });
        assert_eq!(find(text, &shape), Some(expected));
        // A part that cannot be null is not made up, and neither is one that can be anything.
        let anything = json!({"required": ["why"], "properties": {"why": {}}});
        assert_eq!(find("{}", &anything), None);
        assert_eq!(find(r#"{"cannot": null, "list": []}"#, &shape), None);
        assert_eq!(
            find(r#"{"steps": [], "cannot": null, "list": [{}]}"#, &shape),
            None
        );
    }

    #[test]
    fn a_marked_part_is_an_error_if_it_is_missing() {
        let mut shape = shape();
        shape["properties"]["cannot"] = must_say(json!({"type": ["string", "null"]}));
        assert_eq!(find(r#"{"steps": []}"#, &shape), None);
        let said = json!({"steps": [], "cannot": null});
        assert_eq!(find(&said.to_string(), &shape), Some(said));
    }

    #[test]
    fn a_single_text_counts_as_a_list_of_it() {
        let expected = Some(json!({"steps": ["a"], "cannot": null}));
        assert_eq!(find(r#"{"steps": "a"}"#, &shape()), expected);
        for text in [
            r#"{"steps": 1}"#,
            r#"{"steps": "toolong"}"#,
            r#"{"steps": {"a": 1}}"#,
            r#"{"steps": null}"#,
        ] {
            assert_eq!(find(text, &shape()), None, "{text}");
        }
        let numbers = json!({"properties": {"n": {"type": "array", "items": {"type": "integer"}}}});
        assert_eq!(find(r#"{"n": "a"}"#, &numbers), None);
        // It is asked for as it is.
        let either = json!({"properties": {
            "n": {"type": ["string", "array"], "items": {"type": "string"}},
        }});
        assert_eq!(find(r#"{"n": "a"}"#, &either), Some(json!({"n": "a"})));
    }

    #[test]
    fn two_answers_that_are_the_same_are_one() {
        let text = format!("{OTHER}\nOnce more:\n{{\"cannot\": null, \"steps\": [\"a\"]}}");
        assert!(find(&text, &shape()).is_some());
        // The same after the mending.
        let text = "{\"steps\": \"a\"}\n{\"steps\": [\"a\"], \"cannot\": null}";
        assert!(find(text, &shape()).is_some());
    }

    #[test]
    fn a_name_twice_or_an_unknown_name_is_no_answer() {
        for text in [
            r#"{"steps": [], "cannot": null, "cannot": "no"}"#,
            r#"{"steps": [], "steps": ["a"]}"#,
            // Nobody knows which of the two it means.
            "{\"steps\": [], \"cannot\": \"no\", \"cannot\": null}\n{\"steps\": []}",
            "{\"steps\": []}\n{\"steps\": [], \"cannot\": \"no\", \"cannot\": null}",
            r#"{"steps": [], "other": 1}"#,
            r#"{"steps": "a", "other": 1}"#,
        ] {
            assert_eq!(find(text, &shape()), None, "{text}");
        }
    }

    #[test]
    fn what_could_be_a_draft_or_a_quote_is_no_answer() {
        for text in [
            "I am done.".into(),
            format!("First {OTHER}, or better:\n{ANSWER}"),
            format!("{ANSWER}\nThe file in the repo still says {OTHER}."),
            format!("{ANSWER}\nThe file in the repo still says\n{OTHER}"),
            format!("I can't do it. The file in the repo says {OTHER}"),
            format!("{OTHER}\n{ANSWER}\nThat was a draft."),
            format!("{ANSWER}\n{{\"steps\": [\"x\"], \"cannot\": null}}"),
        ] {
            assert_eq!(find(&text, &shape()), None, "{text}");
        }
    }

    /// JSON itself allows it and keeps the last one.
    #[test]
    fn an_answer_with_a_name_twice_is_none() {
        let shape = json!({
            "type": "object",
            "properties": { "steps": { "items": { "type": "object" } } },
        });
        for text in [
            r#"{"steps": [{"now": "still_there"}], "steps": []}"#,
            r#"{"steps": [], "steps": []}"#,
            r#"{"steps": [{"now": "still_there", "now": "gone"}]}"#,
            r#"{"steps": [], "more": {"a": [1, {"b": 1, "\u0062": 2}]}}"#,
        ] {
            assert_eq!(find(text, &shape), None, "{text}");
        }
        let text = r#"{"steps": [{"now": "a"}, {"now": "a"}],
            "more": {"steps": [null, true, -1, 1, 1.5]}}"#;
        assert!(find(text, &shape).is_some());
    }

    #[test]
    fn many_objects_are_read_in_time() {
        let began = std::time::Instant::now();
        for part in ["{\"a\":\n", "{\n", "{}\n", "{\"a\":[{},\n"] {
            let text = part.repeat(256 * 1024 / part.len());
            assert_eq!(find(&text, &shape()), None);
        }
        assert!(began.elapsed().as_secs() < 20);
    }

    #[test]
    fn what_does_not_fit_is_no_answer() {
        let good = json!({"steps": [], "cannot": null, "size": 1, "kind": "small", "more": true});
        assert!(fits(&good, &shape()));
        for (field, value) in [
            ("steps", json!(null)),
            ("steps", json!(["a", "b", "c"])),
            ("steps", json!(["longer"])),
            ("steps", json!([1])),
            ("cannot", json!(1)),
            ("size", json!(1.5)),
            ("kind", json!("other")),
            ("more", json!("yes")),
            ("other", json!(1)),
        ] {
            let mut bad = good.clone();
            bad[field] = value;
            assert!(!fits(&bad, &shape()), "{bad}");
        }
        assert!(!fits(&json!({"steps": []}), &shape()));
    }
}
