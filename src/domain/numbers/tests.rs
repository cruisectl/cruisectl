use uuid::Uuid;

use super::*;
use crate::domain::samples;
use crate::domain::work::{Hold, LimitKind, Need, Step};

const DAY: i64 = 24 * 60 * 60;

fn day(day: i64) -> Timestamp {
    Timestamp::from_second(day * DAY).expect("a day")
}

/// Merged on this day without any trouble.
fn merged(number: u128, on: i64) -> WorkRecord {
    WorkRecord {
        work: WorkId(Uuid::from_u128(number)),
        story: StoryKey(format!("PAY-{number}")),
        repo: "shop/billing-api".into(),
        ran: ran("claude", "opus"),
        began: Some(day(on - 1)),
        end: Some(End {
            how: Ending::Merged,
            at: Some(day(on)),
        }),
        stops: Vec::new(),
        has_all_stops: true,
        rounds: Some(1),
        spent: Some(cost(600, Some(2_000_000), true)),
        corrected: Corrected::Known {
            commits: 0,
            conversations: 0,
        },
    }
}

fn ran(agent: &str, model: &str) -> Ran {
    Ran {
        agent: Some(agent.into()),
        model: Model::Named(model.into()),
    }
}

fn cost(seconds: u64, micro_dollars: Option<u64>, is_price_complete: bool) -> Spent {
    Spent {
        seconds,
        micro_dollars,
        is_price_complete,
        ..Spent::default()
    }
}

fn stopped(record: WorkRecord, kinds: &[StopKind]) -> WorkRecord {
    let at = record.began.expect("a beginning");
    let stops = kinds.iter().map(|kind| Stop { kind: *kind, at }).collect();
    WorkRecord { stops, ..record }
}

fn dropped(record: WorkRecord) -> WorkRecord {
    let at = record.end.and_then(|end| end.at);
    let how = Ending::Dropped;
    WorkRecord {
        end: Some(End { how, at }),
        ..record
    }
}

fn under_way(record: WorkRecord) -> WorkRecord {
    WorkRecord {
        end: None,
        ..record
    }
}

fn all(records: &[WorkRecord]) -> Figures {
    Numbers::of(records, &Filter::default()).all
}

fn within(records: &[WorkRecord], from: i64, until: i64) -> Figures {
    let filter = Filter {
        period: Some(day(from)..day(until)),
        ..Filter::default()
    };
    Numbers::of(records, &filter).all
}

fn share(yes: usize, no: usize, unknown: usize) -> Share {
    Share { yes, no, unknown }
}

#[test]
fn without_any_work_nothing_is_known() {
    let none = all(&[]);
    assert_eq!(none, Figures::default());
    assert_eq!(none.price.between, None);
    assert_eq!(none.paid.known, None);
    assert!(!none.paid.is_at_least);
}

#[test]
fn only_a_merge_counts_as_finished() {
    let records = [
        merged(1, 10),
        dropped(merged(2, 10)),
        under_way(merged(3, 10)),
    ];
    let all = all(&records);
    assert_eq!((all.finished, all.dropped, all.under_way), (1, 1, 1));
    // The time and the price of the others would say nothing about a finished story.
    assert_eq!((all.price.known, all.worked.known), (1, 1));
    assert_eq!(all.needed_me, share(0, 1, 0));
}

#[test]
fn a_work_counts_in_the_period_in_which_it_ended() {
    let records = [merged(1, 10), dropped(merged(2, 10))];
    let ended = |figures: Figures| (figures.finished, figures.dropped);
    assert_eq!(ended(within(&records, 10, 11)), (1, 1));
    // The end of a period is the first moment that doesn't belong to it.
    assert_eq!(ended(within(&records, 9, 10)), (0, 0));
    assert_eq!(ended(within(&records, 11, 20)), (0, 0));
}

