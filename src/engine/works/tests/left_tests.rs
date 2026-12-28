//! What the user reads about a work before its pull request goes to the team.

use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::{AboutWork, Left};
use crate::engine::works::left::{CHECKS, FINDINGS, about};
use serde_json::json;

async fn left(stage: &Stage, id: WorkId) -> Option<AboutWork> {
    let pr = stage.work(id).pr.expect("a pull request");
    let (its, about) = stage.works.left_as_it_is(&pr).await?;
    assert_eq!(its, id);
    Some(about)
}

fn words(all: &[Left]) -> Vec<(Option<&str>, Option<&str>)> {
    all.iter()
        .map(|left| (left.what.as_deref(), left.reason.as_deref()))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn an_accepted_check_is_named_with_the_reason() {
    let plan = Plan {
        weakened: Some("w1".into()),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_held(id).await;
    let checks = vec![WeakId("w1".into())];
    let accepted = stage.works.accept(id, checks, "It was a bad test.").await;
    assert_eq!(accepted, Ok(()));
    stage.until_phase(id, Phase::Clean).await;

    let left = left(&stage, id).await.expect("a work");

    let [check] = &left.accepted[..] else {
        panic!("one check");
    };
    assert_eq!(check.point, Open::Weakened(WeakId("w1".into())));
    assert_eq!(check.reason.as_deref(), Some("It was a bad test."));
    let WeakChange::Check(weak) = weak_change("w1") else {
        panic!("a check");
    };
    let what = check.what.as_ref().expect("words");
    assert_eq!(*what, format!("{}, line 3: {}", weak.path, weak.words));
    assert!(left.rejected.is_empty() && left.findings.is_empty());
    assert!(!left.unread.contains(&CHECKS.into()));
}

/// The reviewer agrees with the agent, so nobody has asked the user.
#[tokio::test(start_paused = true)]
async fn what_the_agent_has_rejected_is_named_with_its_reason() {
    let (stage, id) = office([finds_one(), rejects(WHY), says("gone")]).await;
    stage.until_phase(id, Phase::Clean).await;
    let left = left(&stage, id).await.expect("a work");
    let named = [(Some("It forgets yen"), Some(WHY))];
    assert_eq!(words(&left.rejected), named);
    assert_eq!(left.findings, []);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_comment_is_named_with_its_words() {
    let turns = [finds_nothing(), rejects(WHY), says("gone")];
    let (stage, id) = office_in(remarked("Rounds down."), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let left = left(&stage, id).await.expect("a work");
    assert_eq!(words(&left.rejected), [(Some("Rounds down."), Some(WHY))]);
    assert_eq!(left.rejected[0].point, comment());
}

#[tokio::test(start_paused = true)]
async fn what_the_user_has_left_has_their_reason() {
    let (stage, id) = office([finds_one(), rejects(WHY), says("still_there")]).await;
    let Hold::Needs(Need::Disputed(points)) = stage.until_held(id).await else {
        panic!("no dispute");
    };
    // Before that, both have their say.
    let before = left(&stage, id).await.expect("a work");
    let named = [(Some("It forgets yen"), Some(WHY))];
    assert_eq!(words(&before.rejected), named);

    let decided = stage.works.decide(id, points[0].clone(), leaves("Not now"));
    assert_eq!(decided.await, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let left = left(&stage, id).await.expect("a work");
    let named = [(Some("It forgets yen"), Some("Not now"))];
    assert_eq!(words(&left.rejected), named);
}

/// It starts no fix, but the user should know.
#[tokio::test(start_paused = true)]
async fn a_small_finding_is_still_open() {
    let small = json!([finding("A typo", "low")]);
    let (stage, id) = office([review("met", &small, &json!([]))]).await;
    stage.until_phase(id, Phase::Clean).await;
    let left = left(&stage, id).await.expect("a work");
    assert_eq!(words(&left.findings), [(Some("A typo"), None)]);
    assert_eq!(left.rejected, []);
}

/// No agent starts for it alone, so the user decides whether the team gets it.
#[tokio::test(start_paused = true)]
async fn what_the_story_does_not_need_is_named() {
    let mut needless = finding("It also renames the log", "high");
    needless["about"] = "not_needed".into();
    let (stage, id) = office([review("met", &json!([needless]), &json!([]))]).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 3);
    let left = left(&stage, id).await.expect("a work");
    let named = [(Some("It also renames the log"), None)];
    assert_eq!(words(&left.findings), named);
}

#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_named() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let left = left(&stage, id).await.expect("a work");
    assert_eq!(left, AboutWork::default());

    let note = Note {
        id: "review".into(),
        version: 9,
        json: json!({}),
    };
    let kept = stage.book.keep(id, NoteKind::Finding, note).await;
    kept.expect("saved");
    let spoiled = self::left(&stage, id).await.expect("a work");
    assert_eq!(spoiled.unread, [FINDINGS]);

    let mut saved = stage.saved(id);
    saved.beside.weakened = None;
    let spoiled = about(&saved, None);
    assert_eq!(spoiled.unread, [CHECKS, FINDINGS]);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_said_about_a_pull_request_without_a_work() {
    let (stage, id) = office([finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    let mut pr = stage.work(id).pr.expect("a pull request");
    stage.wish(id, Wish::Drop).await;
    assert_eq!(stage.works.left_as_it_is(&pr).await, None);
    pr.number += 1;
    assert_eq!(stage.works.left_as_it_is(&pr).await, None);
}

#[tokio::test(start_paused = true)]
async fn what_is_fixed_is_not_named() {
    let (stage, id) = office([finds_one(), Turn::fixes("+up"), says("gone")]).await;
    stage.until_phase(id, Phase::Clean).await;
    let left = left(&stage, id).await.expect("a work");
    assert_eq!(left, AboutWork::default());
}

/// GitHub names an open comment, and the question has that already.
#[tokio::test(start_paused = true)]
async fn an_open_comment_is_not_named_twice() {
    let silent = Turn::answers(json!({ "cannot": null, "answers": [] }));
    let tried = [finds_nothing(), Turn::fixes("+up"), says("still_there")];
    let turns = tried.into_iter().chain([silent]);
    let (stage, id) = office_in(remarked("Rounds down."), turns).await;
    stage.until_held(id).await;
    let left = left(&stage, id).await.expect("a work");
    assert_eq!(left.findings, []);
}
