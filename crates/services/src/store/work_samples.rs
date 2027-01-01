//! Works and their records of each form that is saved, for tests.

use serde_json::json;
use uuid::Uuid;

use super::works::{Beside, Note, SavedWork, SentDeed, StoryCheck, ToldStory, TrialSecrets};
use crate::domain::numbers::{Corrected, End, Ending, Model, Ran, Stop, StopKind, WorkRecord};
use crate::domain::samples::own_task::own_task;
use crate::domain::samples::{
    account, at, conversation, details, holds, key, lost_file, noted, own_memory_full, own_words,
    parts, picked, points, pr_id, refused_notes, run_notes, sha, stories, wish,
};
use crate::domain::weakened::SeenChange;
use crate::domain::weakened::{
    Agreed, ChangedLine, ControlFile, ControlFileNamer, Controls, LinePart, WeakChange, WeakKind,
    Weakened,
};
use crate::domain::work::{
    AgreedLoss, AnswerRetry, Attempt, Before, CheckWord, Counts, Files, Folder, Hold, KnownCheck,
    LeftOut, LostFile, LostId, LostSeal, Need, Open, OrderId, PartOf, Phase, PriceBefore,
    Rejection, Reruns, RoundMark, RunNotes, Spent, Step, StepRecord, TakeLess, Tidying, Tree,
    Waited, Waiting, WeakId, Why, Work, WorkId, Yield,
};
use crate::domain::{
    Fingerprint as StoryPrint, OwnTaskKind, Readiness, ReadyAnswer, Sha, StoryDetails, StoryKey,
};

pub fn work_id(number: u128) -> WorkId {
    WorkId(Uuid::from_u128(number))
}

/// As the saved rows of earlier versions have it, which tell no tokens apart.
pub fn spent() -> Spent {
    Spent {
        cached: None,
        unpriced: None,
        ..crate::domain::samples::spent()
    }
}

pub fn record(number: u128, step: Step) -> StepRecord {
    StepRecord {
        id: Uuid::from_u128(number),
        step,
        attempt: 2,
        before: Before {
            is_sent_on: false,
            head: Some(sha()),
            tree: Some(Tree("t1".into())),
            conversation: Some(conversation()),
            told: points(),
        },
        began: at(3),
        is_left: true,
        is_stopped: true,
        is_counted: true,
        is_gone: true,
        is_lost: false,
        why: Some("no".into()),
    }
}

pub fn queued(number: u128) -> Work {
    let branch = format!("feat/pay-{number}");
    Work::new(work_id(number), key(), "shop/pay".into(), branch, at(1))
}

/// Every field has something in it.
pub fn full() -> Work {
    Work {
        phase: Phase::Doing(Step::Fix),
        round: 2,
        step: Some(record(21, Step::Fix)),
        conversation: Some(conversation()),
        base: Some(Sha("b".into())),
        head: Some(sha()),
        pushed: Some(sha()),
        reviewed: Some(sha()),
        pr: Some(pr_id()),
        is_ready: true,
        is_finishing: true,
        open: points(),
        carried_out: vec![wish()],
        begun: vec![OrderId(1)],
        red_files: None,
        next_order: OrderId(3),
        answer_retries: Vec::new(),
        sent_on: None,
        rejected: vec![Rejection {
            point: wish(),
            reason: "It is on purpose".into(),
        }],
        past: vec![RoundMark {
            tree: Tree("t0".into()),
            failures: Vec::new(),
            has_fix: true,
        }],
        reruns: vec![Reruns {
            run: 5,
            times: 1,
            attempt: 1,
        }],
        spent: spent(),
        files: Files {
            folder: Folder::Unread {
                told: vec![OrderId(1)],
            },
            trees: vec![Tree("t0".into()), Tree("t1".into())],
            committed: Some(Tree("t0".into())),
            has_gap: true,
        },
        described: Some(sha()),
        waited: vec![Waited {
            why: Why::ChecksRunning,
            seconds: 60,
            looked: at(4),
        }],
        counts: Counts {
            steps: 9,
            failed: 1,
            red: 1,
            is_red: false,
            merges: 1,
            reviews: 1,
            trials: 0,
            is_merged: true,
            is_retitled: false,
            lost: 0,
            more: 1,
            tokens_before: 0,
            rounds: 0,
            is_round_due: false,
        },
        ..queued(1)
    }
}

