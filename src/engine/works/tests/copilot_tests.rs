//! Requests for a review by Copilot. Each one can cost money.

use super::draft_tests::{says as writes, usual};
use super::login_tests::{assert_asked, go_as, log_in_as};
use super::review_tests::{WHY, finds_one, office_in, plan, rejects, review, says};
use super::*;
use serde_json::json;

use crate::engine::works::LocalIssues;

const NO_QUOTA: &str = "You have no reviews by Copilot left.";

fn no_copilot(text: &str, is_lasting: bool) -> PortError {
    PortError::NoCopilot {
        text: text.into(),
        is_lasting,
    }
}

fn refusing(bad_requests: Vec<PortError>) -> Plan {
    Plan {
        bad_requests,
        ..Plan::default()
    }
}

/// How often Copilot got a request, for each commit.
fn asked(stage: &Stage) -> Vec<Sha> {
    let truth = stage.world.truth();
    truth.prs.iter().flat_map(|pr| pr.asked.clone()).collect()
}

/// The requests that weren't sent any more.
fn left(stage: &Stage) -> usize {
    stage.world.truth().plan.bad_requests.len()
}

/// Our own reviewer is content.
fn nothing_found() -> Turn {
    review("met", &json!([]), &json!([]))
}

async fn until_clean(plan: Plan) -> (Stage, WorkId) {
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(stage.work(ids[0]).hold, None);
    (stage, ids[0])
}

fn part(stage: &Stage, id: WorkId) -> CopilotPart {
    let view = stage.work(id).copilot_view(true);
    view.expect("the settings ask Copilot").part
}

/// Each request got its answer or never left, so nobody looks for it later.
fn assert_no_trace(stage: &Stage, id: WorkId) {
    let sent = stage.saved(id).beside.sent;
    let is_it = sent.is_some_and(|sent| sent.step == Step::AskCopilot);
    assert!(!is_it);
}

#[tokio::test(start_paused = true)]
async fn without_a_quota_copilot_is_off_for_the_work_and_nobody_is_asked() {
    let no_quota = || no_copilot(NO_QUOTA, true);
    let plan = Plan {
        needs_fix: true,
        ..refusing(vec![no_quota(), no_quota()])
    };
    let (stage, id) = until_clean(plan).await;

    assert_eq!(asked(&stage), []);
    assert_eq!(left(&stage), 1, "the second commit asks no more");
    assert_eq!(part(&stage, id), CopilotPart::Off(NO_QUOTA.into()));
    assert_no_trace(&stage, id);
}

/// The user can have switched it on for the repo after they handed the story over.
#[tokio::test(start_paused = true)]
async fn copilot_never_gets_code_that_is_only_for_this_computer() {
    let stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    let mut new = new_work(1);
    new.beside.only_here = true;
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;

    let asked_now = stage.works.wish(id, Wish::AskCopilot).await;
    assert!(asked_now.is_err());

    assert_eq!(asked(&stage), []);
    assert!(!stage.works.rules_for(&stage.saved(id)).copilot);
}

/// Also if the user has said so for the repo of the issue only after they handed it over.
#[tokio::test(start_paused = true)]
async fn copilot_is_not_asked_for_an_issue_that_is_only_for_this_computer() {
    for (story, of_web, of_others, is_asked) in [
        ("shop/web#1", true, false, false),
        ("Shop/Web#1", true, false, false),
        ("shop/web#1", false, true, true),
        ("shop/old-web#1", false, true, false),
        ("PAY-1", true, true, true),
    ] {
        let settings = Settings {
            local_issues: LocalIssues {
                of_repos: vec![("shop/web".into(), of_web)],
                of_others,
            },
            ..settings()
        };
        let stage = Stage::new(Plan::default(), settings);
        stage.start().await;
        let mut new = new_work(1);
        new.story = StoryKey(story.into());
        let id = stage.works.add(new).await.expect("add");
        stage.until_phase(id, Phase::Clean).await;

        assert_eq!(!asked(&stage).is_empty(), is_asked, "{story}");
        assert_eq!(stage.works.rules_for(&stage.saved(id)).copilot, is_asked);
    }
}

