//! The review by Copilot: how often it is asked, and what happens without it.

use jiff::Timestamp;

use super::support::*;
use crate::domain::work::*;
use crate::domain::{CopilotReview, Gap, Sha};

const NO_QUOTA: &str = "You have no reviews by Copilot left.";
const LATER: &str = "Copilot can't review right now.";

fn rules() -> LoopRules {
    LoopRules {
        copilot: true,
        ..LoopRules::default()
    }
}

fn tell(work: &Work, event: &Event, at: Timestamp) -> Next {
    next(work, event, &rules(), at)
}

/// The first request is about to go out.
fn asking() -> Work {
    let work = until(queued(), Step::Open);
    let next = tell(&work, &well(&work), now());
    let next = tell(&next.work, &well(&next.work), now());
    let next = tell(&next.work, &well(&next.work), now());
    assert_eq!(does(&next), Step::AskCopilot);
    next.work
}

fn refused(work: &Work, refusal: Refusal, at: Timestamp) -> Next {
    let why = match refusal {
        Refusal::Lasting => NO_QUOTA,
        _ => LATER,
    };
    let why = why.into();
    let end = StepEnd::Done(Yield::CopilotRefused { why, refusal });
    tell(work, &ends(work, end), at)
}

/// Lets all go well until GitHub has to say something.
fn go_on(work: Work, at: Timestamp) -> Work {
    let mut work = work;
    for _ in 0..50 {
        if work.phase == Phase::Checking {
            return work;
        }
        work = tell(&work, &well(&work), at).work;
    }
    panic!("it never gets there: {work:?}");
}

/// All is fine apart from the review by Copilot.
fn shows(work: &Work, review: CopilotReview, at: Timestamp) -> Next {
    let copilot = review;
    let facts = Facts {
        copilot,
        ..facts(work)
    };
    tell(work, &Event::Facts(Box::new(facts)), at)
}

/// The same, and GitHub names the gap that comes with it.
fn shows_gap(work: &Work, review: CopilotReview, gap: Gap, at: Timestamp) -> Next {
    let mut facts = Facts {
        copilot: review,
        ..facts(work)
    };
    facts.evidence.gaps.push(gap);
    tell(work, &Event::Facts(Box::new(facts)), at)
}

/// Copilot was asked, and our own review is done.
fn asked() -> Work {
    go_on(asking(), now())
}

fn unclear() -> CopilotReview {
    CopilotReview::Unclear("Copilot encountered an error".into())
}

fn unclear_gap() -> Gap {
    Gap::AiReviewUnclear {
        who: "Copilot".into(),
        says: "Copilot encountered an error".into(),
    }
}

fn is_clean(next: &Next) -> bool {
    next.work.described == next.work.pushed
}

#[test]
fn a_finished_review_makes_the_commit_clean() {
    let work = asked();
    assert_eq!(work.copilot.part(), CopilotPart::Asks);
    let next = shows(&work, CopilotReview::Finished, now());
    assert!(is_clean(&next), "{next:?}");
}

#[test]
fn a_review_that_runs_is_waited_for() {
    let next = shows(&asked(), CopilotReview::Waiting, minutes(20));
    assert_eq!(next.work.wait.map(|wait| wait.why), Some(Why::AiReview));
    assert!(!is_clean(&next));
}

/// In the first minute after a change, not all is read yet.
#[test]
fn what_could_not_be_read_is_neither_fine_nor_asked_again() {
    let next = shows(&asked(), CopilotReview::NotRead, minutes(20));
    assert_eq!(next.work.wait.map(|wait| wait.why), Some(Why::Unreachable));
    assert_eq!(next.order, None);
}

/// Each request costs money.
#[test]
fn a_request_that_shows_no_review_is_not_sent_again() {
    for review in [CopilotReview::None, CopilotReview::Old] {
        let work = asked();
        let next = shows(&work, review.clone(), minutes(9));
        assert_eq!(next.work.wait.map(|wait| wait.why), Some(Why::AiReview));

        let gap = Gap::AiReviewOutdated("Copilot".into());
        let next = shows_gap(&work, review, gap, minutes(10));
        assert!(is_clean(&next), "{next:?}");
        let part = next.work.copilot.part();
        assert!(matches!(part, CopilotPart::LeftOut(_)), "{part:?}");
    }
}