pub fn beside() -> Beside {
    Beside {
        account: Some(account()),
        agent: Some("claude".into()),
        me: Some("a1".into()),
        kind: None,
        words: None,
        are_words_lost: false,
        only_here: false,
        skips_checks: false,
        known_secrets: Vec::new(),
        earlier: Vec::new(),
        prices: vec![
            (Uuid::from_u128(77), PriceBefore::Known(5)),
            (Uuid::from_u128(78), PriceBefore::Unknown),
        ],
        sent: Some(SentDeed {
            step: Step::AskCopilot,
            head: Some(sha()),
            since: Some(at(5)),
        }),
        last_run: Some(run_notes()),
        memory_ran_out: None,
        told: None,
        weakened: None,
        check: None,
        own_task: None,
        found_places: None,
        clean: None,
        trial_secrets: None,
    }
}

/// Of the story with nothing around it, as the first versions saw it.
pub fn story_print() -> StoryPrint {
    let alone = StoryDetails {
        subtasks: Vec::new(),
        links: Vec::new(),
        attachments: Vec::new(),
        ..details()
    };
    StoryPrint::of(&stories()[0], &alone)
}

/// The user's word is there, or the story was ready.
pub fn checks() -> [StoryCheck; 3] {
    let story = Some(story_print());
    let word = CheckWord {
        question: Need::NotReady(ReadyAnswer {
            readiness: Readiness::Unclear("Nobody says who pays.".into()),
            questions: vec!["Who pays?".into()],
        }),
        answer: Some(OrderId(1)),
        at: at(7),
    };
    let answered = StoryCheck {
        story: story.clone(),
        word: Some(word),
        before: None,
    };
    let ready = StoryCheck {
        story,
        ..StoryCheck::default()
    };
    let has_begun = StoryCheck {
        before: Some(spent()),
        ..StoryCheck::default()
    };
    [answered, ready, has_begun]
}

pub fn told() -> ToldStory {
    ToldStory {
        title: "Pay by card".into(),
        print: story_print(),
        changed: Some(at(6)),
        other_titles: Vec::new(),
        texts: Vec::new(),
    }
}

/// One of each kind, and one that the user has agreed to.
pub fn weakened() -> Vec<SeenChange> {
    let gone = Weakened {
        id: WeakId("w1".into()),
        kind: WeakKind::TestGone,
        path: "tests/pay.rs".into(),
        line: Some(3),
        is_old_line: false,
        was: "fn it_pays()".into(),
        now: String::new(),
        words: "The test it_pays is gone.".into(),
    };
    let part = |text: &str| LinePart {
        skipped: 0,
        text: text.into(),
    };
    let workflow = ControlFile {
        path: ".github/workflows/ci.yml".into(),
        old_path: Some(".github/workflows/old.yml".into()),
        named_by: None,
        words: vec!["This file is in another place, or has another name.".into()],
        lines: vec![ChangedLine {
            is_new: true,
            number: 4,
            below: Some(vec![part("on:")]),
            parts: vec![part("push:")],
        }],
        hidden_old: 1,
        hidden_new: 2,
    };
    let controls = Controls {
        id: WeakId("w2".into()),
        files: vec![workflow],
        more: 2,
    };
    let agreed = Agreed {
        reason: "It was a bad test.".into(),
        at: at(5),
    };
    vec![
        SeenChange {
            change: WeakChange::Check(gone),
            agreed: Some(agreed),
        },
        SeenChange {
            change: WeakChange::Controls(controls),
            agreed: None,
        },
    ]
}

