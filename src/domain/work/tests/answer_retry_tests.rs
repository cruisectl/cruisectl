//! What was wrong with an answer that was refused for its form, and what the user says about it.

use super::support::*;
use crate::domain::work::*;

fn refused() -> StepEnd {
    StepEnd::WrongForm {
        why: "no answer in the form".into(),
        again: true,
    }
}

fn broken() -> StepEnd {
    StepEnd::Failed {
        why: "it broke".into(),
        again: true,
    }
}

/// Ends each try of the step like this, until the user is asked.
fn asked_after(mut work: Work, step: Step, end: &StepEnd) -> Work {
    while work.hold.is_none() {
        work = until(work, step);
        work = send(&work, &ends(&work, end.clone())).work;
    }
    work
}

fn tell(work: &Work, text: &str) -> Work {
    wish(work, Wish::SendBack(text.into())).work
}

fn guidance(work: &Work) -> Vec<&str> {
    let retry = work.answer_retries.iter();
    let texts = retry.flat_map(|retry| &retry.guidance);
    texts.map(String::as_str).collect()
}

const AGENTS: [Step; 3] = [Step::Plan, Step::Build, Step::Review];

#[test]
fn what_the_user_says_about_a_refused_answer_is_no_order() {
    for step in AGENTS {
        let asked = asked_after(queued(), step, &refused());
        let told = tell(&asked, "Name the steps");
        assert_eq!(told.phase, Phase::Doing(step));
        assert_eq!((told.hold.as_ref(), told.counts.failed), (None, 0));
        assert!(!told.open.iter().any(|open| open.order().is_some()));
        assert_eq!(guidance(&told), ["Name the steps"]);

        let again = tell(&asked_after(told, step, &refused()), "As a list");
        assert_eq!(guidance(&again), ["Name the steps", "As a list"]);
        assert_eq!(again.answer_retries.len(), 1);

        let trying = until(again, step);
        let done = send(&trying, &well(&trying)).work;
        assert_eq!(done.answer_retries, [], "{step:?}");
    }
}

/// An agent that says why it can't go on has answered in the right form.
#[test]
fn an_agent_that_gives_up_has_heard_it() {
    let asked = asked_after(queued(), Step::Build, &refused());
    let trying = until(tell(&asked, "Name the steps"), Step::Build);
    let end = StepEnd::GaveUp("No key".into());
    assert_eq!(send(&trying, &ends(&trying, end)).work.answer_retries, []);
}

#[test]
fn after_any_other_end_it_stays_for_the_next_try() {
    let ends_of = [
        broken(),
        StepEnd::Stalled,
        StepEnd::Unreachable,
        StepEnd::Limit(LimitKind::Time),
        StepEnd::UsageLimit { until: None },
        StepEnd::Login("login".into()),
    ];
    for end in ends_of {
        let asked = asked_after(queued(), Step::Build, &refused());
        let trying = until(tell(&asked, "Name the steps"), Step::Build);
        let ended = send(&trying, &ends(&trying, end.clone())).work;
        assert_eq!(guidance(&ended), ["Name the steps"], "{end:?}");
    }
}

#[test]
fn a_pause_does_not_lose_it() {
    let mut holds = Vec::new();
    for end in [StepEnd::Stopped, refused(), broken()] {
        let asked = asked_after(queued(), Step::Build, &refused());
        let trying = until(tell(&asked, "Name the steps"), Step::Build);
        let paused = wish(&trying, Wish::Pause).work;
        let stopped = send(&paused, &ends(&paused, end)).work;
        assert_eq!(guidance(&stopped), ["Name the steps"]);
        // Nobody knows whether that answer would have had the form.
        assert!(stopped.answer_retries.iter().all(|retry| !retry.is_refused));
        holds.push((stopped.hold.expect("a pause"), stopped.counts.failed));
    }
    assert!(holds.iter().all(|hold| *hold == holds[0]), "{holds:?}");
}

/// The answer that comes can be a good one, and then nobody would hear it.
#[test]
fn while_the_next_try_runs_a_message_is_an_order() {
    let trying = until(queued(), Step::Build);
    let once = send(&trying, &ends(&trying, refused())).work;
    let paused = wish(&until(once, Step::Build), Wish::Pause).work;
    assert!(paused.step.is_some());
    let told = tell(&paused, "Use a list");
    assert_eq!(guidance(&told), [""; 0]);
    assert!(told.open.contains(&order(1, "Use a list")));
}