#[tokio::test(start_paused = true)]
async fn if_copilot_is_busy_it_is_asked_again_later() {
    let began = Instant::now();
    let (usual, _) = until_clean(Plan::default()).await;
    let usual_time = began.elapsed();
    assert_eq!(asked(&usual).len(), 1);

    let began = Instant::now();
    let busy = no_copilot("It is busy.", false);
    let (stage, id) = until_clean(refusing(vec![busy])).await;

    assert_eq!(asked(&stage).len(), 1);
    let longer = began.elapsed().saturating_sub(usual_time);
    assert!(longer >= Duration::from_secs(5 * 60), "{longer:?}");
    assert_eq!(part(&stage, id), CopilotPart::Asks);
    assert_no_trace(&stage, id);
}

/// GitHub can refuse for many reasons. After two times the work goes on, but only with this
/// commit.
#[tokio::test(start_paused = true)]
async fn after_a_refusal_that_nobody_understands_the_next_commit_asks_again() {
    let odd = || PortError::Refused("Something is odd.".into());
    let plan = Plan {
        needs_fix: true,
        ..refusing(vec![odd(), odd()])
    };
    let (stage, id) = until_clean(plan).await;

    assert_eq!(left(&stage), 0);
    let head = stage.work(id).pushed.expect("a commit");
    assert_eq!(asked(&stage), [head]);
}

