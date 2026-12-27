//! The setup of the work folder, before any agent starts there.

use super::support::*;
use crate::domain::work::*;

fn preparing() -> Work {
    until(queued(), Step::Prepare)
}

fn broken(again: bool) -> StepEnd {
    let why = "the setup failed with exit code 1".into();
    StepEnd::Failed { why, again }
}

#[test]
fn the_setup_comes_before_the_first_agent() {
    let folder = until(queued(), Step::Folder);
    let next = send(&folder, &well(&folder));
    assert_eq!(does(&next), Step::Prepare);
    assert!(!Step::Prepare.needs_agent());

    let next = send(&next.work, &well(&next.work));

    assert_eq!(next.work.phase, Phase::Doing(Step::Readiness));
    assert!(next.work.waits_for_agent());
}

/// The same command would fail again.
#[test]
fn a_failed_setup_asks_and_starts_no_agent() {
    let work = preparing();
    let next = send(&work, &ends(&work, broken(false)));

    assert_eq!(next.order, None);
    let why = "the setup failed with exit code 1".into();
    let step = Step::Prepare;
    assert_eq!(need(&next.work), &Need::StepFailed { step, why });
    assert!(!next.work.waits_for_agent());
    assert_eq!(send(&next.work, &Event::Start).order, None);
}

/// It can have changed files, so somebody looks at them first.
#[test]
fn going_on_runs_the_setup_again() {
    let work = preparing();
    let asked = send(&work, &ends(&work, broken(false))).work;
    for wish in [Wish::Go, Wish::SendBack("Only Visa".into())] {
        let next = super::support::wish(&asked, wish);
        assert_eq!(does(&next), Step::ReadFolder);
        assert_eq!(does(&looked(next)), Step::Prepare);
    }
}

#[test]
fn what_may_pass_is_tried_again() {
    let work = preparing();
    let next = looked(send(&work, &ends(&work, broken(true))));
    assert_eq!(does(&next), Step::Prepare);
    assert_eq!(next.work.hold, None);
}

#[test]
fn a_cut_setup_runs_again_after_a_restart() {
    let next = after_restart(&preparing());
    assert_eq!(looks(&next), Step::Prepare);
    let next = looked(send(&next.work, &finds(&next.work, Found::NotDone)));
    assert_eq!(does(&next), Step::Prepare);
}

/// It had no such step, and nobody sends it back for that.
#[test]
fn a_work_of_an_older_version_goes_on() {
    for step in [Step::Readiness, Step::Plan, Step::Build, Step::Test] {
        let next = after_restart(&until(queued(), step));
        let next = looked(send(&next.work, &finds(&next.work, Found::NotDone)));
        assert_eq!(next.work.phase, Phase::Doing(step));
    }
}

/// Any other end says nothing about the folder.
#[test]
fn only_a_setup_that_worked_lets_an_agent_start() {
    for end in [Yield::Nothing, Yield::Read(Tree("start".into()))] {
        let work = preparing();
        let next = send(&work, &ends(&work, StepEnd::Done(end)));
        assert_eq!(need(&next.work), &Need::StepUnclear(Step::Prepare));
    }
}
