//! What is saved and sent keeps its form.

use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::domain::agreed::Agreed;
use crate::domain::fixtures::{at, pr_id};
use crate::domain::work::*;
use crate::domain::{Gap, Readiness, ReadyAnswer, RemarkId, Sha};

fn wish(text: &str) -> Open {
    let (id, text) = (OrderId(1), text.into());
    Open::Wish { id, text }
}

fn assert_kept<T: Serialize + DeserializeOwned + PartialEq + Debug>(all: Vec<T>) {
    for value in all {
        let text = serde_json::to_string(&value).expect("write");
        let read: T = serde_json::from_str(&text).expect("read");
        assert_eq!(read, value, "{text}");
    }
}

#[test]
fn ends_of_steps_are_kept() {
    let sha = || Sha("a1".into());
    let tree = || Tree("t1".into());
    let yields = [
        Yield::Nothing,
        Yield::CopilotAsked,
        Yield::Folder {
            base: sha(),
            tree: tree(),
        },
        Yield::Read(tree()),
        Yield::Judged(ReadyAnswer {
            readiness: Readiness::TooBig("It is two stories.".into()),
            questions: vec!["Which first?".into()],
        }),
        Yield::NotJudged("no answer".into()),
        Yield::Plan("First the form".into()),
        Yield::PlanWithChecks("First the form".into()),
        Yield::Checks(ChecksLeft::Reply),
        Yield::Checks(ChecksLeft::Decision(Agreed::of(&["Visa works".into()]))),
        Yield::NothingToTidy("Each file is short".into()),
        Yield::TooMuchTidied,
        Yield::NoTidyUp("A test is changed: a.rs".into()),
        Yield::Outdated,
        Yield::Files {
            tree: tree(),
            answers: vec![Answer {
                point: Open::Finding(FindingId("f".into())),
                how: Settled::Rejected("It is meant so".into()),
            }],
            not_told: vec![Open::Conflict(Vec::new())],
            to_know: None,
        },
        Yield::OnlyWords {
            tree: tree(),
            points: vec![Open::Finding(FindingId("f".into()))],
            says: Some("Only you can.".into()),
        },
        Yield::NotDescribed(Some("Somebody changed it.".into())),
        Yield::Reworded {
            tree: tree(),
            answers: vec![Answer {
                point: Open::Finding(FindingId("f".into())),
                how: Settled::Fixed,
            }],
            has_words: true,
        },
        Yield::Tested {
            tree: tree(),
            passed: false,
        },
        Yield::Commit(None),
        Yield::Lacks {
            files: vec![LostFile {
                id: LostId("l1".into()),
                name: "a.rs".into(),
            }],
            main: sha(),
        },
        Yield::Inspected(vec![WeakId("w1".into())]),
        Yield::Pushed(sha()),
        Yield::Opened(pr_id(1)),
        Yield::Reviewed,
        Yield::Noted("Look at it.".into()),
        Yield::CopilotRefused {
            why: "No reviews are left.".into(),
            refusal: Refusal::Lasting,
        },
        Yield::MergedMain(Merged::Nothing),
        Yield::MergedMain(Merged::Conflict {
            files: vec!["a.rs".into()],
            tree: Tree("in conflict".into()),
        }),
        Yield::MergedMain(Merged::Done {
            commit: sha(),
            tree: tree(),
        }),
    ];
    let others = [
        StepEnd::Failed {
            why: "no space".into(),
            again: true,
        },
        StepEnd::Limit(LimitKind::Turns),
        StepEnd::UsageLimit { until: Some(at(9)) },
        StepEnd::Login("claude login".into()),
        StepEnd::GaveUp("The story contradicts itself".into()),
        StepEnd::Stalled,
        StepEnd::Stopped,
    ];
    assert_kept(
        yields
            .into_iter()
            .map(StepEnd::Done)
            .chain(others)
            .collect(),
    );
}

