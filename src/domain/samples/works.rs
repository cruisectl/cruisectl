//! Works of agents, for the messages and for the saved rows.

use super::{account, at, key, pr_id, review_draft, sha};
use crate::domain::agreed::{Agreed, Way};
use crate::domain::noticed::{
    Claims, InCommit, Noticed, NoticedGap, NoticedPage, NoticedPutAway, Origin,
};
use crate::domain::numbers::{
    Corrected, End, Ending, Filter, Model, NumbersPage, Ran, Stop, StopKind, WorkRecord,
};
use crate::domain::proof::CriterionId;
use crate::domain::work::{
    Act, AgentNow, Change, Conversation, CopilotPart, CopilotView, Deed, FindingId, HandOver, Hold,
    LeftOver, LeftWithout, LimitKind, LostFile, LostId, LostSeal, MessageIs, Need, Noted, Open,
    OrderId, OutOfMemory, OwnWords, Part, PartOf, PartState, Phase, Picked, RefusedNote, RunNotes,
    Running, Spent, Standstill, Step, UserWish, Waiting, WeakId, Why, WorkId, WorkRequest,
    WorkView,
};
use crate::domain::{
    CopiedFile, FilePlace, Gap, Preparing, Readiness, ReadyAnswer, RemarkId, Reviewer, SetupAnswer,
    StoryKey, SuggestedSetup,
};
use uuid::Uuid;

/// Fails to compile when a variant is added. Then add it to [`work_requests`].
const _: fn(WorkRequest, UserWish) = |request, wish| {
    match request {
        WorkRequest::Start(_)
        | WorkRequest::Move { .. }
        | WorkRequest::Tell { .. }
        | WorkRequest::PutAway(_) => {}
    }
    match wish {
        UserWish::Pause
        | UserWish::Go
        | UserWish::CheckAgain
        | UserWish::SetCheck { .. }
        | UserWish::GoAs(_)
        | UserWish::Forget { .. }
        | UserWish::TakeOver
        | UserWish::HandBack
        | UserWish::Accept { .. }
        | UserWish::Decide { .. }
        | UserWish::LeaveRest(_)
        | UserWish::DecideLoss { .. }
        | UserWish::Undo
        | UserWish::AskCopilot
        | UserWish::WithoutCopilot
        | UserWish::SendBack(_)
        | UserWish::SendNotes { .. }
        | UserWish::Pick(_)
        | UserWish::Drop => {}
    }
};

/// One of each form that a file can have.
fn noticed() -> Vec<Noticed> {
    let one = |file: Option<&str>, why: Option<&str>| serde_json::json!({ "file": file, "line": 12, "what": "The refund rounds", "why": why });
    let list = serde_json::json!([
        one(
            Some("src/refund.rs"),
            Some("Customers get too little back.")
        ),
        one(Some("src/none.rs"), None),
        one(Some("src/unread.rs"), None),
        one(None, None),
    ]);
    Claims::read(&list, str::to_owned).keep(&origin(4), |path| match path {
        "src/refund.rs" => InCommit::Yes { lines: None },
        "src/none.rs" => InCommit::No,
        _ => InCommit::Unknown,
    })
}

fn origin(step: u128) -> Origin {
    Origin {
        site: Some("example.atlassian.net".into()),
        repo: "shop/pay".into(),
        story: key(),
        step: Uuid::from_u128(step),
        at: at(3),
    }
}

pub fn noticed_page() -> NoticedPage {
    let gap = NoticedGap {
        from: origin(5),
        left_out: Some(2),
    };
    let page = NoticedPage::new(noticed(), &[gap], vec!["One is damaged.".into()]);
    NoticedPage { older: 1, ..page }
}

