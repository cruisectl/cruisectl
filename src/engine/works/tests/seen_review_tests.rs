//! What somebody sees of the review by an agent of ours.

use serde_json::json;

use super::review_tests::{
    finding, finds_nothing, finds_one, leaves, office, only_finding, point, rejects, review, says,
    until_disputed,
};
use super::*;
use crate::domain::review::{Described, FindingState, Reply, Weight};

async fn seen(stage: &Stage, id: WorkId) -> SeenReview {
    let page = stage.works.page(id).await.expect("a page");
    page.review.expect("a review")
}

#[tokio::test(start_paused = true)]
async fn nobody_has_reviewed_a_work_that_only_begins() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_step(id, Step::AskCopilot).await;

    let page = stage.works.page(id).await.expect("a page");

    assert_eq!(page.review, None);
}

#[tokio::test(start_paused = true)]
async fn a_work_shows_what_its_reviewer_has_found() {
    let small = review(
        "met",
        &json!([finding("It forgets yen", "low")]),
        &json!([]),
    );
    let (stage, id) = office([small]).await;
    stage.until_phase(id, Phase::Clean).await;

    let seen = seen(&stage, id).await;

    let commit = stage.work(id).pushed.expect("a commit");
    assert_eq!(seen.commit.as_deref(), Some(&*commit.short()));
    assert!(!seen.is_old && !seen.has_lost_parts);
    assert!(seen.by.is_some());
    assert_eq!(seen.description, Some(Described::Fits));
    let [found] = &seen.findings[..] else {
        panic!("one finding");
    };
    assert_eq!(found.finding.words.as_str(), "It forgets yen");
    assert_eq!(found.finding.weight, Weight::Low);
    assert_eq!(found.finding.state, FindingState::Open);
    assert_eq!(found.criterion, None);
}

#[tokio::test(start_paused = true)]
async fn a_finding_names_the_criterion_that_is_not_met_because_of_it() {
    let mut found = finding("It forgets yen", "high");
    found["criterion"] = 1.into();
    let turns = [
        review("not_met", &json!([found]), &json!([])),
        rejects("Nobody pays in yen"),
        says("still_there"),
    ];
    let (stage, id) = office(turns).await;
    until_disputed(&stage, id).await;

    let seen = seen(&stage, id).await;

    assert_eq!(seen.findings[0].criterion.as_deref(), Some("Visa works"));
}

/// The user reads there what they decide about, and later what they have decided.
#[tokio::test(start_paused = true)]
async fn a_finding_shows_what_was_said_about_it_since() {
    let turns = [
        finds_one(),
        rejects("Nobody pays in yen"),
        says("still_there"),
    ];
    let (stage, id) = office(turns).await;
    until_disputed(&stage, id).await;

    let found = seen(&stage, id).await.findings.remove(0).finding;

    let FindingState::Rejected { reason, reply } = &found.state else {
        panic!("{:?}", found.state);
    };
    assert_eq!(reason.as_str(), "Nobody pays in yen");
    assert_eq!(*reply, Reply::No);
    assert!(found.stands());

    let decision = leaves("Later");
    let point = point(&stage, id);
    stage
        .works
        .decide(id, point, decision.clone())
        .await
        .expect("decided");

    let found = seen(&stage, id).await.findings.remove(0).finding;
    assert_eq!(found.decision, Some(decision));
    assert!(!found.stands());
    assert_eq!(found.id, only_finding(&stage, id).id);
}
