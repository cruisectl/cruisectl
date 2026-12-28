//! What the user reads about a work before its pull request goes to the team.

use super::fix_tests::*;
use super::hand_back_tests::{commit_by_hand, hand_back, take_over};
use super::review_tests::*;
use super::*;
use crate::agent::StepJob;
use crate::domain::{AboutWork, Left, ToTeam};
use crate::engine::works::left::{CHECKS, FINDINGS, about};
use serde_json::{Value, json};
use std::time::Duration;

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
    assert_eq!(words(&before.disputed), named);
    assert_eq!(before.rejected, []);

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

fn needless(words: &str) -> Value {
    let mut one = finding(words, "low");
    one["about"] = "not_needed".into();
    one
}

async fn asked(stage: &Stage, id: WorkId) -> (Vec<String>, Vec<String>) {
    let team = ToTeam {
        work: left(stage, id).await,
        ..ToTeam::default()
    };
    (team.lines(), team.needless())
}

/// No agent starts for it alone, so the user decides whether the team gets it.
#[tokio::test(start_paused = true)]
async fn what_the_story_does_not_need_is_named() {
    let both = json!([needless("An export"), finding("A typo", "low")]);
    let (mut stage, id) = office([review("met", &both, &json!([]))]).await;
    stage.until_phase(id, Phase::Clean).await;
    let (lines, needless) = asked(&stage, id).await;
    assert_eq!(lines, ["Our reviewer still says:", "- \"A typo\""]);
    let title = "Our reviewer says that the story doesn't need these parts:";
    assert_eq!(needless, [title, "- \"An export\""]);

    stage.restart().await;
    tokio::time::sleep(Duration::from_secs(4_000)).await;
    assert_eq!(stage.work(id).phase, Phase::Clean);
    assert_eq!(jobs(&stage).len(), 3);
}

/// Such a part is easily forgotten in the description too.
#[tokio::test(start_paused = true)]
async fn a_needless_part_that_nobody_told_costs_no_second_review() {
    let mut turn = review("met", &json!([needless("An export")]), &json!([]));
    turn.answer.as_mut().expect("an answer")["description"] = "differs".into();
    let (stage, id) = office([turn]).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 3);
}

#[tokio::test(start_paused = true)]
async fn many_needless_parts_hide_no_mistake() {
    let mut all: Vec<_> = (0..60).map(|n| needless(&format!("Part {n}"))).collect();
    all.push(finding("Yen are rounded wrong", "low"));
    let (stage, id) = office([review("met", &json!(all), &json!([]))]).await;
    stage.until_phase(id, Phase::Clean).await;
    let (lines, needless) = asked(&stage, id).await;
    let mistake = ["Our reviewer still says:", "- \"Yen are rounded wrong\""];
    assert_eq!(lines, mistake);
    assert_eq!(needless.len(), 7);
    assert_eq!(needless[1], "- \"Part 0\"");
    assert_eq!(needless[6], "- and 55 more");
}

#[tokio::test(start_paused = true)]
async fn mistakes_that_were_not_kept_are_counted() {
    let mut all: Vec<_> = (0..52)
        .map(|n| finding(&format!("Typo {n}"), "low"))
        .collect();
    all.push(needless("An export"));
    let (stage, id) = office([review("met", &json!(all), &json!([]))]).await;
    stage.until_phase(id, Phase::Clean).await;
    let (lines, needless) = asked(&stage, id).await;
    let more = "Our reviewer named 2 more points that cruisectl didn't keep.";
    assert_eq!(lines.last().map(String::as_str), Some(more));
    assert_eq!(needless[1..], ["- and 1 more"]);
}

/// Its reason can name the user, who may never have said that.
#[tokio::test(start_paused = true)]
async fn what_only_the_agent_calls_wrong_is_not_settled() {
    let all = json!([finding("It forgets yen", "high"), needless("An export")]);
    let both = Turn {
        adds: "+yen",
        ..Turn::answers(json!({ "cannot": null, "answers": [
            { "number": 1, "how": "fixed", "reason": null },
            { "number": 2, "how": "rejected", "reason": "The user wants it" },
        ] }))
    };
    let earlier = json!([
        { "number": 1, "now": "gone", "line": null, "words": "Fine" },
        { "number": 2, "now": "still_there", "line": null, "words": "Nobody asked for it" },
    ]);
    let last = review("met", &json!([]), &earlier);
    let (stage, id) = office([review("met", &all, &json!([])), both, last]).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 5);
    let left = left(&stage, id).await.expect("a work");
    let named = [(Some("An export"), Some("The user wants it"))];
    assert_eq!(words(&left.disputed), named);
    assert!(left.disputed[0].is_needless);
    assert!(left.rejected.is_empty() && left.findings.is_empty());
}

/// What the writer hears once something else has to be fixed as well.
async fn hears_of_needless(wish: Option<Wish>) -> bool {
    let all = json!([needless("An export"), finding("It forgets yen", "high")]);
    let found = review("met", &all, &json!([]));
    let earlier = json!([
        { "number": 1, "now": "gone", "line": null, "words": "Fine" },
        { "number": 2, "now": "gone", "line": null, "words": "Fine" },
    ]);
    let last = review("met", &json!([]), &earlier);
    let end = [found, Turn::fixes("+yen"), last];
    let first = match &wish {
        Some(Wish::SendBack(_)) => vec![finds_nothing(), Turn::builds("+export")],
        Some(_) => vec![finds_nothing()],
        None => vec![],
    };
    let (stage, id) = office(first.into_iter().chain(end)).await;
    if let Some(wish) = wish {
        stage.until_phase(id, Phase::Clean).await;
        if wish == Wish::TakeOver {
            take_over(&stage, id).await;
            commit_by_hand(&stage, "+export");
            hand_back(&stage, id).await;
        } else {
            stage.wish(id, wish).await;
        }
    }
    stage
        .until(id, "a fix", |_| jobs(&stage).iter().any(is_fix))
        .await;
    let jobs = jobs(&stage);
    let fix = jobs.iter().rev().find(|job| is_fix(job)).expect("a fix");
    fix.data["comments"].to_string().contains("not_needed")
}

fn is_fix(job: &StepJob) -> bool {
    job.data.get("comments").is_some()
}

/// Its conversation can be lost, and nobody tells it older orders again.
#[tokio::test(start_paused = true)]
async fn nothing_is_taken_out_that_the_user_may_have_wanted() {
    assert!(hears_of_needless(None).await);
    let order = Wish::SendBack("Add an export of all payments".into());
    assert!(!hears_of_needless(Some(order)).await);
    assert!(!hears_of_needless(Some(Wish::TakeOver)).await);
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