/// With every kind of model, and of each figure one that is known.
pub fn numbers_page() -> NumbersPage {
    let models = [
        Model::Named("opus".into()),
        Model::ByProgram,
        Model::Several,
        Model::Unknown,
    ];
    let record = |(number, model)| WorkRecord {
        work: WorkId(Uuid::from_u128(number)),
        site: Some("example.atlassian.net".into()),
        story: key(),
        repo: "shop/pay".into(),
        ran: Ran {
            agent: Some("claude".into()),
            model,
        },
        began: Some(at(1)),
        end: Some(End {
            how: Ending::Merged,
            at: Some(at(9)),
        }),
        stops: vec![Stop {
            kind: StopKind::TestsRed,
            at: at(3),
        }],
        has_all_stops: true,
        rounds: Some(2),
        spent: Some(Spent {
            seconds: 60,
            micro_dollars: Some(5),
            ..Spent::default()
        }),
        corrected: Corrected::NeverClean,
    };
    let records: Vec<WorkRecord> = (1..).zip(models).map(record).collect();
    NumbersPage::new(&records, &Filter::default(), vec!["One is damaged.".into()])
}

pub fn conversation() -> Conversation {
    Conversation {
        id: Uuid::from_u128(77),
        is_started: true,
    }
}

pub fn wish() -> Open {
    Open::Wish {
        id: OrderId(1),
        text: "Also for Visa".into(),
    }
}

pub fn picked() -> Picked {
    Picked {
        remark: RemarkId("IC_2".into()),
        text: "Name it after the card.".into(),
        place: Some(FilePlace {
            path: "src/pay.rs".into(),
            line: Some(4),
        }),
        is_cut: false,
    }
}

pub fn noted() -> Noted {
    Noted {
        note: review_draft().lines[1].clone(),
        commit: Some(sha()),
        may_not_fit: true,
        is_wanted: false,
    }
}

pub fn refused_notes() -> Vec<RefusedNote> {
    let reasons = [Some("The name is used elsewhere.".to_owned()), None];
    let all = (3..).zip(reasons).map(|(number, reason)| RefusedNote {
        id: OrderId(number),
        note: Noted {
            is_wanted: reason.is_none(),
            ..noted()
        },
        reason,
    });
    all.collect()
}

pub fn undo() -> Open {
    Open::Undo {
        id: OrderId(2),
        check: WeakId("w1".into()),
    }
}

pub fn lost_file() -> LostFile {
    LostFile {
        id: LostId("l1".into()),
        name: "a.rs".into(),
    }
}

pub fn points() -> Vec<Open> {
    vec![
        wish(),
        undo(),
        Open::Check {
            name: "build".into(),
            run: Some(5),
            job: None,
        },
        Open::Remark(RemarkId("IC_1".into())),
        Open::Finding(FindingId("f1".into())),
        Open::Conflict(vec!["a.rs".into()]),
        Open::Weakened(WeakId("w2".into())),
    ]
}

pub fn spent() -> Spent {
    Spent {
        seconds: 9,
        turns: Some(2),
        tokens: Some(3),
        cached: Some(2),
        micro_dollars: Some(4),
        is_price_complete: false,
        unpriced: Some(1),
    }
}

/// One in each state.
pub fn parts() -> Vec<Part> {
    use PartState::{Dropped, Gone, Kept, Merged, Open};
    let states = (1..).zip([Merged, Kept, Dropped, Gone, Open]);
    let parts = states.map(|(number, state)| Part {
        number,
        state,
        work: (state != Open).then(|| WorkId(Uuid::from_u128(number.into()))),
    });
    parts.collect()
}

fn left_over() -> LeftOver {
    LeftOver {
        orders: points(),
        done: vec![wish()],
        commit: Some(sha()),
        change: Change::Yes,
        is_incomplete: false,
    }
}

