use uuid::Uuid;

use super::*;
use crate::domain::samples;
use crate::domain::work::{Hold, Need, Step, Why};

const DAY: i64 = 24 * 60 * 60;

fn day(day: i64) -> Timestamp {
    Timestamp::from_second(day * DAY).expect("a day")
}

/// Merged on this day without any trouble.
fn merged(number: u128, on: i64) -> WorkRecord {
    WorkRecord {
        work: WorkId(Uuid::from_u128(number)),
        site: Some("example.atlassian.net".into()),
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
            sent_back: 0,
            is_all: true,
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
        sent_back: 0,
        is_all: true,
    };
    let in_part = |commits| Corrected::Known {
        commits,
        conversations: 0,
        sent_back: 0,
        is_all: false,
    };
    let sent_back = Corrected::Known {
        commits: 0,
        conversations: 0,
        sent_back: 1,
        is_all: false,
    };
    let records = [
        with(1, known(0, 0)),
        with(2, known(1, 0)),
        with(3, known(0, 2)),
        with(4, Corrected::NeverClean),
        with(5, Corrected::Unknown),
        with(6, in_part(1)),
        with(7, in_part(0)),
        with(8, sent_back),
    ];
    assert_eq!(all(&records).corrected, share(4, 1, 2));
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
}