/// Something names the files that have changed, so nobody can say that they decide what is
/// checked.
pub fn with_named_files() -> SavedWork {
    let file = |path: &str, namer| ControlFile {
        path: path.into(),
        old_path: None,
        named_by: Some(namer),
        words: vec!["This file is new.".into()],
        lines: Vec::new(),
        hidden_old: 0,
        hidden_new: 1,
    };
    let script = ControlFileNamer::File("ci/style.py".into());
    let controls = Controls {
        id: WeakId("w3".into()),
        files: vec![
            file("calc.py", script),
            file("test.sh", ControlFileNamer::TestCommand),
        ],
        more: 0,
    };
    let change = WeakChange::Controls(controls);
    SavedWork {
        work: queued(142),
        beside: Beside {
            weakened: Some(vec![SeenChange {
                change,
                agreed: None,
            }]),
            ..Beside::default()
        },
    }
}

/// With all that is known since the handover.
pub fn from_the_form() -> SavedWork {
    SavedWork {
        work: queued(401),
        beside: Beside {
            kind: Some("Bug".into()),
            words: Some(own_words()),
            ..beside()
        },
    }
}

pub fn with_weak_changes() -> SavedWork {
    SavedWork {
        work: queued(100),
        beside: Beside {
            weakened: Some(weakened()),
            ..Beside::default()
        },
    }
}

pub fn without_story() -> SavedWork {
    let story = OwnTaskKind::TidyUp.key(Uuid::nil());
    SavedWork {
        work: Work {
            story,
            ..queued(500)
        },
        beside: Beside {
            account: None,
            own_task: Some(Box::new(own_task())),
            ..Beside::default()
        },
    }
}

/// One that asks, since the user has a say in it, and one that was dropped instead.
pub fn tidy_ups() -> [SavedWork; 2] {
    let work = |number, phase, hold, tidying| SavedWork {
        work: Work {
            phase,
            hold,
            tidying,
            story: without_story().work.story,
            ..queued(number)
        },
        ..without_story()
    };
    let asks = Tidying {
        has_say: true,
        is_wanted: true,
        less: TakeLess::Due,
        may_be_on_github: true,
        dropped_for: None,
    };
    let dropped = Tidying {
        less: TakeLess::Done,
        dropped_for: Some(no_tidy_up()),
        ..Tidying::default()
    };
    let inspect = Phase::Doing(Step::Inspect);
    [
        work(501, inspect, Some(no_tidy_up()), asks),
        work(502, Phase::Dropped, None, dropped),
    ]
}

pub fn no_tidy_up() -> Hold {
    Hold::Needs(Need::NoTidyUp("a test is changed: a.rs".into()))
}

pub fn with_known_secrets() -> SavedWork {
    SavedWork {
        work: queued(405),
        beside: Beside {
            known_secrets: vec![".env.test".into()],
            ..Beside::default()
        },
    }
}

/// Everything that a work keeps about its reviews by Copilot.
pub fn without_copilot(hold: Hold) -> SavedWork {
    let copilot = json!({
        "head": "a1b2c3",
        "asked": 1,
        "refused": 2,
        "at": at(5),
        "why": "It is busy.",
        "is_left_out": true,
        "is_wanted": true,
        "has_found_one": true,
        "off": {"Refused": "No reviews are left."},
    });
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: Some(hold),
            copilot: serde_json::from_value(copilot).expect("a part of a work"),
            ..queued(112)
        },
        beside: Beside::default(),
    }
}

/// The user has given a comment of a colleague to the agent.
pub fn with_picked_comment() -> SavedWork {
    let picked = Open::Picked {
        id: OrderId(3),
        comment: picked(),
    };
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            open: vec![picked],
            ..queued(113)
        },
        beside: Beside::default(),
    }
}

/// The user has sent it back with a note on some lines.
pub fn with_note() -> SavedWork {
    let note = Open::Noted {
        id: OrderId(3),
        note: noted(),
    };
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            open: vec![note],
            ..queued(116)
        },
        beside: Beside::default(),
    }
}

pub fn is_about_price(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::PriceUnknown { .. }))
}

/// It asks because nobody knows what an agent has cost.
pub fn without_price() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Fix),
            hold: holds().into_iter().find(is_about_price),
            ..queued(114)
        },
        beside: Beside::default(),
    }
}

