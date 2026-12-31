//! What the page of a work says about each try to settle what is open.

use serde_json::json;

use super::fix_tests::{comment, red, remarked, until_fix_waits};
use super::review_tests::*;
use super::*;
use crate::domain::samples::refused_notes;
use crate::engine::works::page::{Task, tried};

/// What each step of an agent had to settle, the oldest first.
async fn tries(stage: &Stage, id: WorkId) -> Vec<(Step, Tried)> {
    let page = stage.works.page(id).await.expect("a page");
    let steps = page.steps.into_iter();
    let tries = steps.filter_map(|step| Some((step.step, step.tried?)));
    tries.collect()
}

fn about(about: &[&str], fixed: usize, rejected: usize) -> (Step, Tried) {
    let about = about.iter().map(ToString::to_string).collect();
    let tried = Tried {
        about,
        fixed,
        rejected,
    };
    (Step::Fix, tried)
}

#[tokio::test(start_paused = true)]
async fn each_try_says_what_it_was_about_and_what_the_agent_says() {
    let both = Plan {
        talk: remarked("Rounds down.").talk,
        ..red()
    };
    let first = Turn {
        adds: "+fix",
        ..rejects(WHY)
    };
    let turns = [finds_nothing(), first, says("still_there")];
    let (stage, id) = office_in(both, turns).await;
    stage.until_held(id).await;

    let first = about(&["the check \"build\"", "a comment of an AI"], 0, 1);
    assert_eq!(tries(&stage, id).await, [first]);
}

#[tokio::test(start_paused = true)]
async fn every_round_is_a_try_of_its_own() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+x"),
        says("still_there"),
        Turn::fixes("+y"),
        says("gone"),
    ];
    let (stage, id) = office_in(remarked("Rounds down."), turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let one = about(&["a comment of an AI"], 1, 0);
    assert_eq!(tries(&stage, id).await, [one.clone(), one]);
}

