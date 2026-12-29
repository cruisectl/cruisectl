//! What the user can do at any time.

use super::support::*;
use crate::domain::samples;
use crate::domain::work::*;

#[test]
fn a_pause_stops_the_step_and_goes_on_later() {
    let work = until(queued(), Step::Build);
    let paused = wish(&work, Wish::Pause);
    assert_eq!(paused.order, Some(Order::Stop));
    assert_eq!(paused.work.hold, Some(Hold::Paused));

    let stopped = send(&paused.work, &ends(&paused.work, StepEnd::Stopped)).work;
    // The user knows why, so there is no doubt to tell them about.
    assert_eq!(stopped.hold, Some(Hold::Paused));
    assert_eq!(stopped.wait, None);
    let next = wish(&stopped, Wish::Go);
    assert_eq!(looks(&next), Step::Build);
    let next = looked(send(&next.work, &finds(&next.work, Found::NotDone)));
    assert!(next.work.waits_for_agent());
}

/// The program can also end in its own way before it is stopped.
#[test]
fn a_step_that_the_user_has_stopped_leaves_no_doubt() {
    let failed = StepEnd::Failed {
        why: "killed".into(),
        again: true,
    };
    let ends_of = [StepEnd::Stopped, StepEnd::Stalled, failed];
    let holds = [
        (Hold::Paused, Wish::Pause),
        (Hold::TakenOver, Wish::TakeOver),
    ];
    for step in [Step::Build, Step::Push] {
        let running = until(queued(), step);
        for (end, (hold, asked)) in ends_of
            .iter()
            .flat_map(|end| holds.iter().map(move |it| (end, it)))
        {
            let held = wish(&running, asked.clone()).work;
            assert!(held.was_stopped());

            let ended = send(&held, &ends(&held, end.clone())).work;

            let case = format!("{step:?} {hold:?} {end:?}");
            assert_eq!(
                (ended.hold.as_ref(), &ended.wait),
                (Some(hold), &None),
                "{case}"
            );
            // The user has the folder now, so nobody needs to know what this agent did there.
            let is_over =
                step == Step::Build && *hold == Hold::TakenOver && *end != StepEnd::Stopped;
            assert_eq!(
                (ended.step.is_none(), ended.was_stopped()),
                (is_over, !is_over),
                "{case}"
            );
        }
    }
}

/// A step of a round that is over by now.
#[test]
fn a_step_that_is_left_behind_during_a_pause_leaves_no_doubt() {
    let held = wish(&until(queued(), Step::Build), Wish::Pause).work;
    let step = held.step.clone().map(|record| StepRecord {
        is_left: true,
        ..record
    });
    let held = Work { step, ..held };
    let ended = send(&held, &ends(&held, StepEnd::Stopped)).work;
    assert_eq!((ended.hold, ended.wait), (Some(Hold::Paused), None));
}

/// The commits may be on GitHub, and that is often why the user has a look.
#[test]
fn a_hold_does_not_hide_that_an_end_is_unknown() {
    let pushing = until(queued(), Step::Push);
    let end = StepEnd::Failed {
        why: "no answer".into(),
        again: true,
    };
    let lost = send(&pushing, &ends(&pushing, end)).work;
    assert_eq!(lost.wait.map(|wait| wait.why), Some(Why::StepUnclear));
    // Also after a look that told nothing.
    let looked = send(&lost, &Event::Time).work;
    let looked = send(&looked, &finds(&looked, Found::Unclear)).work;
    // Neither does a pause during the first look after a crash.
    let crashed = after_restart(&pushing).work;
    // It was cruisectl that stopped it here, at its own end.
    let closed = send(&pushing, &ends(&pushing, StepEnd::Stopped)).work;
    // An answer that doesn't belong to its step.
    let building = until(queued(), Step::Build);
    let odd = send(&building, &ends(&building, StepEnd::Done(Yield::Nothing))).work;
    let asks = Hold::Needs(Need::StepUnclear(Step::Build));
    assert_eq!(odd.hold, Some(asks));
    for lost in [lost, looked, crashed, closed, odd] {
        for first in [Wish::Pause, Wish::TakeOver] {
            let held = wish(&lost, first).work;
            assert!(held.step.is_some() && !held.was_stopped());
            let taken = wish(&held, Wish::TakeOver).work;
            assert!(!taken.was_stopped());
        }
    }
    assert!(!pushing.was_stopped());
}

