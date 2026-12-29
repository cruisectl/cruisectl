//! Before a story is built, two agents settle how to check its criteria.

use super::support::*;
use crate::domain::agreed::{
    Agreed, Left, Way, accepted, read_checks, read_objections, read_replies, unanswered,
};
use crate::domain::proof::CriterionId;
use crate::domain::work::*;
use serde_json::{Value, json};

const VISA: &str = "Visa works";
const LOG: &str = "No card number\ngets into a log";

/// Two criteria, each with a check.
fn proposed() -> Agreed {
    let list = Agreed::of(&[VISA.into(), LOG.into()]);
    let checks = json!([
        { "number": 1, "check": { "kind": "test", "what": "pays", "path": "tests/pay.rs" } },
        { "number": 2, "check": { "kind": "run", "what": "Secrets", "path": null } },
    ]);
    let answers = read_checks(&checks, &list).expect("an answer");
    list.with(&answers)
}

/// The reviewer objects to both.
fn objected() -> Agreed {
    let objections = json!([
        { "number": 1, "objection": "It pays with Amex." },
        { "number": 2, "objection": "It never\nreads a log." },
    ]);
    let list = proposed();
    let answers = read_objections(&objections, &list).expect("an answer");
    list.with(&answers)
}

/// The writer gives another check for the first one and keeps the second one.
fn replied() -> Agreed {
    let new = json!({ "kind": "look", "what": "the receipt", "path": null });
    let replies = json!([
        { "number": 1, "check": new, "reason": Value::Null },
        { "number": 2, "check": Value::Null, "reason": "The log is a file." },
    ]);
    let list = objected();
    let answers = read_replies(&replies, &list).expect("an answer");
    list.with(&answers)
}

fn given_up(list: Agreed, left: Left) -> Agreed {
    let failed = unanswered(&list, left);
    list.with(&failed)
}

fn phase(next: &Next) -> Phase {
    assert_eq!(next.work.hold, None);
    next.work.phase
}

fn done(work: &Work, result: Yield) -> Next {
    send(work, &ends(work, StepEnd::Done(result)))
}

fn planned() -> Next {
    let plan = until(queued(), Step::Plan);
    done(&plan, Yield::PlanWithChecks("First the form".into()))
}

fn judging() -> Work {
    until(planned().work, Step::Agree)
}

fn replying() -> Work {
    let next = done(&judging(), Yield::Checks(ChecksLeft::Reply));
    until(next.work, Step::Reply)
}

fn asked(left: ChecksLeft) -> Work {
    done(&judging(), Yield::Checks(left)).work
}

#[test]
fn somebody_else_reads_the_checks_before_the_story_is_built() {
    let next = planned();
    assert_eq!(phase(&next), Phase::Doing(Step::Agree));
    assert!(next.work.waits_for_agent());

    let next = done(&judging(), Yield::Checks(ChecksLeft::Nothing));
    assert_eq!(phase(&next), Phase::Doing(Step::Build));
}

#[test]
fn a_plan_without_checks_is_built_at_once() {
    let plan = until(queued(), Step::Plan);
    let next = done(&plan, Yield::Plan("First the form".into()));
    assert_eq!(phase(&next), Phase::Doing(Step::Build));
}

/// Otherwise the one could talk the other into something.
#[test]
fn only_the_one_who_plans_answers_in_its_conversation() {
    let conversation = |work: &Work| {
        let record = work.step.clone().expect("a step");
        record.before.conversation.expect("a conversation")
    };
    let plan = conversation(&until(queued(), Step::Plan));
    let judge = conversation(&judging());
    assert_ne!(judge.id, plan.id);
    assert!(!judge.is_started);

    let reply = conversation(&replying());
    assert_eq!(reply.id, plan.id);
    assert!(reply.is_started);
    let build = until(replying(), Step::Build);
    assert_eq!(conversation(&build).id, plan.id);
}