#[test]
fn a_work_was_under_way_if_it_had_begun_and_was_not_over_at_the_end_of_the_period() {
    let records = [merged(1, 10), under_way(merged(2, 10))];
    // They began on day 9, and one of them ended on day 10.
    assert_eq!(within(&records, 1, 9).under_way, 0);
    assert_eq!(within(&records, 9, 10).under_way, 2);
    assert_eq!(within(&records, 9, 11).under_way, 1);

    let nobody_knows_since_when = WorkRecord {
        began: None,
        ..under_way(merged(3, 10))
    };
    assert_eq!(within(&[nobody_knows_since_when], 1, 9).under_way, 1);
}

#[test]
fn an_end_without_a_time_is_in_no_period_and_not_hidden() {
    let undated = WorkRecord {
        end: Some(End {
            how: Ending::Merged,
            at: None,
        }),
        ..merged(1, 10)
    };
    let records = [undated];
    let period = within(&records, 9, 11);
    assert_eq!((period.finished, period.under_way), (0, 0));
    assert_eq!(period.undated, 1);
    assert_eq!(period.paid, Total::default());

    let all = all(&records);
    assert_eq!((all.finished, all.undated), (1, 1));
    assert_eq!(all.lasted.unknown, 1);
}

#[test]
fn only_the_works_of_the_repo_count() {
    let other = WorkRecord {
        repo: "shop/web".into(),
        ..stopped(merged(2, 10), &[StopKind::GaveUp])
    };
    let filter = Filter {
        repo: Some("shop/billing-api".into()),
        period: None,
    };
    let numbers = Numbers::of(&[merged(1, 10), other], &filter);
    assert_eq!(numbers.all.finished, 1);
    assert_eq!(numbers.all.reasons, []);
    assert_eq!(numbers.by_agent.len(), 1);
}

#[test]
fn an_unknown_price_is_not_zero() {
    let with = |number, spent| WorkRecord {
        spent,
        ..merged(number, 10)
    };
    let records = [
        with(1, Some(cost(10, Some(4_000_000), true))),
        with(2, Some(cost(20, None, false))),
        with(3, None),
    ];
    let all = all(&records);
    assert_eq!(all.price.between, Some((4_000_000, 4_000_000)));
    assert_eq!((all.price.known, all.price.unknown), (1, 2));
    assert_eq!(all.paid.known, Some(4_000_000));
    assert!(all.paid.is_at_least);
    // Two of them tell how long the agents worked.
    assert_eq!(all.worked.between, Some((10, 20)));
    assert_eq!(all.worked.unknown, 1);

    let none = self::all(&[with(4, None)]);
    assert_eq!(none.paid.known, None);
    assert!(none.paid.is_at_least);
}

#[test]
fn a_price_that_lacks_a_part_is_at_least() {
    let record = WorkRecord {
        spent: Some(cost(10, Some(4_000_000), false)),
        ..merged(1, 10)
    };
    let all = all(&[record, merged(2, 10)]);
    assert_eq!((all.price.known, all.price.at_least), (2, 1));
    assert!(all.paid.is_at_least);
    assert_eq!(all.paid.known, Some(6_000_000));
}

#[test]
fn a_work_without_any_agent_has_cost_nothing() {
    let record = WorkRecord {
        spent: Some(Spent::default()),
        ..dropped(merged(1, 10))
    };
    let all = all(&[record]);
    assert_eq!(all.paid.known, Some(0));
    assert!(!all.paid.is_at_least);
}

#[test]
fn what_was_dropped_has_cost_something_too() {
    let all = all(&[merged(1, 10), dropped(merged(2, 10))]);
    assert_eq!(all.paid.known, Some(4_000_000));
    assert_eq!(all.price.known, 1);
}

#[test]
fn a_wild_value_does_not_move_the_middle() {
    let with = |number, rounds| WorkRecord {
        rounds,
        ..merged(number, 10)
    };
    let mut records = vec![with(1, Some(90)), with(2, Some(1)), with(3, Some(2))];
    assert_eq!(all(&records).rounds.between, Some((2, 2)));
    records.push(with(4, Some(4)));
    assert_eq!(all(&records).rounds.between, Some((2, 4)));
    records.push(with(5, None));
    let rounds = all(&records).rounds;
    assert_eq!(rounds.between, Some((2, 4)));
    assert_eq!((rounds.known, rounds.unknown), (4, 1));
}

