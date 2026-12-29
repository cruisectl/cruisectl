//! A work that was split, and the parts that it waits for.

use serde_json::json;

use super::judge_tests::until_clean;
use super::noted_tests::noted_at;
use super::support::*;
use super::team_tests::ready;
use crate::domain::fixtures;
use crate::domain::work::*;

fn clean_work() -> Work {
    until_clean(&checking(queued()))
}

fn split(of: u8) -> Work {
    let next = wish(&clean_work(), Wish::Split(of));
    assert_eq!(next.order, None);
    next.work
}

fn ended(work: &Work, number: u8, end: PartEnd) -> Next {
    send(work, &Event::PartEnded { number, end })
}

fn states(work: &Work) -> Vec<PartState> {
    work.parts.iter().map(|part| part.state).collect()
}

fn waits_for(work: &Work) -> Option<Why> {
    assert_eq!(work.phase, Phase::Checking);
    work.wait.map(|wait| wait.why)
}

fn conflicting(work: &Work) -> Facts {
    let mut facts = facts(work);
    facts.evidence.conflict = Some(true);
    facts
}

const PART_1: Why = Why::Part { number: 1, of: 3 };
const PART_2: Why = Why::Part { number: 2, of: 3 };

#[test]
fn the_first_work_waits_until_the_part_is_merged() {
    let work = split(3);
    assert_eq!(states(&work), [PartState::Open; 2]);
    assert_eq!(work.parts.last().map(|part| part.number), Some(2));
    assert_eq!(waits_for(&work), Some(PART_1));
    assert_eq!(PART_1.to_string(), "Waits until part 1 of 3 is merged");
    assert!(work.waits_for_part(1) && !work.waits_for_part(3));

    let next = ended(&work, 1, PartEnd::Merged);
    assert_eq!((waits_for(&next.work), next.order), (Some(PART_2), None));
    assert_eq!(states(&next.work), [PartState::Merged, PartState::Open]);
    let again = ended(&next.work, 1, PartEnd::Dropped);
    assert_eq!((again.work, again.order), (next.work.clone(), None));

    // Only GitHub can tell what is left of it.
    let last = ended(&next.work, 2, PartEnd::Merged).work;
    assert!(!last.is_split());
    assert_eq!(waits_for(&last), Some(Why::ChecksStarting));
    let conflict = told(&last, conflicting(&last));
    assert_eq!(does(&conflict), Step::MergeMain);
}

/// Every one of them would change what the parts are taken from, or what people read.
#[test]
fn nothing_begins_while_it_waits_for_a_part() {
    let work = split(2);
    for event in [
        Event::Start,
        Event::Time,
        Event::Facts(Box::new(facts(&work))),
        Event::Facts(Box::new(failing(&work, "lint", "bad"))),
        Event::Facts(Box::new(conflicting(&work))),
        Event::User(Wish::Go),
        Event::User(Wish::TakeOver),
        Event::User(Wish::AskCopilot),
        Event::User(Wish::WithoutCopilot),
        Event::User(Wish::StandStill),
        Event::User(Wish::Split(3)),
        Event::User(Wish::SendBack("Round down".into())),
        Event::User(Wish::SendNotes {
            text: String::new(),
            notes: vec![noted_at(7)],
        }),
    ] {
        let next = send_at(&work, &event, minutes(60 * 24 * 30));
        assert_eq!((next.order, &next.work), (None, &work), "{event:?}");
    }
    let restarted = after_restart(&work);
    assert_eq!((restarted.order, restarted.work), (None, work));
}

/// Somebody can have done that on GitHub.
#[test]
fn what_people_can_read_is_known_once_it_goes_on() {
    let work = split(2);
    let there = told(&work, ready(facts(&work))).work;
    assert!(there.is_ready && there.is_split());
    let work = ended(&there, 1, PartEnd::Merged).work;
    let asked = told(&work, ready(failing(&work, "lint", "bad"))).work;
    assert_ne!(asked.hold, None, "no push without a word");

    let merged = Facts {
        pr: PrState::Merged,
        ..facts(&there)
    };
    let over = told(&there, merged).work;
    assert_eq!((over.phase, over.is_split()), (Phase::Merged, false));
    assert!(!over.waits_for_part(1));
}

#[test]
fn a_dropped_part_asks_what_to_do_with_the_rest() {
    let next = ended(&split(3), 1, PartEnd::Dropped);
    let asked = next.work;
    assert_eq!(next.order, None);
    assert_eq!(need(&asked), &Need::PartDropped { number: 1, of: 3 });
    assert_eq!(
        need(&asked).to_string(),
        "Part 1 of 3 is over without a merge. Go on to keep its files in this pull request, or \
         drop the work."
    );
    let pushy = wish(&asked, Wish::SendBack("Round down".into()));
    assert_eq!((pushy.work, pushy.order), (asked.clone(), None));

    let kept = wish(&asked, Wish::Go);
    assert_eq!(states(&kept.work), [PartState::Kept, PartState::Open]);
    assert_eq!((waits_for(&kept.work), kept.order), (Some(PART_2), None));
    assert_eq!(kept.work.hold, None);

    assert_eq!(wish(&asked, Wish::Drop).work.phase, Phase::Dropped);
    assert_eq!(wish(&split(3), Wish::Drop).work.phase, Phase::Dropped);
}

