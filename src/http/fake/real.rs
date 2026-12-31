//! What a real service sends, so that the made-up one can't say something else.
//!
//! A test with a made-up service only shows that the program fits what we believe about the
//! real one. The lists in `real.json` come from real answers. They name the fields and the
//! kind of each value, and hold no value.
//!
//! If a test fails because an answer is "not like the real service", repair the made-up
//! answer. If the documentation of the service has the field, add it to `DOCUMENTED` of its
//! fake. If the test sends nonsense on purpose, set `is_strange` there.

use serde_json::Value;

use super::{Reply, Seen};

pub struct Real {
    /// By question, such as `GET /rest/api/3/issue/*/comment`, and then by status.
    answers: Value,
    /// Fields that the documentation names, but that no recorded answer happens to have.
    documented: &'static [&'static str],
}

/// What is in these depends on what was asked for.
const AS_ASKED: [&str; 3] = ["fields", "properties", "permissions"];

impl Real {
    pub fn new(list: &str, documented: &'static [&'static str]) -> Self {
        let answers = serde_json::from_str(list).expect("a list of real answers");
        Self {
            answers,
            documented,
        }
    }

    /// What this answer has that the real one doesn't, each with its place. Without a real
    /// answer to compare with, that is nothing.
    pub fn unlike(&self, question: &str, reply: &Reply) -> Vec<String> {
        let Some(real) = self.of(question, reply.status) else {
            return Vec::new();
        };
        let made = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
        let mut found = Vec::new();
        self.compare(real, &made, "", &mut found);
        let name = |what| format!("{question} {}: {what}", reply.status);
        found.into_iter().map(name).collect()
    }

    /// The one with the fewest `*` that fits.
    fn of(&self, question: &str, status: u16) -> Option<&Value> {
        let all = self.answers.as_object()?.iter();
        let fitting = all.filter(|(real, _)| fits(real, question));
        let (_, answers) = fitting.min_by_key(|(real, _)| real.matches('*').count())?;
        answers.get(status.to_string())
    }

    fn compare(&self, real: &Value, made: &Value, place: &str, found: &mut Vec<String>) {
        // A real answer that had a value here can't show that there always is one.
        if made.is_null() || real == "null" {
            return;
        }
        // It was one of several kinds.
        if let Some(kinds) = real["or"].as_array() {
            if !kinds.iter().any(|x| x == kind(made)) {
                self.compare(&real["this"], made, place, found);
            }
            return;
        }
        match (real, made) {
            (Value::Object(real), Value::Object(made)) => {
                let last = place.rsplit('/').next().unwrap_or_default();
                // Nothing is known about the inside of an empty one.
                let is_open = real.is_empty() || AS_ASKED.contains(&last);
                for (name, made) in made {
                    let place = format!("{place}/{name}");
                    match real.get(known(name)) {
                        Some(real) => self.compare(real, made, &place, found),
                        None if is_open || self.documented.contains(&&**name) => {}
                        None => found.push(format!("{place} is not in it")),
                    }
                }
            }
            (Value::Array(real), Value::Array(made)) => {
                // Nothing is known about what is in an empty one.
                let Some(real) = real.first() else { return };
                for (at, made) in made.iter().enumerate() {
                    self.compare(real, made, &format!("{place}/{at}"), found);
                }
            }
            (Value::String(kinds), made) if kinds.split(" or ").any(|x| x == kind(made)) => {}
            (real, made) => {
                let real = real.as_str().unwrap_or_else(|| kind(real));
                found.push(format!("{place} is {real}, not {}", kind(made)));
            }
        }
    }
}

/// `GET /rest/api/3/issue/PAY-1`, without what stands behind a `?`.
pub fn question(seen: &Seen) -> String {
    format!("{} {}", seen.method, seen.url.path())
}

fn fits(real: &str, question: &str) -> bool {
    let (real, asked) = (real.split('/'), question.split('/'));
    real.clone().count() == asked.clone().count()
        && real
            .zip(asked)
            .all(|(real, asked)| real == "*" || real == asked)
}

/// Each Jira numbers its own fields.
fn known(name: &str) -> &str {
    if name.starts_with("customfield_") {
        "customfield_*"
    } else {
        name
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "text",
        Value::Array(_) => "list",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const LIST: &str = r#"{
        "GET /story/*": {"200": {
            "id": "text",
            "size": "null or number",
            "name": "null",
            "owner": {"or": ["null"], "this": {"id": "text"}},
            "links": [{"id": "text"}],
            "labels": [],
            "extra": {},
            "fields": {"customfield_*": "number"}
        }},
        "GET /story/new": {"200": {"id": "number"}}
    }"#;

    fn unlike(question: &str, status: u16, answer: &Value) -> Vec<String> {
        Real::new(LIST, &["nextPageToken"]).unlike(question, &Reply::json(status, answer))
    }

    #[test]
    fn an_answer_with_the_fields_of_the_real_one_is_like_it() {
        for like in [
            json!({}),
            json!({"id": "1", "size": 3, "name": "any", "owner": {"id": "7"}}),
            json!({"id": null, "size": null, "owner": null}),
            json!({"links": [], "labels": ["any"], "extra": {"any": 1}}),
            json!({"links": [{"id": "1"}, {"id": "2"}], "nextPageToken": "2"}),
            json!({"fields": {"customfield_10016": 3, "any": 1}}),
        ] {
            assert_eq!(unlike("GET /story/7", 200, &like), [""; 0], "{like}");
        }
    }

    #[test]
    fn a_field_or_a_kind_that_the_real_one_does_not_have_is_named_with_its_place() {
        for (made, what) in [
            (json!({"looped": true}), "/looped is not in it"),
            (json!({"id": 1}), "/id is text, not number"),
            (json!({"size": "3"}), "/size is null or number, not text"),
            (json!({"owner": "Alex"}), "/owner is object, not text"),
            (json!({"owner": {"key": "1"}}), "/owner/key is not in it"),
            (
                json!({"links": [{"id": "1"}, {"key": "2"}]}),
                "/links/1/key is not in it",
            ),
            (
                json!({"fields": {"customfield_10016": "3"}}),
                "/fields/customfield_10016 is number, not text",
            ),
            (json!([]), " is object, not list"),
        ] {
            let found = unlike("GET /story/7", 200, &made);
            assert_eq!(found, [format!("GET /story/7 200: {what}")]);
        }
    }

    #[test]
    fn the_answer_to_exactly_this_question_counts_first() {
        assert!(unlike("GET /story/new", 200, &json!({"id": 1})).is_empty());
        assert_eq!(unlike("GET /story/new", 200, &json!({"id": "1"})).len(), 1);
    }

    #[test]
    fn without_a_real_answer_there_is_nothing_to_compare_with() {
        let made = json!({"any": 1});
        assert!(unlike("GET /story/7", 404, &made).is_empty());
        assert!(unlike("GET /story/7/links", 200, &made).is_empty());
        assert!(unlike("POST /story/7", 200, &made).is_empty());
    }
}