/// Copilot can break off, and then a second try helps.
#[test]
fn a_review_that_broke_off_is_asked_for_once_more() {
    let work = asked();
    let next = shows(&work, unclear(), now());
    assert_eq!(looks(&next), Step::AskCopilot);
    let next = tell(&next.work, &finds(&next.work, Found::NotDone), minutes(1));
    assert_eq!(does(&next), Step::AskCopilot);

    // Our own review of this commit is done.
    let next = tell(&next.work, &well(&next.work), minutes(1));
    assert_eq!(next.work.phase, Phase::Checking);

    let next = shows_gap(&next.work, unclear(), unclear_gap(), minutes(30));
    assert!(is_clean(&next), "{next:?}");
    let part = next.work.copilot.part();
    assert!(matches!(part, CopilotPart::LeftOut(_)), "{part:?}");
}

/// Another request would hear the same.
#[test]
fn a_review_in_which_copilot_refuses_is_not_asked_for_again() {
    let review = CopilotReview::Refused("Copilot was unable to review this.".into());
    let next = shows(&asked(), review, now());
    assert!(is_clean(&next), "{next:?}");
    let expected = "Copilot says: \"Copilot was unable to review this\".".into();
    assert_eq!(next.work.copilot.part(), CopilotPart::LeftOut(expected));
}

#[test]
fn without_quota_the_whole_work_goes_on_without_copilot() {
    let next = refused(&asking(), Refusal::Lasting, now());
    assert_eq!(next.work.hold, None);
    assert_eq!(next.work.phase, Phase::Doing(Step::Review));
    let work = go_on(next.work, now());
    assert_eq!(work.copilot.part(), CopilotPart::Off(NO_QUOTA.into()));
    let gap = Gap::AiReviewOutdated("Copilot".into());
    let next = shows_gap(&work, CopilotReview::Old, gap, minutes(60));
    assert!(is_clean(&next), "{next:?}");

    // Nor does it ask for the next commit.
    let work = asked_for_more(&next.work);
    assert_eq!(work.phase, Phase::Doing(Step::Review));
    let head = work.pushed.clone().expect("a commit");
    assert!(work.copilot.is_missing(&head));
}

/// The user wants something, and that is pushed.
fn asked_for_more(work: &Work) -> Work {
    let work = go_on(work.clone(), now());
    let wish = Event::User(Wish::SendBack("Also the form".into()));
    let mut work = tell(&work, &wish, now()).work;
    let old = work.pushed.clone();
    for _ in 0..50 {
        if work.pushed != old {
            return work;
        }
        work = tell(&work, &well(&work), now()).work;
    }
    panic!("it is never pushed: {work:?}");
}

#[test]
fn a_busy_copilot_is_asked_again_later_and_our_review_goes_on_meanwhile() {
    let next = refused(&asking(), Refusal::ForNow, now());
    assert_eq!(next.work.phase, Phase::Doing(Step::Review));
    let work = go_on(next.work, now());
    assert_eq!(work.copilot.part(), CopilotPart::AsksAgain(LATER.into()));

    let early = shows(&work, CopilotReview::None, minutes(9));
    let why = early.work.wait.map(|wait| wait.why);
    assert_eq!(why, Some(Why::AiReview));
    let next = shows(&work, CopilotReview::None, minutes(10));
    assert_eq!(looks(&next), Step::AskCopilot);
}

/// How often it is asked until the work goes on without a review.
fn requests_until_left_out(refusal: Refusal) -> usize {
    let mut work = asking();
    for nth in 1..20 {
        let at = |minute| minutes(i64::try_from(nth).expect("few") * 20 + minute);
        let next = refused(&work, refusal, at(0));
        assert_eq!(next.work.hold, None);
        work = go_on(next.work, at(0));
        let next = shows(&work, CopilotReview::None, at(15));
        if is_clean(&next) {
            assert_eq!(next.work.copilot.part(), CopilotPart::LeftOut(LATER.into()));
            return nth;
        }
        assert_eq!(looks(&next), Step::AskCopilot);
        work = tell(&next.work, &finds(&next.work, Found::NotDone), at(15)).work;
    }
    panic!("it asks without an end");
}

#[test]
fn a_refusal_comes_to_an_end() {
    assert_eq!(requests_until_left_out(Refusal::ForNow), 6);
    assert_eq!(requests_until_left_out(Refusal::Unknown), 2);
}

/// It was only left out for the commit before.
#[test]
fn the_next_commit_is_asked_for_again() {
    let next = shows(&asked(), CopilotReview::None, minutes(10));
    let work = asked_for_more(&next.work);
    assert_eq!(work.phase, Phase::Doing(Step::AskCopilot));
    assert_eq!(work.copilot.part(), CopilotPart::LeftOut(part_text(&next)));
}