#[test]
fn questions_are_kept() {
    let open = vec![
        Open::Check {
            name: "build".into(),
            run: Some(1),
            job: None,
        },
        Open::Remark(RemarkId("r".into())),
        Open::Finding(FindingId("f".into())),
        Open::Conflict(Vec::new()),
        Open::Lost(LostFile {
            id: LostId("l1".into()),
            name: "a.rs".into(),
        }),
        wish("Use the old form"),
        Open::Weakened(WeakId("w".into())),
        Open::Undo {
            id: OrderId(2),
            check: WeakId("w".into()),
        },
    ];
    let rerun = Step::Rerun { run: 1, attempt: 2 };
    assert_kept(vec![
        Hold::Paused,
        Hold::TakenOver,
        Hold::AskPush,
        Hold::Weakened(vec![WeakId("w".into())]),
        Hold::Needs(Need::StepFailed {
            step: rerun,
            why: "refused".into(),
        }),
        Hold::Needs(Need::NoProgress {
            sign: Standstill::OldTree,
            open,
        }),
        Hold::Needs(Need::NotReady(ReadyAnswer {
            readiness: Readiness::Unclear("Nobody says who pays.".into()),
            questions: vec!["Who pays?".into()],
        })),
        Hold::Needs(Need::NotChecked("no answer".into())),
        Hold::Needs(Need::ChecksOpen(Agreed::of(&["Visa works".into()]))),
        Hold::Needs(Need::ChecksNotSettled {
            step: Step::Reply,
            why: "no answer".into(),
        }),
        Hold::Needs(Need::ChecksUnread),
        Hold::Needs(Need::MergesUsed),
        Hold::Needs(Need::Disputed(vec![Open::Finding(FindingId("f".into()))])),
        Hold::Needs(Need::NotFinished {
            left: LeftOver {
                orders: vec![wish("Use the old form")],
                done: vec![Open::Undo {
                    id: OrderId(2),
                    check: WeakId("w".into()),
                }],
                commit: Some(Sha("a1".into())),
                change: Change::Theirs,
                is_incomplete: false,
            },
            points: vec![Open::Remark(RemarkId("r".into()))],
        }),
        Hold::Needs(Need::Unproven(vec![Gap::NoCheckRan])),
        Hold::Needs(Need::WaitedTooLong(Why::Unreachable)),
    ]);
}

#[test]
fn an_unknown_part_of_what_was_spent_does_not_hide_the_known_one() {
    let known = Spent {
        is_price_complete: false,
        seconds: 5,
        turns: Some(2),
        tokens: None,
        cached: None,
        micro_dollars: Some(u64::MAX),
        unpriced: None,
    };
    let unknown = Spent {
        seconds: 1,
        ..Spent::default()
    };

    assert_eq!(known.plus(unknown).turns, Some(2));
    assert_eq!(unknown.plus(known).seconds, 6);
    assert_eq!(known.plus(known).micro_dollars, Some(u64::MAX));
    assert_eq!(known.plus(known).tokens, None);
    assert!(!unknown.plus(known).is_price_complete);
    assert!(unknown.plus(unknown).is_price_complete);
}

/// Such as a step that ended together with the engine.
#[test]
fn a_part_without_tokens_leaves_the_split_as_it_is() {
    let known = Spent {
        tokens: Some(10),
        cached: Some(8),
        ..Spent::default()
    };
    let without = Spent {
        seconds: 1,
        ..Spent::default()
    };
    let split = |spent: Spent| (spent.tokens, spent.cached);
    assert_eq!(split(known.plus(without)), (Some(10), Some(8)));
    assert_eq!(split(without.plus(known)), (Some(10), Some(8)));
    let without_split = Spent {
        cached: None,
        ..known
    };
    assert_eq!(split(known.plus(without_split)), (Some(20), None));
}

#[test]
fn steps_and_waits_are_kept() {
    let conversation = Conversation {
        id: Uuid::from_u128(1),
        is_started: true,
    };
    let record = StepRecord {
        id: Uuid::from_u128(2),
        step: Step::Rerun { run: 7, attempt: 1 },
        attempt: 0,
        before: Before {
            conversation: Some(conversation),
            ..Before::default()
        },
        began: at(1),
        is_left: true,
        is_stopped: false,
        is_counted: true,
        is_gone: false,
        is_lost: false,
        why: None,
    };
    assert_kept(vec![record]);
    assert_kept(vec![Waited {
        why: Why::ChecksRunning,
        seconds: 60,
        looked: at(60),
    }]);

    assert_kept(vec![PrState::Draft, PrState::Ready, PrState::Closed]);
}