#[test]
fn what_is_left_says_who_comes_next() {
    let list = replied();
    for (left, step) in [
        (ChecksLeft::Nothing, Step::Build),
        (ChecksLeft::Plan, Step::Plan),
        (ChecksLeft::Reply, Step::Reply),
    ] {
        let next = done(&judging(), Yield::Checks(left));
        assert_eq!(phase(&next), Phase::Doing(step));
    }
    for (left, step) in [
        (ChecksLeft::Nothing, Step::Build),
        (ChecksLeft::Plan, Step::Plan),
        (ChecksLeft::Reading, Step::Agree),
    ] {
        let next = done(&replying(), Yield::Checks(left));
        assert_eq!(phase(&next), Phase::Doing(step));
    }
    for work in [judging(), replying()] {
        let next = done(&work, Yield::Checks(ChecksLeft::Decision(list.clone())));
        assert_eq!(need(&next.work), &Need::ChecksOpen(list.clone()));
        let next = done(&work, Yield::Checks(ChecksLeft::Unread));
        assert_eq!(need(&next.work), &Need::ChecksUnread);
    }
}

/// The story can have changed while the work waited for its turn.
#[test]
fn a_build_that_could_not_begin_goes_back_to_what_is_left() {
    let build = until(replying(), Step::Build);
    for (left, step) in [
        (ChecksLeft::Plan, Step::Plan),
        (ChecksLeft::Reading, Step::Agree),
        (ChecksLeft::Reply, Step::Reply),
    ] {
        let next = done(&build, Yield::Checks(left));
        assert_eq!(phase(&next), Phase::Doing(step));
    }
    let next = done(&build, Yield::Checks(ChecksLeft::Decision(replied())));
    assert_eq!(need(&next.work), &Need::ChecksOpen(replied()));
}

#[test]
fn a_list_says_what_is_left() {
    let left = |list: Agreed| ChecksLeft::of(&list);
    assert_eq!(left(Agreed::of(&[VISA.into()])), ChecksLeft::Plan);
    assert_eq!(left(proposed()), ChecksLeft::Reading);
    assert_eq!(left(objected()), ChecksLeft::Reply);
    assert_eq!(left(replied()), ChecksLeft::Decision(replied()));
    let list = replied();
    let answer = accepted(&list);
    assert_eq!(left(list.with(&answer)), ChecksLeft::Nothing);
}

/// It would run again and again, and each time costs something.
#[test]
fn a_step_that_did_not_do_its_part_is_a_question() {
    for (work, left) in [
        (judging(), ChecksLeft::Reading),
        (replying(), ChecksLeft::Reply),
        (until(replying(), Step::Build), ChecksLeft::Nothing),
    ] {
        let step = work.step.clone().expect("a step").step;
        let next = done(&work, Yield::Checks(left));
        assert_eq!(need(&next.work), &Need::StepUnclear(step));
    }
    let next = done(&judging(), Yield::Nothing);
    assert_eq!(need(&next.work), &Need::StepUnclear(Step::Agree));
}

#[test]
fn whoever_goes_on_has_the_story_built() {
    for left in [ChecksLeft::Decision(replied()), ChecksLeft::Unread] {
        let next = wish(&asked(left), Wish::Go);
        assert_eq!(phase(&next), Phase::Doing(Step::Build));
    }
}

#[test]
fn an_answer_about_the_checks_goes_to_the_one_who_plans() {
    let answer = || Wish::SendBack("Look at the log".into());
    let next = wish(&asked(ChecksLeft::Decision(replied())), answer());
    assert_eq!(phase(&next), Phase::Doing(Step::Plan));
    let plan = until(next.work, Step::Plan).step.expect("a step");
    assert_eq!(plan.before.told, [order(1, "Look at the log")]);
}

/// No plan can make a list readable.
#[test]
fn an_answer_to_a_list_that_nobody_can_read_does_not_lead_to_the_same_question() {
    let next = wish(&asked(ChecksLeft::Unread), Wish::SendBack("Go".into()));
    assert_eq!(phase(&next), Phase::Doing(Step::Build));
    let build = until(next.work, Step::Build).step.expect("a step");
    assert_eq!(build.before.told, [order(1, "Go")]);
}

/// The one who judges doesn't get it, and it can change the plan.
#[test]
fn an_order_after_a_failed_try_goes_to_the_one_who_plans() {
    for work in [judging(), replying()] {
        let end = StepEnd::GaveUp("No.".into());
        let held = send(&work, &ends(&work, end)).work;
        let next = wish(&held, Wish::SendBack("Only Visa".into()));
        assert_eq!(phase(&next), Phase::Doing(Step::Plan));
    }
}