/// The first pause stopped the step, but the user let it go on, and the look told nothing.
#[test]
fn a_look_that_told_nothing_outweighs_an_earlier_pause() {
    let pushing = until(queued(), Step::Push);
    let held = wish(&pushing, Wish::Pause).work;
    let held = send(&held, &ends(&held, StepEnd::Stopped)).work;
    assert!(held.was_stopped());

    let looks = wish(&held, Wish::Go).work;
    let looked = send(&looks, &finds(&looks, Found::Unclear)).work;
    let held = wish(&looked, Wish::Pause).work;
    assert!(held.step.is_some() && !held.was_stopped());
}

/// Nothing begins while GitHub makes a draft ready, but that is no pause of the user.
#[test]
fn an_end_that_is_unknown_stays_so_while_the_team_gets_the_pull_request() {
    let end = StepEnd::Failed {
        why: "no answer".into(),
        again: true,
    };
    for step in [Step::Push, Step::Open] {
        let sending = Work {
            is_sending: true,
            ..until(queued(), step)
        };
        let lost = send(&sending, &ends(&sending, end.clone())).work;
        assert!(lost.step.is_some() && lost.hold.is_none());
        let held = wish(&lost, Wish::Pause).work;
        assert!(!held.was_stopped(), "{step:?}");

        // Who pauses before that end has stopped the step.
        let held = wish(&sending, Wish::Pause).work;
        let held = send(&held, &ends(&held, end.clone())).work;
        assert!(held.was_stopped(), "{step:?}");
    }
}

#[test]
fn a_step_that_ends_during_a_pause_is_not_repeated() {
    let work = until(queued(), Step::Commit);
    let paused = wish(&work, Wish::Pause).work;
    let next = send(&paused, &ends(&paused, StepEnd::Done(good(&paused))));
    assert_eq!(next.order, None);
    assert_eq!(next.work.hold, Some(Hold::Paused));

    assert_eq!(does(&wish(&next.work, Wish::Go)), Step::Inspect);
}

#[test]
fn a_question_is_stronger_than_a_pause() {
    let work = until(queued(), Step::Inspect);
    let paused = wish(&work, Wish::Pause).work;
    let weak = vec![WeakId("a".into())];
    let end = StepEnd::Done(Yield::Inspected(weak.clone()));
    let held = send(&paused, &ends(&paused, end)).work;
    assert_eq!(held.hold, Some(Hold::Weakened(weak)));

    assert_eq!(wish(&held, Wish::Pause), Next::rest(held.clone()));
}

#[test]
fn a_paused_work_ignores_all_but_the_user() {
    let work = wish(&checking(queued()), Wish::Pause).work;
    for event in [
        Event::Start,
        Event::Time,
        Event::Facts(Box::new(failing(&work, "lint", "bad"))),
    ] {
        assert_eq!(send(&work, &event), Next::rest(work.clone()));
    }
    let next = wish(&work, Wish::Go);
    assert_eq!((next.work.phase, next.work.hold), (Phase::Checking, None));
}

#[test]
fn taken_over_nothing_runs_and_afterwards_all_is_tested() {
    for step in [Step::Build, Step::Push, Step::Describe] {
        let work = until(queued(), step);
        let taken = wish(&work, Wish::TakeOver);
        assert_eq!(taken.order, Some(Order::Stop));
        let taken = send(&taken.work, &ends(&taken.work, StepEnd::Stopped)).work;
        for wish in [Wish::Go, Wish::Pause, Wish::SendBack("x".into())] {
            assert_eq!(
                super::support::wish(&taken, wish),
                Next::rest(taken.clone())
            );
        }

        let back = hand_back(&taken);
        assert_eq!(looks(&back), step, "it may have done something");
        let back = send(&back.work, &finds(&back.work, Found::NotDone));
        assert_eq!(does(&back), Step::Test);
        assert_eq!(back.work.hold, None);
        let inspected = until(back.work, Step::Inspect);
        assert_eq!(inspected.pr, work.pr);
    }
}

#[test]
fn taking_over_answers_a_question_about_weakened_checks_by_a_new_look() {
    let work = until(queued(), Step::Inspect);
    let end = StepEnd::Done(Yield::Inspected(vec![WeakId("a".into())]));
    let held = send(&work, &ends(&work, end)).work;
    let back = hand_back(&wish(&held, Wish::TakeOver).work);

    assert_eq!(does(&back), Step::Test);
}

#[test]
fn a_work_without_a_folder_can_not_be_taken_over() {
    let work = queued();
    assert_eq!(wish(&work, Wish::TakeOver), Next::rest(work.clone()));
}