fn part_text(next: &Next) -> String {
    match next.work.copilot.part() {
        CopilotPart::LeftOut(why) => why,
        part => panic!("{part:?}"),
    }
}

/// A fix makes a new commit, and that needs a review of its own.
#[test]
fn nobody_pays_for_a_review_while_something_else_is_open() {
    let next = refused(&asking(), Refusal::ForNow, now());
    let work = go_on(next.work, now());
    let facts = failing(&work, "build", "no");
    let next = tell(&work, &Event::Facts(Box::new(facts)), minutes(20));
    assert_eq!(next.work.phase, Phase::Doing(Step::Fix));
}

/// Our reviewer can have to read a commit twice.
#[test]
fn another_look_of_our_reviewer_asks_copilot_nothing() {
    let work = asked();
    let facts = Facts {
        wants_review: true,
        copilot: CopilotReview::Finished,
        ..facts(&work)
    };
    let next = tell(&work, &Event::Facts(Box::new(facts)), now());
    assert_eq!(next.work.phase, Phase::Doing(Step::Review));
}

/// Our own review is over, so its limit is none for Copilot.
#[test]
fn a_late_request_is_no_review_of_ours() {
    let next = refused(&asking(), Refusal::ForNow, now());
    let work = go_on(next.work, now());
    let counts = Counts {
        reviews: REVIEWS,
        ..work.counts
    };
    let work = Work { counts, ..work };
    let next = shows(&work, CopilotReview::None, minutes(10));
    assert_eq!(next.work.hold, None);
    assert_eq!(looks(&next), Step::AskCopilot);
}

#[test]
fn a_change_of_the_settings_counts_before_the_next_request() {
    let work = until(queued(), Step::Open);
    let looked = tell(&work, &well(&work), now());
    let looked = tell(&looked.work, &well(&looked.work), now());
    assert_eq!(looks(&looked), Step::AskCopilot);
    let next = send(&looked.work, &finds(&looked.work, Found::NotDone));
    assert_eq!(next.work.phase, Phase::Doing(Step::Review));
    assert_eq!(next.work.counts.failed, 0);

    // Nor is it asked again.
    let next = refused(&asking(), Refusal::ForNow, now());
    let work = go_on(next.work, now());
    let next = send_at(&work, &Event::Facts(Box::new(facts(&work))), minutes(20));
    assert!(is_clean(&next), "{next:?}");
}

/// GitHub got nothing, so a later try is no second one.
#[test]
fn without_a_connection_it_waits_and_looks_again_without_a_failed_try() {
    let work = asking();
    let next = tell(&work, &ends(&work, StepEnd::Unreachable), now());
    assert_eq!(next.work.wait.map(|wait| wait.why), Some(Why::Unreachable));
    assert_eq!(next.work.counts.failed, 0);
    let early = tell(&next.work, &Event::Time, minutes(1));
    assert_eq!(early.order, None);
    let next = tell(&next.work, &Event::Time, minutes(5));
    assert_eq!(looks(&next), Step::AskCopilot);
    assert_eq!(next.work.copilot, Copilot::default());
}

/// Nobody can tell whether the request has arrived.
fn unclear_step() -> Work {
    let work = asking();
    let mut work = tell(&work, &finds(&work, Found::Unclear), now()).work;
    for minute in 1..=60 {
        let found = finds(&work, Found::Unclear);
        work = tell(&work, &found, minutes(minute)).work;
    }
    assert_eq!(need(&work), &Need::WaitedTooLong(Why::StepUnclear));
    assert!(work.asks_about_copilot());
    work
}

#[test]
fn an_unclear_request_can_be_sent_again() {
    let next = tell(&unclear_step(), &Event::User(Wish::AskCopilot), minutes(70));
    assert_eq!(next.work.hold, None);
    assert_eq!(looks(&next), Step::AskCopilot);
    let next = tell(&next.work, &finds(&next.work, Found::NotDone), minutes(70));
    assert_eq!(does(&next), Step::AskCopilot);
}

