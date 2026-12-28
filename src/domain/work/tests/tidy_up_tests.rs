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