/// It asks about a check that GitHub has no log of.
pub fn failed_elsewhere() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: holds().into_iter().find(is_elsewhere),
            ..queued(115)
        },
        beside: Beside::default(),
    }
}

pub fn is_elsewhere(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::CheckElsewhere { .. }))
}

/// Its merge lacks something of the main branch, and the agent has said why.
pub fn without_lost_lines() -> SavedWork {
    let point = Open::Lost(lost_file());
    SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Test),
            hold: holds().into_iter().find(is_about_lost),
            open: vec![point.clone()],
            rejected: vec![Rejection {
                point,
                reason: "It is meant so.".into(),
            }],
            counts: Counts {
                lost: 1,
                ..Counts::default()
            },
            ..queued(117)
        },
        beside: Beside::default(),
    }
}

/// The user has agreed to one file and wants the other one back.
pub fn with_agreed_loss() -> SavedWork {
    let agreed = AgreedLoss {
        file: LostFile {
            id: LostId("l2".into()),
            name: "b.rs".into(),
        },
        seal: LostSeal("s2".into()),
    };
    SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Fix),
            open: vec![Open::Lost(lost_file())],
            agreed_losses: vec![agreed],
            left_out: vec![LeftOut {
                name: "c.rs".into(),
                lines: Some(2),
            }],
            ..queued(130)
        },
        beside: Beside::default(),
    }
}

pub fn is_about_lost(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::LinesLost { .. }))
}

pub fn is_about_conflicts(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::WaitedTooLong(Why::Conflicts)))
}

/// Each of these questions belongs to a work of its own, after those of earlier versions.
pub fn has_own_work(hold: &Hold) -> bool {
    let kinds = [
        is_about_price,
        is_elsewhere,
        is_about_checks,
        is_about_notes,
        is_about_lost,
        is_about_conflicts,
        is_about_story,
        is_about_tidying,
        is_not_settled,
        is_about_tokens,
        is_about_trials,
        is_about_part,
    ];
    kinds.iter().any(|is_one| is_one(hold))
}

pub fn is_about_tokens(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::TokensUsed { .. }))
}

/// The user has said how the answer has to look, and it was wrong once more.
pub fn with_refused_answer() -> SavedWork {
    let step = Step::Fix;
    let why = "The agent's answer lacks `cannot`";
    let reason = why.into();
    let why = why.into();
    SavedWork {
        work: Work {
            phase: Phase::Doing(step),
            hold: Some(Hold::Needs(Need::StepFailed { step, why })),
            answer_retries: vec![AnswerRetry {
                step,
                is_refused: true,
                reason: Some(reason),
                guidance: vec!["Name each comment".into()],
            }],
            ..queued(149)
        },
        beside: Beside::default(),
    }
}

/// The agent had left the red tests as they were.
pub fn with_agent_sent_on() -> SavedWork {
    let step = Step::Fix;
    let mut record = record(22, step);
    record.before.is_sent_on = true;
    SavedWork {
        work: Work {
            phase: Phase::Doing(step),
            step: Some(record),
            sent_on: Some(step),
            red_files: Some(Tree("t1".into())),
            ..queued(150)
        },
        beside: Beside::default(),
    }
}

/// The user has allowed more of them before.
pub fn with_used_tokens() -> SavedWork {
    let work = queued(147);
    SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Build),
            hold: holds().into_iter().find(is_about_tokens),
            counts: Counts {
                tokens_before: 1_200_000,
                ..work.counts
            },
            spent: crate::domain::samples::spent(),
            ..work
        },
        beside: Beside::default(),
    }
}

pub fn is_about_tidying(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::NoTidyUp(_)))
}

pub fn is_about_trials(hold: &Hold) -> bool {
    *hold == Hold::Needs(Need::TrialsUsed)
}

/// Its app was tried as often as it may be.
pub fn with_trials() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: holds().into_iter().find(is_about_trials),
            tried: Some(sha()),
            counts: Counts {
                trials: 3,
                ..Counts::default()
            },
            ..queued(145)
        },
        beside: Beside::default(),
    }
}

