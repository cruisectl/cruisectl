use rusqlite::ErrorCode;
use serde_json::json;

use super::*;
use crate::domain::noticed::StepNoticed;
use crate::domain::samples::own_task::own_task;
use crate::domain::samples::*;
use crate::domain::weakened::{
    Agreed, ChangedLine, ControlFile, ControlFileNamer, Controls, LinePart, WeakChange, WeakKind,
    Weakened,
};
use crate::domain::work::*;
use crate::domain::{
    AskedInJira, Fingerprint as StoryPrint, OwnTaskKind, Readiness, ReadyAnswer, Sha, StoryDetails,
    StoryKey,
};
use crate::store::Copies;
use crate::store::tests::{entry, temp_store};

pub fn work_id(number: u128) -> WorkId {
    WorkId(Uuid::from_u128(number))
}

/// As the saved rows of earlier versions have it, which tell no tokens apart.
fn spent() -> Spent {
    Spent {
        cached: None,
        unpriced: None,
        ..crate::domain::samples::spent()
    }
}

fn record(number: u128, step: Step) -> StepRecord {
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

fn queued(number: u128) -> Work {
    let branch = format!("feat/pay-{number}");
    Work::new(work_id(number), key(), "shop/pay".into(), branch, at(1))
}

/// Every field has something in it.
fn full() -> Work {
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

fn beside() -> Beside {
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
fn story_print() -> StoryPrint {
    let alone = StoryDetails {
        subtasks: Vec::new(),
        links: Vec::new(),
        attachments: Vec::new(),
        ..details()
    };
    StoryPrint::of(&stories()[0], &alone)
}

/// The user's word is there, or the story was ready.
fn checks() -> [StoryCheck; 3] {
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

fn told() -> ToldStory {
    ToldStory {
        title: "Pay by card".into(),
        print: story_print(),
        changed: Some(at(6)),
        other_titles: Vec::new(),
        texts: Vec::new(),
    }
}

/// One of each kind, and one that the user has agreed to.
fn weakened() -> Vec<SeenChange> {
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
fn with_named_files() -> SavedWork {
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
fn from_the_form() -> SavedWork {
    SavedWork {
        work: queued(401),
        beside: Beside {
            kind: Some("Bug".into()),
            words: Some(own_words()),
            ..beside()
        },
    }
}

fn with_weak_changes() -> SavedWork {
    SavedWork {
        work: queued(100),
        beside: Beside {
            weakened: Some(weakened()),
            ..Beside::default()
        },
    }
}

fn without_story() -> SavedWork {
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
fn tidy_ups() -> [SavedWork; 2] {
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

fn no_tidy_up() -> Hold {
    Hold::Needs(Need::NoTidyUp("a test is changed: a.rs".into()))
}

fn with_known_secrets() -> SavedWork {
    SavedWork {
        work: queued(405),
        beside: Beside {
            known_secrets: vec![".env.test".into()],
            ..Beside::default()
        },
    }
}

/// Everything that a work keeps about its reviews by Copilot.
fn without_copilot(hold: Hold) -> SavedWork {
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
fn with_picked_comment() -> SavedWork {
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
fn with_note() -> SavedWork {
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

fn is_about_price(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::PriceUnknown { .. }))
}

/// It asks because nobody knows what an agent has cost.
fn without_price() -> SavedWork {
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
fn failed_elsewhere() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: holds().into_iter().find(is_elsewhere),
            ..queued(115)
        },
        beside: Beside::default(),
    }
}

fn is_elsewhere(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::CheckElsewhere { .. }))
}

/// Its merge lacks something of the main branch, and the agent has said why.
fn without_lost_lines() -> SavedWork {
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
fn with_agreed_loss() -> SavedWork {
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

fn is_about_lost(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::LinesLost { .. }))
}

fn is_about_conflicts(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::WaitedTooLong(Why::Conflicts)))
}

/// Each of these questions belongs to a work of its own, after those of earlier versions.
fn has_own_work(hold: &Hold) -> bool {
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

fn is_about_tokens(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::TokensUsed { .. }))
}

/// The user has said how the answer has to look, and it was wrong once more.
fn with_refused_answer() -> SavedWork {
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
fn with_agent_sent_on() -> SavedWork {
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
fn with_used_tokens() -> SavedWork {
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

fn is_about_tidying(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::NoTidyUp(_)))
}

fn is_about_trials(hold: &Hold) -> bool {
    *hold == Hold::Needs(Need::TrialsUsed)
}

/// Its app was tried as often as it may be.
fn with_trials() -> SavedWork {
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
fn with_trial_secrets() -> SavedWork {
    SavedWork {
        work: queued(146),
        beside: Beside {
            trial_secrets: Some(trial_secrets()),
            ..Beside::default()
        },
    }
}

fn trial_secrets() -> TrialSecrets {
    TrialSecrets {
        reader: "opencode:ollama".into(),
        files: vec![".env.test".into()],
    }
}

/// GitHub never said whether there are conflicts.
fn without_word_on_conflicts() -> SavedWork {
    SavedWork {
        work: Work {
            phase: Phase::Checking,
            hold: holds().into_iter().find(is_about_conflicts),
            ..queued(131)
        },
        beside: Beside::default(),
    }
}

fn is_not_settled(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::ChecksNotSettled { .. }))
}

/// An agent failed at the planned checks.
fn without_settled_checks() -> SavedWork {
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
fn without_checks() -> SavedWork {
    SavedWork {
        work: queued(135),
        beside: Beside {
            skips_checks: true,
            ..Beside::default()
        },
    }
}

/// A question about a part, or a part that takes long.
fn is_about_part(hold: &Hold) -> bool {
    use Need::{PartDropped, PartGone, WaitedTooLong};
    matches!(
        hold,
        Hold::Needs(PartDropped { .. } | PartGone { .. } | WaitedTooLong(Why::Part { .. }))
    )
}

/// Works that were split, with each question about their parts, and the part of one.
fn works_with_parts() -> Vec<SavedWork> {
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
fn with_lost_end() -> SavedWork {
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

fn is_about_notes(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::NotesRefused(_)))
}

/// It asks about notes that its agent did nothing about.
fn with_refused_notes() -> SavedWork {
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

fn is_about_checks(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::ChecksOpen(_) | Need::ChecksUnread))
}

/// The questions about how the criteria will be checked.
fn works_about_checks() -> impl Iterator<Item = SavedWork> {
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

fn is_about_story(hold: &Hold) -> bool {
    matches!(hold, Hold::Needs(Need::NotReady(_) | Need::NotChecked(_)))
}

/// Those that ask about their story, and those that keep a check of it.
fn works_with_check() -> impl Iterator<Item = SavedWork> {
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
fn works_with_title() -> [SavedWork; 2] {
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
fn work_with_rounds() -> SavedWork {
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
fn never_taken() -> SavedWork {
    SavedWork {
        work: queued(118),
        beside: Beside::default(),
    }
}

/// The last run of its agent had too little of it.
fn without_enough_memory() -> SavedWork {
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
fn after_memory_ran_out() -> SavedWork {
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
fn without_any_check() -> SavedWork {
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

fn works_since_tokens() -> [SavedWork; 4] {
    [
        with_used_tokens(),
        after_memory_ran_out(),
        with_refused_answer(),
        with_agent_sent_on(),
    ]
}

fn newest_works() -> [SavedWork; 5] {
    [
        never_taken(),
        with_agreed_loss(),
        without_word_on_conflicts(),
        without_story(),
        with_named_files(),
    ]
}

/// How a check can end, and a plan that needs another one.
fn ended_checks() -> [(Step, Yield); 3] {
    let unclear = ReadyAnswer {
        readiness: Readiness::Unclear("Nobody says who pays.".into()),
        questions: vec!["Who pays?".into()],
    };
    [
        (Step::Readiness, Yield::Judged(unclear)),
        (Step::Readiness, Yield::NotJudged("no answer".into())),
        (Step::Plan, Yield::Outdated),
    ]
}

/// What can be left to do about the checks for the criteria.
fn ends_about_checks() -> [(Step, Yield); 7] {
    let plan = Yield::PlanWithChecks("First the form".into());
    let list = crate::domain::agreed::Agreed::of(&["Visa works".into()]);
    let judged = |left| (Step::Agree, Yield::Checks(left));
    [
        (Step::Plan, plan),
        judged(ChecksLeft::Reply),
        judged(ChecksLeft::Plan),
        judged(ChecksLeft::Nothing),
        judged(ChecksLeft::Unread),
        (Step::Reply, Yield::Checks(ChecksLeft::Reading)),
        (Step::Reply, Yield::Checks(ChecksLeft::Decision(list))),
    ]
}

fn copilot_ends() -> [(Step, Yield); 2] {
    let refused = Yield::CopilotRefused {
        why: "no".into(),
        refusal: Refusal::Unknown,
    };
    [Yield::CopilotAsked, refused].map(|end| (Step::AskCopilot, end))
}

fn answers() -> Vec<Answer> {
    let answer = |point, how| Answer { point, how };
    vec![
        answer(wish(), Settled::Fixed),
        answer(undo(), Settled::Rejected("No".into())),
    ]
}

/// A fix that the user has to know something about.
fn told_fix() -> (Step, Yield) {
    let files = Yield::Files {
        tree: Tree("t1".into()),
        answers: Vec::new(),
        not_told: Vec::new(),
        to_know: Some("Somebody has answered".into()),
    };
    (Step::Fix, files)
}

/// A fix that says what has become of a note.
fn noted_fix() -> (Step, Yield) {
    let point = refused_notes()[0].point();
    let how = Settled::Changed("Named after the card".into());
    let files = Yield::Files {
        tree: Tree("t1".into()),
        answers: vec![Answer { point, how }],
        not_told: Vec::new(),
        to_know: None,
    };
    (Step::Fix, files)
}

/// A setup after which the user has to know something.
fn told_setup() -> (Step, Yield) {
    let prepared = Yield::Prepared {
        tree: Tree("t1".into()),
        to_know: Some("All changes in a.rs are gone.".into()),
    };
    (Step::Prepare, prepared)
}

/// A commit that would have lost lines of the main branch.
fn lacks() -> (Step, Yield) {
    let lacks = Yield::Lacks {
        files: vec![lost_file()],
        main: sha(),
    };
    (Step::Commit, lacks)
}

/// A commit without lines that the user has agreed to lose.
fn without() -> (Step, Yield) {
    let without = Yield::CommitWithout {
        commit: sha(),
        left_out: vec![LeftOut {
            name: "c.rs".into(),
            lines: None,
        }],
    };
    (Step::Commit, without)
}

fn tidied() -> [(Step, Yield); 3] {
    [
        (
            Step::Plan,
            Yield::NothingToTidy("Each file is short".into()),
        ),
        (Step::Inspect, Yield::TooMuchTidied),
        (
            Step::Inspect,
            Yield::NoTidyUp("a test is changed: a.rs".into()),
        ),
    ]
}

fn tried() -> [(Step, Yield); 2] {
    [Yield::Tried, Yield::NothingToTry].map(|result| (Step::Try, result))
}

/// The beginning and the end of each kind of step.
pub fn step_lines() -> Vec<StepLine> {
    let tree = || Tree("t1".into());
    let done = |step, result| (step, StepResult::Said(StepEnd::Done(result)));
    let said = |end| (Step::Build, StepResult::Said(end));
    let steps = vec![
        done(
            Step::Folder,
            Yield::Folder {
                base: sha(),
                tree: tree(),
            },
        ),
        done(Step::Plan, Yield::Plan("First the form".into())),
        done(
            Step::Build,
            Yield::Files {
                tree: tree(),
                answers: answers(),
                not_told: Vec::new(),
                to_know: None,
            },
        ),
        done(
            Step::Test,
            Yield::Tested {
                tree: tree(),
                passed: true,
            },
        ),
        done(Step::Commit, Yield::Commit(Some(sha()))),
        done(Step::Inspect, Yield::Inspected(vec![WeakId("w1".into())])),
        done(Step::Push, Yield::Pushed(sha())),
        done(Step::Open, Yield::Opened(pr_id())),
        done(Step::AskCopilot, Yield::Nothing),
        done(Step::Review, Yield::Reviewed),
        done(Step::Describe, Yield::Nothing),
        done(Step::Rerun { run: 5, attempt: 1 }, Yield::Nothing),
        done(Step::MergeMain, Yield::MergedMain(Merged::Nothing)),
        done(
            Step::MergeMain,
            Yield::MergedMain(Merged::Done {
                commit: sha(),
                tree: tree(),
            }),
        ),
        done(
            Step::MergeMain,
            Yield::MergedMain(Merged::Conflict {
                files: vec!["a.rs".into()],
                tree: tree(),
            }),
        ),
        done(Step::ReadFolder, Yield::Read(tree())),
        said(StepEnd::Failed {
            why: "no".into(),
            again: true,
        }),
        said(StepEnd::Limit(LimitKind::Time)),
        said(StepEnd::UsageLimit { until: Some(at(9)) }),
        said(StepEnd::Login("claude /login".into())),
        said(StepEnd::GaveUp("I can't".into())),
        said(StepEnd::Stalled),
        said(StepEnd::Stopped),
        (Step::Open, StepResult::Seen(Yield::Opened(pr_id()))),
        (Step::Push, StepResult::NotDone),
        (Step::Push, StepResult::ForeignCommit),
        (Step::Open, StepResult::ClosedPr(pr_id())),
        (Step::Test, StepResult::Unknown),
        (Step::Review, StepResult::Said(StepEnd::Unreachable)),
        done(Step::Retitle, Yield::Nothing),
    ];
    let later = ended_checks().into_iter().chain(copilot_ends());
    let later = later.chain([told_fix()]).chain(ends_about_checks());
    let later = later.chain([lacks(), noted_fix(), told_setup(), without()]);
    let later = later.chain(tidied()).chain(tried());
    let tidied = Yield::NoTidyUp("a test is changed: a.rs".into());
    // All others are from versions that don't tell the cached tokens apart, and this one from
    // before the tokens without a price were.
    let with_cached = (
        done(Step::Inspect, tidied),
        Some(Spent {
            unpriced: None,
            ..crate::domain::samples::spent()
        }),
    );
    let later = later.map(|(step, result)| done(step, result));
    let lines = steps
        .into_iter()
        .chain(later)
        .zip([None, Some(spent())].into_iter().cycle())
        .chain([with_cached])
        .zip(1..)
        .flat_map(|(((step, result), spent), number)| {
            let began = record(number, step);
            let ended = StepPart::Ended {
                result,
                spent: spent.map(Box::new),
                at: at(8),
            };
            let id = began.id;
            [StepPart::Began(Box::new(began)), ended].map(|part| StepLine { step: id, part })
        });
    lines.collect()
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

/// The user's own word, and the rules'.
pub fn saved_ready() -> Vec<SavedReady> {
    let story = story_print();
    let mine = ReadyRecord::by_me(story.clone(), Readiness::Ready, at(5));
    let rules = ReadyRecord::by_rules(story, Readiness::TooBig("Split it.".into()), at(5));
    let saved = |(story, record): (&str, ReadyRecord)| SavedReady {
        site: account().site,
        story: StoryKey(story.into()),
        record,
    };
    let ready = Readiness::Ready.into();
    let agent = ReadyRecord::by_agent(story_print(), "Codex".into(), ready, Vec::new(), at(5));
    let agent = agent.with_repo("shop/pay");
    let read_at = agent.clone().with_updated(Some(at(4)));
    let asked = ReadyRecord {
        asked: Some(AskedInJira::Sent),
        ..read_at.clone()
    };
    let there = ReadyRecord {
        asked: Some(AskedInJira::There),
        ..read_at.clone()
    };
    let over = ReadyRecord::by_me(story_print(), Readiness::Ready, at(6));
    let over = over.over(Some(there.clone()));
    let all = [
        ("PAY-1", mine),
        ("PAY-2", rules),
        ("PAY-3", agent),
        ("PAY-4", read_at),
        ("PAY-5", asked),
        ("PAY-6", there),
        ("PAY-7", over),
    ];
    all.map(saved).to_vec()
}

#[test]
fn a_work_comes_back_as_it_was_saved() {
    let (_dir, mut store) = temp_store();
    let mut works = saved_works();
    let told = works
        .iter_mut()
        .find_map(|saved| saved.beside.told.as_mut());
    let told = told.expect("a story");
    told.other_titles.push("Pay with a card".into());
    for saved in &works {
        store.save_work(saved, &[]).expect("save");
    }

    let loaded = store.works().expect("load");

    assert_eq!(loaded.items, works);
    assert_eq!(loaded.problems, Vec::<String>::new());
}

#[test]
fn a_work_is_there_once_with_its_newest_state() {
    let (_dir, mut store) = temp_store();
    let first = saved_works().remove(0);
    let later = SavedWork {
        work: Work {
            phase: Phase::Clean,
            ..first.work.clone()
        },
        beside: Beside::default(),
    };
    store.save_work(&first, &[]).expect("save");
    store.save_work(&later, &[]).expect("save again");

    assert_eq!(store.works().expect("load").items, [later]);
}

/// Its place is known without its text, so the user can be asked about it.
#[test]
fn a_damaged_work_is_a_question_and_not_lost() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    store.save_work(&saved, &[]).expect("save");
    let sql = "UPDATE works SET work = 'private words'";
    store.conn.execute(sql, []).expect("damage");

    let loaded = store.works().expect("load");

    let [read] = &loaded.items[..] else {
        panic!("one work, not {}", loaded.items.len());
    };
    assert_eq!(read.work.place(), saved.work.place());
    let hold = &read.work.hold;
    assert!(matches!(hold, Some(Hold::Needs(Need::NotReadable(_)))));
    assert_eq!(read.beside, saved.beside);
}

/// What it lacks is unknown and not empty, so somebody has to say so.
#[test]
fn damage_beside_a_work_is_told_and_the_work_stays() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    store.save_work(&saved, &[]).expect("save");
    let sql = "UPDATE works SET beside = 'private words'";
    store.conn.execute(sql, []).expect("damage");

    let loaded = store.works().expect("load");

    assert_eq!(loaded.items[0].work, saved.work);
    let nothing = Beside {
        are_words_lost: true,
        only_here: true,
        ..Beside::default()
    };
    assert_eq!(loaded.items[0].beside, nothing);
    assert_eq!(loaded.problems, [NO_LOGIN, NO_WORDS, NO_NOTES]);
}

const NO_LOGIN: &str = "Could not read for which GitHub login 1 work may act. Nothing \
    is sent to GitHub there until you go on as the login that you have now. A work asks you \
    for that when it needs it.";
const NO_WORDS: &str = "Could not read what you told the agent at the start of 1 work, so no \
    agent gets it. Where it matters, drop the work and hand the story over again.";
const NO_NOTES: &str = "Could not read some notes about 1 work, such as what its agent has \
    cost. What is lost counts as unknown from now on.";

/// All that is beside a work.
const PARTS: [&str; 18] = [
    "me",
    "earlier",
    "account",
    "agent",
    "prices",
    "sent",
    "last_run",
    "memory_ran_out",
    "told",
    "weakened",
    "check",
    "kind",
    "words",
    "only_here",
    "skips_checks",
    "known_secrets",
    "trial_secrets",
    "own_task",
];

fn lose(beside: &mut Beside, part: &str) {
    let none = Beside::default();
    match part {
        "me" => beside.me = none.me,
        "earlier" => beside.earlier = none.earlier,
        "account" => beside.account = none.account,
        "agent" => beside.agent = none.agent,
        "prices" => beside.prices = none.prices,
        "sent" => beside.sent = none.sent,
        "last_run" => beside.last_run = none.last_run,
        "memory_ran_out" => beside.memory_ran_out = none.memory_ran_out,
        "told" => beside.told = none.told,
        "weakened" => beside.weakened = none.weakened,
        "check" => beside.check = none.check,
        "kind" => beside.kind = none.kind,
        "own_task" => beside.own_task = none.own_task,
        "words" => {
            beside.words = none.words;
            beside.are_words_lost = true;
        }
        // Nobody may break a promise that they can't read.
        "only_here" => beside.only_here = true,
        // Then the checks are planned.
        "skips_checks" => beside.skips_checks = none.skips_checks,
        // Then it asks once more.
        "known_secrets" => beside.known_secrets = none.known_secrets,
        "trial_secrets" => beside.trial_secrets = none.trial_secrets,
        _ => panic!("there is no {part}"),
    }
}

/// Without its login, for example, a work can't end at all.
#[test]
fn a_damaged_part_beside_a_work_takes_no_other_with_it() {
    let mut works = saved_works().into_iter();
    let has_all = |saved: &SavedWork| saved.beside.told.is_some() && saved.beside.me.is_some();
    let mut saved = works.rfind(has_all).expect("a work");
    saved.beside.weakened = Some(weakened());
    saved.beside.earlier = vec!["b2".into()];
    saved.beside.kind = Some("Bug".into());
    saved.beside.skips_checks = true;
    saved.beside.known_secrets = vec![".env.test".into()];
    saved.beside.memory_ran_out = Some(own_memory_full());
    saved.beside.trial_secrets = Some(trial_secrets());
    saved.beside.words = Some(own_words());
    saved.beside.check = Some(checks()[0].clone());
    saved.beside.own_task = Some(Box::new(own_task()));
    for part in PARTS {
        let mut expected = saved.beside.clone();
        lose(&mut expected, part);
        let problem = match part {
            "me" => NO_LOGIN,
            "words" => NO_WORDS,
            _ => NO_NOTES,
        };
        let (_dir, mut store) = temp_store();
        store.save_work(&saved, &[]).expect("save");
        let sql = "UPDATE works SET beside = json_set(beside, '$.' || ?1, 7)";
        store.conn.execute(sql, [part]).expect("damage");

        let loaded = store.works().expect("load");

        assert_ne!(expected, saved.beside, "{part} has something in it");
        assert_eq!(loaded.items[0].beside, expected, "{part}");
        assert_eq!(loaded.problems, [problem], "{part}");

        let sql = "UPDATE works SET beside = json_remove(beside, '$.' || ?1)";
        store.conn.execute(sql, [part]).expect("remove");
        expected.are_words_lost = false;
        expected.only_here = false;
        let loaded = store.works().expect("load");
        assert_eq!(loaded.items[0].beside, expected, "{part} is only missing");
        assert_eq!(loaded.problems, Vec::<String>::new(), "{part}");
    }
}

/// The next save would hide it otherwise.
#[test]
fn a_work_remembers_that_the_words_of_the_user_are_lost() {
    let (_dir, mut store) = temp_store();
    store.save_work(&from_the_form(), &[]).expect("save");
    let sql = "UPDATE works SET beside = json_set(beside, '$.words', 7)";
    store.conn.execute(sql, []).expect("damage");
    let damaged = store.works().expect("load").items.remove(0);
    store.save_work(&damaged, &[]).expect("save");

    let loaded = store.works().expect("load");

    assert_eq!(loaded.problems, Vec::<String>::new(), "it was said before");
    assert!(loaded.items[0].beside.are_words_lost);
    assert_eq!(loaded.items[0], damaged);
}

#[test]
fn a_work_without_a_readable_id_is_counted() {
    let (_dir, store) = temp_store();
    let sql = "INSERT INTO works VALUES ('x', 'PAY-1', 'shop/pay', 'feat/pay-1', '{}', '{}')";
    store.conn.execute(sql, []).expect("insert");

    let loaded = store.works().expect("load");

    assert!(loaded.items.is_empty());
    let expected = "Could not read 1 work, so it was skipped.";
    assert_eq!(loaded.problems, [expected]);
    let lost = store.lost_works().expect("load");
    let expected = LostWork {
        story: StoryKey("PAY-1".into()),
        repo: "shop/pay".into(),
        branch: "feat/pay-1".into(),
    };
    assert_eq!(lost, [expected]);
}

#[test]
fn the_price_of_a_conversation_is_only_known_if_it_was_saved() {
    let mut beside = Beside::default();
    let new = Conversation {
        is_started: false,
        ..conversation()
    };
    assert_eq!(beside.price_before(&new), PriceBefore::New);
    assert_eq!(beside.price_before(&conversation()), PriceBefore::Unknown);

    beside.set_price(conversation().id, PriceBefore::Known(1));
    beside.set_price(conversation().id, PriceBefore::Known(4));

    assert_eq!(beside.price_before(&conversation()), PriceBefore::Known(4));
    assert_eq!(beside.prices.len(), 1);
}

#[test]
fn the_steps_of_a_work_come_back_in_their_order() {
    let (_dir, mut store) = temp_store();
    let works = saved_works();
    let lines = step_lines();
    let (first, second) = lines.split_at(7);
    store.save_work(&works[0], first).expect("save");
    store
        .save_work(&works[1], &[other_line()])
        .expect("another");
    store.save_work(&works[0], second).expect("save");

    let loaded = store.work_steps(works[0].work.id).expect("load");

    assert_eq!(loaded.items, lines);
    assert_eq!(loaded.problems, Vec::<String>::new());
}

fn other_line() -> StepLine {
    StepLine {
        step: Uuid::from_u128(999),
        part: StepPart::Began(Box::new(record(999, Step::Plan))),
    }
}

/// A save can be tried again after an error that came too late.
#[test]
fn a_step_begins_and_ends_once() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    let lines = &step_lines()[..2];
    let another_end = StepLine {
        step: lines[1].step,
        part: StepPart::Ended {
            result: StepResult::Unknown,
            spent: None,
            at: at(99),
        },
    };
    for lines in [lines, lines, &[another_end]] {
        store.save_work(&saved, lines).expect("save");
    }

    assert_eq!(store.work_steps(saved.work.id).expect("load").items, lines);
}

#[test]
fn nobody_can_change_the_steps() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    let lines = &step_lines()[..2];
    store.save_work(&saved, lines).expect("save");

    for sql in [
        "UPDATE work_steps SET json = '{}'",
        "DELETE FROM work_steps",
        "INSERT OR REPLACE INTO work_steps VALUES (1, 'w', 's', 'began', '{}')",
    ] {
        let error = store.conn.execute(sql, []).expect_err(sql);
        assert!(error.to_string().contains("only added to"), "{error}");
    }
    let replace = "INSERT OR REPLACE INTO work_steps (work, step, part, json)
        SELECT work, step, part, '{}' FROM work_steps";
    store.conn.execute(replace, []).expect("nothing happens");
    assert_eq!(store.work_steps(saved.work.id).expect("load").items, lines);
}

#[test]
fn what_a_step_gives_besides_is_saved_with_its_end() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    let [first, second] = [0, 1].map(|nth| notes().remove(nth));
    let both = [
        (NoteKind::Finding, first.clone()),
        (NoteKind::Proof, second.clone()),
    ];

    let lines = &step_lines()[..2];
    store
        .save_work_with(&saved, lines, &both, None, &StepNoticed::default())
        .expect("save");

    let id = saved.work.id;
    assert_eq!(
        store.notes(NoteKind::Finding, id).expect("load").items,
        [first]
    );
    assert_eq!(
        store.notes(NoteKind::Proof, id).expect("load").items,
        [second]
    );
    assert_eq!(store.work_steps(id).expect("load").items, lines);
}

/// Or the next start would do a step again that it knows nothing about.
#[test]
fn a_full_disk_saves_neither_the_work_nor_its_step() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    store.save_work(&saved, &[]).expect("save");
    let pages = "PRAGMA max_page_count = 1";
    store.conn.query_row(pages, [], |_| Ok(())).expect("limit");
    let later = SavedWork {
        work: Work {
            branch: "x".repeat(100_000),
            ..saved.work.clone()
        },
        beside: Beside::default(),
    };

    let error = store
        .save_work(&later, &step_lines())
        .expect_err("it is full");

    assert!(
        matches!(&error, StoreError::Database(error)
            if error.sqlite_error_code() == Some(ErrorCode::DiskFull)),
        "{error}"
    );
    let id = saved.work.id;
    assert_eq!(store.works().expect("load").items, [saved]);
    assert_eq!(store.work_steps(id).expect("load").items, []);
}

#[test]
fn the_logins_before_stay_known() {
    let mut beside = Beside::default();
    beside.act_for("a1");
    assert_eq!(beside.earlier, Vec::<String>::new());
    for me in ["b2", "b2", "c3", "a1"] {
        beside.act_for(me);
    }

    assert_eq!(beside.me.as_deref(), Some("a1"));
    assert_eq!(beside.earlier, ["b2", "c3"]);
}

#[test]
fn a_forgotten_work_leaves_only_its_steps() {
    let (_dir, mut store) = temp_store();
    let kinds = [NoteKind::Finding, NoteKind::Proof, NoteKind::Accepted];
    let works = &saved_works()[..2];
    for saved in works {
        store.save_work(saved, &[]).expect("save");
        for kind in kinds {
            let saved = store.save_notes(kind, saved.work.id, &notes());
            saved.expect("save");
        }
    }
    let [old, other] = [0, 1].map(|nth: usize| works[nth].work.id);
    let lines = &step_lines()[..2];
    store.save_work(&works[0], lines).expect("save");

    let line = entry("forget");
    store
        .forget_work(old, std::slice::from_ref(&line))
        .expect("forget");

    assert_eq!(store.recent_log(9).expect("read the log").items, [line]);
    assert_eq!(store.works().expect("load").items, works[1..]);
    for kind in kinds {
        assert_eq!(store.notes(kind, old).expect("load").items, []);
        assert_eq!(store.notes(kind, other).expect("load").items, notes());
    }
    assert_eq!(store.work_steps(old).expect("load").items, lines);
}

/// Or nobody could tell any more what its agent did.
#[test]
fn a_work_stays_if_the_log_takes_no_line() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    store.save_work(&saved, &[]).expect("save");
    let full = "CREATE TRIGGER full BEFORE INSERT ON action_log
        BEGIN SELECT RAISE(ABORT, 'full'); END";
    store.conn.execute_batch(full).expect("a trigger");

    let forgotten = store.forget_work(saved.work.id, &[entry("forget")]);

    assert!(forgotten.is_err());
    assert_eq!(store.works().expect("load").items, [saved]);
}

#[test]
fn steps_without_a_work_are_found() {
    let (_dir, mut store) = temp_store();
    let works = &saved_works()[..2];
    for saved in works {
        store.save_work(saved, &step_lines()).expect("save");
    }
    assert_eq!(store.works_with_only_steps().expect("load"), []);

    let old = works[0].work.id;
    store.forget_work(old, &[]).expect("forget");

    assert_eq!(store.works_with_only_steps().expect("load"), [old]);
}

#[test]
fn notes_belong_to_one_work_and_one_kind() {
    let (_dir, mut store) = temp_store();
    let kinds = [NoteKind::Finding, NoteKind::Proof, NoteKind::Accepted];
    let notes = notes();
    for (kind, note) in kinds.into_iter().zip([&notes[0], &notes[1], &notes[0]]) {
        store
            .save_notes(kind, work_id(1), std::slice::from_ref(note))
            .expect("save");
    }
    let newer = Note {
        version: 2,
        json: json!(null),
        ..notes[0].clone()
    };
    store
        .save_notes(
            NoteKind::Finding,
            work_id(1),
            &[newer.clone(), notes[1].clone()],
        )
        .expect("save");

    let of = |kind, number| store.notes(kind, work_id(number)).expect("load").items;
    assert_eq!(of(NoteKind::Finding, 1), [newer, notes[1].clone()]);
    assert_eq!(of(NoteKind::Proof, 1), notes[1..]);
    assert_eq!(of(NoteKind::Accepted, 1), notes[..1]);
    assert_eq!(of(NoteKind::Finding, 2), []);
}

#[test]
fn a_note_that_can_not_be_read_is_still_named() {
    let (_dir, mut store) = temp_store();
    let kind = NoteKind::Finding;
    store.save_notes(kind, work_id(1), &notes()).expect("save");
    let id = notes()[0].id.clone();
    let damage = "UPDATE findings SET json = 'x' WHERE id = ?1";
    store.conn.execute(damage, [&id]).expect("damage");

    let loaded = store.notes(kind, work_id(1)).expect("load");

    let unread = Note {
        id,
        version: 0,
        json: json!(null),
    };
    assert_eq!(loaded.items, [unread, notes()[1].clone()]);
    let problem = "Could not read 1 note about a work, so it was skipped.";
    assert_eq!(loaded.problems, [problem]);

    store
        .save_notes(kind, work_id(1), &notes()[..1])
        .expect("save again");
    let loaded = store.notes(kind, work_id(1)).expect("load");
    assert_eq!((loaded.items, loaded.problems), (notes(), vec![]));
}

#[test]
fn the_ready_record_of_one_story_is_found() {
    let (_dir, mut store) = temp_store();
    let saved = saved_ready();
    for ready in &saved {
        store.save_ready(ready).expect("save");
    }
    let find = |store: &Store, site: &str, story: &StoryKey| {
        let found = store.ready_record(site, story);
        found.expect("load")
    };

    for ready in &saved {
        let site = ready.site.to_uppercase();
        let found = find(&store, &site, &ready.story);
        assert_eq!(found, Some(ready.record.clone()));
    }
    let story = &saved[0].story;
    assert_eq!(find(&store, "other.example", story), None);
    // It is checked anew then, and never taken for ready.
    let damage = "UPDATE ready SET json = 'x'";
    store.conn.execute(damage, []).expect("damage");
    assert_eq!(find(&store, &saved[0].site, story), None);
}

#[test]
fn a_story_has_one_ready_record_on_each_site() {
    let (_dir, mut store) = temp_store();
    let mut saved = saved_ready();
    for ready in &saved {
        store.save_ready(ready).expect("save");
    }
    let elsewhere = SavedReady {
        site: "https://other.example".into(),
        ..saved[0].clone()
    };
    saved[0].record = saved[1].record.clone();
    for ready in [&elsewhere, &saved[0]] {
        store.save_ready(ready).expect("save");
    }

    let loaded = store.ready_records().expect("load").items;

    assert_eq!(loaded.len(), saved.len() + 1);
    for ready in saved.iter().chain([&elsewhere]) {
        assert!(loaded.contains(ready), "{ready:?}");
    }
}

#[test]
fn the_queue_keeps_the_order_of_the_user() {
    let (_dir, mut store) = temp_store();
    let ids = [3, 1, 2].map(work_id);
    store.save_queue(&ids).expect("save");
    assert_eq!(store.queue().expect("load").items, ids);

    store.save_queue(&ids[1..]).expect("save again");

    assert_eq!(store.queue().expect("load").items, ids[1..]);
}

#[test]
fn damaged_places_in_the_queue_are_counted() {
    let (_dir, mut store) = temp_store();
    store.save_queue(&[work_id(1)]).expect("save");
    let blob = "INSERT INTO queue (work) VALUES (x'ff')";
    store.conn.execute(blob, []).expect("damage");
    let loaded = store.queue().expect("load");
    assert_eq!(loaded.items, [work_id(1)]);
    let one = "Could not read 1 place in the queue, so it was skipped.";
    assert_eq!(loaded.problems, [one]);

    let text = "INSERT INTO queue (work) VALUES ('no id')";
    store.conn.execute(text, []).expect("damage");
    let loaded = store.queue().expect("load");
    assert_eq!(loaded.items, [work_id(1)]);
    let two = "Could not read 2 places in the queue, so they were skipped.";
    assert_eq!(loaded.problems, [two]);
}

/// They have branches and pull requests, which stay after a logout too.
#[test]
fn works_stay_when_the_board_is_forgotten() {
    let (_dir, mut store) = temp_store();
    let saved = saved_works().remove(0);
    store.save_work(&saved, &step_lines()).expect("save");

    store.forget_board(Copies::Delete).expect("forget");

    assert_eq!(store.works().expect("load").items, [saved]);
}

/// Their texts come from stories, agents and repos.
#[test]
fn what_is_printed_of_a_work_has_none_of_its_texts() {
    let saved = saved_works().remove(0);
    let text = format!("{saved:?} {:?} {:?}", step_lines(), notes());
    for private in ["Visa", "form", "on purpose", "git push", "missing", "a.rs"] {
        assert!(!text.contains(private), "{private} in {text}");
    }
}