#[test]
fn the_judge_can_need_another_login_than_the_writer() {
    let login = || StepEnd::Login("claude /login".into());
    let judge = judging();
    let held = send(&judge, &ends(&judge, login())).work;
    assert_eq!(need(&held), &Need::ReviewerLogin("claude /login".into()));
    let reply = replying();
    let held = send(&reply, &ends(&reply, login())).work;
    assert_eq!(need(&held), &Need::Login("claude /login".into()));
}

#[test]
fn a_judgment_that_was_cut_short_is_done_again() {
    for (work, step) in [(judging(), Step::Agree), (replying(), Step::Reply)] {
        let next = after_restart(&work);
        assert_eq!(looks(&next), step);
        let next = send(&next.work, &finds(&next.work, Found::NotDone));
        assert_eq!(phase(&next), Phase::Doing(step));
    }
}

/// If a part of it can't be read, the way begins anew.
#[test]
fn a_damaged_work_settles_its_checks_again() {
    for work in [judging(), replying()] {
        let mut saved = serde_json::to_value(work).expect("write");
        saved["open"] = "damaged".into();
        let work: Work = serde_json::from_value(saved).expect("read");
        assert_eq!(work.phase, Phase::Doing(Step::Folder));
    }
}

#[test]
fn the_question_has_both_sides_beside_each_other() {
    let hold = Hold::Needs(Need::ChecksOpen(replied()));
    let expected = [
        "Criterion: No card number gets into a log\n\
         Check: the run Secrets\n\
         Second agent, against it: It never reads a log.\n\
         Agent that builds, for it: The log is a file.",
        "Criterion: Visa works\n\
         New check, which nobody has read: you look at it: the receipt\n\
         Second agent, against the old one: It pays with Amex.",
    ];
    assert_eq!(hold.unsaid(), expected);
    assert_eq!(hold.details(), Vec::<String>::new());
}

#[test]
fn the_question_says_if_an_agent_gave_no_answer() {
    let unsaid = |list: Agreed| Hold::Needs(Need::ChecksOpen(list)).unsaid();
    let list = Agreed::of(&[VISA.into()]);
    assert_eq!(
        unsaid(given_up(list, Left::Check)),
        ["Criterion: Visa works\nCheck: none, since no agent has said how to check it"]
    );
    assert_eq!(
        unsaid(given_up(proposed(), Left::Reading))[0],
        "Criterion: Visa works\nCheck: a test in tests/pay.rs: pays\nSecond agent: no answer"
    );
    assert_eq!(
        unsaid(given_up(objected(), Left::Reply))[0],
        "Criterion: Visa works\n\
         Check: a test in tests/pay.rs: pays\n\
         Second agent, against it: It pays with Amex.\n\
         Agent that builds, for it: no answer"
    );
}

/// The user can't always make this agent work, and the story doesn't depend on it.
#[test]
fn a_step_that_settles_nothing_is_a_question_of_its_own() {
    let fails = |again| StepEnd::Failed {
        why: "it isn't installed".into(),
        again,
    };
    for work in [judging(), replying()] {
        let step = work.step.clone().expect("a step").step;
        for (end, why) in [
            (fails(false), "it isn't installed"),
            (StepEnd::GaveUp("No.".into()), "No."),
            (
                StepEnd::Limit(LimitKind::Turns),
                "the agent reached its turn limit",
            ),
        ] {
            let held = send(&work, &ends(&work, end)).work;
            let why = why.into();
            assert_eq!(need(&held), &Need::ChecksNotSettled { step, why });
        }

        let mut work = work;
        for _ in 1..TRIES {
            let next = send(&work, &ends(&work, fails(true)));
            assert_eq!(phase(&next), Phase::Doing(step));
            work = until(next.work, step);
        }
        let held = send(&work, &ends(&work, StepEnd::Stalled)).work;
        let why = "the agent kept stalling".into();
        assert_eq!(need(&held), &Need::ChecksNotSettled { step, why });
    }
}