/// How each question is saved. A name that is changed here is lost in what was saved before.
#[test]
fn a_question_is_saved_under_the_name_of_its_kind() {
    let name = |hold: &Hold| {
        let kind = serde_json::to_value(StopKind::of(hold)).expect("JSON");
        kind.as_str().expect("a name").to_owned()
    };
    let expected = |hold: &Hold| match hold {
        Hold::Paused => "Paused",
        Hold::TakenOver => "TakenOver",
        Hold::AskPush => "AsksToPush",
        Hold::Weakened(_) => "WeakenedChecks",
        Hold::Needs(need) => match need {
            Need::NotReady(_) => "StoryNotReady",
            Need::NotChecked(_) => "StoryNotChecked",
            Need::ChecksOpen(_) => "ChecksNotAgreed",
            Need::ChecksNotSettled { .. } => "ChecksNotSettled",
            Need::StepFailed { .. } | Need::NoTidyUp(_) => "StepFailed",
            Need::Stalled(_) => "Stalled",
            Need::PriceUnknown {
                is_limited: false, ..
            } => "PriceUnknown",
            Need::PriceUnknown {
                is_limited: true, ..
            }
            | Need::UsageLimit
            | Need::WaitedTooLong(Why::UsageLimit) => "UsageLimit",
            Need::StepLimit { .. } | Need::WorkLimit(_) | Need::TokensUsed { .. } => "Limit",
            Need::Login(_) | Need::ReviewerLogin(_) => "LoginMissing",
            Need::GaveUp(_) => "GaveUp",
            Need::TestsRed => "TestsRed",
            Need::NoChange => "NothingBuilt",
            Need::RoundsUsed(_) | Need::MergesUsed | Need::ReviewsUsed | Need::TrialsUsed => {
                "RoundsUsed"
            }
            Need::NoProgress { .. } => "NoProgress",
            Need::RerunsUsed { .. }
            | Need::CheckNeedsYou(_)
            | Need::CheckElsewhere { .. }
            | Need::WaitedTooLong(Why::ChecksRunning | Why::ChecksStarting | Why::ChecksDown) => {
                "ChecksNotGreen"
            }
            Need::Unproven(_) => "NotProven",
            Need::ConflictUnclear
            | Need::StepUnclear(_)
            | Need::WaitedTooLong(Why::StepUnclear) => "Unclear",
            Need::WaitedTooLong(_) => "WaitedTooLong",
            Need::Disputed(_) | Need::LinesLost { .. } => "Disputed",
            Need::NotesRefused(_) => "NotesRefused",
            Need::NotFinished { .. } | Need::NotCleanWithTeam(_) => "OpenWithTeam",
            Need::ForeignCommit
            | Need::PrClosed(_)
            | Need::PartDropped { .. }
            | Need::PartGone { .. } => "ChangedOutside",
            Need::NotReadable(_) | Need::ChecksUnread => "NotReadable",
        },
    };
    let waits = [
        Why::Slot,
        Why::UsageLimit,
        Why::ChecksRunning,
        Why::ChecksStarting,
        Why::ChecksDown,
        Why::AiReview,
        Why::CopilotReview,
        Why::OwnReview,
        Why::Answers,
        Why::Unreachable,
        Why::Conflicts,
        Why::Jira,
        Why::OwnData,
        Why::OtherHead,
        Why::StepUnclear,
        Why::Part { number: 1, of: 3 },
    ];
    let waits = waits.map(|why| Hold::Needs(Need::WaitedTooLong(why)));
    let price = Hold::Needs(Need::PriceUnknown {
        step: Step::Fix,
        why: "it stopped".into(),
        is_limited: false,
    });
    let holds = samples::holds().into_iter().chain(waits).chain([price]);
    let mut names = std::collections::BTreeSet::new();
    for hold in holds {
        assert_eq!(name(&hold), expected(&hold), "{hold:?}");
        names.insert(name(&hold));
    }
    // All but the one that no question has.
    assert_eq!(names.len(), 28, "{names:?}");
    let other = serde_json::to_string(&StopKind::Other).expect("JSON");
    assert_eq!(other, r#""Other""#);
}

#[test]
fn a_record_is_saved_with_these_names() {
    let record = stopped(merged(1, 10), &[StopKind::GaveUp]);
    let saved = serde_json::to_value(&record).expect("JSON");
    assert_eq!(saved["end"]["how"], "Merged");
    assert_eq!(saved["ran"]["model"]["Named"], "opus");
    let corrected = r#"{"Known":{"commits":0,"conversations":0,"is_all":true}}"#;
    assert_eq!(saved["corrected"].to_string(), corrected);
    let name = |model| serde_json::to_string(&model).expect("JSON");
    assert_eq!(name(Model::ByProgram), r#""ByProgram""#);
    assert_eq!(name(Model::Several), r#""Several""#);
    assert_eq!(name(Model::Unknown), r#""Unknown""#);
    let ending = serde_json::to_string(&Ending::Dropped).expect("JSON");
    assert_eq!(ending, r#""Dropped""#);
    let ending = serde_json::to_string(&Ending::ClosedWithTeam).expect("JSON");
    assert_eq!(ending, r#""ClosedWithTeam""#);
    let name = |corrected: Corrected| serde_json::to_string(&corrected).expect("JSON");
    assert_eq!(name(Corrected::NeverClean), r#""NeverClean""#);
    assert_eq!(name(Corrected::Unknown), r#""Unknown""#);
}

/// The rest of the record still counts.
#[test]
fn what_a_newer_version_knows_about_the_model_or_the_corrections_is_unknown() {
    let mut saved = serde_json::to_value(merged(1, 10)).expect("JSON");
    saved["ran"]["model"] = serde_json::json!({"Mixed": ["opus", "haiku"]});
    saved["corrected"] = serde_json::json!("ByTheTeam");
    let read: WorkRecord = serde_json::from_value(saved).expect("a record");
    assert_eq!(read.ran.agent.as_deref(), Some("claude"));
    assert_eq!(read.ran.model, Model::Unknown);
    assert_eq!(read.corrected, Corrected::Unknown);
    assert_eq!(read.end, merged(1, 10).end);
}

/// Another try of the same story.
fn again(record: WorkRecord, story: u128) -> WorkRecord {
    WorkRecord {
        story: StoryKey(format!("PAY-{story}")),
        ..record
    }
}

#[test]
fn a_story_that_was_tried_before_does_not_look_like_one_that_went_well() {
    let records = [
        again(dropped(stopped(merged(1, 6), &[StopKind::GaveUp])), 1),
        again(dropped(merged(2, 8)), 1),
        again(merged(3, 10), 1),
        merged(4, 10),
    ];
    // The tries count although they were dropped before the period.
    for figures in [all(&records), within(&records, 10, 11)] {
        assert_eq!((figures.finished, figures.tried_before), (2, 1));
        assert_eq!(figures.needed_me, share(1, 1, 0));
        // It was the user who dropped it.
        assert_eq!(figures.stepped_in, share(1, 1, 0));
        assert_eq!(figures.price.between, Some((2_000_000, 6_000_000)));
        assert_eq!(figures.worked.between, Some((600, 1_800)));
        assert_eq!(figures.rounds.between, Some((1, 3)));
        let days = |days: i64| u64::try_from(days * DAY).expect("a time");
        assert_eq!(figures.lasted.between, Some((days(1), days(5))));
    }
    // Each work is paid once.
    assert_eq!(all(&records).paid.known, Some(8_000_000));
    assert_eq!(within(&records, 10, 11).paid.known, Some(4_000_000));
}

#[test]
fn what_is_unknown_about_an_earlier_try_makes_the_whole_at_least() {
    let with = |number, spent, rounds| WorkRecord {
        spent,
        rounds,
        has_all_stops: false,
        ..again(dropped(merged(number, 8)), 1)
    };
    let last = again(merged(3, 10), 1);
    let some = all(&[with(1, None, None), last.clone()]);
    assert_eq!(some.price.between, Some((2_000_000, 2_000_000)));
    assert_eq!((some.price.at_least, some.worked.at_least), (1, 1));
    assert_eq!((some.rounds.at_least, some.rounds.known), (1, 1));
    assert_eq!(some.needed_me, share(0, 0, 1));

    let early = WorkRecord {
        began: None,
        ..with(2, Some(cost(1, Some(1), true)), Some(1))
    };
    let some = all(&[early, last]);
    assert_eq!((some.lasted.known, some.lasted.at_least), (1, 1));
    assert_eq!(some.price.at_least, 0);
}

#[test]
fn only_a_try_of_the_same_story_before_it_belongs_to_a_work() {
    let last = || again(merged(9, 10), 1);
    let tried = |other: WorkRecord| all(&[again(other, 1), last()]).tried_before;
    assert_eq!(tried(dropped(merged(1, 8))), 1);
    // It was tried again after the merge.
    assert_eq!(tried(dropped(merged(1, 20))), 0);
    let later_as_far_as_known = WorkRecord {
        began: None,
        ..dropped(merged(1, 20))
    };
    assert_eq!(tried(later_as_far_as_known), 0);
    assert_eq!(tried(under_way(merged(1, 8))), 0);
    assert_eq!(tried(merged(1, 8)), 0);
    let other_site = WorkRecord {
        site: Some("other.example".into()),
        ..dropped(merged(1, 8))
    };
    assert_eq!(tried(other_site), 0);
    let other_repo = WorkRecord {
        repo: "shop/web".into(),
        ..dropped(merged(1, 8))
    };
    assert_eq!(tried(other_repo), 0);
    assert_eq!(all(&[dropped(merged(2, 8)), last()]).tried_before, 0);

    // Each try belongs to the first merge after it.
    let two = [
        again(dropped(merged(1, 8)), 1),
        last(),
        again(merged(2, 20), 1),
    ];
    let two = all(&two);
    assert_eq!((two.finished, two.tried_before), (2, 1));
    assert_eq!(two.price.between, Some((2_000_000, 4_000_000)));
}

fn closed(record: WorkRecord) -> WorkRecord {
    let at = record.end.and_then(|end| end.at);
    let how = Ending::ClosedWithTeam;
    WorkRecord {
        end: Some(End { how, at }),
        ..record
    }
}

#[test]
fn what_the_team_closed_is_not_what_the_user_dropped() {
    let records = [again(closed(merged(1, 8)), 1), again(merged(2, 10), 1)];
    let all = all(&records);
    assert_eq!((all.finished, all.dropped, all.closed), (1, 0, 1));
    assert_eq!(all.tried_before, 1);
    assert_eq!(all.stepped_in, share(0, 1, 0));
    assert_eq!(all.price.between, Some((4_000_000, 4_000_000)));
    assert_eq!(all.paid.known, Some(4_000_000));
    let period = within(&records, 8, 9);
    assert_eq!((period.finished, period.closed), (0, 1));
    assert_eq!(period.paid.known, Some(2_000_000));
    assert_eq!(within(&records, 9, 10).closed, 0);

    let both = [
        again(dropped(merged(3, 6)), 1),
        records[0].clone(),
        records[1].clone(),
    ];
    assert_eq!(self::all(&both).stepped_in, share(1, 0, 0));
}

/// The first try belongs to the merge by the other one.
#[test]
fn an_agent_gets_no_try_from_before_a_merge_by_another_one() {
    let by_other = WorkRecord {
        ran: ran("opencode", "qwen"),
        ..again(merged(2, 8), 1)
    };
    let records = [
        again(dropped(merged(1, 6)), 1),
        by_other,
        again(merged(3, 10), 1),
    ];
    let numbers = Numbers::of(&records, &Filter::default());
    assert_eq!(numbers.all.tried_before, 1);
    let (agent, its) = &numbers.by_agent[0];
    assert_eq!(*agent, ran("claude", "opus"));
    assert_eq!((its.finished, its.dropped, its.tried_before), (1, 1, 0));
    assert_eq!(its.price.between, Some((2_000_000, 2_000_000)));
}

/// What another program has tried is no fault of this one.
#[test]
fn an_agent_only_has_its_own_tries() {
    let by_other = WorkRecord {
        ran: ran("opencode", "qwen"),
        ..again(dropped(merged(1, 8)), 1)
    };
    let numbers = Numbers::of(&[by_other, again(merged(2, 10), 1)], &Filter::default());
    assert_eq!(numbers.all.tried_before, 1);
    let agents = numbers
        .by_agent
        .iter()
        .map(|(_, its)| (its.finished, its.dropped, its.tried_before));
    assert_eq!(agents.collect::<Vec<_>>(), [(1, 0, 0), (0, 1, 0)]);
}

#[test]
fn a_run_without_a_price_after_a_try_without_an_agent_is_no_known_zero() {
    let spent = Spent::NO_AGENT.plus(cost(60, None, false));
    let record = WorkRecord {
        spent: Some(spent),
        ..merged(1, 10)
    };
    let all = all(&[record]);
    assert_eq!((all.price.known, all.price.unknown), (0, 1));
    assert_eq!(all.paid.known, None);
    assert!(all.paid.is_at_least);
    assert_eq!(all.worked.between, Some((60, 60)));
}

#[test]
fn a_few_known_values_are_too_few_to_compare() {
    let with = |number, spent| WorkRecord {
        spent,
        corrected: Corrected::NeverClean,
        ..merged(number, 10)
    };
    let known = Some(cost(10, Some(1), true));
    let mut records: Vec<_> = (1..=9).map(|number| with(number, None)).collect();
    records.extend((10..=13).map(|number| with(number, known)));
    let some = all(&records);
    assert!(!some.are_few() && !some.rounds.are_few() && !some.needed_me.are_few());
    assert!(some.price.are_few() && some.worked.are_few());
    assert!(some.corrected.are_few());
    records.push(with(14, known));
    assert!(!all(&records).price.are_few());

    assert!(share(2, 2, 9).are_few());
    assert!(!share(2, 3, 0).are_few());
}

#[test]
fn works_without_notes_about_their_stops_are_counted_beside_the_reasons() {
    let older = |record| WorkRecord {
        has_all_stops: false,
        ..record
    };
    let records = [
        older(under_way(merged(1, 10))),
        older(merged(2, 10)),
        merged(3, 10),
    ];
    let all = all(&records);
    assert_eq!((all.reasons.len(), all.without_notes), (0, 2));
    // They began on day 9, and one of them ended on day 10.
    assert_eq!(within(&records, 1, 9).without_notes, 0);
    assert_eq!(within(&records, 9, 10).without_notes, 2);
    assert_eq!(within(&records, 10, 11).without_notes, 2);
    assert_eq!(within(&records, 11, 12).without_notes, 1);
    let nobody_knows_when = older(WorkRecord {
        began: None,
        end: Some(End {
            how: Ending::Merged,
            at: None,
        }),
        ..merged(4, 10)
    });
    assert_eq!(within(&[nobody_knows_when], 1, 2).without_notes, 1);
}

#[test]
fn a_sum_that_gets_too_large_stays_large() {
    let with = |number| WorkRecord {
        spent: Some(cost(1, Some(u64::MAX), true)),
        ..merged(number, 10)
    };
    let tried = [again(dropped(merged(1, 8)), 1), again(with(2), 1)];
    assert_eq!(all(&[with(3), with(4)]).paid.known, Some(u64::MAX));
    assert_eq!(all(&tried).price.between, Some((u64::MAX, u64::MAX)));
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

fn page(records: &[WorkRecord], filter: &Filter) -> NumbersPage {
    NumbersPage::new(records, filter, Vec::new())
}

fn in_repo(record: WorkRecord, repo: &str) -> WorkRecord {
    WorkRecord {
        repo: repo.into(),
        ..record
    }
}

#[test]
fn a_page_has_each_repo_by_name() {
    let records = [
        in_repo(merged(1, 10), "shop/web"),
        in_repo(merged(2, 10), "shop/api"),
        in_repo(dropped(merged(3, 10)), "shop/web"),
        // It has nothing in this period.
        in_repo(merged(4, 90), "shop/old"),
    ];
    let filter = Filter {
        period: Some(day(5)..day(20)),
        ..Filter::default()
    };

    let page = page(&records, &filter);

    assert_eq!(page.numbers, Numbers::of(&records, &filter));
    let repos = page.by_repo.iter().map(|(repo, figures)| {
        let figures = (figures.finished, figures.dropped);
        (repo.as_str(), figures)
    });
    let repos: Vec<_> = repos.collect();
    assert_eq!(repos, [("shop/api", (1, 0)), ("shop/web", (1, 1))]);
}

#[test]
fn a_page_about_one_repo_has_no_list_of_repos() {
    let records = [
        in_repo(merged(1, 10), "shop/web"),
        in_repo(merged(2, 10), "shop/api"),
    ];
    let filter = Filter {
        repo: Some("shop/web".into()),
        ..Filter::default()
    };

    let page = page(&records, &filter);

    assert_eq!(page.numbers.all.finished, 1);
    assert_eq!(page.by_repo, []);
}

/// The way to earlier months ends there, whatever the page is about.
#[test]
fn a_page_knows_the_first_time_of_all_records() {
    let stop = |on| Stop {
        kind: StopKind::TestsRed,
        at: day(on),
    };
    let began = merged(1, 10);
    let only_ended = WorkRecord {
        began: None,
        ..merged(2, 8)
    };
    let only_stopped = WorkRecord {
        began: None,
        end: None,
        stops: vec![stop(7), stop(6)],
        ..merged(3, 30)
    };
    let filter = Filter {
        repo: Some("shop/none".into()),
        period: Some(day(20)..day(30)),
    };

    let first = |records: &[WorkRecord]| page(records, &filter).first;
    let nowhere = WorkRecord {
        stops: Vec::new(),
        ..only_stopped.clone()
    };

    assert_eq!(first(&[]), None);
    assert_eq!(first(&[nowhere]), None);
    assert_eq!(first(&[merged(4, 40), began.clone()]), Some(day(9)));
    assert_eq!(first(&[began.clone(), only_ended.clone()]), Some(day(8)));
    assert_eq!(first(&[began, only_ended, only_stopped]), Some(day(6)));
}

#[test]
fn a_page_tells_what_could_not_be_read() {
    let problems = vec!["One is damaged.".to_owned()];
    let page = NumbersPage::new(&[], &Filter::default(), problems.clone());
    assert_eq!(page.problems, problems);
}
