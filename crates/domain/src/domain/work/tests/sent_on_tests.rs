//! An agent that stops without a change and without a reason is sent on once.

use super::noted_tests::noted_at;
use super::support::*;
use crate::domain::work::*;

/// The agent ends like this and says nothing that it needs.
fn stops(work: &Work) -> Next {
    says(work, Vec::new())
}

fn says(work: &Work, answers: Vec<Answer>) -> Next {
    let end = StepEnd::Done(with_answers(last_files(work), answers));
    send(work, &ends(work, end))
}

fn is_sent_on(work: &Work) -> bool {
    let record = work.step.as_ref().expect("an open step");
    record.before.is_sent_on
}

/// The agent that goes on because it has done nothing.
fn sent_on(next: Next, step: Step) -> Work {
    assert_eq!(
        (&next.work.hold, next.work.phase),
        (&None, Phase::Doing(step))
    );
    let work = until(next.work, step);
    assert!(is_sent_on(&work));
    work
}

fn tests_fail(work: &Work) -> Next {
    let (tree, passed) = (last_files(work), false);
    let red = StepEnd::Done(Yield::Tested { tree, passed });
    send(work, &ends(work, red))
}

/// The agent breaks off, and these files are in the folder then.
fn breaks_off(work: &Work, left: &str) -> Next {
    let why = "it crashed".into();
    let failed = StepEnd::Failed { why, again: true };
    let look = until(send(work, &ends(work, failed)).work, Step::ReadFolder);
    let left = StepEnd::Done(Yield::Read(Tree(left.into())));
    send(&look, &ends(&look, left))
}

/// The user has paused it while the agent was at work.
fn stopped(work: &Work) -> Work {
    let paused = wish(work, Wish::Pause).work;
    send(&paused, &ends(&paused, StepEnd::Stopped)).work
}

fn finding(id: &str) -> Open {
    Open::Finding(FindingId(id.into()))
}

fn answer(point: &Open, how: Settled) -> Answer {
    let point = point.clone();
    Answer { point, how }
}

/// An agent begins to repair these points of a pushed commit.
fn repairs(open: Vec<Open>) -> Work {
    let work = checking(queued());
    let turn = super::super::turn::Turn {
        rules: &LoopRules::default(),
        now: now(),
    };
    until(turn.start_round(Work { open, ..work }).work, Step::Fix)
}

fn nothing_changed(open: Vec<Open>) -> Need {
    let sign = Standstill::NothingChanged;
    Need::NoProgress { sign, open }
}

#[test]
fn an_agent_that_builds_nothing_is_sent_on_once_in_the_same_conversation() {
    let build = until(queued(), Step::Build);
    let conversation = |work: &Work| {
        let record = work.step.as_ref().expect("an open step");
        record.before.conversation.expect("a conversation")
    };
    let again = sent_on(stops(&build), Step::Build);
    assert_eq!(conversation(&again).id, conversation(&build).id);
    assert!(conversation(&again).is_started);

    // The tests would only say how the main branch is, and another agent would get their output
    // if they are red there.
    let next = stops(&again);
    assert_eq!(need(&next.work), &Need::NoChange);
    assert_eq!(next.order, None);
    let work = next.work;
    // Both tries count for the limits.
    assert_eq!(work.spent.seconds, build.spent.seconds + 2);

    // Whoever goes on after the question has another try, which is their own.
    let theirs = until(wish(&work, Wish::Go).work, Step::Build);
    assert!(!is_sent_on(&theirs));
}

#[test]
fn an_agent_that_says_what_it_needs_is_not_sent_on() {
    let build = until(queued(), Step::Build);
    let reason = "I need write access".to_owned();
    let next = send(&build, &ends(&build, StepEnd::GaveUp(reason.clone())));
    assert_eq!(need(&next.work), &Need::GaveUp(reason));

    // The reason why a comment is wrong is one too.
    let (wrong, silent) = (finding("wrong"), finding("silent"));
    let fix = repairs(vec![wrong.clone(), silent.clone()]);
    let reason = Settled::Rejected("It is on purpose".into());
    let next = says(&fix, vec![answer(&wrong, reason)]);
    assert_eq!(need(&next.work), &nothing_changed(vec![wrong, silent]));
}

#[test]
fn nobody_is_sent_on_at_a_limit_or_during_a_pause() {
    let build = until(queued(), Step::Build);
    let event = Event::Ended {
        step: build.step.as_ref().expect("an open step").id,
        end: StepEnd::Done(files(last_files(&build))),
        spent: Spent {
            seconds: 30,
            micro_dollars: Some(100),
            ..Spent::default()
        },
    };
    let default = LoopRules::default;
    let time = LoopRules {
        seconds: build.spent.seconds + 30,
        ..default()
    };
    let money = LoopRules {
        micro_dollars: 100,
        ..default()
    };
    for rules in [time, money] {
        let next = next(&build, &event, &rules, now());
        assert_eq!(next.order, None);
        assert!(matches!(need(&next.work), Need::WorkLimit(_)));
    }

    let paused = wish(&build, Wish::Pause).work;
    let next = send(&paused, &event);
    assert_eq!((next.order, &next.work.hold), (None, &Some(Hold::Paused)));
    let theirs = until(wish(&next.work, Wish::Go).work, Step::Build);
    assert!(!is_sent_on(&theirs));
}