/// The user knows what the program that tries the app can read.
pub fn with_trial_secrets() -> SavedWork {
    SavedWork {
        work: queued(146),
        beside: Beside {
            trial_secrets: Some(trial_secrets()),
            ..Beside::default()
        },
    }
}

pub fn trial_secrets() -> TrialSecrets {
    TrialSecrets {
        reader: "opencode:ollama".into(),
        files: vec![".env.test".into()],
    }
}

/// GitHub never said whether there are conflicts.
pub fn without_word_on_conflicts() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: holds().into_iter().find(is_about_conflicts),
            ..queued(131)
        },
        beside: Beside::default(),
    }
}

pub fn is_not_settled(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::ChecksNotSettled { .. }))
}

/// An agent failed at the planned checks.
pub fn without_settled_checks() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Agree),
            hold: holds().into_iter().find(is_not_settled),
            ..queued(134)
        },
        beside: Beside::default(),
    }
}

/// Its checks were never planned.
pub fn without_checks() -> SavedWork {
    SavedWork {
        work: queued(135),
        beside: Beside {
            skips_checks: true,
            ..Beside::default()
        },
    }
}

/// A question about a part, or a part that takes long.
pub fn is_about_part(hold: &Hold) -> bool {
    use Need::{PartDropped, PartGone, WaitedTooLong};
    matches!(
        hold,
        Hold::Needs(PartDropped { .. } | PartGone { .. } | WaitedTooLong(Why::Part { .. }))
    )
}

/// Works that were split, with each question about their parts, and the part of one.
pub fn works_with_parts() -> Vec<SavedWork> {
    let holds = holds().into_iter().filter(is_about_part);
    let split = holds.zip(160..).map(|(hold, number)| Work {
        phase: Phase::Checking,
        hold: Some(hold),
        parts: parts(),
        ..queued(number)
    });
    let part = Work {
        part: Some(PartOf {
            split: work_id(160),
            number: 5,
            of: 6,
        }),
        ..queued(170)
    };
    let works = split.chain([part]).map(|work| SavedWork {
        work,
        beside: Beside::default(),
    });
    works.collect()
}

/// The user has paused it when nobody could tell any more how its push went.
pub fn with_lost_end() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Push),
            hold: Some(Hold::Paused),
            step: Some(StepRecord {
                is_lost: true,
                ..record(22, Step::Push)
            }),
            ..queued(137)
        },
        beside: Beside::default(),
    }
}

pub fn is_about_notes(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::NotesRefused(_)))
}

/// It asks about notes that its agent did nothing about.
pub fn with_refused_notes() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: holds().into_iter().find(is_about_notes),
            refused_notes: refused_notes(),
            done_notes: vec![OrderId(1)],
            ..queued(119)
        },
        beside: Beside::default(),
    }
}

pub fn is_about_checks(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::ChecksOpen(_) | Need::ChecksUnread))
}

/// The questions about how the criteria will be checked.
pub fn works_about_checks() -> impl Iterator<Item = SavedWork> {
    let asking = holds().into_iter().filter(is_about_checks).zip(120..);
    asking.map(|(hold, number)| SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Agree),
            hold: Some(hold),
            ..queued(number)
        },
        beside: Beside::default(),
    })
}

pub fn is_about_story(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::NotReady(_) | Need::NotChecked(_)))
}

/// Those that ask about their story, and those that keep a check of it.
pub fn works_with_check() -> impl Iterator<Item = SavedWork> {
    let asking = holds().into_iter().filter(is_about_story).zip(201..);
    let asking = asking.map(|(hold, number)| SavedWork {
        work: Work {
            phase: Phase::Doing(Step::Readiness),
            hold: Some(hold),
            ..queued(number)
        },
        beside: Beside::default(),
    });
    let checked = checks().into_iter().zip(301..);
    let checked = checked.map(|(check, number)| SavedWork {
        work: queued(number),
        beside: Beside {
            check: Some(check),
            ..Beside::default()
        },
    });
    asking.chain(checked)
}

