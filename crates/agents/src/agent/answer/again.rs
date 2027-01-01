//! What an agent writes after an answer. Mostly these are words, but the answer can also have been
//! a draft, and the real one after it can't be read. Then the draft must not count.

use serde_json::{Map, Value};

use super::flaw::{self, BROKEN, CUT, TWICE};
use super::{Unambiguous, first, fix_slips};

/// What is wrong with the next answer, if it answers once more: with an object that is cut off,
/// with a part of the form in one that can't be read or has a name twice, or with another value
/// for a part.
pub(super) fn flaw_of_next(after: &str, answer: &Value, shape: &Value) -> Option<String> {
    let parts = shape["properties"].as_object()?;
    let last_part = last_part(after, parts);
    let mut start = 0;
    while let Some(next) = after[start..].find('{') {
        let at = start + next;
        start = match first::<Value>(&after[at..]) {
            Ok((object, length)) => {
                let end = at + length;
                let next = &after[at..end];
                if has_part_twice(next, parts) {
                    return Some(TWICE.into());
                }
                if says_else(&object, answer, parts) {
                    return Some(flaw::of(next, shape));
                }
                end
            }
            Err(error) if error.is_eof() => return Some(CUT.into()),
            Err(_) if last_part > Some(at) => return Some(BROKEN.into()),
            // Such as code.
            Err(_) => at + 1,
        };
    }
    None
}

/// Where a name of the form is followed by a colon for the last time, with or without quotes.
fn last_part(text: &str, parts: &Map<String, Value>) -> Option<usize> {
    let is_quote_or_space = |c: char| c.is_whitespace() || "\"'".contains(c);
    let last = |name: &String| {
        let mut places = text.rmatch_indices(name.as_str());
        let place = places.find(|(at, _)| {
            let rest = &text[at + name.len()..];
            rest.trim_start_matches(is_quote_or_space).starts_with(':')
        });
        place.map(|(at, _)| at)
    };
    parts.keys().filter_map(last).max()
}

/// Whether an object with a part of the form has a name twice. Only the last of the two is read.
fn has_part_twice(object: &str, parts: &Map<String, Value>) -> bool {
    first::<Unambiguous>(object).is_err() && last_part(object, parts).is_some()
}

/// Some put their answer into another object.
fn says_else(value: &Value, answer: &Value, parts: &Map<String, Value>) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(name, value)| {
            let Some(shape) = parts.get(name) else {
                return says_else(value, answer, parts);
            };
            let mut mended = value.clone();
            fix_slips(&mut mended, shape);
            answer.get(name) != Some(&mended)
        }),
        Value::Array(items) => items.iter().any(|item| says_else(item, answer, parts)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::super::check;
    use super::*;

    fn shape() -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["steps", "cannot"],
            "properties": {
                "steps": {"type": "array", "items": {"type": "string"}},
                "cannot": {"type": ["string", "null"]},
            },
        })
    }

    const DRAFT: &str = "{\"steps\": \"a\", \"cannot\": null}";

    #[test]
    fn a_draft_does_not_count_if_the_real_answer_can_not_be_read() {
        let lacks = "The agent's answer lacks `steps`";
        for (real, why) in [
            ("{\"cannot\": \"The comment is wr", CUT),
            ("{", CUT),
            (
                "{\"steps\": [\"a\"], \"cannot\": \"It says \"no\" there\"}",
                BROKEN,
            ),
            ("{'steps': ['a'], 'cannot' : 'No'}", BROKEN),
            ("{cannot: \"No\"}", BROKEN),
            ("{'cannot' : 'No'}", BROKEN),
            ("{\"cannot\": \"No\", \"why\": 1}", lacks),
            ("{\"cannot\": [\"No\"]}", lacks),
            (
                "{\"steps\": 1}",
                "The agent's answer has a number in `steps` instead of a list",
            ),
            ("{\"answer\": {\"cannot\": \"No\"}}", lacks),
            ("{\"answers\": [{\"cannot\": \"No\"}]}", lacks),
            ("It is {\"cannot\": \"No\", }", BROKEN),
        ] {
            let text = format!("Such as\n{DRAFT}\nMy answer:\n{real}");
            assert_eq!(check(&text, &shape()), Err(why.into()), "{real}");
            // What counts is the last one.
            let answer = Ok(json!({"steps": ["a"], "cannot": null}));
            for text in [format!("{real}\n{DRAFT}"), format!("{text}\n{DRAFT}")] {
                assert_eq!(check(&text, &shape()), answer, "{text}");
            }
        }
    }

    #[test]
    fn it_is_the_next_answer_whose_flaw_is_named() {
        let text = format!("{DRAFT}\n{{\"steps\": 1}}\n{{\"steps\": {{}}, \"cannot\": null}}");
        let why = "The agent's answer has a number in `steps` instead of a list";
        assert_eq!(check(&text, &shape()), Err(why.into()));
    }

    #[test]
    fn a_name_twice_after_an_answer_is_another_one() {
        for real in [
            "{\"cannot\": \"No\", \"cannot\": null, \"why\": 1}",
            "It is {\"cannot\": \"No\", \"cannot\": null}.",
            "{\"answer\": {\"cannot\": \"No\"}, \"answer\": {}}",
        ] {
            let text = format!("{DRAFT}\n{real}");
            assert_eq!(check(&text, &shape()), Err(TWICE.into()), "{real}");
        }
        let other = format!("{DRAFT}\nIt says {{\"a\": 1, \"a\": 2}}.");
        assert!(check(&other, &shape()).is_ok());
    }

    #[test]
    fn code_and_words_after_an_answer_are_no_other_one() {
        for after in [
            "I cannot say more: the steps are done.",
            "fn pay() { a(1); }\nfn b()\n{\n  steps();\n}",
            "It says {} and {\"a\": {\"b\": [1]}}.",
            "{\"steps\": \"a\"}",
            "{\"steps\": \"a\", \"cannot\": null, \"more\": 1}",
            "Steps:\n- a\ncannot: none\nif x { y }",
        ] {
            let text = format!("{DRAFT}\n{after}");
            assert!(check(&text, &shape()).is_ok(), "{after}");
        }
    }

    #[test]
    fn a_long_text_after_an_answer_is_read_in_time() {
        let began = Instant::now();
        for part in ["{\"x\": [", "{ steps ", "{\"x\": 1}", "{cannot "] {
            let text = format!("{DRAFT}\n{}]", part.repeat(256 * 1024 / part.len()));
            let _ = check(&text, &shape());
        }
        assert!(began.elapsed() < Duration::from_secs(10));
    }
}
