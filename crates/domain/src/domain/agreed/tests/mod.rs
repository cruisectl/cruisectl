//! A story with three criteria.

mod answer_tests;
mod beside_tests;
mod list_tests;
mod saved_tests;
mod way_tests;

use serde_json::{Value, json};

use super::*;
use crate::domain::proof::SeenWay;

const VISA: &str = "Visa works";
const LOG: &str = "No card number gets into a log";
const LOOKS: &str = "The button is blue";

fn criteria(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).into()).collect()
}

fn list() -> Agreed {
    Agreed::of(&criteria(&[VISA, LOG, LOOKS]))
}

fn words(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn test(shows: &str) -> Way {
    Way::test(shows, Some("tests/pay.rs")).expect("a check")
}

fn run(name: &str) -> Way {
    Way::run(name).expect("a check")
}

fn look(at: &str) -> Way {
    Way::look(at).expect("a check")
}

fn a_test(shows: &str) -> Value {
    json!({ "kind": "test", "what": shows, "path": "tests/pay.rs" })
}

/// One check for each criterion, one of each kind.
fn checks() -> Value {
    json!([
        { "number": 1, "check": a_test("pays with a Visa card") },
        { "number": 2, "check": { "kind": "run", "what": "Secrets", "path": null } },
        { "number": 3, "check": { "kind": "look", "what": "the button to pay", "path": null } },
    ])
}

/// The reviewer objects to the second one.
fn objections() -> Value {
    json!([
        { "number": 1, "objection": null },
        { "number": 2, "objection": "It never reads a log." },
        { "number": 3, "objection": null },
    ])
}

fn proposed() -> Agreed {
    let list = list();
    let checks = read_checks(&checks(), &list).expect("an answer");
    list.with(&checks)
}

fn objected() -> Agreed {
    let list = proposed();
    let objections = read_objections(&objections(), &list).expect("an answer");
    list.with(&objections)
}

fn replied(reply: &Value) -> Agreed {
    let list = objected();
    let replies = read_replies(reply, &list).expect("an answer");
    list.with(&replies)
}

/// The agent has failed to do this.
fn given_up(list: Agreed, left: Left) -> Agreed {
    let failed = unanswered(&list, left);
    list.with(&failed)
}

fn kept() -> Value {
    json!([{ "number": 2, "check": null, "reason": "The log is a file of the repo." }])
}

fn states(list: &Agreed) -> Vec<State> {
    let points = list.points().iter();
    points.map(|point| point.state().clone()).collect()
}

fn state(list: &Agreed, criterion: &str) -> State {
    let mut points = list.points().iter();
    let point = points.find(|point| point.criterion() == criterion);
    point.expect("a point").state().clone()
}

/// After the objection to the second one.
fn changed(way: Way, reason: Option<&str>) -> State {
    State::Changed {
        way,
        objection: words("It never reads a log."),
        reason: reason.map(words),
    }
}

fn decided(list: Agreed, criterion: &str, way: Way) -> Agreed {
    let list = list.decided(&CriterionId::of(criterion), way);
    list.expect("a criterion of the story")
}

fn numbers(list: &Agreed, left: Left) -> Vec<u64> {
    let points = list.waiting_for(left).into_iter();
    points.map(|(number, _)| number).collect()
}
