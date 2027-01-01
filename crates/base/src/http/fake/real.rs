//! What a real service sends, to notice where the made-up one says something else.
//!
//! A test with a made-up service only shows that the program fits what we believe about the
//! real one. The lists in `real.json` come from real answers. They name the fields and the
//! kind of each value, and hold no value.
//!
//! This doesn't see everything. Many questions aren't in the lists, and their answers are
//! compared with nothing. Where the real answer had `null` or an empty list, anything can
//! stand. Wrong values, headers and the order of things aren't noticed either.
//!
//! If a test fails because an answer is "not like the real service", repair the made-up
//! answer. If the documentation of the service has the field, add its place to `DOCUMENTED`
//! of its fake. If the test sends nonsense on purpose, set `is_strange` there.

use std::collections::HashMap;

use serde_json::Value;

use super::{Reply, Seen};

pub struct Real {
    /// By question, such as `GET /rest/api/3/issue/*/comment`, and then by status.
    answers: Value,
    /// What the answers to all questions have in their `fields`, by name. Which of them an
    /// answer has depends on what was asked for.
    fields: HashMap<String, Vec<Value>>,
    /// The errors that a question in GraphQL can get, whatever it asks for.
    errors: Option<Value>,
    /// Places that the documentation names, but that no recorded answer happens to have. Each
    /// is the end of a place, such as `columns/*/max`, or all of it if it starts with a `/`.
    documented: &'static [&'static str],
}