#[test]
fn an_unclear_request_can_be_left_out() {
    let wish = Event::User(Wish::WithoutCopilot);
    let next = tell(&unclear_step(), &wish, minutes(70));
    assert_eq!(next.work.hold, None);
    assert_eq!(next.work.phase, Phase::Doing(Step::Review));
    assert_eq!(next.work.copilot.part(), CopilotPart::OffByUser);

    let work = go_on(next.work, minutes(70));
    let head = work.pushed.clone().expect("a commit");
    assert!(work.copilot.is_missing(&head));
    // It has arrived after all, but the user doesn't want to wait for it.
    let gap = Gap::AiReviewPending("Copilot".into());
    let next = shows_gap(&work, CopilotReview::Waiting, gap, minutes(80));
    assert!(is_clean(&next), "{next:?}");
}

#[test]
fn nobody_has_to_wait_for_copilot() {
    let work = asked();
    let gap = || Gap::AiReviewPending("Copilot".into());
    let waits = shows_gap(&work, CopilotReview::Waiting, gap(), minutes(1)).work;
    assert_eq!(waits.wait.map(|wait| wait.why), Some(Why::AiReview));
    let next = tell(&waits, &Event::User(Wish::WithoutCopilot), minutes(2));
    let next = shows_gap(&next.work, CopilotReview::Waiting, gap(), minutes(3));
    assert!(is_clean(&next), "{next:?}");
}

/// An AI of somebody else is none of ours.
#[test]
fn another_ai_is_still_waited_for() {
    let next = refused(&asking(), Refusal::Lasting, now());
    let work = go_on(next.work, now());
    let work = tell(&work, &Event::User(Wish::WithoutCopilot), now()).work;
    let gap = Gap::AiReviewPending("rabbit".into());
    let next = shows_gap(&work, CopilotReview::None, gap, minutes(20));
    assert_eq!(next.work.wait.map(|wait| wait.why), Some(Why::AiReview));
    let gap = Gap::AiReviewOutdated("rabbit".into());
    let next = shows_gap(&work, CopilotReview::None, gap, minutes(20));
    assert!(matches!(need(&next.work), Need::Unproven(_)));
}

/// A review that somebody has asked for by hand is on its way, and its comments count.
#[test]
fn without_quota_a_review_that_runs_is_still_waited_for() {
    let next = refused(&asking(), Refusal::Lasting, now());
    let work = go_on(next.work, now());
    let gap = Gap::AiReviewPending("Copilot".into());
    let next = shows_gap(&work, CopilotReview::Waiting, gap, minutes(20));
    assert_eq!(next.work.wait.map(|wait| wait.why), Some(Why::AiReview));
}

#[test]
fn a_pause_stays_when_the_user_goes_without_copilot() {
    let paused = tell(&asking(), &Event::User(Wish::Pause), now()).work;
    let next = tell(&paused, &Event::User(Wish::WithoutCopilot), now());
    assert_eq!(next.work.hold, Some(Hold::Paused));
    assert_eq!(next.order, None);
    let next = tell(&next.work, &Event::User(Wish::Go), now());
    assert_eq!(next.work.phase, Phase::Doing(Step::Review));
}

/// They have bought more, for example.
#[test]
fn the_user_can_have_copilot_asked_after_all() {
    let next = refused(&asking(), Refusal::Lasting, now());
    let work = go_on(next.work, now());
    let work = shows(&work, CopilotReview::None, now()).work;
    let work = go_on(work, now());
    let work = shows(&work, CopilotReview::None, now()).work;
    assert_eq!(work.phase, Phase::Clean);
    let next = tell(&work, &Event::User(Wish::AskCopilot), minutes(5));
    assert_eq!(looks(&next), Step::AskCopilot);
    assert_eq!(next.work.copilot.part(), CopilotPart::Asks);
    // The pull request says that there is no review, and that has to be changed.
    assert_eq!(next.work.described, None);
}

/// Another request would cost money for nothing.
#[test]
fn a_wish_for_copilot_does_nothing_if_there_is_a_review_or_the_settings_forbid_it() {
    let work = asked();
    let same = Next {
        work: work.clone(),
        order: None,
    };
    assert_eq!(tell(&work, &Event::User(Wish::AskCopilot), now()), same);

    let work = unclear_step();
    let same = Next {
        work: work.clone(),
        order: None,
    };
    assert_eq!(wish(&work, Wish::AskCopilot), same);
}