#[tokio::test(start_paused = true)]
async fn a_try_that_runs_says_already_what_it_is_about() {
    let (stage, id) = office_in(red(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;

    let first = about(&["the check \"build\""], 0, 0);
    assert_eq!(tries(&stage, id).await, [first]);
}

/// Nobody has tried anything there.
#[tokio::test(start_paused = true)]
async fn a_step_in_which_no_agent_began_is_no_try() {
    let (stage, id) = office_in(red(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().prs[0].state = State::Closed(fixtures::at(5));
    stage.until_held(id).await;

    assert_eq!(tries(&stage, id).await, []);
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_gave_up_has_tried_it() {
    let stuck = Turn::answers(json!({ "cannot": "Which yen?", "answers": [] }));
    let (stage, id) = office([finds_one(), stuck]).await;
    stage.until_held(id).await;

    let first = about(&["a finding of our review"], 0, 0);
    assert_eq!(tries(&stage, id).await, [first]);
}

/// The rounds can end with nothing but this.
#[tokio::test(start_paused = true)]
async fn repairing_our_own_tests_is_a_try() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+fix"),
        Turn::fixes("+repair"),
        finds_nothing(),
    ];
    let (stage, id) = office_in(red(), turns).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().plan.tests_want = Some("+repair".into());
    stage.until_phase(id, Phase::Clean).await;

    let first = about(&["the check \"build\""], 0, 0);
    let second = about(&["the tests that failed"], 0, 0);
    assert_eq!(tries(&stage, id).await, [first, second]);
}

#[tokio::test(start_paused = true)]
async fn repairing_tests_that_a_merge_has_broken_is_a_try() {
    let plan = Plan {
        has_moved_main: true,
        merges_cleanly: true,
        ..plan()
    };
    let turns = [finds_nothing(), Turn::fixes("+repair"), finds_nothing()];
    let (stage, id) = office_in(plan, turns).await;
    let is_pushed = |state: &WorkState| state.saved.work.pushed.is_some();
    stage.until(id, "pushed", is_pushed).await;
    stage.world.truth().plan.tests_want = Some("+repair".into());
    stage.until_phase(id, Phase::Clean).await;

    let only = about(&["the tests that failed"], 0, 0);
    assert_eq!(tries(&stage, id).await, [only]);
}

/// They go along with every order, but the page doesn't name them.
#[tokio::test(start_paused = true)]
async fn answers_to_small_findings_are_not_counted() {
    let three = json!([
        finding("It forgets yen", "high"),
        finding("An odd name", "low"),
        finding("Odd too", "low")
    ]);
    let fixed = |number: u8| json!({ "number": number, "how": "fixed", "reason": null });
    let answers = json!([fixed(1), fixed(2), fixed(3)]);
    let fix = Turn {
        adds: "+yen",
        ..Turn::answers(json!({ "cannot": null, "answers": answers }))
    };
    let gone = |number: u8| json!({ "number": number, "now": "gone", "line": null, "words": "Ok" });
    let turns = [
        review("met", &three, &json!([])),
        fix,
        review("met", &json!([]), &json!([gone(1), gone(2), gone(3)])),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let only = about(&["a finding of our review"], 1, 0);
    assert_eq!(tries(&stage, id).await, [only]);
}

/// Otherwise two tries would stand there for one agent.
#[tokio::test(start_paused = true)]
async fn a_step_that_ended_before_its_agent_began_is_no_try() {
    let turns = [finds_nothing(), Turn::fixes("+fix"), finds_nothing()];
    let (mut stage, id) = office_in(red(), turns).await;
    until_fix_waits(&stage, id).await;
    stage.restart().await;
    let team = stage.team.as_ref().expect("a team");
    *team.story_takes.lock().expect("a time") = Duration::ZERO;
    stage.until_phase(id, Phase::Clean).await;

    let page = stage.works.page(id).await.expect("a page");
    let fixes = page.steps.iter().filter(|step| step.step == Step::Fix);
    assert_eq!(fixes.count(), 2);
    let only = about(&["the check \"build\""], 0, 0);
    assert_eq!(tries(&stage, id).await, [only]);
}

#[test]
fn what_the_agent_never_heard_of_is_not_in_its_try() {
    let wish = Open::Wish {
        id: OrderId(1),
        text: "Use the mock".into(),
    };
    let files = Yield::Files {
        tree: Tree("a".into()),
        answers: Vec::new(),
        not_told: vec![comment()],
        to_know: None,
    };
    // The engine can have ended before the agent, and looked afterwards what is there.
    let ends = [
        StepResult::Said(StepEnd::Done(files.clone())),
        StepResult::Seen(files),
    ];
    for end in ends {
        let task = Task {
            told: vec![comment(), wish.clone()],
            ..Task::default()
        };
        let seen = tried(&task, Some((&end, None))).expect("a try");
        assert_eq!(seen.about, ["your words \"Use the mock\""]);
    }
}

/// The page has a list of its own for them.
#[test]
fn the_answers_to_notes_are_not_counted_as_those_to_comments() {
    let note = refused_notes()[0].point();
    let files = Yield::Files {
        tree: Tree("a".into()),
        answers: vec![Answer {
            point: note.clone(),
            how: Settled::Changed("Renamed it.".into()),
        }],
        not_told: Vec::new(),
        to_know: None,
    };
    let task = Task {
        told: vec![note],
        ..Task::default()
    };
    let end = StepResult::Said(StepEnd::Done(files));
    let seen = tried(&task, Some((&end, None))).expect("a try");
    assert_eq!((seen.fixed, seen.rejected), (0, 0));
}

/// Anybody can name a check in a pull request.
#[test]
fn the_name_of_a_check_can_not_control_the_terminal() {
    let check = Open::Check {
        name: "a\u{1b}[31m\u{202e}b".into(),
        run: None,
        job: None,
    };

    let task = Task {
        told: vec![check],
        ..Task::default()
    };
    let seen = tried(&task, None).expect("a try");
    assert_eq!(seen.about, ["the check \"a[31mb\""]);
}

/// The user can have told the agent something confidential.
#[test]
fn what_an_agent_had_to_do_does_not_get_into_a_log() {
    let (_, tried) = about(&["your words \"Use the mock\""], 1, 0);
    let text = format!("{tried:?}");
    assert!(
        !text.contains("mock") && text.contains("fixed: 1"),
        "{text}"
    );
}

/// Tests that are green again have nothing to do with the next round.
#[tokio::test(start_paused = true)]
async fn repaired_tests_are_not_named_in_the_next_round() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+fix"),
        Turn::fixes("+repair"),
        finds_one(),
        Turn::fixes("+yen"),
        says("gone"),
    ];
    let (stage, id) = office_in(red(), turns).await;
    until_fix_waits(&stage, id).await;
    stage.world.truth().plan.tests_want = Some("+repair".into());
    stage.until_phase(id, Phase::Clean).await;

    let tries = tries(&stage, id).await;
    let last = about(&["a finding of our review"], 1, 0);
    assert_eq!((tries.len(), tries.last()), (3, Some(&last)));
}

#[test]
fn the_list_of_steps_says_that_the_agent_was_sent_on() {
    let task = Task {
        is_sent_on: true,
        had_failed_tests: true,
        ..Task::default()
    };
    let attempt = tried(&task, None).expect("a continuation");
    assert_eq!(
        attempt.about,
        [
            "the tests that failed",
            "another try by cruisectl, because the agent had changed nothing"
        ]
    );
}