impl Real {
    pub fn new(list: &str, documented: &'static [&'static str]) -> Self {
        let answers: Value = serde_json::from_str(list).expect("a list of real answers");
        let mut fields: HashMap<String, Vec<Value>> = HashMap::new();
        collect(&answers, &mut fields);
        // One that was `null` allows everything, so it only counts if there is no other.
        for all in fields
            .values_mut()
            .filter(|all| all.iter().any(|x| x != "null"))
        {
            all.retain(|x| x != "null");
        }
        let mut all = answers.as_object().into_iter().flatten();
        let errors = all.find_map(|(question, answers)| {
            let errors = answers["200"].get("errors")?;
            question.starts_with(GRAPHQL).then(|| errors.clone())
        });
        Self {
            answers,
            fields,
            errors,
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
        let mut found = match (real == "null", made.is_null()) {
            (true, true) => Vec::new(),
            (true, false) => vec!["has JSON".into()],
            (false, true) => vec!["has no JSON".into()],
            (false, false) => self.compare(real, &made, ""),
        };
        if question.starts_with(GRAPHQL)
            && let (Some(real), Some(errors)) = (&self.errors, made.get("errors"))
        {
            found.retain(|what| what != "/errors is not in it");
            found.extend(self.compare(real, errors, "/errors"));
        }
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

    fn compare(&self, real: &Value, made: &Value, place: &str) -> Vec<String> {
        // A real answer that had a value here can't show that there always is one.
        if made.is_null() || real == "null" {
            return Vec::new();
        }
        // It was one of several kinds.
        if let Some(kinds) = real["or"].as_array() {
            if kinds.iter().any(|x| x == kind(made)) {
                return Vec::new();
            }
            return self.compare(&real["this"], made, place);
        }
        match (real, made) {
            // Nothing is known about the inside of an empty one.
            (Value::Object(real), Value::Object(_)) if real.is_empty() => Vec::new(),
            (Value::Object(real), Value::Object(made)) => {
                let each = made.iter().flat_map(|(name, made)| {
                    let place = format!("{place}/{name}");
                    match real.get(known(name)) {
                        Some(real) => self.compare(real, made, &place),
                        None => self.compare_missing(name, made, &place),
                    }
                });
                each.collect()
            }
            (Value::Array(real), Value::Array(made)) => {
                let each = real.first().into_iter().flat_map(|real| {
                    let made = made.iter().enumerate();
                    made.flat_map(|(at, made)| self.compare(real, made, &format!("{place}/{at}")))
                });
                each.collect()
            }
            (Value::String(kinds), made) if kinds.split(" or ").any(|x| x == kind(made)) => {
                Vec::new()
            }
            // The documentation can name more kinds than were recorded.
            _ if self.is_documented(place) => Vec::new(),
            (real, made) => {
                let real = real.as_str().unwrap_or_else(|| kind(real));
                vec![format!("{place} is {real}, not {}", kind(made))]
            }
        }
    }

    fn is_documented(&self, place: &str) -> bool {
        self.documented.iter().any(|end| ends_with(place, end))
    }

    /// The real answer to this question doesn't have this one.
    fn compare_missing(&self, name: &str, made: &Value, place: &str) -> Vec<String> {
        if self.is_documented(place) {
            return Vec::new();
        }
        if place.rsplit('/').nth(1) == Some("fields") {
            // Each of these has a kind of its own, so another question can't tell.
            if known(name) == SITES_OWN {
                return Vec::new();
            }
            let elsewhere = self.fields.get(name).into_iter().flatten();
            let compared = elsewhere.map(|real| self.compare(real, made, place));
            if let Some(best) = compared.min_by_key(Vec::len) {
                return best;
            }
        }
        vec![format!("{place} is not in it")]
    }
}

const GRAPHQL: &str = "graphql ";

/// Whatever stands in something called `fields`.
fn collect(answer: &Value, fields: &mut HashMap<String, Vec<Value>>) {
    for (name, field) in answer["fields"].as_object().into_iter().flatten() {
        fields.entry(name.clone()).or_default().push(field.clone());
    }
    match answer {
        Value::Object(all) => all.values().for_each(|below| collect(below, fields)),
        Value::Array(all) => all.iter().for_each(|below| collect(below, fields)),
        _ => {}
    }
}

/// Whether this is the end of the place, where a `*` stands for one part of it. A place
/// starts with a `/`, so an end that does so too is all of it.
fn ends_with(place: &str, end: &str) -> bool {
    let count = end.split('/').count();
    let parts: Vec<&str> = place.split('/').collect();
    let start = parts.len().saturating_sub(count);
    fits(end, &parts[start..].join("/"))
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
const SITES_OWN: &str = "customfield_*";

/// How the lists call a name that has a number in it.
fn known(name: &str) -> &str {
    let is_number = |part: &str| part.parse::<u32>().is_ok();
    let is_size = name
        .split_once('x')
        .is_some_and(|(wide, high)| is_number(wide) && is_number(high));
    if name.starts_with("customfield_") {
        SITES_OWN
    } else if is_size {
        "NxN"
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
            "fields": {"customfield_*": "number", "due": "text"},
            "columns": [{"name": "text"}],
            "pictures": {"NxN": "text"}
        }},
        "GET /story/new": {"200": {"id": "number"}},
        "GET /stories": {"200": {"found": [{"fields": {"points": "number", "due": "number"}}]}},
        "GET /backlog": {"200": {"fields": {"points": "null"}}},
        "PUT /story/*": {"204": "null"},
        "graphql Stories": {"200": {"data": {"id": "text"}}},
        "graphql Files": {"200": {"errors": [{"type": "text"}]}}
    }"#;

    fn unlike(question: &str, status: u16, answer: &Value) -> Vec<String> {
        Real::new(
            LIST,
            &[
                "/nextPageToken",
                "columns/*/max",
                "fields/size",
                "/links/*/id",
            ],
        )
        .unlike(question, &Reply::json(status, answer))
    }

    #[test]
    fn an_answer_with_the_fields_of_the_real_one_is_like_it() {
        for like in [
            json!({}),
            json!({"id": "1", "size": 3, "name": "any", "owner": {"id": "7"}}),
            json!({"id": null, "size": null, "owner": null}),
            json!({"links": [], "labels": ["any"], "extra": {"any": 1}}),
            json!({"links": [{"id": "1"}, {"id": 2}], "nextPageToken": "2"}),
            json!({"fields": {"customfield_10016": 3, "due": "any"}}),
            // Another question had these, or the documentation has them.
            json!({"fields": {"points": 3, "size": 1}}),
            json!({"columns": [{"name": "Any", "max": 3}], "pictures": {"48x48": "any"}}),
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
            (json!({"fields": {"any": 1}}), "/fields/any is not in it"),
            (
                json!({"fields": {"points": "3"}}),
                "/fields/points is number, not text",
            ),
            (
                json!({"fields": {"due": 3}}),
                "/fields/due is text, not number",
            ),
            (json!({"max": 3}), "/max is not in it"),
            (
                json!({"links": [{"nextPageToken": "2"}]}),
                "/links/0/nextPageToken is not in it",
            ),
        ] {
            let found = unlike("GET /story/7", 200, &made);
            assert_eq!(found, [format!("GET /story/7 200: {what}")]);
        }
    }

    #[test]
    fn a_body_that_is_no_json_only_fits_where_the_real_one_has_none() {
        let real = Real::new(LIST, &[]);
        for (question, reply, what) in [
            (
                "GET /story/7",
                Reply::text(200, "<html>"),
                "200: has no JSON",
            ),
            ("GET /story/7", Reply::text(200, ""), "200: has no JSON"),
            (
                "GET /story/7",
                Reply::json(200, &Value::Null),
                "200: has no JSON",
            ),
            (
                "PUT /story/7",
                Reply::json(204, &json!({})),
                "204: has JSON",
            ),
        ] {
            let found = real.unlike(question, &reply);
            assert_eq!(found, [format!("{question} {what}")]);
        }
        let empty = Reply::text(204, "");
        assert!(real.unlike("PUT /story/7", &empty).is_empty());
    }

    /// Any question in GraphQL can have them.
    #[test]
    fn errors_in_graphql_are_like_those_of_another_question() {
        let answer = |kind: Value| json!({"data": {"id": "1"}, "errors": [{"type": kind}]});
        let question = "graphql Stories";
        assert!(unlike(question, 200, &answer(json!("ANY"))).is_empty());
        let found = unlike(question, 200, &answer(json!(1)));
        assert_eq!(
            found,
            ["graphql Stories 200: /errors/0/type is text, not number"]
        );
        let rest = unlike("GET /story/7", 200, &json!({"errors": []}));
        assert_eq!(rest, ["GET /story/7 200: /errors is not in it"]);
    }

    #[test]
    fn a_field_can_be_like_the_one_of_any_other_question() {
        let backlog = |due: Value| unlike("GET /backlog", 200, &json!({"fields": {"due": due}}));
        assert!(backlog(json!(3)).is_empty());
        assert!(backlog(json!("any")).is_empty());
        assert_eq!(backlog(json!([])).len(), 1);
    }

    /// Each has a kind of its own, so only the one of the same question can tell.
    #[test]
    fn a_field_of_a_site_that_this_question_never_showed_can_be_anything() {
        let made = json!({"found": [{"fields": {"customfield_10016": {"any": 1}}}]});
        assert!(unlike("GET /stories", 200, &made).is_empty());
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