#[test]
fn a_work_that_ended_before_it_began_has_no_known_time() {
    let record = WorkRecord {
        began: Some(day(11)),
        ..merged(1, 10)
    };
    let lasted = all(&[record, merged(2, 10)]).lasted;
    let a_day = u64::try_from(DAY).expect("a time");
    assert_eq!(lasted.between, Some((a_day, a_day)));
    assert_eq!((lasted.known, lasted.unknown), (1, 1));
}

#[test]
fn a_work_needed_the_user_only_if_it_could_not_go_on() {
    let records = [
        stopped(merged(1, 10), &[StopKind::TestsRed, StopKind::Paused]),
        stopped(merged(2, 10), &[StopKind::AsksToPush]),
        stopped(merged(3, 10), &[StopKind::TakenOver]),
        merged(4, 10),
    ];
    let all = all(&records);
    assert_eq!(all.needed_me, share(1, 3, 0));
    assert_eq!(all.stepped_in, share(2, 2, 0));
}

#[test]
fn stops_that_nobody_wrote_down_are_unknown() {
    let older = |number, kinds: &[StopKind]| WorkRecord {
        has_all_stops: false,
        ..stopped(merged(number, 10), kinds)
    };
    let records = [
        older(1, &[]),
        older(2, &[StopKind::GaveUp]),
        // A newer version knows why.
        stopped(merged(3, 10), &[StopKind::Other]),
    ];
    let all = all(&records);
    assert_eq!(all.needed_me, share(1, 0, 2));
    assert_eq!(all.stepped_in, share(0, 0, 3));
}

#[test]
fn the_reason_that_stopped_the_most_works_comes_first() {
    let often = stopped(merged(1, 10), &[StopKind::TestsRed; 3]);
    let records = [
        stopped(merged(2, 10), &[StopKind::GaveUp, StopKind::Paused]),
        often,
        // Those that are stuck count too, or the worst would be missing.
        stopped(under_way(merged(3, 10)), &[StopKind::RoundsUsed]),
        stopped(dropped(merged(4, 10)), &[StopKind::RoundsUsed]),
        stopped(merged(5, 10), &[StopKind::AsksToPush, StopKind::Other]),
    ];
    let reasons = all(&records).reasons;
    let reasons: Vec<_> = reasons
        .iter()
        .map(|reason| (reason.kind, reason.times, reason.works))
        .collect();
    assert_eq!(
        reasons,
        [
            (StopKind::RoundsUsed, 2, 2),
            (StopKind::TestsRed, 3, 1),
            (StopKind::GaveUp, 1, 1),
            (StopKind::Other, 1, 1),
        ]
    );
}

#[test]
fn a_reason_counts_in_the_period_in_which_the_work_stopped() {
    // They stopped on day 9.
    let records = [
        stopped(merged(1, 10), &[StopKind::GaveUp]),
        stopped(under_way(merged(2, 10)), &[StopKind::GaveUp]),
    ];
    assert_eq!(within(&records, 9, 10).reasons[0].works, 2);
    assert_eq!(within(&records, 10, 11).reasons, []);
}

#[test]
fn what_the_team_had_to_correct_counts_only_after_clean() {
    let with = |number, corrected| WorkRecord {
        corrected,
        ..merged(number, 10)
    };
    let known = |commits, conversations| Corrected::Known {
        commits,
        conversations,
    };
    let records = [
        with(1, known(0, 0)),
        with(2, known(1, 0)),
        with(3, known(0, 2)),
        with(4, Corrected::NeverClean),
        with(5, Corrected::Unknown),
    ];
    assert_eq!(all(&records).corrected, share(2, 1, 1));
}