pub fn holds() -> Vec<Hold> {
    let left = left_over();
    let needs = [
        Need::StepFailed {
            step: Step::Push,
            why: "no".into(),
        },
        Need::Stalled(Step::Plan),
        Need::PriceUnknown {
            step: Step::Fix,
            why: "it stopped".into(),
            is_limited: true,
        },
        Need::StepLimit {
            step: Step::Build,
            kind: LimitKind::Turns,
        },
        Need::UsageLimit,
        Need::Login("claude /login".into()),
        Need::GaveUp("I can't".into()),
        Need::StepUnclear(Step::Open),
        Need::TestsRed,
        Need::NoChange,
        Need::WorkLimit(LimitKind::Price),
        Need::RoundsUsed(points()),
        Need::NoProgress {
            sign: Standstill::OldTree,
            open: points(),
        },
        Need::RerunsUsed { run: 5 },
        Need::MergesUsed,
        Need::ReviewsUsed,
        Need::Disputed(points()),
        Need::NotFinished {
            left,
            points: points(),
        },
        Need::ForeignCommit,
        Need::PrClosed(pr_id()),
        Need::ConflictUnclear,
        Need::CheckNeedsYou("deploy".into()),
        Need::Unproven(vec![Gap::ChecksChanged("a.yml".into())]),
        Need::NotCleanWithTeam(points()),
        Need::WaitedTooLong(Why::AiReview),
        Need::NotReadable(vec!["phase".into()]),
        Need::ReviewerLogin("opencode auth login".into()),
        Need::NotReady(ReadyAnswer {
            readiness: Readiness::Unclear("Nobody says who pays.".into()),
            questions: vec!["Who pays?".into()],
        }),
        Need::NotChecked("The answer could not be read".into()),
        Need::WaitedTooLong(Why::CopilotReview),
        Need::ChecksOpen(Agreed::of(&["Visa works".into()])),
        Need::ChecksUnread,
        Need::CheckElsewhere {
            name: "sonar".into(),
            page: Some("https://sonar.example/pay/1".into()),
            more: vec!["vercel".into()],
        },
        Need::LinesLost {
            files: vec![LeftWithout {
                file: lost_file(),
                reason: Some("It is meant so.".into()),
            }],
            main: sha(),
        },
        Need::NotesRefused(refused_notes().iter().map(RefusedNote::point).collect()),
        Need::WaitedTooLong(Why::Conflicts),
        Need::NoTidyUp("a dependency is changed: Cargo.toml".into()),
        Need::ChecksNotSettled {
            step: Step::Agree,
            why: "it isn't installed".into(),
        },
        Need::TrialsUsed,
        Need::PartDropped { number: 1, of: 3 },
        Need::PartGone { number: 1, of: 3 },
        Need::WaitedTooLong(Why::Part { number: 1, of: 3 }),
        Need::TokensUsed {
            used: 31_200_000,
            limit: 30_000_000,
        },
    ];
    let others = [
        Hold::Paused,
        Hold::TakenOver,
        Hold::AskPush,
        Hold::Weakened(vec![WeakId("w1".into())]),
    ];
    let needs = needs.into_iter().map(Hold::Needs);
    others.into_iter().chain(needs).collect()
}

pub fn run_notes() -> RunNotes {
    RunNotes {
        step: Uuid::from_u128(20),
        words: "I built the form.".into(),
        refused: vec!["git push".into()],
        blocked: vec!["example.com was not allowed".into()],
        left_out: vec!["HTTPS_PROXY".into()],
        about_login: Some("Log in again".into()),
        is_memory_open: true,
        out_of_memory: None,
    }
}

pub fn own_memory_full() -> OutOfMemory {
    OutOfMemory::Own {
        most_mb: 16_000,
        can_grow: true,
    }
}

/// As if the desktop had ended it.
pub fn unclear_memory_full() -> OutOfMemory {
    OutOfMemory::OwnOrShared {
        most_mb: 16_000,
        can_grow: true,
    }
}

/// One for each thing that an agent can do.
pub fn running() -> Vec<(WorkId, Running)> {
    let deeds = [
        Deed::Read,
        Deed::Search,
        Deed::Change,
        Deed::Run,
        Deed::Other,
    ];
    let acts = deeds
        .into_iter()
        .flat_map(|deed| [Act::Does(deed), Act::Did(deed)]);
    let acts = acts
        .chain([Act::Thinks, Act::ThinksOrDoes, Act::Waits])
        .map(Some);
    let steps = acts.chain([None]).zip(1..).map(|(act, number)| {
        let is_told = act.is_some();
        let running = Running {
            step: Step::Build,
            began: at(1),
            limit: is_told.then_some(3600),
            heard: is_told.then(|| at(2)),
            agent: AgentNow {
                act,
                turns: is_told.then_some(3),
                tokens: is_told.then_some(1200),
                cached: is_told.then_some(1000),
                micro_dollars: is_told.then_some(25_000),
            },
        };
        (WorkId(Uuid::from_u128(number)), running)
    });
    steps.collect()
}

