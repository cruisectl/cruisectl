use std::fs;
use std::path::Path;
use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::http::fake::{Fake, Reply, Seen, Service};

struct Nothing;

impl Service for Nothing {
    fn answer(&mut self, _: &Seen) -> Option<Reply> {
        None
    }

    fn missing(_: &str) -> Reply {
        Reply::text(404, "404: Not Found")
    }
}

fn list_with(change: impl FnOnce(&mut Value)) -> Value {
    let mut model = json!({
        "name": "new-one:30b",
        "download": 18_000_000_000_u64,
        "parameters": 30,
        "in_llmfit": "Some/New-One_1.5",
        "format": "Q4_K_M",
    });
    change(&mut model);
    json!({ "models": [model] })
}

async fn newest_from(reply: Reply) -> KnownModels {
    let fake = Fake::<Nothing>::start();
    fake.on("GET", HOST, PATH, reply);
    newest_with(&Web::to_fake(&fake), PATIENCE).await
}

fn assert_built_in(known: &KnownModels, why: ModelList) {
    assert_eq!(known.list, why);
    assert_eq!(known.models, built_in(why).models);
}

#[test]
fn the_built_in_list_can_be_read_and_begins_with_the_biggest() {
    let models = read(BUILT_IN.as_bytes()).expect("a list");

    assert!(models.is_sorted_by(|one, next| one.download >= next.download));
    for (at, model) in models.iter().enumerate() {
        let same = |other: &&AgentModel| other.in_llmfit == model.in_llmfit;
        let mut same = models[at + 1..].iter().filter(same);
        assert!(same.all(|other| other.parameters == model.parameters));
    }
}

/// Versions that are out ask for the file at this place.
#[test]
fn the_list_is_where_every_version_looks_for_it() {
    let (_, place) = PATH
        .split_once("/main/")
        .expect("a file on the main branch");
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(place);

    let list = fs::read_to_string(file).expect("the list");

    assert_eq!(list, BUILT_IN);
}

#[tokio::test]
async fn a_new_model_needs_no_new_version() {
    let known = newest_from(Reply::json(200, &list_with(|_| {}))).await;

    assert_eq!(known.list, ModelList::Newest);
    let names: Vec<_> = known.models.iter().map(|model| &model.name).collect();
    assert_eq!(names, ["new-one:30b"]);
}

/// A later list may say more about each model.
#[tokio::test]
async fn what_a_later_list_adds_does_no_harm() {
    let mut list = list_with(|model| model["added"] = json!("later"));
    list["added"] = json!(1);

    let known = newest_from(Reply::json(200, &list)).await;

    assert_eq!(known.list, ModelList::Newest);
}

#[tokio::test]
async fn the_request_says_nothing_about_the_user() {
    let fake = Fake::<Nothing>::start();
    fake.on("GET", HOST, PATH, Reply::json(200, &list_with(|_| {})));

    newest_with(&Web::to_fake(&fake), PATIENCE).await;

    let seen = fake.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].url.query(), None);
    assert!(seen[0].body.is_empty());
    let mut names: Vec<_> = seen[0].headers.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["accept", "host", "user-agent"]);
    let version = concat!("cruisectl/", env!("CARGO_PKG_VERSION"));
    assert_eq!(seen[0].headers["user-agent"], version);
}

#[tokio::test]
async fn without_an_answer_the_built_in_list_is_used() {
    for reply in [
        Reply::text(404, "404: Not Found"),
        Reply::json(500, &list_with(|_| {})),
        Reply::text(200, "").lost(),
        Reply::json(200, &list_with(|_| {})).cut(),
    ] {
        assert_built_in(&newest_from(reply).await, ModelList::NotLoaded);
    }
    let fake = Fake::<Nothing>::start();
    let web = Web::to_fake(&fake);
    fake.disappear();
    assert_built_in(&newest_with(&web, PATIENCE).await, ModelList::NotLoaded);
}

#[tokio::test]
async fn nobody_waits_long_for_the_list() {
    let fake = Fake::<Nothing>::start();
    let late = Reply::json(200, &list_with(|_| {})).after(Duration::from_secs(60));
    fake.on("GET", HOST, PATH, late);
    let start = Instant::now();

    let known = newest_with(&Web::to_fake(&fake), Duration::from_millis(50)).await;

    assert_built_in(&known, ModelList::NotLoaded);
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn a_list_that_is_not_understood_is_not_used_in_part() {
    let mut half = list_with(|_| {});
    let models = half["models"].as_array_mut().expect("models");
    models.push(json!({ "name": "other:1b" }));

    for list in [json!({}), json!({ "models": [] }), json!([]), half] {
        let known = newest_from(Reply::json(200, &list)).await;
        assert_built_in(&known, ModelList::NotUnderstood);
    }
    let known = newest_from(Reply::text(200, "<html>Log in</html>")).await;
    assert_built_in(&known, ModelList::NotUnderstood);
}

#[test]
fn only_plain_names_and_possible_sizes_are_taken() {
    let is_read = |list: &Value| read(list.to_string().as_bytes()).is_some();
    assert!(is_read(&list_with(|_| {})));

    let long = format!("{}:30b", "a".repeat(LONGEST_NAME));
    for (field, value) in [
        ("name", json!("new-one")),
        ("name", json!("new-one:latest")),
        // Ollama runs these at ollama.com.
        ("name", json!("new-one:cloud")),
        ("name", json!("new-one:30b-cloud")),
        ("name", json!("new-one:30B-Cloud")),
        // For Ollama, this isn't a tag but a place.
        ("name", json!("new-one:local")),
        ("name", json!("new-one:30b; rm -rf ~")),
        ("name", json!("new-one:$(id)")),
        ("name", json!("new-one:30b\u{1b}[2J")),
        ("name", json!("new-one:30b\"]")),
        ("name", json!("--help:30b")),
        ("name", json!("some.where/else:30b")),
        ("name", json!(long)),
        ("in_llmfit", json!("--help")),
        ("in_llmfit", json!("Some/../One")),
        ("in_llmfit", json!("Some/--help")),
        ("format", json!("--quant")),
        ("format", json!("")),
        ("download", json!(0)),
        ("download", json!(-1)),
        ("download", json!(u64::MAX)),
        ("parameters", json!(0)),
        ("parameters", json!(1_000_000)),
    ] {
        let list = list_with(|model| model[field] = value.clone());
        assert!(!is_read(&list), "{field}: {value}");
    }
}

#[test]
fn a_list_that_is_too_long_or_names_a_model_twice_is_not_taken() {
    let of = |count: usize| {
        let one =
            |at: usize| list_with(|m| m["name"] = json!(format!("m{at}:1b")))["models"][0].clone();
        json!({ "models": (0..count).map(one).collect::<Vec<_>>() })
    };
    let read = |list: &Value| read(list.to_string().as_bytes());
    assert!(read(&of(MOST_MODELS)).is_some());
    assert!(read(&of(MOST_MODELS + 1)).is_none());

    for same in ["m0:1b", "M0:1b", "m0:1B"] {
        let mut twice = of(2);
        twice["models"][1]["name"] = json!(same);
        assert!(read(&twice).is_none(), "{same}");
    }

    let padded = format!("{}{}", list_with(|_| {}), " ".repeat(LARGEST));
    assert!(super::read(padded.as_bytes()).is_none());
}