/// Somebody only looks at the folder in between.
#[test]
fn a_look_at_the_folder_does_not_change_what_a_message_is_about() {
    let trying = until(queued(), Step::Build);
    let looking = send(&trying, &ends(&trying, refused())).work;
    let looking = until(looking, Step::ReadFolder);
    let paused = wish(&looking, Wish::Pause).work;
    let paused = send(&paused, &well(&paused)).work;
    let told = tell(&paused, "Name the steps");
    assert_eq!(guidance(&told), ["Name the steps"]);
}

#[test]
fn after_another_failure_the_user_talks_about_the_code() {
    let asked = asked_after(queued(), Step::Build, &refused());
    let told = tell(&asked, "Name the steps");
    let broke = asked_after(told, Step::Build, &broken());
    let told = tell(&broke, "Use a list");
    assert!(told.open.contains(&order(1, "Use a list")));
    assert_eq!(guidance(&told), ["Name the steps"]);
}

/// The next review is another step, but its answer has to look the same.
#[test]
fn it_waits_while_other_steps_run() {
    let asked = asked_after(queued(), Step::Review, &refused());
    let told = tell(&asked, "Name the criterion");
    let broke = asked_after(told, Step::Review, &broken());
    let told = tell(&broke, "Use a list");
    let reviewed = until(told, Step::Review);
    assert_eq!(guidance(&reviewed), ["Name the criterion"]);
    assert_eq!(send(&reviewed, &well(&reviewed)).work.answer_retries, []);
}

#[test]
fn while_another_step_is_next_a_message_is_an_order() {
    let mut work = asked_after(queued(), Step::Build, &refused());
    work.phase = Phase::Doing(Step::Review);
    let told = tell(&work, "Use a list");
    assert!(told.open.iter().any(|open| open.order().is_some()));
}

#[test]
fn a_refused_answer_leaves_nothing_behind_once_another_try_has_the_form() {
    let trying = until(queued(), Step::Plan);
    let once = send(&trying, &ends(&trying, refused())).work;
    assert!(!once.answer_retries.is_empty());
    let again = until(once, Step::Plan);
    assert_eq!(send(&again, &well(&again)).work.answer_retries, []);
}

/// Whoever reviews hears it, however many answers of another step were refused since.
#[test]
fn each_step_keeps_its_own() {
    let asked = asked_after(queued(), Step::Review, &refused());
    let told = tell(&asked, "Name the criterion");
    let broke = asked_after(told, Step::Review, &broken());
    let fixing = tell(&broke, "Use a list");
    let asked = asked_after(fixing, Step::Fix, &refused());
    let told = tell(&asked, "Name the steps");
    let words = |step| told.answer_retry(step).map(|retry| &retry.guidance[..]);
    assert_eq!(
        words(Step::Review),
        Some(&["Name the criterion".into()][..])
    );
    assert_eq!(words(Step::Fix), Some(&["Name the steps".into()][..]));

    let fixing = until(told, Step::Fix);
    let fixed = send(&fixing, &well(&fixing)).work;
    assert_eq!(guidance(&fixed), ["Name the criterion"]);
}

#[test]
fn the_user_can_know_what_a_message_is_about() {
    let asked = asked_after(queued(), Step::Build, &refused());
    assert_eq!(asked.message_is(), MessageIs::AboutAnswer);
    let broke = asked_after(queued(), Step::Build, &broken());
    assert_eq!(broke.message_is(), MessageIs::Order);

    // Only the last answer counts.
    let mut trying = until(queued(), Step::Build);
    trying.answer_retries = asked_after(queued(), Step::Review, &refused()).answer_retries;
    let building = send(&trying, &ends(&trying, refused())).work;
    let refused_steps = building
        .answer_retries
        .iter()
        .filter(|retry| retry.is_refused);
    let steps: Vec<_> = refused_steps.map(|retry| retry.step).collect();
    assert_eq!(steps, [Step::Build]);
}

#[test]
fn what_was_wrong_with_an_answer_stays_until_another_one_has_the_form() {
    let reason = |work: &Work| {
        let retry = work.answer_retries.first();
        retry.and_then(|retry| retry.reason.clone())
    };
    let other = |why: &str| StepEnd::WrongForm {
        why: why.into(),
        again: true,
    };
    for step in AGENTS {
        let trying = until(queued(), step);
        let once = send(&trying, &ends(&trying, other("no steps"))).work;
        assert_eq!(reason(&once), Some("no steps".into()));

        // This one gave no answer, so nothing is known that is newer.
        let trying = until(once, step);
        let broke = send(&trying, &ends(&trying, broken())).work;
        assert_eq!(reason(&broke), Some("no steps".into()));

        let trying = until(broke, step);
        let twice = send(&trying, &ends(&trying, other("no words"))).work;
        assert_eq!(reason(&twice), Some("no words".into()));
    }
}