#[test]
fn a_second_look_knows_when_there_is_enough() {
    let work = asked();
    let head = work.pushed.clone().expect("a commit");
    let new = Copilot::default();
    let cases = [
        (CopilotReview::NotRead, None, None),
        (CopilotReview::None, Some(false), Some(true)),
        (CopilotReview::Old, Some(false), Some(true)),
        (CopilotReview::Waiting, Some(true), Some(true)),
        (CopilotReview::Finished, Some(true), Some(true)),
        (CopilotReview::Refused("no".into()), Some(true), Some(true)),
        (unclear(), Some(true), Some(false)),
    ];
    for (review, before, after) in cases {
        assert_eq!(new.has_enough(&head, &review), before, "{review:?}");
        assert_eq!(work.copilot.has_enough(&head, &review), after, "{review:?}");
    }
    let record = asking().step.expect("a step");
    let twice = work.copilot.was_asked(&record);
    assert_eq!(twice.has_enough(&head, &unclear()), Some(true));
}

/// The clock can go back, and nobody should wait until it is as late again.
#[test]
fn a_clock_that_was_set_back_holds_nobody_up() {
    let next = refused(&asking(), Refusal::ForNow, now());
    let work = go_on(next.work, now());
    let next = shows(&work, CopilotReview::None, minutes(-1));
    assert_eq!(looks(&next), Step::AskCopilot);
}

/// A look can find a request that nobody has to pay for twice.
#[test]
fn a_request_that_was_found_is_no_second_one() {
    let next = shows(&asked(), unclear(), now());
    let found = finds(&next.work, Found::Done(Yield::Nothing));
    let work = tell(&next.work, &found, minutes(1)).work;
    let next = shows(&work, unclear(), minutes(30));
    assert_eq!(looks(&next), Step::AskCopilot);
}

#[test]
fn what_switched_copilot_off_stays_known() {
    let work = refused(&asking(), Refusal::Lasting, now()).work;
    let next = Sha("next".into());
    let off = CopilotPart::Off(NO_QUOTA.into());
    let copilot = work.copilot.clone().not_in_settings(Some(&next));
    assert_eq!(copilot.part(), off);

    // An answer that comes late doesn't change what the user wanted.
    let copilot = work.copilot.off_by_user(Some(&next), true);
    let record = asking().step.expect("a step");
    let copilot = copilot.was_refused(&record, LATER, Refusal::ForNow);
    assert_eq!(copilot.part(), CopilotPart::OffByUser);
}

/// What the keys can do, by what the settings say: whether it is a question, can be asked, and
/// can be left out.
fn can(work: &Work, asks: bool) -> Option<(bool, bool, bool)> {
    let view = work.copilot_view(asks)?;
    Some((view.is_question, view.can_ask, view.can_skip))
}

#[test]
fn the_user_can_only_do_what_makes_sense() {
    let work = asked();
    assert_eq!(can(&work, true), Some((false, false, true)));
    assert_eq!(can(&work, false), None);
    // The question needs an answer, even if the settings have changed meanwhile.
    let unclear = unclear_step();
    assert_eq!(can(&unclear, true), Some((true, true, true)));
    assert_eq!(can(&unclear, false), Some((true, false, true)));

    let next = refused(&asking(), Refusal::Lasting, now());
    assert_eq!(can(&next.work, true), Some((false, true, false)));
    for (phase, hold) in [
        (Phase::WithTeam, None),
        (Phase::Merged, None),
        (Phase::Dropped, None),
        (Phase::Checking, Some(Hold::TakenOver)),
    ] {
        for work in [&work, &next.work] {
            let work = Work {
                phase,
                hold: hold.clone(),
                ..work.clone()
            };
            assert_eq!(can(&work, true), Some((false, false, false)), "{phase:?}");
        }
    }
}

#[test]
fn a_pause_also_stays_before_a_second_request() {
    let next = shows(&asked(), unclear(), now());
    let next = tell(&next.work, &finds(&next.work, Found::NotDone), minutes(1));
    let paused = tell(&next.work, &Event::User(Wish::Pause), minutes(1)).work;
    let next = tell(&paused, &Event::User(Wish::WithoutCopilot), minutes(1));
    assert_eq!(next.work.hold, Some(Hold::Paused));
    assert_eq!((next.work.phase, next.order), (Phase::Checking, None));
    assert_eq!(next.work.wait, None);
}

/// It is asked once the work goes on.
#[test]
fn a_wish_for_copilot_ends_no_pause() {
    let next = refused(&asking(), Refusal::Lasting, now());
    let work = go_on(next.work, now());
    let paused = tell(&work, &Event::User(Wish::Pause), now()).work;
    let next = tell(&paused, &Event::User(Wish::AskCopilot), now());
    assert_eq!(next.work.hold, Some(Hold::Paused));
    assert_eq!(next.order, None);
    assert_eq!(next.work.copilot, Copilot::default());
}