#[tokio::test(start_paused = true)]
async fn a_request_that_surely_never_left_is_sent_later() {
    let gone = || PortError::Offline;
    let (stage, id) = until_clean(refusing(vec![gone(), gone(), gone(), gone()])).await;

    assert_eq!(asked(&stage).len(), 1);
    assert_eq!(stage.work(id).counts.failed, 0);
    assert_no_trace(&stage, id);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_found_and_nothing_is_sent_twice() {
    for hides_reviewers in [false, true] {
        let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
        lose_answer(&stage, ids[0], hides_reviewers).await;
        stage.until_phase(ids[0], Phase::Clean).await;
        assert_eq!(asked(&stage).len(), 1);
    }
}

/// It is ours and paid for, even if GitHub shows nothing of it any more later.
#[tokio::test(start_paused = true)]
async fn a_request_that_was_found_counts_as_ours() {
    let plan = Plan {
        copilot: Some(CopilotReview::Waiting),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    lose_answer(&stage, ids[0], false).await;
    let waits = |state: &WorkState| {
        let wait = &state.saved.work.wait;
        wait.is_some_and(|wait| wait.why == Why::CopilotReview)
    };
    stage.until(ids[0], "waiting for the review", waits).await;
    stage.world.truth().plan.hides_reviewers = true;

    stage.until_phase(ids[0], Phase::Clean).await;

    assert_eq!(asked(&stage).len(), 1);
}

/// Copilot can still be at the commit before, and then nobody has asked for ours.
#[tokio::test(start_paused = true)]
async fn a_request_of_somebody_else_does_not_count_as_ours() {
    let plan = Plan {
        copilot: Some(CopilotReview::Waiting),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    let older = Sha("older".into());
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
    stage.world.truth().prs[0].asked.push(older.clone());
    let waits = |state: &WorkState| {
        let wait = &state.saved.work.wait;
        wait.is_some_and(|wait| wait.why == Why::CopilotReview)
    };
    stage.until(id, "waiting for the review", waits).await;
    assert_eq!(asked(&stage), std::slice::from_ref(&older));
    stage.world.truth().plan.copilot = None;

    stage.until_phase(id, Phase::Clean).await;

    let head = stage.work(id).pushed.expect("a commit");
    assert_eq!(asked(&stage), [older, head]);
}

/// Until the request has arrived and nobody knows it.
async fn lose_answer(stage: &Stage, id: WorkId, hides_reviewers: bool) {
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
    {
        let mut truth = stage.world.truth();
        truth.plan.loses_answer = true;
        truth.plan.hides_reviewers = hides_reviewers;
    }
    let mut changed = stage.works.changed();
    while asked(stage).is_empty() {
        changed.changed().await.expect("an engine");
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_found_after_two_other_logins_and_a_restart() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    lose_answer(&stage, id, true).await;
    stage.world.truth().plan.has_other_login = true;
    assert_asked(&stage, id, "as somebody else now").await;
    stage.world.truth().plan.people.me = Some("b2".into());
    stage.wish(id, go_as(&stage, id, "b2")).await;
    let is_free = |state: &WorkState| state.saved.work.hold.is_none();
    stage.until(id, "free", is_free).await;
    assert_asked(&stage, id, "as somebody else now").await;
    log_in_as(&stage, "c3");
    stage.wish(id, go_as(&stage, id, "c3")).await;
    stage.restart().await;

    stage.until_phase(id, Phase::Clean).await;

    let truth = stage.world.truth();
    let by: Vec<&str> = truth.requests.iter().map(|(_, by, _)| &**by).collect();
    assert_eq!(by, [ME]);
}

/// It surely never left, so nobody looks for it.
#[tokio::test(start_paused = true)]
async fn after_a_question_about_the_login_the_request_is_sent() {
    for other in [None, Some("b2")] {
        let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
        let id = ids[0];
        stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
        stage.world.truth().plan.has_other_login = true;
        assert_asked(&stage, id, "as somebody else now").await;

        let wish = if let Some(other) = other {
            log_in_as(&stage, other);
            go_as(&stage, id, other)
        } else {
            stage.world.truth().plan.has_other_login = false;
            Wish::Go
        };
        stage.wish(id, wish).await;
        stage.until_phase(id, Phase::Clean).await;

        let truth = stage.world.truth();
        let by: Vec<&str> = truth.requests.iter().map(|(_, by, _)| &**by).collect();
        assert_eq!(by, [other.unwrap_or(ME)]);
    }
}

/// Our reviewer reads the same commit once more, but Copilot doesn't.
#[tokio::test(start_paused = true)]
async fn another_review_of_the_same_commit_asks_copilot_only_once() {
    for hides_reviewers in [false, true] {
        let plan = Plan {
            hides_reviewers,
            ..plan()
        };
        let (stage, id) = office_in(plan, [finds_one(), rejects(WHY), says("gone")]).await;
        stage.until_phase(id, Phase::Clean).await;
        assert_eq!(asked(&stage).len(), 1, "{hides_reviewers}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_review_that_broke_off_is_asked_for_once_more_and_then_left_out() {
    let plan = Plan {
        copilot: Some(CopilotReview::BrokeOff(
            "Copilot encountered an error.".into(),
        )),
        ..Plan::default()
    };
    let (stage, id) = until_clean(plan).await;

    assert_eq!(asked(&stage).len(), 2);
    let part = part(&stage, id);
    assert!(matches!(part, CopilotPart::LeftOut(_)), "{part:?}");
}

/// It can be a whole review, and a second one would cost money for nothing.
#[tokio::test(start_paused = true)]
async fn a_review_that_nobody_can_read_is_paid_only_once() {
    let plan = Plan {
        copilot: Some(CopilotReview::Unclear("## Approval recommended".into())),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let hold = stage.until_held(ids[0]).await;
    assert!(
        hold.to_string().contains("## Approval recommended"),
        "{hold}"
    );
    assert!(stage.work(ids[0]).asks_about_copilot());
    assert_eq!(asked(&stage).len(), 1);

    stage.wish(ids[0], Wish::WithoutCopilot).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 1);
}

/// Without quota, Copilot answers with a review that says so. The user has bought more.
#[tokio::test(start_paused = true)]
async fn after_a_refusal_in_a_review_the_user_can_have_it_asked_again() {
    let plan = Plan {
        copilot: Some(CopilotReview::Refused("The change is too large.".into())),
        ..Plan::default()
    };
    let (stage, id) = until_clean(plan).await;
    assert_eq!(asked(&stage).len(), 1);
    let view = stage.work(id).copilot_view(true).expect("a view");
    assert!(view.can_ask);
    stage.wish(id, Wish::AskCopilot).await;
    let asks = |state: &WorkState| state.saved.work.phase == Phase::Doing(Step::AskCopilot);
    stage.until(id, "asking", asks).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 2);
}

/// The form promises that nothing is sent if Copilot is at it.
#[tokio::test(start_paused = true)]
async fn a_yes_that_finds_a_running_review_is_over() {
    let plan = Plan {
        hides_reviewers: true,
        ..Plan::default()
    };
    let (stage, id) = until_clean(plan).await;
    assert_eq!(asked(&stage).len(), 1);
    {
        let mut truth = stage.world.truth();
        truth.plan.hides_reviewers = false;
        truth.plan.copilot = Some(CopilotReview::Waiting);
    }
    stage.wish(id, Wish::AskCopilot).await;
    let waits = |state: &WorkState| {
        let wait = &state.saved.work.wait;
        wait.is_some_and(|wait| wait.why == Why::CopilotReview)
    };
    stage.until(id, "waiting for the review", waits).await;
    let unclear = CopilotReview::Unclear("## Approval recommended".into());
    stage.world.truth().plan.copilot = Some(unclear);

    let hold = stage.until_held(id).await;

    assert!(hold.to_string().contains("## Approval"), "{hold}");
    assert_eq!(asked(&stage).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_review_that_never_shows_up_does_not_stop_the_work() {
    let hidden = Plan {
        hides_reviewers: true,
        ..Plan::default()
    };
    let refused = Plan {
        copilot: Some(CopilotReview::Refused("The change is too large.".into())),
        ..Plan::default()
    };
    for (plan, why) in [
        (hidden, "GitHub shows no review"),
        (refused, "The change is too large"),
    ] {
        let (stage, id) = until_clean(plan).await;
        assert_eq!(asked(&stage).len(), 1);
        let CopilotPart::LeftOut(said) = part(&stage, id) else {
            panic!("{:?}", part(&stage, id));
        };
        assert!(said.contains(why), "{said}");
    }
}

/// A second one would cost money.
#[tokio::test(start_paused = true)]
async fn while_nobody_knows_what_is_there_nothing_is_asked() {
    let plan = Plan {
        copilot: Some(CopilotReview::NotRead),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage
        .until_phase(ids[0], Phase::Doing(Step::AskCopilot))
        .await;
    sleep(Duration::from_secs(20 * 60)).await;
    assert_eq!(asked(&stage), []);
    assert_eq!(stage.work(ids[0]).hold, None, "it only waits");

    stage.world.truth().plan.copilot = None;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_stays_unread_becomes_a_question_with_its_reason() {
    let plan = Plan {
        copilot: Some(CopilotReview::NotRead),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;

    let hold = stage.until_held(ids[0]).await.to_string();

    assert!(hold.contains("GitHub doesn't tell whether"), "{hold}");
    assert!(stage.work(ids[0]).asks_about_copilot());
    stage.wish(ids[0], Wish::WithoutCopilot).await;
    stage.world.truth().plan.copilot = None;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage), []);
}

/// The review would be about something that we don't know.
#[tokio::test(start_paused = true)]
async fn a_commit_of_somebody_else_gets_no_request() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage
        .until_phase(ids[0], Phase::Doing(Step::AskCopilot))
        .await;
    let theirs = Commit {
        sha: Sha("theirs".into()),
        parents: Vec::new(),
        files: "theirs".into(),
    };
    let ours = {
        let mut truth = stage.world.truth();
        truth.remote.insert("feat/pay-1".into(), theirs)
    };

    let hold = stage.until_held(ids[0]).await.to_string();

    assert!(hold.contains("another commit"), "{hold}");
    assert_eq!(asked(&stage), []);
    let ours = ours.expect("our commit");
    let mut remote = std::mem::take(&mut stage.world.truth().remote);
    remote.insert("feat/pay-1".into(), ours);
    stage.world.truth().remote = remote;
    stage.wish(ids[0], Wish::Go).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 1);
}

/// The request got lost on its way, and GitHub never says that there is none.
async fn unclear() -> (Stage, WorkId) {
    let lost = PortError::NoAnswer("It broke off.".into());
    let (stage, ids) = Stage::with(refusing(vec![lost]), settings(), 1).await;
    let hold = stage.until_held(ids[0]).await;
    assert_eq!(asked(&stage), [], "nobody sends it again by itself");
    assert!(stage.work(ids[0]).asks_about_copilot(), "{hold}");
    (stage, ids[0])
}

#[tokio::test(start_paused = true)]
async fn the_user_can_have_an_unclear_request_sent_again() {
    let (stage, id) = unclear().await;

    stage.wish(id, Wish::AskCopilot).await;

    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 1);
    assert_eq!(part(&stage, id), CopilotPart::Asks);
    assert_no_trace(&stage, id);
}

/// The look before it finds what arrived after all.
#[tokio::test(start_paused = true)]
async fn if_the_request_is_there_by_now_no_other_one_is_sent() {
    let (stage, id) = unclear().await;
    let head = stage.work(id).pushed.expect("a commit");
    stage.world.truth().prs[0].asked.push(head);

    stage.wish(id, Wish::AskCopilot).await;

    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(stage.world.truth().requests, []);
}

#[tokio::test(start_paused = true)]
async fn the_user_can_go_on_without_copilot() {
    let (mut stage, id) = unclear().await;

    stage.wish(id, Wish::WithoutCopilot).await;

    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(asked(&stage), []);
    assert_no_trace(&stage, id);
    stage.restart().await;
    assert_eq!(part(&stage, id), CopilotPart::OffByUser);
}

#[tokio::test(start_paused = true)]
async fn whoever_wants_no_copilot_from_the_beginning_gets_no_request() {
    let plan = Plan {
        needs_fix: true,
        ..Plan::default()
    };
    let (mut stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.wish(ids[0], Wish::WithoutCopilot).await;
    stage.restart().await;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage), []);

    // One more commit isn't needed for a change of mind.
    stage.wish(ids[0], Wish::AskCopilot).await;
    let has_asked = |state: &WorkState| state.saved.work.phase == Phase::Doing(Step::AskCopilot);
    stage.until(ids[0], "asking", has_asked).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn nobody_has_to_wait_for_a_review_that_takes_long() {
    let plan = Plan {
        copilot: Some(CopilotReview::Waiting),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let waits = |state: &WorkState| {
        let wait = &state.saved.work.wait;
        wait.is_some_and(|wait| wait.why == Why::CopilotReview)
    };
    stage.until(ids[0], "waiting for the review", waits).await;

    stage.wish(ids[0], Wish::WithoutCopilot).await;

    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(asked(&stage).len(), 1);
}

/// Without this, the next start would look for a request that nobody has sent.
#[tokio::test(start_paused = true)]
async fn an_engine_that_closes_leaves_no_trace_of_a_request() {
    for is_full in [false, true] {
        let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
        // It looks first, and would send the request next.
        stage
            .until_phase(ids[0], Phase::Doing(Step::AskCopilot))
            .await;
        if is_full {
            // What the look has found can only be saved when the engine closes.
            stage.book.is_full.store(true, Ordering::Relaxed);
            stage
                .until(ids[0], "in trouble", |state| state.trouble.is_some())
                .await;
            stage.book.is_full.store(false, Ordering::Relaxed);
        }
        stage.works.close().await;
        let next = stage.saved(ids[0]).work.step.expect("the next step");
        assert_eq!(next.step, Step::AskCopilot);
        assert_eq!(next.attempt > 0, is_full);
        assert_no_trace(&stage, ids[0]);

        stage.restart().await;
        stage.until_phase(ids[0], Phase::Clean).await;
        assert_eq!(asked(&stage).len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn the_pull_request_says_that_copilot_has_not_reviewed_it() {
    let missing = "Copilot was meant to review it too.";
    for (bad_requests, is_told) in [(vec![no_copilot(NO_QUOTA, true)], true), (vec![], false)] {
        let plan = Plan {
            bad_requests,
            ..plan()
        };
        let team = Team::new([Turn::plans(), writes(&usual()), nothing_found()]);
        let stage = Stage::with_team(plan, settings(), Some(team));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");
        stage.until_phase(id, Phase::Clean).await;
        let part = stage.world.truth().prs[0].part.clone().expect("a text");
        assert_eq!(part.contains(missing), is_told, "{part}");
        assert!(!part.contains("left."), "why is only for the user: {part}");
    }
}

/// Colleagues read that nobody will review it any more, and then there is a review.
#[tokio::test(start_paused = true)]
async fn the_pull_request_takes_back_that_a_late_review_is_missing() {
    let missing = "Copilot was meant to review it too.";
    let plan = Plan {
        hides_reviewers: true,
        ..plan()
    };
    let team = Team::new([Turn::plans(), writes(&usual()), nothing_found()]);
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let part = |stage: &Stage| stage.world.truth().prs[0].part.clone().expect("a text");
    assert!(part(&stage).contains(missing), "{}", part(&stage));

    stage.world.truth().plan.hides_reviewers = false;
    let is_told = |state: &WorkState| state.saved.work.phase == Phase::Doing(Step::Describe);
    stage.until(id, "telling it", is_told).await;
    stage.until_phase(id, Phase::Clean).await;

    assert!(!part(&stage).contains(missing), "{}", part(&stage));
    assert_eq!(asked(&stage).len(), 1);
}

/// Asks a real one for its words, up to the request.
async fn before_the_request(effort: Option<Effort>) -> (Stage, WorkId) {
    let team = Team::new([Turn::plans(), Turn::builds("+form"), nothing_found()]);
    team.pr.lock().expect("means").copilot = effort;
    let stage = Stage::with_team(plan(), settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
    (stage, id)
}

#[tokio::test(start_paused = true)]
async fn copilot_reads_as_thoroughly_as_the_settings_say() {
    for effort in [Effort::Lite, Effort::Balanced] {
        let (stage, id) = before_the_request(Some(effort)).await;
        stage.until_phase(id, Phase::Clean).await;
        assert_eq!(stage.world.truth().efforts, [effort]);
    }
}

/// The settings change between the choice of the step and its request.
#[tokio::test(start_paused = true)]
async fn once_the_settings_say_no_nobody_asks_copilot() {
    let (stage, id) = before_the_request(None).await;
    sleep(Duration::from_secs(60)).await;
    stage.works.set_settings(Settings::default());

    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(asked(&stage), []);
    assert_eq!(stage.work(id).hold, None);
}

/// What was sent has to be found even if nobody would send it any more.
#[tokio::test(start_paused = true)]
async fn a_lost_request_is_found_after_copilot_was_switched_off() {
    let (stage, id) = before_the_request(Some(Effort::Lite)).await;
    lose_answer(&stage, id, false).await;
    let team = stage.team.as_ref().expect("a team");
    team.pr.lock().expect("means").copilot = None;
    stage.works.set_settings(Settings::default());

    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(asked(&stage).len(), 1);
    assert_eq!(stage.work(id).hold, None);
}

#[tokio::test(start_paused = true)]
async fn a_closed_pull_request_gets_no_request() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage
        .until_phase(ids[0], Phase::Doing(Step::AskCopilot))
        .await;
    stage.world.truth().prs[0].state = State::Closed(fixtures::at(5));
    let hold = stage.until_held(ids[0]).await;
    assert!(matches!(hold, Hold::Needs(Need::PrClosed(_))), "{hold}");
    assert_eq!(asked(&stage), []);
}

/// What became of the request for the old commit says nothing about the new one.
#[tokio::test(start_paused = true)]
async fn a_new_commit_is_asked_for_after_an_unclear_request() {
    let (stage, id) = unclear().await;
    let old = stage.work(id).pushed;
    stage.wish(id, Wish::TakeOver).await;
    {
        let mut truth = stage.world.truth();
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        folder.files.push_str("+yen");
    }
    assert_eq!(stage.works.hand_back(id).await, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let new = stage.work(id).pushed;
    assert_ne!(new, old);
    assert_eq!(asked(&stage), [new.expect("a commit")]);
}

/// The request can still be on its way.
#[tokio::test(start_paused = true)]
async fn a_wish_that_changes_nothing_forgets_no_request() {
    let (stage, id) = unclear().await;
    let before = stage.saved(id).beside.sent;
    assert!(before.is_some());
    stage.works.set_settings(Settings::default());

    let error = stage.works.wish(id, Wish::AskCopilot).await;

    assert!(error.is_err());
    stage.wish(id, Wish::Go).await;
    assert_eq!(stage.saved(id).beside.sent, before);
}