#[test]
fn a_claim_alone_does_not_save_an_agent_from_being_sent_on() {
    let point = finding("one");
    let fixed = || vec![answer(&point, Settled::Fixed)];
    let fix = repairs(vec![point.clone()]);
    let again = sent_on(says(&fix, fixed()), Step::Fix);
    assert_eq!(again.open, std::slice::from_ref(&point));
    let next = says(&again, fixed());
    assert_eq!(need(&next.work), &nothing_changed(vec![point.clone()]));
}

#[test]
fn files_of_an_earlier_try_of_the_same_repair_are_no_standstill() {
    let conflict = Open::Conflict(vec!["a.rs".into()]);
    for point in [finding("one"), open_check("lint"), conflict] {
        let fix = repairs(vec![point.clone()]);
        let again = until(breaks_off(&fix, "repaired").work, Step::Fix);
        let next = stops(&again);
        assert_eq!(next.work.hold, None, "{point:?}");
        assert_eq!(next.work.phase, Phase::Doing(Step::Test), "{point:?}");
    }
    // The first try has come to nothing, so the files are still those before it.
    let fix = repairs(vec![finding("one")]);
    let again = until(breaks_off(&fix, &last_files(&fix).0).work, Step::Fix);
    sent_on(stops(&again), Step::Fix);
}

#[test]
fn an_order_that_an_earlier_try_has_begun_does_not_count_for_a_new_one() {
    let work = wish(&checking(queued()), Wish::SendBack("First".into())).work;
    let fix = until(work, Step::Fix);
    let again = until(breaks_off(&fix, "first").work, Step::Fix);
    let both = wish(&stopped(&again), Wish::SendBack("Second".into())).work;
    let both = until(send(&both, &finds(&both, Found::NotDone)).work, Step::Fix);
    assert_eq!(both.open.len(), 2);
    let again = sent_on(stops(&both), Step::Fix);
    assert_eq!(again.open.len(), 2);
    let next = stops(&again);
    assert_eq!(need(&next.work), &nothing_changed(vec![order(2, "Second")]));
}

#[test]
fn an_order_that_the_agent_has_not_heard_of_does_not_send_it_on() {
    let point = finding("one");
    let fix = repairs(vec![point.clone()]);
    let again = until(breaks_off(&fix, "repaired").work, Step::Fix);
    let more = || Wish::SendBack("Second".into());

    // The user says it while the agent comes to its end.
    let late = wish(&wish(&again, Wish::Pause).work, more()).work;
    let next = stops(&late);
    assert_eq!(next.work.phase, Phase::Doing(Step::Test));
    assert_eq!(next.work.open, [order(1, "Second")]);

    // It couldn't be passed on.
    let both = wish(&stopped(&again), more()).work;
    let both = until(send(&both, &finds(&both, Found::NotDone)).work, Step::Fix);
    let end = StepEnd::Done(Yield::Files {
        tree: last_files(&both),
        answers: Vec::new(),
        not_told: vec![order(1, "Second")],
        to_know: None,
    });
    let next = send(&both, &ends(&both, end));
    assert_eq!(next.work.phase, Phase::Doing(Step::Test));
    assert_eq!(next.work.open, [order(1, "Second")]);
}

/// Whatever the agent says about something else.
#[test]
fn an_order_that_came_during_an_empty_build_is_heard_before_anybody_is_asked() {
    let build = until(queued(), Step::Build);
    let paused = wish(&build, Wish::Pause).work;
    let late = wish(&paused, Wish::SendBack("Second".into())).work;
    let reason = Settled::Rejected("It is on purpose".into());

    let next = says(&late, vec![answer(&finding("one"), reason)]);

    // Not even the tests come before it.
    assert_eq!(
        (&next.work.hold, next.work.phase),
        (&None, Phase::Doing(Step::Build))
    );
    let build = until(next.work, Step::Build);
    let record = build.step.as_ref().expect("an open step");
    assert_eq!(record.before.told, [order(1, "Second")]);
}

#[test]
fn an_agent_that_leaves_red_tests_as_they_are_is_sent_on_and_then_the_user_is_asked() {
    let build = until(tests_fail(&until(queued(), Step::Test)).work, Step::Build);
    let again = sent_on(stops(&build), Step::Build);
    let next = stops(&again);
    // They failed once, so the question for the third time would be wrong.
    assert_eq!(need(&next.work), &nothing_changed(Vec::new()));
    assert_eq!(next.order, None);
    let next = wish(&next.work, Wish::Go);
    assert_eq!(next.work.phase, Phase::Doing(Step::Test));
}

