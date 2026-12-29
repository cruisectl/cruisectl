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

/// The story was looked at and planned before the change was made that it is taken from.
#[test]
fn a_part_is_built_without_another_plan() {
    let part = PartOf {
        split: WorkId(Uuid::from_u128(1)),
        number: 1,
        of: 3,
    };
    for (part, expected) in [(None, Step::Readiness), (Some(part), Step::Build)] {
        let mut next = send(&Work { part, ..queued() }, &Event::Start);
        for step in [Step::Folder, Step::Prepare] {
            assert_eq!(does(&next), step);
            next = send(&next.work, &well(&next.work));
        }
        assert_eq!(next.work.phase, Phase::Doing(expected));
    }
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

/// A part with this number, in this phase.
fn part_of(split: &Work, number: u8, phase: Phase) -> Work {
    let its_id = u128::from(number) + 100;
    let of = PartOf {
        split: split.id,
        number,
        of: 3,
    };
    Work {
        id: WorkId(uuid::Uuid::from_u128(its_id)),
        part: Some(of),
        phase,
        ..queued()
    }
}

/// Tells the work all that is new about its parts, as often as something is.
fn after_news(work: &Work, parts: &[&Work]) -> Work {
    let mut work = work.clone();
    for _ in 0..5 {
        let news = work.news_of_parts(parts);
        let Some(event) = news.first() else {
            return work;
        };
        work = send(&work, event).work;
    }
    panic!("there is always something new: {work:?}");
}

#[test]
fn it_remembers_which_work_its_part_is() {
    let split = split(3);
    let part = part_of(&split, 1, Phase::Queued);
    assert_eq!(split.news_of_parts(&[]), [], "it hasn't begun");
    let of_another = Work {
        part: part.part.map(|its| PartOf {
            split: part.id,
            ..its
        }),
        ..part.clone()
    };
    assert!(!split.waits_for(&of_another));
    assert_eq!(split.news_of_parts(&[&of_another]), []);

    let knows = after_news(&split, &[&part]);
    assert_eq!(knows.parts[0].work, Some(part.id));
    assert_eq!((waits_for(&knows), &knows.hold), (Some(PART_1), &None));
    // Nothing takes its place, and the other part isn't touched.
    let id = WorkId(uuid::Uuid::from_u128(7));
    let event = Event::PartBegan {
        number: 1,
        work: id,
    };
    assert_eq!(send(&knows, &event).work, knows);
    assert_eq!(knows.parts[1].work, None);
    let over = ended(&split, 1, PartEnd::Merged).work;
    assert_eq!(send(&over, &event).work, over);

    let merged = part_of(&split, 1, Phase::Merged);
    // An older version of cruisectl has dropped what the part said.
    let silent = Work {
        part: None,
        ..merged.clone()
    };
    for part in [&merged, &silent] {
        assert!(knows.waits_for(part));
        let later = after_news(&knows, &[part]);
        assert_eq!(states(&later), [PartState::Merged, PartState::Open]);
        assert!(!later.waits_for(part));
    }
}

/// Or it would wait for ever.
#[test]
fn a_part_that_is_gone_is_a_question() {
    let of_two = split(2);
    let split = split(3);
    let part = part_of(&split, 1, Phase::Queued);
    let knows = after_news(&split, &[&part]);
    let asked = after_news(&after_news(&of_two, &[&part]), &[]);
    assert!(asked.is_split(), "{:?}", asked.hold);
    let paused = wish(&knows, Wish::Pause).work;
    for work in [&knows, &paused] {
        let asked = after_news(work, &[]);
        assert_eq!(need(&asked), &Need::PartGone { number: 1, of: 3 });
        assert_eq!(states(&asked), [PartState::Gone, PartState::Open]);
        assert!(asked.is_split());
        let on = wish(&asked, Wish::Go).work;
        assert_eq!(states(&on), [PartState::Kept, PartState::Open]);
        assert_eq!(waits_for(&on), Some(PART_2));
        assert_eq!(wish(&asked, Wish::Drop).work.phase, Phase::Dropped);
    }
    assert_eq!(
        Need::PartGone { number: 1, of: 3 }.to_string(),
        "cruisectl no longer has part 1 of 3, so it doesn't know whether that was merged. Go on \
         to keep its files in this pull request, or drop the work."
    );
}

/// Each part is taken from what those before it have left.
#[test]
fn one_part_begins_after_the_other_and_only_once() {
    let split = split(3);
    let unheard = ended(&split, 1, PartEnd::Dropped).work;
    assert_eq!(unheard.part_to_begin([].into_iter()), None);
    let next = |work: &Work, parts: &[&Work]| work.part_to_begin(parts.iter().copied());
    assert_eq!(next(&split, &[]), Some(1));
    for phase in [Phase::Queued, Phase::Clean, Phase::Dropped, Phase::Merged] {
        let part = part_of(&split, 1, phase);
        assert_eq!(next(&split, &[&part]), None, "nobody has heard: {phase:?}");
    }
    let part = part_of(&split, 1, Phase::Queued);
    let knows = after_news(&split, &[&part]);
    assert_eq!(next(&knows, &[]), None);

    let dropped = part_of(&split, 1, Phase::Dropped);
    let asks = after_news(&knows, &[&dropped]);
    assert_eq!(next(&asks, &[&dropped]), None, "the user hasn't said yet");
    let on = wish(&asks, Wish::Go).work;
    assert_eq!(next(&on, &[&dropped]), Some(2));
    let over = wish(&on, Wish::Drop).work;
    assert_eq!(next(&over, &[&dropped]), None);
    assert_eq!(over.news_of_parts(&[&dropped]), []);

    let over = wish(&knows, Wish::Drop).work;
    assert!(knows.waits_for(&part) && !over.waits_for(&part));
    assert_eq!(over.news_of_parts(&[&dropped]), []);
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
    // A pause would take the place of the question.
    let paused = wish(&asked, Wish::Pause);
    assert_eq!((paused.work, paused.order), (asked.clone(), None));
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
        work: None,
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

/// It can't read what the work waits for, and it knows nothing of the parts.
#[test]
fn an_older_version_asks_about_a_split_work_even_if_it_is_paused() {
    let work = split(3);
    let paused = wish(&work, Wish::Pause).work;
    let later = ended(&paused, 1, PartEnd::Merged).work;
    for (work, number) in [(work, 1), (paused, 1), (later, 2)] {
        let waits = Why::Part { number, of: 3 };
        assert_eq!(work.wait.map(|wait| wait.why), Some(waits));
        let old = read(&work, |saved| {
            saved["wait"]["why"] = json!("FromTheFuture");
            saved.as_object_mut().expect("a work").remove("parts");
        });
        assert!(matches!(need(&old), Need::NotReadable(_)));
    }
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
    assert_eq!(wish(&odd, Wish::Pause).work, odd);
    let on = wish(&odd, Wish::Go).work;
    assert!(matches!(on.wait, Some(wait) if matches!(wait.why, Why::Part { number: 1, .. })));
}

/// It is looked at from the tests on then, but nothing begins before its parts are over. As
/// one of the works that are busy, it would take the place that its part needs.
#[test]
fn a_split_work_takes_no_place_among_the_agents() {
    let work = read(&split(2), |saved| saved["pr"] = json!("odd"));
    let work = wish(&work, Wish::Go).work;
    assert_eq!(work.phase, Phase::Doing(Step::Test));
    assert!(work.is_split() && work.hold.is_none());
    let part = part_of(&work, 1, Phase::Queued);
    let one = LoopLimits {
        agents: 1,
        ..LoopLimits::default()
    };

    let next = may_start(&[work, part.clone()], &[], &one, |_, _| ());

    assert_eq!(next, [part.id]);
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

#[test]
fn the_view_knows_its_part_as_the_work_does() {
    let split = split(3);
    let part = part_of(&split, 1, Phase::Queued);
    let knows = after_news(&split, &[&part]);
    let view = |work: &Work, id: &Work| WorkView {
        id: id.id,
        part: work.part,
        parts: work.parts.clone(),
        phase: work.phase,
        ..fixtures::work("PAY-1", Phase::Checking, 1)
    };
    let other = part_of(&split, 2, Phase::Queued);
    let over = wish(&knows, Wish::Drop).work;
    let silent = Work {
        part: None,
        ..part.clone()
    };
    for (whole, part, waits) in [
        (&split, &part, true),
        (&split, &silent, false),
        (&knows, &silent, true),
        (&knows, &split, false),
        (&other, &part, false),
        (&over, &part, false),
    ] {
        assert_eq!(whole.waits_for(part), waits);
        assert_eq!(view(whole, whole).waits_for(&view(part, part)), waits);
    }
}
