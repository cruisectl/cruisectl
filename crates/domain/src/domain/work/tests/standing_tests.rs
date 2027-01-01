//! A work whose pull request goes to the team at this moment.

use super::judge_tests::until_clean;
use super::noted_tests::noted_at;
use super::support::*;
use super::team_tests::ready;
use crate::domain::work::*;

fn stands(work: &Work) -> Work {
    let next = wish(work, Wish::StandStill);
    assert_eq!(next.order, None);
    assert!(next.work.is_sending);
    next.work
}

/// An agent repairs a failed check of what is pushed already.
fn fixing() -> Work {
    let work = checking(queued());
    until(told(&work, failing(&work, "lint", "bad")).work, Step::Fix)
}

fn sent(told: Told) -> Wish {
    Wish::Sent(told)
}

fn is_free(work: &Work) -> bool {
    !work.is_sending
}

#[test]
fn nothing_begins_before_github_has_answered() {
    let standing = stands(&fixing());
    let next = send(&standing, &well(&standing));
    assert_eq!((next.order, &next.work.step), (None, &None));
    assert_eq!(next.work.hold, None, "the user has nothing to answer");
    let work = next.work;
    for event in [
        Event::Start,
        Event::Time,
        Event::Facts(Box::new(failing(&work, "lint", "bad"))),
        Event::User(Wish::Go),
        Event::User(Wish::SendBack("Round down".into())),
        Event::User(Wish::SendNotes {
            text: String::new(),
            notes: vec![noted_at(7)],
        }),
    ] {
        let next = send_at(&work, &event, minutes(5));
        assert_eq!((next.order, &next.work), (None, &work), "{event:?}");
    }

    // The rest goes on as if nothing had been.
    let freed = wish(&work, Wish::NotSent);
    assert!(is_free(&freed.work));
    assert_eq!(does(&freed), Step::Test);
}

/// A push that has begun can't be stopped, and the team would get what it brings.
#[test]
fn nobody_sends_it_while_a_push_runs() {
    let looking = until(fixing(), Step::Push);
    assert_eq!(looking.step.as_ref().expect("a step").attempt, 0);
    // So far, somebody only looks whether it is there already.
    let standing = stands(&looking);
    let next = send(&standing, &finds(&standing, Found::NotDone));
    assert_eq!((next.order, &next.work.step), (None, &None));
    let freed = wish(&next.work, Wish::NotSent);
    assert_eq!(looks(&freed), Step::Push);

    let pushing = send(&looking, &finds(&looking, Found::NotDone)).work;
    assert!(pushing.is_pushing());
    let next = wish(&pushing, Wish::StandStill);
    assert_eq!((&next.work, next.order), (&pushing, None));
}

#[test]
fn without_a_pull_request_there_is_nothing_to_send() {
    let work = until(queued(), Step::Build);
    for wanted in [Wish::StandStill, sent(Told::default())] {
        let next = wish(&work, wanted);
        assert_eq!((next.work, next.order), (work.clone(), None));
    }
}

/// If it is sent all the same, the user hears of the commit that nobody has seen.
#[test]
fn a_push_that_runs_is_never_left_without_a_word() {
    let work = until(fixing(), Step::Push);
    let work = send(&work, &finds(&work, Found::NotDone)).work;
    let left = work.left_over();
    let next = wish(
        &work,
        sent(Told {
            left,
            points: vec![],
        }),
    );
    let after = send(&next.work, &well(&next.work)).work;
    assert_ne!(after.pushed, work.pushed);
    assert!(matches!(need(&after), Need::NotFinished { .. }));
}

#[test]
fn a_question_is_still_there_if_github_refuses() {
    let held = Work {
        hold: Some(Hold::Needs(Need::NoChange)),
        ..until_clean(&checking(queued()))
    };
    let standing = stands(&held);
    assert_eq!(wish(&standing, Wish::NotSent).work, held);
    let paused = wish(&stands(&fixing()), Wish::Pause).work;
    let freed = wish(&paused, Wish::NotSent);
    assert_eq!(freed.work.hold, Some(Hold::Paused));
    assert_eq!(freed.order, None);
}

#[test]
fn a_question_that_comes_up_meanwhile_stays() {
    let standing = stands(&fixing());
    let gave_up = StepEnd::GaveUp("No card to test with".into());
    let asked = send(&standing, &ends(&standing, gave_up)).work;
    let freed = wish(&asked, Wish::NotSent);
    assert!(matches!(need(&freed.work), Need::GaveUp(_)));
    assert_eq!(freed.order, None);
}