#[test]
fn the_team_has_the_work_and_no_wish_about_copilot_changes_it() {
    let next = refused(&asking(), Refusal::Lasting, now());
    for work in [asked(), next.work] {
        let work = Work {
            phase: Phase::WithTeam,
            step: None,
            wait: None,
            ..work
        };
        for wish in [Wish::AskCopilot, Wish::WithoutCopilot] {
            let next = tell(&work, &Event::User(wish), now());
            assert_eq!((next.work, next.order), (work.clone(), None));
        }
    }
}

#[test]
fn the_question_about_another_ai_is_none_about_copilot() {
    let next = refused(&asking(), Refusal::Lasting, now());
    let work = go_on(next.work, now());
    let held = |work: Work| Work {
        hold: Some(Hold::Needs(Need::WaitedTooLong(Why::AiReview))),
        ..work
    };
    assert!(!held(work).asks_about_copilot());
    assert!(held(asked()).asks_about_copilot());
}

/// Only an outage that goes on for an hour is a question.
#[test]
fn after_an_answer_the_next_outage_is_another_one() {
    let next = refused(&asking(), Refusal::ForNow, now());
    let work = go_on(next.work, now());
    let look = shows(&work, CopilotReview::None, minutes(10)).work;
    let mut work = tell(&look, &finds(&look, Found::NotDone), minutes(10)).work;
    for minute in (10..50).step_by(5) {
        work = tell(&work, &ends(&work, StepEnd::Unreachable), minutes(minute)).work;
        assert_eq!(work.hold, None);
        work = tell(&work, &Event::Time, minutes(minute + 5)).work;
        work = tell(&work, &finds(&work, Found::NotDone), minutes(minute + 5)).work;
    }
    work = refused(&work, Refusal::ForNow, minutes(50)).work;
    assert_eq!(work.phase, Phase::Checking);
    for minute in (50..90).step_by(5) {
        work = shows(&work, CopilotReview::NotRead, minutes(minute)).work;
        assert_eq!(work.hold, None, "{minute}");
    }
}

/// GitHub never says that a request isn't there, so the question would come again and again.
#[test]
fn whoever_took_the_work_over_hears_nothing_more_about_an_unclear_request() {
    let look_fails = |again| Found::Failed {
        why: "no".into(),
        again,
    };
    for found in [Found::Unclear, look_fails(true), look_fails(false)] {
        let taken = tell(&unclear_step(), &Event::User(Wish::TakeOver), minutes(70)).work;
        let files = last_files(&taken);
        let back = tell(&taken, &Event::User(Wish::HandBack(files)), minutes(80)).work;
        assert_eq!(back.phase, Phase::Doing(Step::Test));
        for work in [taken, back] {
            let next = tell(&work, &finds(&work, found.clone()), minutes(90));
            let hold = work.hold.clone();
            assert_eq!((next.work.hold, next.work.wait), (hold, None), "{found:?}");
            let step = next.work.step.map(|record| record.step);
            assert_ne!(step, Some(Step::AskCopilot), "{found:?}");
        }
    }
}

/// Somebody can ask Copilot by hand where the loop doesn't.
#[test]
fn what_copilot_leaves_open_counts_even_if_the_loop_never_asked() {
    for gap in [unclear_gap(), Gap::AiReviewOutdated("Copilot".into())] {
        let work = go_on(until(queued(), Step::Review), now());
        assert_eq!(work.copilot, Copilot::default());
        let mut facts = facts(&work);
        facts.evidence.gaps.push(gap);
        let next = send(&work, &Event::Facts(Box::new(facts)));
        assert!(matches!(need(&next.work), Need::Unproven(_)));
        assert!(next.work.asks_about_copilot());
    }
}

/// The pull request has to say that this commit has no review.
#[test]
fn a_commit_that_was_left_out_stays_so_if_the_user_wants_no_more_reviews() {
    let work = shows(&asked(), CopilotReview::None, minutes(10)).work;
    let head = work.pushed.clone().expect("a commit");
    assert!(work.copilot.is_missing(&head));
    let next = tell(&work, &Event::User(Wish::WithoutCopilot), minutes(11));
    assert_eq!(next.work.copilot.part(), CopilotPart::OffByUser);
    assert!(next.work.copilot.is_missing(&head));
}