/// Otherwise the first thing that goes wrong would be a question again.
#[test]
fn whoever_settles_the_checks_again_has_all_tries_again() {
    for work in [judging(), replying()] {
        let step = work.step.clone().expect("a step").step;
        let stalls = |work: Work| {
            (1..TRIES).fold(work, |work, _| {
                let next = send(&work, &ends(&work, StepEnd::Stalled));
                assert_eq!(phase(&next), Phase::Doing(step));
                until(next.work, step)
            })
        };
        let work = stalls(work);
        let held = send(&work, &ends(&work, StepEnd::Stalled)).work;
        assert!(matches!(need(&held), Need::ChecksNotSettled { .. }));

        stalls(until(wish(&held, Wish::CheckAgain).work, step));
    }
}

#[test]
fn after_a_step_that_settled_nothing_the_user_goes_on_or_has_it_done_again() {
    for work in [judging(), replying()] {
        let step = work.step.clone().expect("a step").step;
        let held = send(&work, &ends(&work, StepEnd::GaveUp("No.".into()))).work;

        let next = wish(&held, Wish::CheckAgain);
        assert_eq!(phase(&next), Phase::Doing(step));
        let next = wish(&held, Wish::Go);
        assert_eq!(phase(&next), Phase::Doing(Step::Build));
    }
    let other = asked(ChecksLeft::Unread);
    assert_eq!(wish(&other, Wish::CheckAgain).work, other);
}

fn sets(criterion: &str, criteria: &[&str]) -> Wish {
    Wish::SetCheck {
        criterion: CriterionId::of(criterion),
        way: Way::look("The form").expect("a check"),
        criteria: criteria.iter().copied().map(Into::into).collect(),
    }
}

/// Nobody has said how to check these criteria, so the user is asked about each.
fn asked_about(criteria: &[&str]) -> Work {
    let criteria: Vec<String> = criteria.iter().copied().map(Into::into).collect();
    let open = Agreed::of(&criteria);
    let open = open.clone().with(&unanswered(&open, Left::Check));
    asked(ChecksLeft::Decision(open))
}

/// It is an answer to the question, as going on is one.
#[test]
fn the_last_check_of_the_user_is_a_fresh_start() {
    let mut asking = asked_about(&[VISA]);
    asking.counts.failed = 2;

    let next = wish(&asking, sets(VISA, &[VISA])).work;

    assert_eq!(next.counts.failed, 0);
    assert_eq!(next.counts, wish(&asking, Wish::Go).work.counts);
}

/// Nobody can answer for that one any more.
#[test]
fn a_criterion_that_is_gone_keeps_no_question_open() {
    let asking = asked_about(&[VISA, LOG, "Yen work"]);

    let one = wish(&asking, sets(VISA, &[VISA, LOG])).work;
    let Need::ChecksOpen(list) = need(&one) else {
        panic!("{:?}", one.hold);
    };
    assert_eq!(list.points().len(), 2);
    let next = wish(&one, sets(LOG, &[VISA, LOG]));
    assert_eq!(phase(&next), Phase::Doing(Step::Build));
}

/// An agent gets that one before the build, so the user has nothing to decide about it yet.
#[test]
fn a_new_criterion_ends_no_question_about_the_others() {
    let asking = asked_about(&[VISA, LOG]);
    let now = [VISA, LOG, "Yen work"];

    let one = wish(&asking, sets(VISA, &now)).work;
    assert!(matches!(need(&one), Need::ChecksOpen(_)));
    let next = wish(&one, sets(LOG, &now));
    assert_eq!(phase(&next), Phase::Doing(Step::Build));
}

/// Once nothing is open any more, nobody has to say so.
#[test]
fn the_question_ends_with_the_last_check_that_the_user_sets() {
    let asking = asked_about(&[VISA, LOG]);
    let Need::ChecksOpen(open) = need(&asking).clone() else {
        panic!("{:?}", asking.hold);
    };
    let way = || Way::look("The form").expect("a check");
    let set = |criterion| sets(criterion, &[VISA, LOG]);

    let next = wish(&asking, set(VISA));
    let one = open.decided(&CriterionId::of(VISA), way()).expect("a list");
    assert_eq!(need(&next.work), &Need::ChecksOpen(one));
    let next = wish(&next.work, set(LOG));
    assert_eq!(phase(&next), Phase::Doing(Step::Build));

    assert_eq!(wish(&asking, set("Yen work")).work, asking);
    let paused = wish(&judging(), Wish::Pause).work;
    assert_eq!(wish(&paused, set(VISA)).work, paused);
}
