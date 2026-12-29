//! The setup of the work folder, before any agent starts there.

use super::support::*;
use crate::domain::Sha;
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

fn tree(name: &str) -> Tree {
    Tree(name.into())
}

/// The user goes on, and the folder has these files then.
fn goes_on_with(work: &Work, files: &str) -> Next {
    let next = super::support::wish(work, Wish::Go);
    assert_eq!(does(&next), Step::ReadFolder);
    let read = StepEnd::Done(Yield::Read(tree(files)));
    send(&next.work, &ends(&next.work, read))
}

/// Up to the end of the first agent that writes, which leaves these files.
fn built(prepared: Next, files_after: &str) -> Work {
    let building = until(prepared.work, Step::Build);
    let end = StepEnd::Done(files(tree(files_after)));
    send(&building, &ends(&building, end)).work
}

#[test]
fn after_a_takeover_the_setup_still_comes_before_any_agent() {
    let running = super::support::wish(&preparing(), Wish::TakeOver).work;
    let cut = send(&running, &ends(&running, StepEnd::Stopped)).work;
    let work = preparing();
    let asked = send(&work, &ends(&work, broken(false))).work;
    let failed = super::support::wish(&asked, Wish::TakeOver).work;

    for taken in [cut, failed] {
        for files_now in ["start", "changed by the user"] {
            let back = super::support::wish(&taken, super::support::gives_back(tree(files_now)));
            let next = match &back.order {
                Some(Order::LookUp(_)) => send(&back.work, &finds(&back.work, Found::NotDone)),
                _ => back,
            };
            assert_eq!(does(&next), Step::Prepare, "{files_now}");
            assert_eq!(next.work.hold, None);

            let next = send(&next.work, &well(&next.work));
            assert_eq!(next.work.phase, Phase::Doing(Step::Readiness));
            // Neither the user's files nor those from before are older ones of an agent.
            let work = built(next, "with the form");
            assert_eq!((work.hold, work.phase), (None, Phase::Doing(Step::Test)));
        }
    }
}

/// Nothing of an agent can be lost there yet.
#[test]
fn whoever_undoes_what_a_setup_changed_is_not_asked_about_it() {
    let work = preparing();
    let asked = send(&work, &ends(&work, broken(false))).work;
    let cut = after_restart(&preparing()).work;
    let cut = send(&cut, &finds(&cut, Found::NotDone)).work;
    let looked = send(
        &cut,
        &ends(&cut, StepEnd::Done(Yield::Read(tree("with lock")))),
    );

    for next in [goes_on_with(&asked, "with lock"), looked] {
        assert_eq!(does(&next), Step::Prepare);
        let asked = send(&next.work, &ends(&next.work, broken(false))).work;
        let next = goes_on_with(&asked, "start");
        assert_eq!(next.work.hold, None);
        assert_eq!(does(&next), Step::Prepare);

        let next = send(&next.work, &well(&next.work));
        let work = built(next, "with the form");
        assert_eq!((work.hold, work.phase), (None, Phase::Doing(Step::Test)));
    }
}

/// From the first agent on, they can be all that is left of its work.
#[test]
fn files_from_before_an_agent_are_older_ones() {
    let work = preparing();
    let end = Yield::Prepared {
        tree: tree("changed by the user"),
        to_know: None,
    };
    let next = send(&work, &ends(&work, StepEnd::Done(end)));
    let work = built(next, "start");
    let sign = Standstill::OldTree;
    let open = Vec::new();
    assert_eq!(need(&work), &Need::NoProgress { sign, open });
}

/// A damaged work can come back to its setup after agents were there.
#[test]
fn once_an_agent_was_there_older_files_are_a_question_again() {
    let with_commit = |work: Work| Work {
        head: Some(Sha("a commit".into())),
        ..work
    };
    let in_talk = |work: Work| Work {
        conversation: until(queued(), Step::Build).conversation,
        ..work
    };
    for work in [with_commit(preparing()), in_talk(preparing())] {
        let asked = send(&work, &ends(&work, broken(false))).work;
        let next = goes_on_with(&asked, "with lock");
        assert_eq!(does(&next), Step::Prepare);
        let asked = send(&next.work, &ends(&next.work, broken(false))).work;
        let next = goes_on_with(&asked, "start");
        let sign = Standstill::OldTree;
        let open = Vec::new();
        assert_eq!(need(&next.work), &Need::NoProgress { sign, open });
    }
}

#[test]
fn a_damaged_work_gets_its_setup_before_it_goes_on() {
    let damaged = |work: &Work| {
        let mut saved = serde_json::to_value(work).expect("json");
        saved["counts"] = "nonsense".into();
        Work::read(&work.place(), &saved.to_string())
    };
    let work = damaged(&preparing());
    let next = looked(super::support::wish(&work, Wish::Go));
    assert_eq!(does(&next), Step::Folder);
    let next = send(&next.work, &well(&next.work));
    assert_eq!(does(&looked(next)), Step::Prepare);

    let taken = super::support::wish(&preparing(), Wish::TakeOver).work;
    let work = damaged(&taken);
    assert_eq!(work.hold, Some(Hold::TakenOver));
    assert_eq!(does(&looked(hand_back(&work))), Step::Prepare);
}