/// Those with something about checks of the title.
pub fn works_with_title() -> [SavedWork; 2] {
    let retitled = SavedWork {
        work: Work {
            phase: Phase::Checking,
            refused: vec![Attempt { run: 5, attempt: 2 }],
            counts: Counts {
                is_retitled: true,
                ..Counts::default()
            },
            ..queued(110)
        },
        beside: Beside::default(),
    };
    // One is in a workflow of GitHub, and the other one comes from somewhere else.
    let title_checks = [Some(20), None].map(|workflow| KnownCheck {
        workflow,
        name: "main".into(),
    });
    let knows_checks = SavedWork {
        work: Work {
            phase: Phase::Checking,
            title_checks: title_checks.into(),
            ..queued(111)
        },
        beside: Beside::default(),
    };
    [retitled, knows_checks]
}

/// One that also counts the rounds from before the user allowed more.
pub fn work_with_rounds() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            counts: Counts {
                rounds: 4,
                ..Counts::default()
            },
            ..queued(402)
        },
        beside: Beside::default(),
    }
}

/// One that says that the user never had the folder.
pub fn never_taken() -> SavedWork {
    SavedWork {
        work: queued(118),
        beside: Beside::default(),
    }
}

/// The last run of its agent had too little of it.
pub fn without_enough_memory() -> SavedWork {
    SavedWork {
        work: queued(132),
        beside: Beside {
            last_run: Some(RunNotes {
                out_of_memory: Some(own_memory_full()),
                ..run_notes()
            }),
            ..Beside::default()
        },
    }
}

/// That happened to the agent that built it, and one that only read came after that.
pub fn after_memory_ran_out() -> SavedWork {
    SavedWork {
        work: queued(148),
        beside: Beside {
            last_run: Some(run_notes()),
            memory_ran_out: Some(own_memory_full()),
            ..Beside::default()
        },
    }
}

/// One whose repo starts no checks.
pub fn without_any_check() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            unchecked: Some(Sha("a1".into())),
            ..queued(136)
        },
        beside: Beside::default(),
    }
}

/// Every phase and every kind of question.
pub fn saved_works() -> Vec<SavedWork> {
    let first = SavedWork {
        work: full(),
        beside: beside(),
    };
    let waiting = Work {
        phase: Phase::Doing(Step::Build),
        wait: Some(Waiting {
            why: Why::UsageLimit,
            since: at(3),
            until: Some(at(9)),
        }),
        ..queued(2)
    };
    let phases = [
        Phase::Queued,
        Phase::Checking,
        Phase::Clean,
        Phase::WithTeam,
        Phase::Merged,
        Phase::Dropped,
    ];
    // They came later, and the rows of a sample never change.
    let is_new = |hold: &Hold| {
        matches!(
            hold,
            Hold::Needs(Need::Disputed(_) | Need::ReviewerLogin(_))
        )
    };
    let about_copilot = Hold::Needs(Need::WaitedTooLong(Why::CopilotReview));
    let is_later = |hold: &Hold| has_own_work(hold) || *hold == about_copilot;
    let others = holds().into_iter().filter(|hold| !is_later(hold));
    let (new, old): (Vec<Hold>, Vec<Hold>) = others.partition(is_new);
    let held = old.into_iter().map(|hold| (Phase::Checking, Some(hold)));
    let rest = phases.into_iter().map(|phase| (phase, None)).chain(held);
    let rest = rest.zip(3..).map(|((phase, hold), number)| Work {
        phase,
        hold,
        ..queued(number)
    });
    let rest = std::iter::once(waiting).chain(rest).map(|work| SavedWork {
        work,
        beside: Beside::default(),
    });
    let read = SavedWork {
        work: Work {
            counts: Counts {
                is_red: true,
                ..Counts::default()
            },
            ..queued(37)
        },
        beside: Beside {
            told: Some(told()),
            ..beside()
        },
    };
    let new = new.into_iter().zip(101..).map(|(hold, number)| SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: Some(hold),
            ..queued(number)
        },
        beside: Beside::default(),
    });
    let works = std::iter::once(first).chain(rest);
    let works = works.chain([with_weak_changes(), read]).chain(new);
    // Those of an earlier version keep their place.
    let works = works.chain(works_with_title());
    let works = works.chain(works_with_check());
    let last = vec![
        without_copilot(about_copilot),
        from_the_form(),
        with_picked_comment(),
        without_price(),
        failed_elsewhere(),
        with_note(),
        work_with_rounds(),
    ];
    // These rows are from before a work said whether the user had the folder.
    let works = works.chain(last).chain(works_about_checks());
    let works = works
        .chain([without_lost_lines(), with_refused_notes()])
        .chain([with_known_secrets()]);
    let works = works.map(|saved| SavedWork {
        work: Work {
            was_taken: true,
            ..saved.work
        },
        ..saved
    });
    let works = works.chain(newest_works()).chain(tidy_ups());
    let last = [
        without_settled_checks(),
        without_checks(),
        with_trials(),
        without_any_check(),
        without_enough_memory(),
        with_lost_end(),
    ];
    let newest = [with_trial_secrets()].into_iter().chain(works_with_parts());
    let works = works.chain(last).chain(newest);
    works.chain(works_since_tokens()).collect()
}