#[test]
fn tests_run_again_if_an_earlier_try_has_changed_the_files() {
    let build = until(tests_fail(&until(queued(), Step::Test)).work, Step::Build);
    let again = until(breaks_off(&build, "repaired").work, Step::Build);
    let next = stops(&again);
    assert_eq!(next.work.hold, None);
    assert_eq!(next.work.phase, Phase::Doing(Step::Test));

    // Somebody has stopped it, so it hasn't failed.
    let on = wish(&stopped(&build), Wish::Go).work;
    let look = until(
        send(&on, &finds(&on, Found::NotDone)).work,
        Step::ReadFolder,
    );
    let left = StepEnd::Done(Yield::Read(Tree("repaired".into())));
    let again = until(send(&look, &ends(&look, left)).work, Step::Build);
    let next = stops(&again);
    assert_eq!(next.work.phase, Phase::Doing(Step::Test));
}

#[test]
fn an_agent_that_was_sent_on_stays_so_until_it_comes_to_an_end() {
    let point = finding("one");
    let fix = repairs(vec![point.clone()]);
    let again = sent_on(stops(&fix), Step::Fix);

    let out = send(&again, &ends(&again, StepEnd::Unreachable)).work;
    let wait = out.wait.expect("a wait");
    assert_eq!(wait.why, Why::Unreachable);
    let later = wait.until.unwrap_or(minutes(24 * 60));
    let back = send_at(&out, &Event::Time, later).work;
    let after_outage = until(back, Step::Fix);

    let same = last_files(&again).0;
    let after_crash = until(breaks_off(&again, &same).work, Step::Fix);

    let lost = send(&again, &finds(&again, Found::NotDone)).work;
    let after_restart = until(lost, Step::Fix);

    for work in [after_outage, after_crash, after_restart] {
        assert!(is_sent_on(&work));
        let next = stops(&work);
        assert_eq!(need(&next.work), &nothing_changed(vec![point.clone()]));
    }
}

/// Otherwise it hears that the last try has changed no file, and so does the user.
#[test]
fn a_try_that_leaves_something_behind_is_no_unchanged_one() {
    let build = until(queued(), Step::Build);
    let build = sent_on(stops(&build), Step::Build);
    let fix = sent_on(stops(&repairs(vec![finding("one")])), Step::Fix);
    for (again, step) in [(build, Step::Build), (fix, Step::Fix)] {
        let after_crash = until(breaks_off(&again, "half").work, step);

        let lost = send(&again, &finds(&again, Found::NotDone)).work;
        let look = until(lost, Step::ReadFolder);
        let left = StepEnd::Done(Yield::Read(Tree("half".into())));
        let after_restart = until(send(&look, &ends(&look, left)).work, step);

        for work in [after_crash, after_restart] {
            assert!(!is_sent_on(&work), "{step:?}");
            assert_eq!(stops(&work).work.phase, Phase::Doing(Step::Test));
        }
    }
}

#[test]
fn each_repair_and_each_go_of_the_user_has_a_second_try() {
    let fix = repairs(vec![finding("one")]);
    let again = sent_on(stops(&fix), Step::Fix);

    let changes = StepEnd::Done(files(Tree("repaired".into())));
    let test = until(send(&again, &ends(&again, changes)).work, Step::Test);
    let next = until(tests_fail(&test).work, Step::Fix);
    assert!(!is_sent_on(&next));
    sent_on(stops(&next), Step::Fix);

    let limit = send(&again, &ends(&again, StepEnd::Limit(LimitKind::Time)));
    let theirs = until(wish(&limit.work, Wish::Go).work, Step::Fix);
    assert!(!is_sent_on(&theirs));
    sent_on(stops(&theirs), Step::Fix);
}

#[test]
fn a_note_without_an_answer_counts_as_refused_only_after_the_second_try() {
    let note = Open::Noted {
        id: OrderId(1),
        note: noted_at(7),
    };
    let fix = repairs(vec![note.clone()]);
    let again = sent_on(stops(&fix), Step::Fix);
    assert_eq!(again.open, [note]);
    assert_eq!(again.refused_notes, []);
    let next = stops(&again);
    assert_eq!(next.work.open, []);
    assert_eq!(next.work.refused_notes.len(), 1);
}

#[test]
fn a_step_without_an_agent_sends_nobody_on() {
    let work = Work {
        counts: Counts {
            is_red: true,
            ..Counts::default()
        },
        ..repairs(Vec::new())
    };
    let event = Event::Ended {
        step: work.step.as_ref().expect("an open step").id,
        end: StepEnd::Done(files(last_files(&work))),
        spent: Spent::NO_AGENT,
    };
    let next = send(&work, &event);
    assert_eq!(need(&next.work), &nothing_changed(Vec::new()));
}

#[test]
fn being_sent_on_is_no_failed_try() {
    let build = until(queued(), Step::Build);
    let same = last_files(&build).0;
    let second = until(breaks_off(&build, &same).work, Step::Build);
    assert_eq!(second.step.as_ref().expect("a build").attempt, 2);
    let again = sent_on(stops(&second), Step::Build);
    assert_eq!(again.step.expect("a build").attempt, 1);
}
