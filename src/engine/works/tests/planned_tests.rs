//! The checks that were planned before the build, beside the proofs.

use super::agreed_tests::{AMEX, VISA, note_of, save, texts};
use super::proof_tests::{around, clean, page, with_test};
use super::*;
use crate::domain::agreed::{Agreed, Way};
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

/// The reviewer names a test for the first of these criteria.
async fn seen(criteria: &[&str], note: Option<Note>) -> ProofPage {
    let (stage, id) = clean(with_test()).await;
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = texts(criteria));
    if let Some(note) = note {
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