#[test]
fn programs_and_models_are_compared_by_name() {
    let by = |number, ran| WorkRecord {
        ran,
        ..merged(number, 10)
    };
    let own = Ran {
        agent: Some("claude".into()),
        model: Model::ByProgram,
    };
    let records = [
        by(1, ran("opencode", "qwen")),
        by(2, ran("claude", "opus")),
        by(3, own.clone()),
        by(4, ran("claude", "opus")),
        by(5, Ran::default()),
    ];
    let numbers = Numbers::of(&records, &Filter::default());
    let by_agent = numbers.by_agent.iter();
    let by_agent: Vec<_> = by_agent
        .map(|(ran, figures)| (ran.clone(), figures.finished))
        .collect();
    assert_eq!(
        by_agent,
        [
            (Ran::default(), 1),
            (ran("claude", "opus"), 2),
            (own, 1),
            (ran("opencode", "qwen"), 1),
        ]
    );
    assert_eq!(numbers.all.finished, 5);
}

#[test]
fn an_agent_without_a_work_in_the_period_is_not_compared() {
    let old = WorkRecord {
        ran: ran("claude", "sonnet"),
        ..merged(1, 2)
    };
    let filter = Filter {
        period: Some(day(9)..day(11)),
        ..Filter::default()
    };
    let numbers = Numbers::of(&[old, merged(2, 10)], &filter);
    let agents: Vec<_> = numbers.by_agent.iter().map(|(ran, _)| ran).collect();
    assert_eq!(agents, [&ran("claude", "opus")]);
}

#[test]
fn a_few_works_are_too_few_to_compare() {
    let mut records: Vec<_> = (1..=4).map(|number| merged(number, 10)).collect();
    // Those that didn't finish say nothing about time and price.
    records.push(dropped(merged(5, 10)));
    assert!(all(&records).are_few());
    records.push(merged(6, 10));
    assert!(!all(&records).are_few());
}

#[test]
fn every_question_has_a_kind() {
    for hold in samples::holds() {
        let kind = StopKind::of(&hold);
        assert_ne!(kind, StopKind::Other, "{hold:?}");
        let is_by_user = matches!(hold, Hold::Paused | Hold::TakenOver);
        assert_eq!(kind.is_by_user(), is_by_user, "{hold:?}");
        let is_trouble = !is_by_user && hold != Hold::AskPush;
        assert_eq!(kind.is_trouble(), is_trouble, "{hold:?}");
    }
    let of = |need| StopKind::of(&Hold::Needs(need));
    let limit = Need::StepLimit {
        step: Step::Build,
        kind: LimitKind::Time,
    };
    assert_eq!(of(limit), StopKind::Limit);
    assert_eq!(of(Need::UsageLimit), StopKind::UsageLimit);
    assert_eq!(of(Need::ReviewsUsed), StopKind::RoundsUsed);
    assert_eq!(of(Need::ForeignCommit), StopKind::ChangedOutside);
}

#[test]
fn a_stop_that_a_newer_version_has_saved_is_another_one() {
    let known: Stop =
        serde_json::from_str(r#"{"kind":"TestsRed","at":"2026-12-27T10:00:00Z"}"#).expect("known");
    assert_eq!(known.kind, StopKind::TestsRed);
    for kind in [r#""TooTired""#, r#"{"TooTired":3}"#] {
        let json = format!(r#"{{"kind":{kind},"at":"2026-12-27T10:00:00Z"}}"#);
        let stop: Stop = serde_json::from_str(&json).expect("a stop");
        assert_eq!(stop.kind, StopKind::Other);
    }
}

#[test]
fn what_a_record_lacks_is_unknown() {
    let id = Uuid::from_u128(1);
    let json = format!(r#"{{"work":"{id}","story":"PAY-1","repo":"shop/web"}}"#);
    let record: WorkRecord = serde_json::from_str(&json).expect("a record");
    assert!(!record.has_all_stops);
    assert_eq!(record.corrected, Corrected::Unknown);
    assert_eq!(record.ran.model, Model::Unknown);
    assert_eq!(
        (record.rounds, record.spent, record.end),
        (None, None, None)
    );

    let whole = stopped(merged(1, 10), &[StopKind::GaveUp]);
    let json = serde_json::to_string(&whole).expect("JSON");
    assert_eq!(
        serde_json::from_str::<WorkRecord>(&json).expect("the same"),
        whole
    );
}
