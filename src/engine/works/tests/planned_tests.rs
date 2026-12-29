//! The checks that were planned before the build, beside the proofs.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::agreed_tests::{AMEX, VISA, note_of, save, texts};
use super::proof_tests::{around, clean, job, page, with_test};
use super::team::{Team, Turn};
use super::*;
use crate::domain::CheckState;
use crate::domain::agreed::{Agreed, Left, Way, told, unanswered};
use crate::domain::proof::{CheckBy, CriterionId, Fit, ProofPage, SeenCheck, SeenWay};
use crate::engine::works::agreed::Planned;

const UNREAD: &str = "cruisectl can't read which checks were planned before the build.";

/// The user wants to see this run for the first criterion, and nobody said how to check the
/// other one.
fn list() -> Agreed {
    let list = Agreed::of(&texts(&[VISA, AMEX]));
    let way = Way::run("Unit tests").expect("a check");
    list.decided(&CriterionId::of(VISA), way).expect("a list")
}

/// As if the review that is there had been told these checks.
fn tell(stage: &Stage, id: WorkId, list: &Agreed) {
    let points = list.points().iter();
    let checks = points.filter_map(|point| Some((point.id(), point.settled()?)));
    let checks: BTreeMap<CriterionId, &Way> = checks.collect();
    let mut store = stage.store.lock().expect("the store");
    let notes = store.notes(NoteKind::Finding, id).expect("load").items;
    let review = notes.into_iter().find(|note| note.id == "review");
    let mut review = review.expect("a review");
    review.json["checks"] = json!(checks);
    let saved = store.save_notes(NoteKind::Finding, id, &[review]);
    saved.expect("save");
}

/// The reviewer names a test for the first of these criteria, and knows the checks of this note.
async fn seen(criteria: &[&str], note: Option<Note>) -> ProofPage {
    let (stage, id) = clean(with_test()).await;
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = texts(criteria));
    if let Some(note) = note {
        let list = serde_json::from_value(note.json.clone()).expect("a list");
        tell(&stage, id, &list);
        save(&stage, id, note);
    }
    page(&stage, id, around(&stage, id, Vec::new())).await
}

fn checks(page: ProofPage) -> Vec<Option<SeenCheck>> {
    let criteria = page.criteria.expect("criteria").into_iter();
    criteria.map(|proof| proof.check).collect()
}

fn other_kind() -> SeenCheck {
    SeenCheck::Planned {
        way: SeenWay::Run {
            name: "Unit tests".into(),
        },
        by: CheckBy::User,
        fit: Some(Fit::OtherKind),
    }
}

#[tokio::test(start_paused = true)]
async fn each_proof_stands_beside_its_planned_check() {
    let page = seen(&[AMEX, VISA], Some(note_of(&list()))).await;

    assert_eq!(page.unread, Vec::<String>::new());
    let proofs = page.criteria.as_ref().expect("criteria");
    assert!(proofs[1].holds(), "it is a proof all the same");
    let expected = [Some(SeenCheck::Missing), Some(other_kind())];
    assert_eq!(checks(page), expected);
}

/// The text is in the story twice, and in the list once.
#[tokio::test(start_paused = true)]
async fn a_criterion_that_the_story_has_twice_has_its_check_twice() {
    let page = seen(&[VISA, " Visa \n works ", AMEX], Some(note_of(&list()))).await;

    let expected = [
        Some(other_kind()),
        Some(other_kind()),
        Some(SeenCheck::Missing),
    ];
    assert_eq!(checks(page), expected);
}

/// Nobody was asked, so nothing is missing either.
#[tokio::test(start_paused = true)]
async fn without_a_list_there_is_nothing_to_compare() {
    let page = seen(&[VISA, AMEX], None).await;

    assert_eq!(page.unread, Vec::<String>::new());
    assert_eq!(checks(page), [None, None]);
}