#[test]
fn a_second_dropped_part_is_a_question_of_its_own() {
    let asked = ended(&split(3), 1, PartEnd::Dropped).work;
    let both = ended(&asked, 2, PartEnd::Dropped).work;
    assert_eq!(need(&both), &Need::PartDropped { number: 1, of: 3 });
    let second = wish(&both, Wish::Go).work;
    assert_eq!(need(&second), &Need::PartDropped { number: 2, of: 3 });
    let last = wish(&second, Wish::Go).work;
    assert_eq!(states(&last), [PartState::Kept; 2]);
    assert_eq!(waits_for(&last), Some(Why::ChecksStarting));
}

#[test]
fn a_pause_stays_while_the_parts_go_on() {
    let paused = wish(&split(3), Wish::Pause).work;
    assert_eq!(paused.hold, Some(Hold::Paused));
    let later = ended(&paused, 1, PartEnd::Merged).work;
    assert_eq!(later.hold, Some(Hold::Paused));
    let on = wish(&later, Wish::Go).work;
    assert_eq!((waits_for(&on), &on.hold), (Some(PART_2), &None));

    // A question is stronger.
    let asked = ended(&later, 2, PartEnd::Dropped).work;
    assert_eq!(need(&asked), &Need::PartDropped { number: 2, of: 3 });

    let merged = ended(&later, 2, PartEnd::Merged).work;
    assert_eq!(merged.hold, Some(Hold::Paused));
    let on = wish(&merged, Wish::Go).work;
    assert_eq!(waits_for(&on), Some(Why::ChecksStarting));
}

/// The parts are taken from what GitHub has, so nothing may be only here.
#[test]
fn only_a_quiet_work_with_all_on_github_can_be_split() {
    let clean = clean_work();
    assert!(split(2).is_split());
    assert!(wish(&checking(queued()), Wish::Split(2)).work.is_split());
    let part = PartOf {
        split: WorkId(uuid::Uuid::nil()),
        number: 1,
        of: 2,
    };
    let over = Part {
        number: 1,
        state: PartState::Merged,
    };
    let held = |hold| Work {
        hold: Some(hold),
        ..clean.clone()
    };
    let cases = vec![
        queued(),
        until(queued(), Step::Build),
        held(Hold::Paused),
        held(Hold::TakenOver),
        Work {
            is_ready: true,
            ..clean.clone()
        },
        Work {
            is_sending: true,
            ..clean.clone()
        },
        Work {
            part: Some(part),
            ..clean.clone()
        },
        Work {
            parts: vec![over],
            ..clean.clone()
        },
        Work {
            step: until(queued(), Step::Build).step,
            ..clean.clone()
        },
        Work {
            open: vec![order(1, "Round down")],
            ..clean.clone()
        },
        Work {
            head: Some(crate::domain::Sha("only here".into())),
            ..clean.clone()
        },
        wish(&clean, Wish::Sent(Told::default())).work,
        wish(&clean, Wish::Drop).work,
    ];
    for work in cases {
        let next = wish(&work, Wish::Split(2));
        assert_eq!((&next.work, next.order), (&work, None));
    }
    for of in [0, 1] {
        assert_eq!(wish(&clean, Wish::Split(of)).work, clean);
    }
}

fn read(work: &Work, change: impl FnOnce(&mut serde_json::Value)) -> Work {
    let mut saved = serde_json::to_value(work).expect("write");
    change(&mut saved);
    Work::read(&work.place(), &saved.to_string())
}

#[test]
fn an_older_version_reads_a_work_without_parts() {
    let work = clean_work();
    let saved = serde_json::to_value(&work).expect("write");
    assert!(saved.get("parts").is_none() && saved.get("part").is_none());
    assert_eq!(read(&work, |_| ()), work);

    let both = Work {
        part: Some(PartOf {
            split: WorkId(uuid::Uuid::nil()),
            number: 1,
            of: 3,
        }),
        ..split(3)
    };
    assert_eq!(read(&both, |_| ()), both);
}

/// Or it would go on beside a part that is still open.
#[test]
fn parts_that_can_not_be_read_are_a_question() {
    let work = split(3);
    let odd = read(&work, |saved| {
        saved["parts"][1]["state"] = json!("FromTheFuture");
    });
    assert!(matches!(need(&odd), Need::NotReadable(_)));
    assert!(odd.waits_for_part(1));
    let on = wish(&odd, Wish::Go).work;
    assert!(matches!(on.wait, Some(wait) if matches!(wait.why, Why::Part { number: 1, .. })));
}

/// The user sees only what would do something.
#[test]
fn the_view_offers_nothing_that_a_split_work_refuses() {
    let work = split(2);
    let view = |parts: Vec<Part>| WorkView {
        parts,
        ..fixtures::work("PAY-1", Phase::Checking, 1)
    };
    let (free, waits) = (view(Vec::new()), view(work.parts.clone()));
    for (view, is_free) in [(&free, true), (&waits, false)] {
        assert_eq!(view.can_be_told(), is_free);
        assert_eq!(view.takes_comments(), is_free);
        assert_eq!(view.can_be_taken_over(), is_free);
        assert!(view.can_pause());
    }
    let copilot = work.copilot_view(true).expect("the settings ask for one");
    assert!(!copilot.can_ask && !copilot.can_skip);
    // Nothing is waited for any more.
    assert!(waits.is_split());
    let over = WorkView {
        phase: Phase::Dropped,
        ..waits
    };
    assert!(!over.is_split());
}