#[test]
fn a_push_can_wait_for_a_yes() {
    let rules = LoopRules {
        ask_before_push: true,
        ..LoopRules::default()
    };
    let work = until(queued(), Step::Inspect);
    let asks = next(&work, &well(&work), &rules, now());
    assert_eq!(asks.order, None);
    assert_eq!(asks.work.hold, Some(Hold::AskPush));

    let yes = next(&asks.work, &Event::User(Wish::Go), &rules, now());
    assert_eq!(looks(&yes), Step::Push);
}

#[test]
fn a_text_for_the_agent_starts_new_rounds() {
    let work = checking(queued());
    let next = told(&work, failing(&work, "lint", "bad"));
    let work = checking(next.work);
    assert_eq!(work.round, 1);
    let back = wish(&work, Wish::SendBack("Use the old form".into())).work;

    assert_eq!(back.phase, Phase::Doing(Step::Fix));
    assert_eq!(back.round, 1, "the first of the new ones");
    assert_eq!(back.open, [order(1, "Use the old form")]);
    let done = checking(back);
    assert_eq!(done.open, [], "the agent was told");
}

#[test]
fn an_answer_to_an_agent_that_gave_up_goes_to_the_same_step() {
    for (step, again) in [
        (Step::Plan, Step::Plan),
        (Step::Build, Step::Build),
        (Step::Commit, Step::Build),
    ] {
        let work = until(queued(), step);
        let work = send(&work, &ends(&work, StepEnd::GaveUp("Which form?".into()))).work;
        let next = wish(&work, Wish::SendBack("The old one".into())).work;
        assert_eq!(next.phase, Phase::Doing(again));
        assert_eq!((next.round, next.hold), (0, None));
    }
}

#[test]
fn a_text_that_comes_during_a_step_is_told_later() {
    let work = until(queued(), Step::Build);
    let paused = wish(&work, Wish::Pause).work;
    let next = wish(&paused, Wish::SendBack("The old one".into()));
    assert_eq!(looks(&next), Step::Build);

    // The step had ended before the agent could read it.
    let next = send(
        &next.work,
        &finds(&next.work, Found::Done(good(&next.work))),
    );
    assert_eq!(next.work.open, [order(1, "The old one")]);
}

#[test]
fn an_empty_text_and_a_text_to_a_running_step_change_nothing() {
    let running = until(queued(), Step::Build);
    let text = Wish::SendBack("The old one".into());
    assert_eq!(wish(&running, text), Next::rest(running.clone()));

    let work = checking(queued());
    let blank = Wish::SendBack(" \n\u{200b}".into());
    assert_eq!(wish(&work, blank), Next::rest(work.clone()));
}

#[test]
fn only_a_work_with_a_pr_can_be_sent() {
    let work = until(queued(), Step::Build);
    assert_eq!(
        wish(&work, Wish::Sent(Told::default())),
        Next::rest(work.clone())
    );

    // The user may send it although it isn't proven to be clean.
    let describing = until(queued(), Step::Describe);
    let sent = wish(&describing, Wish::Sent(Told::default()));
    assert_eq!(sent.work.phase, Phase::WithTeam);
    assert_eq!(sent.order, Some(Order::Stop));
    let end = ends(&sent.work, StepEnd::Done(Yield::Nothing));
    let ended = send(&sent.work, &end).work;
    assert_eq!((ended.phase, ended.step), (Phase::WithTeam, None));
}

#[test]
fn a_dropped_work_stays_dropped() {
    let work = until(queued(), Step::Build);
    let dropped = wish(&work, Wish::Drop).work;
    let ended = send(&dropped, &ends(&dropped, StepEnd::Stopped)).work;
    assert_eq!((ended.phase, &ended.step), (Phase::Dropped, &None));

    for wish in [
        Wish::Go,
        gives_back(last_files(&ended)),
        Wish::Sent(Told::default()),
        Wish::TakeOver,
    ] {
        let next = super::support::wish(&ended, wish);
        assert_eq!(next, Next::rest(ended.clone()));
    }
}

#[test]
fn a_branch_that_was_pushed_before_the_user_took_over_still_gets_its_pr() {
    let work = until(queued(), Step::Open);
    let taken = wish(&work, Wish::TakeOver).work;
    let back = hand_back(&taken).work;
    let back = send(&back, &finds(&back, Found::NotDone)).work;
    let commit = until(back, Step::Commit);
    let end = StepEnd::Done(Yield::Commit(None));

    assert_eq!(looks(&send(&commit, &ends(&commit, end))), Step::Open);
}