/// Every field, every phase and every kind of question.
pub fn work_views() -> Vec<WorkView> {
    let first = WorkView {
        id: WorkId(Uuid::from_u128(1)),
        account: Some(account()),
        me: Some("a1".into()),
        story: key(),
        repo: "shop/pay".into(),
        branch: "feat/pay-1".into(),
        agent: Some("claude".into()),
        phase: Phase::Doing(Step::Fix),
        step: Some(Step::Rerun { run: 5, attempt: 1 }),
        running: Some(running()[0].1),
        hold: None,
        wait: Some(Waiting {
            why: Why::UsageLimit,
            since: at(3),
            until: Some(at(9)),
        }),
        since: at(1),
        round: 2,
        pr: Some(pr_id()),
        copilot: Some(CopilotView {
            part: CopilotPart::Asks,
            is_question: true,
            can_ask: false,
            can_skip: true,
        }),
        spent: spent(),
        place: Some(0),
        trouble: Some("The disk is full.".into()),
        last_run: Some(run_notes()),
        has_begun: true,
        wrong_words: vec![points()[4].clone()],
        puts_back: true,
        left: Some(left_over()),
        conflict: vec!["src/pay.rs".into()],
        part: None,
        parts: Vec::new(),
        was_stopped: true,
        message_is: MessageIs::AboutAnswer,
    };
    let phases = [
        Phase::Queued,
        Phase::Checking,
        Phase::Clean,
        Phase::WithTeam,
        Phase::Merged,
        Phase::Dropped,
    ];
    let phases = phases.map(|phase| (phase, None));
    let held = holds()
        .into_iter()
        .map(|hold| (Phase::Checking, Some(hold)));
    let rest = phases.into_iter().chain(held).zip(2..);
    let copilot = |part, can_ask, can_skip| {
        Some(CopilotView {
            part,
            is_question: false,
            can_ask,
            can_skip,
        })
    };
    let mut copilots = [
        copilot(CopilotPart::AsksAgain("It is busy.".into()), false, true),
        copilot(CopilotPart::LeftOut("It never came.".into()), true, true),
        copilot(CopilotPart::Off("No reviews are left.".into()), true, false),
        copilot(CopilotPart::OffByUser, true, false),
        None,
    ]
    .into_iter()
    .cycle();
    let rest = rest.map(|((phase, hold), number)| WorkView {
        id: WorkId(Uuid::from_u128(number)),
        account: None,
        me: None,
        agent: None,
        phase,
        step: None,
        running: None,
        hold,
        wait: None,
        pr: None,
        copilot: copilots.next().flatten(),
        spent: Spent::default(),
        place: None,
        trouble: None,
        last_run: None,
        wrong_words: Vec::new(),
        puts_back: false,
        left: None,
        conflict: Vec::new(),
        was_stopped: false,
        message_is: MessageIs::Order,
        ..first.clone()
    });
    let rest: Vec<_> = rest.collect();
    let without_memory = views_without_memory(&rest[0]);
    let mut views: Vec<_> = std::iter::once(first).chain(rest).collect();
    split(&mut views);
    views.extend(without_memory);
    views
}

/// The second is split, and the third is a part of it.
fn split(views: &mut [WorkView]) {
    views[1].parts = parts();
    views[2].part = Some(PartOf {
        split: views[1].id,
        number: 1,
        of: 4,
    });
}

/// Each way how the memory can run out for an agent.
fn views_without_memory(like: &WorkView) -> [WorkView; 3] {
    [
        (100, own_memory_full()),
        (101, OutOfMemory::Shared),
        (102, unclear_memory_full()),
    ]
    .map(|(number, full)| WorkView {
        id: WorkId(Uuid::from_u128(number)),
        last_run: Some(RunNotes {
            out_of_memory: Some(full),
            ..run_notes()
        }),
        ..like.clone()
    })
}