/// Nobody is asked for a check of a story with one criterion. One from before still counts.
#[tokio::test(start_paused = true)]
async fn a_small_story_misses_no_check() {
    let small = seen(&[AMEX], Some(note_of(&list()))).await;
    assert_eq!(checks(small), [None]);

    let settled = seen(&[VISA], Some(note_of(&list()))).await;
    assert_eq!(checks(settled), [Some(other_kind())]);
}

/// The story had more criteria before, and the user has answered in words about this one. No
/// agent makes a check of that any more.
#[tokio::test(start_paused = true)]
async fn a_small_story_has_no_open_check() {
    let mut open = list();
    for answers in [
        |list: &Agreed| unanswered(list, Left::Check),
        |list: &Agreed| told(list),
    ] {
        open = open.clone().with(&answers(&open));
        let whole = seen(&[VISA, AMEX], Some(note_of(&open))).await;
        assert_eq!(checks(whole), [Some(other_kind()), Some(SeenCheck::Open)]);

        let small = seen(&[AMEX], Some(note_of(&open))).await;
        assert_eq!(checks(small), [None], "{open:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_list_that_nobody_can_read_is_no_missing_one() {
    let note = Note {
        version: 2,
        ..note_of(&list())
    };
    let page = seen(&[VISA, AMEX], Some(note)).await;

    assert_eq!(page.unread, [UNREAD]);
    assert_eq!(checks(page), [None, None]);
}

/// It can be the row with the list.
#[test]
fn a_row_that_nobody_can_read_may_be_the_list() {
    let lost = Loaded {
        items: Vec::new(),
        problems: vec!["1 saved note can't be read".into()],
    };
    let planned = Planned::of(&lost, &texts(&[VISA, AMEX]));
    assert_eq!(planned.problem().as_deref(), Some(UNREAD));
}

/// The answer of the reviewer about the criterion with this number.
fn answer(number: u8, answer: &str, proof: &Value) -> Value {
    json!({ "number": number, "answer": answer, "words": "Look there", "proof": proof })
}

fn a_test() -> Value {
    json!({ "kind": "test", "path": "src/pay.rs", "line": null, "name": "pays" })
}

fn a_run() -> Value {
    json!({ "kind": "check", "path": null, "line": null, "name": "Unit tests" })
}

/// How the proofs for these criteria compare, after a review with these answers. The run has
/// ended like this.
async fn fits(criteria: &[&str], answers: &[Value], run: CheckState) -> Vec<Option<Fit>> {
    let review = Turn::answers(json!({
        "criteria": answers,
        "description": "fits",
        "findings": [],
        "earlier": [],
        "checked": ["The form"],
    }));
    let team = Team::new([Turn::plans(), Turn::builds("+form"), review]);
    team.change_story(|story| story.criteria = texts(criteria));
    let stage = Stage::with_team(with_test(), settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    save(&stage, id, note_of(&list()));
    tell(&stage, id, &list());
    let runs = vec![job("Unit tests", run, 1)];
    let page = page(&stage, id, around(&stage, id, runs)).await;
    let proofs = page.criteria.as_ref().expect("criteria");
    assert!(proofs[0].holds(), "{proofs:?}");
    let checks = checks(page);
    let fit = |check| match check {
        Some(SeenCheck::Planned { fit, .. }) => fit,
        other => panic!("{other:?}"),
    };
    checks.into_iter().map(fit).collect()
}

/// It doesn't matter which of the two the reviewer names the planned run for.
#[tokio::test(start_paused = true)]
async fn the_planned_proof_counts_for_a_criterion_that_is_there_twice() {
    let twice = [VISA, VISA];
    for [first, second] in [[a_test(), a_run()], [a_run(), a_test()]] {
        let answers = [answer(1, "met", &first), answer(2, "met", &second)];
        let shown = fits(&twice, &answers, CheckState::Passed).await;
        assert_eq!(shown, [Some(Fit::Fits); 2], "{first}");
    }
    // As long as it runs, it shows nothing.
    let answers = [answer(1, "met", &a_test()), answer(2, "met", &a_run())];
    let shown = fits(&twice, &answers, CheckState::Running).await;
    assert_eq!(shown, [Some(Fit::OtherKind); 2]);
}