/// A step that still runs is only looked at, and what waited waits on.
#[test]
fn nothing_begins_twice_when_it_goes_on() {
    let freed = wish(&stands(&fixing()), Wish::NotSent);
    assert_eq!(looks(&freed), Step::Fix);

    let until = Some(minutes(60));
    let fixing = fixing();
    let limited = send(&fixing, &ends(&fixing, StepEnd::UsageLimit { until })).work;
    assert!(limited.wait.is_some_and(|wait| wait.until == until));
    let freed = wish(&stands(&limited), Wish::NotSent);
    assert_eq!((freed.work, freed.order), (limited, None));
}

/// Nobody can tell the user to wait for GitHub before they get their folder back.
#[test]
fn the_user_can_still_stop_it() {
    let standing = stands(&fixing());
    for (wanted, hold) in [
        (Wish::Pause, Hold::Paused),
        (Wish::TakeOver, Hold::TakenOver),
    ] {
        let next = wish(&standing, wanted);
        assert_eq!(next.order, Some(Order::Stop));
        assert_eq!(next.work.hold, Some(hold));
    }
    // The user keeps it, also once the team has the pull request.
    let taken = wish(&standing, Wish::TakeOver).work;
    let there = send_knowingly(&taken).work;
    assert_eq!(there.hold, Some(Hold::TakenOver));
    assert!(is_free(&there));
    let dropped = wish(&standing, Wish::Drop).work;
    assert_eq!(dropped.phase, Phase::Dropped);
    assert!(is_free(&dropped));
}

/// People may read it by now, so only the user or GitHub can allow another push.
#[test]
fn if_nobody_knows_whether_it_was_sent_no_push_comes_without_a_word() {
    let standing = stands(&fixing());
    let work = send(&standing, &well(&standing)).work;
    let unclear = wish(&work, Wish::MaybeSent);
    assert_eq!(does(&unclear), Step::Test);
    assert!(is_free(&unclear.work));
    let asked = go_until_held(unclear.work);
    assert!(matches!(need(&asked), Need::NotFinished { left, .. } if left.commit.is_some()));

    // Also if the user wanted the rest when the team had it before.
    let is_finishing = true;
    let finishing = stands(&Work {
        is_finishing,
        ..fixing()
    });
    let unclear = wish(&finishing, Wish::MaybeSent).work;
    assert!(matches!(
        need(&go_until_held(unclear)),
        Need::NotFinished { .. }
    ));

    // GitHub says that it's still a draft, so nothing has happened.
    let clean = until_clean(&checking(queued()));
    let unclear = wish(&stands(&clean), Wish::MaybeSent).work;
    assert!(unclear.is_ready);
    let known = told(&unclear, facts(&unclear)).work;
    assert_eq!(known, clean);
    let known = told(&unclear, ready(facts(&unclear))).work;
    assert_eq!(known.phase, Phase::WithTeam);
}

/// The next engine doesn't know what GitHub has said.
#[test]
fn a_work_does_not_stand_still_for_ever_after_a_crash() {
    let rules = LoopRules::default();
    let standing = stands(&until_clean(&checking(queued())));
    let next = after_restart(&standing).work;
    assert_eq!((next.is_sending, next.is_ready), (false, true));

    let weak = Work {
        hold: Some(Hold::Weakened(vec![WeakId("w".into())])),
        phase: Phase::Doing(Step::Push),
        is_sending: true,
        ..checking(queued())
    };
    let next = after_restart(&weak).work;
    assert_eq!((next.is_sending, next.is_ready), (false, true));
    let next = inspect_anew(&weak, &rules, now()).expect("it asks").work;
    assert_eq!((next.is_sending, next.is_ready), (false, true));
}

/// Nobody has read a question that comes while GitHub answers.
#[test]
fn what_came_up_meanwhile_is_still_a_question() {
    let work = checking(queued());
    let work = Work {
        hold: Some(Hold::Needs(Need::RoundsUsed(vec![open_check("lint")]))),
        open: vec![open_check("lint")],
        ..work
    };
    let sent = wish(&work, sent(Told::default())).work;
    assert_eq!((sent.phase, &sent.hold), (Phase::WithTeam, &None));
    let seen = told(&sent, ready(failing(&work, "lint", "bad"))).work;
    let open = vec![open_check("lint")];
    assert_eq!(need(&seen), &Need::NotCleanWithTeam(open));
}

/// A work that the team had and that is a draft again.
#[test]
fn what_goes_to_the_team_once_more_stands_still_too() {
    let clean = until_clean(&checking(queued()));
    let there = wish(&clean, sent(Told::default())).work;
    let standing = stands(&there);
    assert_eq!(wish(&standing, sent(Told::default())).work, there);
    assert_eq!(wish(&standing, Wish::NotSent).work, there);
}

fn go_until_held(work: Work) -> Work {
    let mut work = work;
    for _ in 0..20 {
        if work.hold.is_some() {
            return work;
        }
        work = send(&work, &well(&work)).work;
    }
    panic!("nobody asks: {work:?}");
}
