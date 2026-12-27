//! What the page of a work says about each try to settle what is open.

use serde_json::json;

use super::fix_tests::{comment, red, remarked, until_fix_waits};
use super::review_tests::*;
use super::*;
use crate::engine::works::page::tried;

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
        let seen = tried(&[comment(), wish.clone()], Some((&end, None))).expect("a try");
        assert_eq!(seen.about, ["your words \"Use the mock\""]);
    }
}

/// Anybody can name a check in a pull request.
#[test]
fn the_name_of_a_check_can_not_control_the_terminal() {
    let check = Open::Check {
        name: "a\u{1b}[31m\u{202e}b".into(),
        run: None,
        job: None,
    };

    let seen = tried(&[check], None).expect("a try");
    assert_eq!(seen.about, ["the check \"a[31mb\""]);
}