/// Another window can still show the question, and `since` is how the engine finds that out.
#[test]
fn a_question_that_was_answered_is_from_another_time() {
    let work = checking(queued());
    let paused = send_at(&work, &Event::User(Wish::Pause), minutes(1)).work;
    assert_eq!(paused.since, minutes(1));
    let next = send_at(&paused, &Event::User(Wish::Go), minutes(2)).work;
    assert_eq!((next.phase, &next.hold), (Phase::Checking, &None));
    assert_eq!(next.since, minutes(2));
    // Nothing has changed after this one.
    let again = send_at(&next, &Event::User(Wish::Go), minutes(3)).work;
    assert_eq!(again.since, minutes(2));

    // The clock of the computer can go back meanwhile.
    let ahead = Work {
        since: minutes(5),
        ..paused
    };
    let next = send_at(&ahead, &Event::User(Wish::Go), now()).work;
    assert_eq!(next.hold, None);
    assert!(next.since > ahead.since);
}

#[test]
fn another_login_goes_on_only_with_a_failed_step_that_depends_on_it() {
    let failed = |step| Need::StepFailed {
        step,
        why: "no".into(),
    };
    let go_as = |seen| Wish::GoAs {
        me: "b2".into(),
        seen,
    };
    let rerun = Step::Rerun { run: 7, attempt: 1 };
    for step in [
        Step::Open,
        Step::Describe,
        Step::AskCopilot,
        rerun,
        Step::Push,
    ] {
        let looked_at = if step == Step::Push { step } else { Step::Open };
        let work = Work {
            hold: Some(Hold::Needs(failed(step))),
            ..until(queued(), looked_at)
        };
        let next = wish(&work, go_as(work.since));
        assert_eq!(next, wish(&work, Wish::Go), "{step:?}");
        assert_eq!(looks(&next), looked_at);
        let another = work.since + jiff::SignedDuration::from_secs(1);
        assert_eq!(wish(&work, go_as(another)), Next::rest(work));
    }
    for hold in [
        Hold::Paused,
        Hold::AskPush,
        Hold::TakenOver,
        Hold::Needs(Need::TestsRed),
        Hold::Needs(failed(Step::Commit)),
        Hold::Needs(failed(Step::Build)),
    ] {
        let work = Work {
            hold: Some(hold),
            ..until(queued(), Step::Push)
        };
        let next = wish(&work, go_as(work.since));
        assert_eq!(next, Next::rest(work));
    }
}

/// The window offers a key by these, and the rules decide what comes of it.
#[test]
fn the_window_offers_a_pause_and_a_way_there_and_back_only_where_they_are_possible() {
    let folder = until(queued(), Step::Folder);
    let build = until(queued(), Step::Build);
    let checking = checking(queued());
    let clean = Work {
        phase: Phase::Clean,
        ..checking.clone()
    };
    let with_team = Work {
        phase: Phase::WithTeam,
        ..checking.clone()
    };
    let begun = [&build, &checking, &clean, &with_team];
    let held = begun.into_iter().flat_map(|work| {
        samples::holds().into_iter().map(|hold| Work {
            hold: Some(hold),
            ..work.clone()
        })
    });
    let over = [Phase::Merged, Phase::Dropped].into_iter();
    let over = over.flat_map(|phase| {
        [None, Some(Hold::TakenOver)].map(|hold| Work {
            phase,
            hold,
            ..checking.clone()
        })
    });
    let all = [queued(), folder].into_iter().chain(held).chain(over);
    for work in all.chain(begun.map(Clone::clone)) {
        let view = WorkView {
            phase: work.phase,
            hold: work.hold.clone(),
            ..samples::work_views().remove(0)
        };
        let does = |what| wish(&work, what) != Next::rest(work.clone());
        let what = format!("{:?} {:?}", work.phase, work.hold);
        let back = gives_back(last_files(&work));
        assert_eq!(view.can_be_taken_over(), does(Wish::TakeOver), "{what}");
        assert_eq!(view.can_be_handed_back(), does(back), "{what}");
        // Where nothing goes on by itself, a pause would only hide that it is done.
        let rests = matches!(work.phase, Phase::Clean | Phase::WithTeam);
        assert_eq!(view.can_pause(), does(Wish::Pause) && !rests, "{what}");
    }
}