pub fn works_since_tokens() -> [SavedWork; 4] {
    [
        with_used_tokens(),
        after_memory_ran_out(),
        with_refused_answer(),
        with_agent_sent_on(),
    ]
}

pub fn newest_works() -> [SavedWork; 5] {
    [
        never_taken(),
        with_agreed_loss(),
        without_word_on_conflicts(),
        without_story(),
        with_named_files(),
    ]
}

/// A commit that would have lost lines of the main branch.
pub fn lacks() -> (Step, Yield) {
    let lacks = Yield::Lacks {
        files: vec![lost_file()],
        main: sha(),
    };
    (Step::Commit, lacks)
}

pub fn tried() -> [(Step, Yield); 2] {
    [Yield::Tried, Yield::NothingToTry].map(|result| (Step::Try, result))
}

pub fn notes() -> Vec<Note> {
    vec![
        Note {
            id: "n1".into(),
            version: 1,
            json: json!({"text": "A part is missing", "is_new": true}),
        },
        Note {
            id: "n2".into(),
            version: 7,
            json: json!(["a later version"]),
        },
    ]
}

/// One of each form that is saved.
pub fn work_records() -> Vec<WorkRecord> {
    let full = WorkRecord {
        work: work_id(1),
        site: Some("example.atlassian.net".into()),
        story: StoryKey("PAY-1".into()),
        repo: "shop/pay".into(),
        ran: Ran {
            agent: Some("claude".into()),
            model: Model::Named("opus".into()),
        },
        began: Some(at(1)),
        end: Some(End {
            how: Ending::Merged,
            at: Some(at(9)),
        }),
        stops: [StopKind::Paused, StopKind::TestsRed]
            .map(|kind| Stop { kind, at: at(3) })
            .into(),
        has_all_stops: true,
        rounds: Some(2),
        spent: Some(Spent {
            seconds: 60,
            turns: Some(3),
            tokens: Some(4),
            cached: None,
            micro_dollars: Some(5),
            is_price_complete: false,
            unpriced: None,
        }),
        corrected: Corrected::Known {
            commits: 1,
            conversations: 2,
            sent_back: 0,
            is_all: true,
        },
    };
    let end = |how| Some(End { how, at: None });
    let model = |model| Ran {
        agent: Some("opencode".into()),
        model,
    };
    let others = [
        (
            end(Ending::Dropped),
            model(Model::ByProgram),
            Corrected::NeverClean,
        ),
        (
            end(Ending::ClosedWithTeam),
            model(Model::Several),
            Corrected::Unknown,
        ),
        (None, Ran::default(), Corrected::Unknown),
    ];
    let others = others.into_iter().zip(2..).map(|(other, number)| {
        let (end, ran, corrected) = other;
        WorkRecord {
            work: work_id(number),
            site: None,
            ran,
            began: None,
            end,
            stops: Vec::new(),
            has_all_stops: false,
            rounds: None,
            spent: None,
            corrected,
            ..full.clone()
        }
    });
    std::iter::once(full.clone()).chain(others).collect()
}