pub fn own_words() -> OwnWords {
    let words = OwnWords::of("Only Visa for now.\nNo new form.");
    words.expect("not too long").expect("words")
}

fn preparing() -> Preparing {
    Preparing {
        setup: Some("npm ci".into()),
        minutes: 15,
        files: vec![CopiedFile {
            path: ".env.test".into(),
            may_be_secret: true,
        }],
        tries_app: true,
    }
}

pub fn suggested() -> SuggestedSetup {
    SuggestedSetup {
        file: "package-lock.json".into(),
        command: "npm ci".into(),
    }
}

pub fn work_requests() -> Vec<WorkRequest> {
    let work = WorkId(Uuid::from_u128(1));
    let start = |is_known: bool| {
        WorkRequest::Start(Box::new(HandOver {
            story: StoryKey("PAY-2".into()),
            account: is_known.then(account),
            me: is_known.then(|| "a1".into()),
            repo: "shop/pay".into(),
            agent: is_known.then(|| "claude".into()),
            model: is_known.then(|| "opus".into()),
            branch: "feat/PAY-2".into(),
            reviewer: Reviewer {
                id: "opencode".into(),
                name: "OpenCode".into(),
                model: is_known.then(|| "openai/gpt-5".into()),
            },
            words: is_known.then(own_words),
            asks_copilot: is_known,
            plans_checks: is_known,
            only_here: is_known,
            prepare: if is_known {
                preparing()
            } else {
                Preparing::default()
            },
            setup: is_known.then(|| SetupAnswer::Use {
                setup: suggested(),
                instead_of: Some("npm install".into()),
            }),
            opened: is_known
                .then(|| "Others in your network may reach servers that the agent starts.".into()),
        }))
    };
    let wishes = [
        UserWish::Pause,
        UserWish::Go,
        UserWish::GoAs("U_lena".into()),
        UserWish::Forget {
            left: Some(left_over()),
        },
        UserWish::TakeOver,
        UserWish::HandBack,
        UserWish::Accept {
            checks: vec![WeakId("w1".into())],
            reason: "It was a bad test".into(),
        },
        UserWish::Decide {
            point: Box::new(Open::Finding(FindingId("f1".into()))),
            leave: Some("Nobody pays in yen".into()),
        },
        UserWish::Decide {
            point: Box::new(Open::Remark(RemarkId("r1".into()))),
            leave: None,
        },
        UserWish::Decide {
            point: Box::new(refused_notes()[0].point()),
            leave: Some(String::new()),
        },
        UserWish::Undo,
        UserWish::AskCopilot,
        UserWish::WithoutCopilot,
        UserWish::SendBack("Also for Visa".into()),
        UserWish::Pick(picked()),
        UserWish::Drop,
        UserWish::CheckAgain,
        UserWish::SendNotes {
            text: "Also for Visa".into(),
            notes: vec![noted()],
        },
        UserWish::DecideLoss {
            file: lost_file(),
            agreed: Some(LostSeal("s1".into())),
        },
        UserWish::DecideLoss {
            file: lost_file(),
            agreed: None,
        },
        UserWish::SetCheck {
            criterion: CriterionId::of("Visa works"),
            way: Way::test("Visa pays", Some("tests/pay.rs")).expect("a check"),
        },
        UserWish::LeaveRest("Good enough for now".into()),
    ];
    let wishes = wishes.map(|what| WorkRequest::Tell {
        work,
        seen: at(1),
        what,
    });
    let first = [
        start(true),
        start(false),
        WorkRequest::Move { work, place: 1 },
    ];
    let away = NoticedPutAway {
        noticed: vec![noticed()[0].id()],
        gaps: vec![Uuid::from_u128(5)],
    };
    let last = [WorkRequest::PutAway(away)];
    first.into_iter().chain(wishes).chain(last).collect()
}
