//! An agent looks for a place that is worth tidying up, and there can be none.

use uuid::Uuid;

use super::files_tests::orders;
use super::support::*;
use crate::domain::work::*;
use crate::domain::{OwnTaskKind, StoryKey};

fn planning(story: StoryKey) -> Work {
    until(Work { story, ..queued() }, Step::Plan)
}

fn tidying() -> Work {
    planning(OwnTaskKind::TidyUp.key(Uuid::from_u128(1)))
}

fn finds_nothing(work: &Work) -> Next {
    let nothing = Yield::NothingToTidy("Each file is short".into());
    send(work, &ends(work, StepEnd::Done(nothing)))
}

#[test]
fn nothing_worth_it_makes_no_pull_request() {
    let next = finds_nothing(&tidying());

    assert_eq!(next.work.phase, Phase::Dropped);
    assert_eq!((&next.work.hold, &next.work.step), (&None, &None));
    assert_eq!((next.order, next.work.pr), (None, None));
}

#[test]
fn a_place_that_is_worth_it_is_tidied_up() {
    let work = tidying();
    let next = send(&work, &well(&work));
    assert_eq!(next.work.phase, Phase::Doing(Step::Build));
}

/// Somebody has written it because they want it.
#[test]
fn a_story_or_a_rule_is_never_worth_nothing() {
    for story in [queued().story, OwnTaskKind::Rule.key(Uuid::from_u128(1))] {
        let next = finds_nothing(&planning(story));
        assert_eq!(need(&next.work), &Need::StepUnclear(Step::Plan));
    }
}

/// The agent didn't know of it when it looked.
#[test]
fn what_the_user_has_said_meanwhile_is_not_thrown_away() {
    let paused = wish(&tidying(), Wish::Pause).work;
    let work = orders(&paused, "Look at the sums");

    let next = finds_nothing(&work);

    assert_eq!(next.work.phase, Phase::Doing(Step::Plan));
    let again = until(next.work, Step::Plan);
    let told = &again.step.as_ref().expect("a plan").before.told;
    assert_eq!(*told, [order(1, "Look at the sums")]);
    assert_eq!(finds_nothing(&again).work.phase, Phase::Dropped);
}

/// Before the first push, when its commit is looked at.
fn inspecting() -> Work {
    until(tidying(), Step::Inspect)
}

fn says(work: &Work, result: Yield) -> Next {
    send(work, &ends(work, StepEnd::Done(result)))
}

fn no_tidy_up() -> Yield {
    Yield::NoTidyUp("a test is changed: a.rs".into())
}

#[test]
fn an_agent_is_asked_once_to_take_less() {
    let next = says(&inspecting(), Yield::TooMuchTidied);
    assert_eq!(next.work.phase, Phase::Doing(Step::Build));
    assert!(next.work.counts.is_less_asked);

    let again = until(next.work, Step::Inspect);
    let small = says(&again, Yield::Inspected(Vec::new()));
    assert_eq!(small.work.phase, Phase::Doing(Step::Push));
    let next = says(&again, Yield::TooMuchTidied);
    assert_eq!(next.work.phase, Phase::Dropped);
    assert_eq!((next.work.hold, next.work.pushed), (None, None));
}

#[test]
fn what_is_no_tidy_up_is_thrown_away_at_once() {
    let next = says(&inspecting(), no_tidy_up());
    assert_eq!(next.work.phase, Phase::Dropped);
    assert_eq!((next.work.hold, next.work.pushed), (None, None));
}

/// Its pull request is there, so people decide about it.
#[test]
fn a_story_and_a_pushed_tidy_up_are_never_thrown_away() {
    let story = until(queued(), Step::Inspect);
    let pushed = checking(tidying());
    let pushed = until(orders(&pushed, "Look at the sums"), Step::Inspect);
    for work in [story, pushed] {
        for result in [Yield::TooMuchTidied, no_tidy_up()] {
            let next = says(&work, result);
            assert_eq!(need(&next.work), &Need::StepUnclear(Step::Inspect));
        }
    }
}

/// An agent has done it already, or none was told yet.
#[test]
fn a_tidy_up_that_the_user_works_on_is_a_question() {
    for (step, done) in [(Step::Plan, 1), (Step::Build, 0)] {
        let paused = wish(&until(tidying(), step), Wish::Pause).work;
        let work = until(orders(&paused, "Look at the sums"), Step::Inspect);
        assert_eq!((work.carried_out.len(), work.open.len()), (done, 1 - done));

        let next = says(&work, no_tidy_up());
        let why = "a test is changed: a.rs".into();
        let step = Step::Inspect;
        assert_eq!(need(&next.work), &Need::StepFailed { step, why });
    }
}
