//! What is only read while somebody looks at it, with every variant.

use super::settling::lost_change;
use super::{
    alex, at, changed_split, demo_material, hints_with_lines, key, known_split, noticed_page,
    numbers_page, own_memory_full, place, pr_id, replies_put_away, repo_page, report, rules_page,
    settling, sha, spent, to_review, to_team, unclear_memory_full,
};
use crate::domain::folder_changes::{FolderChanges, FolderOwner, LeftOutFile, WhyLeftOut};
use crate::domain::half_merge::{
    ForgottenMerge, KeptWork, LateInMerge, MergeAt, MergeEnd, MergeEnded, MergeFolder, MergeMark,
    MergeStage, OpenInMerge, UndoneMerge, WaitingMerge,
};
use crate::domain::numbers::Filter;
use crate::domain::proof::{
    CheckBy, CiJob, CriterionId, Fit, Opens, ProofFile, ProofPage, ProofState, RunBy, Seen,
    SeenCheck, SeenDispute, SeenProof, SeenWay, Target, Why,
};
use crate::domain::put_aside::{
    AsideCommit, AsideDeletion, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, AsideMark,
    FirstOf, OnlyAside, PutBack, RescuedWork, UnreadAside,
};
use crate::domain::report::{ReportOf, Zone};
use crate::domain::trial::TrialOutcome;
use crate::domain::work::{
    AboutTrial, FindingNow, HowEnded, LostWhat, NoteEnd, OutOfMemory, PastEnd, PastStep,
    SeenCriterion, SeenNote, SeenPlan, SeenTests, SeenTrial, SeenTrialFinding, Step, TestsEnd,
    ToSettle, Tried, WorkId, WorkPage,
};
use crate::domain::{
    Answered, ChangeBody, ChangeKind, Changes, Cleanliness, Content, Deployment, Deployments,
    FailedIn, FailedJob, FailedStep, FailedTest, FailedTests, Failure, FileChange, Finding, Given,
    Hunk, Input, InputKind, Inputs, Job, LineKind, Log, LogLine, MergeMethod, MergePlan,
    MergeState, MergeWay, NewCommit, NewPr, NewThere, NoJobs, NoLog, Remark, RemarkId, RemarkKind,
    Row, RowKind, RunState, Sha, Shipped, Since, Source, Subject, Talk, Thread, ThreadId,
    ThreadKind, ThreadRights, Unsure, Workflow, Workflows,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use uuid::Uuid;

/// Fails to compile when a variant is added. Then add it below.
const _: fn(Subject, Content, ChangeBody, ChangeKind) = |subject, content, body, change| {
    match subject {
        Subject::Changes(_)
        | Subject::Since { .. }
        | Subject::Talk(_)
        | Subject::MergePlan(_)
        | Subject::NewPr { .. }
        | Subject::Failure { .. }
        | Subject::Log { .. }
        | Subject::Workflows { .. }
        | Subject::Inputs { .. }
        | Subject::Deployments { .. }
        | Subject::Work(_)
        | Subject::Proofs(_)
        | Subject::Proof(..)
        | Subject::Hints(_)
        | Subject::Replies(_)
        | Subject::Split(_)
        | Subject::Rules(_)
        | Subject::ToReview { .. }
        | Subject::Repo(_)
        | Subject::Repos
        | Subject::Report(ReportOf::Sprint(..) | ReportOf::Days(_))
        | Subject::Noticed
        | Subject::Numbers(Filter { .. })
        | Subject::Slides(_)
        | Subject::ToTeam(_)
        | Subject::PutAside
        | Subject::OnlyAside(AsideId {
            kind: AsideKind::WorkFolder | AsideKind::AgentGit | AsideKind::LeftByAgent,
            ..
        })
        | Subject::HalfMerge(_)
        | Subject::FolderChanges(FolderOwner::Work(_) | FolderOwner::Session(_)) => {}
    }
    match content {
        Content::Changes(_)
        | Content::Since(Since::Added(_) | Since::Rewritten | Since::Gone)
        | Content::Talk(_)
        | Content::MergePlan(_)
        | Content::NewPr(_)
        | Content::Failure(_)
        | Content::Log(_)
        | Content::Workflows(_)
        | Content::Inputs(_)
        | Content::Deployments(_)
        | Content::Work(_)
        | Content::Proofs(_)
        | Content::Proof(_)
        | Content::Hints(_)
        | Content::Replies(_)
        | Content::Split(_)
        | Content::Rules(_)
        | Content::ToReview(_)
        | Content::Report(_)
        | Content::Noticed(_)
        | Content::Numbers(_)
        | Content::Slides(_)
        | Content::ToTeam(_)
        | Content::Repo(_)
        | Content::Repos(_)
        | Content::PutAside(_)
        | Content::OnlyAside(_)
        | Content::HalfMerge(_)
        | Content::FolderChanges(_) => {}
    }
    match body {
        ChangeBody::Rows(_)
        | ChangeBody::OnlyRenamed
        | ChangeBody::TooLarge
        | ChangeBody::Binary
        | ChangeBody::NoPatch
        | ChangeBody::Unreadable => {}
    }
    match change {
        ChangeKind::Added
        | ChangeKind::Removed
        | ChangeKind::Modified
        | ChangeKind::Renamed
        | ChangeKind::Copied
        | ChangeKind::Other => {}
    }
};

const _: fn(RowKind, LineKind, NoLog, Source) = |row, line, no_log, source| {
    match row {
        RowKind::Same | RowKind::Added | RowKind::Removed | RowKind::NoNewline | RowKind::Cut => {}
    }
    match line {
        LineKind::Plain
        | LineKind::Group
        | LineKind::GroupEnd
        | LineKind::Command
        | LineKind::Debug
        | LineKind::Notice
        | LineKind::Warning
        | LineKind::Error
        | LineKind::Action
        | LineKind::Cut => {}
    }
    match no_log {
        NoLog::Gone | NoLog::StillRunning | NoLog::TooLarge | NoLog::Failed | NoLog::Refused(_) => {
        }
    }
    match source {
        Source::Annotation | Source::Log(_) => {}
    }
};

const _: fn(ThreadKind, Answered, MergeMethod, InputKind) = |thread, answered, method, input| {
    match thread {
        ThreadKind::Lines | ThreadKind::Conversation | ThreadKind::Review => {}
    }
    match answered {
        Answered::Resolved | Answered::Fixed { .. } | Answered::Rejected(_) | Answered::Seen => {}
    }
    match method {
        MergeMethod::Merge | MergeMethod::Squash | MergeMethod::Rebase => {}
    }
    match input {
        InputKind::Text
        | InputKind::Yes
        | InputKind::Number
        | InputKind::Choice(_)
        | InputKind::Environment => {}
    }
};

const REPO: &str = "shop/pay";

pub fn subjects() -> Vec<Subject> {
    let log = |step| Subject::Log {
        repo: REPO.into(),
        run: 7,
        job: 9,
        step,
    };
    vec![
        Subject::Changes(pr_id()),
        Subject::Since {
            pr: pr_id(),
            from: Sha("0ld".into()),
            to: sha(),
        },
        Subject::Talk(pr_id()),
        Subject::MergePlan(pr_id()),
        Subject::NewPr {
            repo: REPO.into(),
            branch: "feat/card".into(),
        },
        Subject::Failure {
            repo: REPO.into(),
            run: 7,
            attempt: 2,
        },
        log(None),
        log(Some(3)),
        Subject::Workflows { repo: REPO.into() },
        Subject::Inputs {
            repo: REPO.into(),
            workflow: 3,
            branch: "main".into(),
        },
        Subject::Deployments {
            repo: REPO.into(),
            run: 7,
        },
        Subject::Work(WorkId(Uuid::from_u128(1))),
        Subject::Proofs(WorkId(Uuid::from_u128(1))),
        Subject::Proof(WorkId(Uuid::from_u128(1)), CriterionId::of("Visa works")),
        Subject::Hints(pr_id()),
        Subject::Replies(pr_id()),
        Subject::Split(pr_id()),
        Subject::Rules(REPO.into()),
        Subject::ToReview {
            story: key(),
            repo: REPO.into(),
        },
        Subject::Report(ReportOf::Sprint(42, Zone::of(&TimeZone::UTC))),
        Subject::Report(ReportOf::Days(report().period)),
        Subject::Slides(ReportOf::Days(report().period)),
        Subject::ToTeam(pr_id()),
        Subject::Repo(REPO.into()),
        Subject::Repos,
        Subject::Noticed,
        Subject::Numbers(Filter::default()),
        Subject::Numbers(Filter {
            repo: Some(REPO.into()),
            period: Some(at(1)..at(9)),
        }),
        Subject::PutAside,
        Subject::OnlyAside(aside_id(AsideKind::WorkFolder)),
        Subject::OnlyAside(aside_id(AsideKind::AgentGit)),
        Subject::OnlyAside(aside_id(AsideKind::LeftByAgent)),
        Subject::HalfMerge(merge_at()),
        Subject::FolderChanges(FolderOwner::Work(WorkId(Uuid::from_u128(1)))),
        Subject::FolderChanges(FolderOwner::Session(Uuid::from_u128(2))),
    ]
}

pub fn contents() -> Vec<Content> {
    vec![
        Content::Changes(changes()),
        Content::Since(Since::Added(changes())),
        Content::Since(Since::Rewritten),
        Content::Since(Since::Gone),
        Content::Talk(talk()),
        Content::MergePlan(merge_plan()),
        Content::NewPr(NewPr {
            head: Some(sha()),
            base: "main".into(),
            title: "Add card form".into(),
            body: "## Why".into(),
            existing: Some(pr_id()),
            hides_key: true,
        }),
        Content::Failure(failure()),
        Content::Log(log_lines()),
        Content::Workflows(Workflows {
            workflows: vec![Workflow {
                id: 3,
                name: "CI".into(),
                path: ".github/workflows/ci.yml".into(),
            }],
            is_cut: true,
        }),
        Content::Inputs(Inputs {
            inputs: Some(inputs()),
        }),
        Content::Deployments(Deployments {
            attempt: 2,
            head: sha(),
            title: "Add card form".into(),
            started_by: Some("lena".into()),
            is_mine: false,
            waiting: deployments(),
        }),
    ]
    .into_iter()
    .chain(
        work_pages()
            .into_iter()
            .map(|page| Content::Work(Box::new(page))),
    )
    .chain([Content::Proofs(proof_page()), Content::Proof(proof_file())])
    .chain([None, Some(Box::new(hints_with_lines()))].map(Content::Hints))
    .chain([None, Some(Box::new(replies_put_away()))].map(Content::Replies))
    .chain(
        [None, Some(known_split()), Some(changed_split())]
            .map(|split| Content::Split(split.map(Box::new))),
    )
    .chain([Content::Rules(Box::new(rules_page()))])
    .chain(to_review().map(Content::ToReview))
    .chain([Content::Report(Box::new(report()))])
    .chain([Content::Slides(Box::new(demo_material()))])
    .chain([Content::ToTeam(Box::new(to_team()))])
    .chain([
        Content::Repo(Box::new(repo_page())),
        Content::Repos(vec!["shop/pay".into(), "shop/web".into()]),
    ])
    .chain([Content::Noticed(Box::new(noticed_page()))])
    .chain([Content::Numbers(Box::new(numbers_page()))])
    .chain([Content::PutAside(aside_list())])
    .chain([true, false].map(|has_files| Content::OnlyAside(Box::new(only_aside(has_files)))))
    .chain(merge_folders())
    .chain([None, Some(Box::new(folder_changes()))].map(Content::FolderChanges))
    .collect()
}

pub fn folder_changes() -> FolderChanges {
    FolderChanges {
        repo: REPO.into(),
        branch: "feat/card".into(),
        from: sha(),
        changes: changes(),
        left_out: left_out(),
    }
}

/// One for each reason.
fn left_out() -> FirstOf<LeftOutFile> {
    let files = [
        (Some(".env"), WhyLeftOut::LooksPrivate),
        (None, WhyLeftOut::AgentLogin),
        (Some("local.toml"), WhyLeftOut::Hidden),
        (Some("a.lock"), WhyLeftOut::NotForGit),
        (Some("vendor/card"), WhyLeftOut::OtherRepo),
        (Some("vendor/tax"), WhyLeftOut::Submodule),
    ];
    let files = files.map(|(path, why)| LeftOutFile {
        path: path.map(Into::into),
        why,
    });
    FirstOf {
        total: files.len(),
        first: files.into(),
    }
}

pub fn merge_at() -> MergeAt {
    MergeAt {
        repo: REPO.into(),
        branch: "feat/card".into(),
    }
}

/// One of each stage, one without a merge where nobody could read what was kept, and none.
fn merge_folders() -> impl Iterator<Item = Content> {
    let stages = [
        MergeStage::InConflict,
        MergeStage::CutOff,
        MergeStage::Unchecked,
    ];
    let waiting = stages.map(|stage| {
        Some(WaitingMerge {
            stage,
            files: one_name("src/tax.rs"),
            commits: 2,
            in_the_way: (stage == MergeStage::InConflict).then(|| "Another Git works.".into()),
        })
    });
    let kept = FirstOf {
        first: vec![KeptWork {
            id: sha(),
            title: "Open changes in feat/card".into(),
            date: Some(Timestamp::UNIX_EPOCH),
            others: 3,
            is_on_branch: false,
        }],
        total: 1,
    };
    let folders = waiting.into_iter().chain([None]).map(move |waiting| {
        let unread = || "A name in it leads to no commit.".to_string();
        Some(Box::new(MergeFolder {
            path: "/data/works/shop/pay/feat~card".into(),
            kept: waiting.as_ref().map(|_| kept.clone()).ok_or_else(unread),
            waiting,
        }))
    });
    folders.chain([None]).map(Content::HalfMerge)
}

/// One of each kind.
pub fn merge_ends() -> [MergeEnd; 3] {
    let mark = MergeMark("5f70bf18".into());
    [
        MergeEnd::Undo,
        MergeEnd::Forget(None),
        MergeEnd::Forget(Some(mark)),
    ]
}

/// One of each kind.
pub fn ended_merges() -> [MergeEnded; 3] {
    let path = || "/data/works/shop/pay/feat~card".to_string();
    let late = || LateInMerge {
        taken_back: vec![sha()],
        rescued: one_name("src/tax.rs.rescued"),
    };
    [
        MergeEnded::Undone(UndoneMerge {
            path: path(),
            to: sha(),
            kept: vec![sha()],
            commits: 2,
            is_agent_aside: true,
            left_out: one_name(".env"),
            late: late(),
        }),
        MergeEnded::Forgotten(ForgottenMerge {
            path: path(),
            kept: vec![sha()],
            late: late(),
        }),
        MergeEnded::Asks {
            open: OpenInMerge {
                marks: one_name("src/tax.rs"),
                lacking: FirstOf {
                    first: vec![lost_change(LostWhat::Lines)],
                    total: 1,
                },
                uncommitted: one_name("src/total.rs"),
            },
            mark: MergeMark("5f70bf18".into()),
        },
    ]
}

fn one_name(name: &str) -> FirstOf<String> {
    FirstOf {
        first: vec![name.into()],
        total: 1,
    }
}

pub fn aside_id(kind: AsideKind) -> AsideId {
    AsideId {
        repo: REPO.into(),
        kind,
        folder: "1767225600000~feat~card".into(),
    }
}

pub fn aside_list() -> AsideList {
    let entry = |kind, story| AsideEntry {
        id: aside_id(kind),
        branch: "feat/card".into(),
        story,
        since: at(0),
        stays_until: (kind != AsideKind::LeftByAgent).then(|| at(1)),
        path: "/data/trash/shop/pay/1767225600000~feat~card".into(),
    };
    AsideList {
        entries: vec![
            entry(AsideKind::WorkFolder, Some(key())),
            entry(AsideKind::AgentGit, None),
            entry(AsideKind::LeftByAgent, None),
        ],
        unread: vec![UnreadAside {
            path: "/data/trash/shop/old".into(),
            why: "Permission denied.".into(),
        }],
    }
}

/// One of each kind.
pub fn put_back() -> [PutBack; 3] {
    let path = || "/data/works/shop/pay/feat~card".to_string();
    let only = only_aside(true);
    [
        PutBack::WorkFolder(path()),
        PutBack::AgentGit(path()),
        PutBack::NewFolder(RescuedWork {
            path: path(),
            commits: only.agent,
            staged: only.staged,
            repos: only.repos,
        }),
    ]
}

/// One of each kind.
pub fn aside_deletions() -> [AsideDeletion; 3] {
    let asks = AsideDeletion::Asks {
        only: Box::new(only_aside(true)),
        mark: aside_mark(),
    };
    let rest = Some("/home/me/.local/share/cruisectl/git/scratch/1/2".into());
    [
        AsideDeletion::Deleted { rest: None },
        AsideDeletion::Deleted { rest },
        asks,
    ]
}

pub fn aside_mark() -> AsideMark {
    AsideMark("5f70bf18".into())
}

/// Without files, other repos are among them.
fn only_aside(has_files: bool) -> OnlyAside {
    let commits = |is_amended: bool| FirstOf {
        first: vec![AsideCommit {
            id: sha(),
            title: "Add card form".into(),
            date: is_amended.then(|| at(0)),
            is_amended,
        }],
        total: 201,
    };
    OnlyAside {
        own: commits(true),
        agent: commits(false),
        staged: one_name("staged.rs"),
        files: has_files.then(|| AsideFiles {
            changed: one_name("changed.rs"),
            new: one_name("new.rs"),
            ignored: one_name("build"),
        }),
        repos: one_name("vendor/other"),
        too_deep: one_name("a/b/c"),
    }
}

/// Every state of a proof, with every target.
fn proof_page() -> ProofPage {
    let check = Target::Check {
        name: "build".into(),
    };
    let test = || Target::Test {
        path: "src/pay.rs".into(),
        name: "takes_visa".into(),
    };
    let change = Target::Change {
        path: "src/pay.rs".into(),
        line: 4,
    };
    let ci = || CiJob {
        check: "build".into(),
        job: Some(9),
        url: Some("https://github.com/shop/pay/actions/runs/7/job/9".into()),
    };
    let holds = |where_seen| ProofState::Holds { where_seen };
    let log = Opens::Log {
        repo: REPO.into(),
        run: 7,
        job: 9,
        url: ci().url,
    };
    let by = |by| holds(Seen::Test { line: 2, by });
    let mut proofs = vec![
        proof(Some(test()), by(RunBy::Us), Some(Opens::File)),
        proof(Some(test()), by(RunBy::Ci(ci())), Some(Opens::File)),
        proof(Some(change), holds(Seen::Change), Some(Opens::File)),
        proof(Some(check), holds(Seen::Check(ci())), Some(log)),
        proof(None, ProofState::Old, None),
    ];
    let why = [
        Why::NotReviewed,
        Why::NotMet,
        Why::Unsure,
        Why::NoTarget,
        Why::NotThere,
        Why::Skipped,
        Why::Failed,
        Why::NotSeen,
        Why::SeveralTests,
        Why::NotRead,
    ];
    proofs.extend(why.map(|why| proof(None, ProofState::Missing(why), None)));
    for (proof, check) in proofs.iter_mut().zip(checks()) {
        proof.check = Some(check);
    }
    ProofPage {
        criteria: Some(proofs),
        commit: Some(sha()),
        unread: vec!["Some of what the review has said can't be read any more.".into()],
    }
}

fn checks() -> Vec<SeenCheck> {
    let test = |path: Option<&str>| SeenWay::Test {
        shows: "The form takes a Visa card".into(),
        path: path.map(Into::into),
    };
    let run = SeenWay::Run {
        name: "build".into(),
    };
    let look = SeenWay::Look {
        at: "The logo of Visa".into(),
    };
    let planned = |way, by, fit| SeenCheck::Planned { way, by, fit };
    vec![
        planned(test(Some("src/pay.rs")), CheckBy::Agents, Some(Fit::Fits)),
        planned(
            test(Some("src/card.rs")),
            CheckBy::User,
            Some(Fit::OtherFile),
        ),
        planned(test(None), CheckBy::AfterAnswer, Some(Fit::OtherKind)),
        planned(run, CheckBy::AfterObjection, Some(Fit::OtherRun)),
        planned(look, CheckBy::User, None),
        SeenCheck::Missing,
        SeenCheck::Open,
        SeenCheck::Without,
        planned(test(None), CheckBy::User, Some(Fit::NotCompared)),
    ]
}

fn proof(target: Option<Target>, state: ProofState, opens: Option<Opens>) -> SeenProof {
    let dispute = |is_settled| SeenDispute {
        words: "It forgets yen".into(),
        is_settled,
        how: "It is still open.".into(),
        reason: is_settled.then(|| "Nobody has yen".into()),
    };
    SeenProof {
        criterion: CriterionId::of("Visa works"),
        text: "Visa works".into(),
        target,
        state,
        words: Some("The form takes one".into()),
        doubt: Some("CI still runs.".into()),
        disputes: vec![dispute(true), dispute(false)],
        check: None,
        opens,
    }
}

fn proof_file() -> ProofFile {
    ProofFile {
        path: "src/pay.rs".into(),
        commit: sha(),
        line: Some(2),
        before: 0,
        lines: vec!["#[test]".into(), "fn takes_visa() {}".into()],
        after: 3,
    }
}

/// One for each way in which tests can end. The first has every way in which a step can.
fn work_pages() -> Vec<WorkPage> {
    let _: fn(HowEnded, TestsEnd) = |how, tests| {
        match how {
            HowEnded::Done | HowEnded::Found(_) | HowEnded::Failed(_) | HowEnded::Unknown => {}
        }
        match tests {
            TestsEnd::NotRun
            | TestsEnd::Passed
            | TestsEnd::Code(_)
            | TestsEnd::Signal
            | TestsEnd::TimeUp
            | TestsEnd::OutOfMemory(
                OutOfMemory::Own { .. } | OutOfMemory::Shared | OutOfMemory::OwnOrShared { .. },
            ) => {}
        }
    };
    let ends = [
        None,
        Some(HowEnded::Done),
        Some(HowEnded::Found("the tests failed".into())),
        Some(HowEnded::Failed("The disk is full".into())),
        Some(HowEnded::Unknown),
    ];
    let steps = ends.into_iter().zip(1..).map(|(how, number)| PastStep {
        id: Uuid::from_u128(number),
        step: Step::Test,
        began: at(1),
        tried: (number == 1).then(|| Tried {
            about: vec!["the check \"unit\"".into(), "3 comments of AIs".into()],
            fixed: 2,
            rejected: 1,
        }),
        end: how.map(|how| PastEnd {
            at: at(2),
            how,
            spent: Some(spent()),
        }),
    });
    let tests = |how| SeenTests {
        command: Some("just test".into()),
        is_setup: true,
        how,
        output: "1 failed".into(),
        failed_at: Some(0),
        blocked: vec!["example.com".into()],
        is_memory_open: true,
        at: at(2),
    };
    let first = WorkPage {
        title: Some("Pay by card".into()),
        story_changed: Some(at(3)),
        steps: steps.collect(),
        earlier: 2,
        words: Some("Only Visa".into()),
        to_settle: None,
        review: Some(settling::seen_review()),
        plan: Some(SeenPlan {
            text: "1. Add a form".into(),
            at: at(1),
            is_old: true,
        }),
        setup: Some(tests(TestsEnd::Passed)),
        tests: Some(tests(TestsEnd::Code(1))),
        trial: Some(seen_trial()),
        notes: seen_notes(),
        earlier_notes: 4,
        folder: Some("/home/alex/work/feat-pay-1".into()),
        is_folder_unread: true,
        unread: vec!["Something is missing.".into()],
    };
    let others = [
        TestsEnd::NotRun,
        TestsEnd::Passed,
        TestsEnd::Signal,
        TestsEnd::TimeUp,
        TestsEnd::OutOfMemory(own_memory_full()),
        TestsEnd::OutOfMemory(OutOfMemory::Shared),
        TestsEnd::OutOfMemory(unclear_memory_full()),
    ];
    let others = others.map(|how| WorkPage {
        tests: Some(tests(how)),
        ..WorkPage::default()
    });
    let asking = settling::to_settle().into_iter().map(|what| WorkPage {
        to_settle: Some(ToSettle { since: at(3), what }),
        ..WorkPage::default()
    });
    [first].into_iter().chain(others).chain(asking).collect()
}

/// With everything that can be known of one.
fn seen_trial() -> SeenTrial {
    let criterion = |outcome| SeenCriterion {
        words: Some("Takes Visa".into()),
        outcome,
        says: Some("It took the card.".into()),
    };
    let outcomes = [
        TrialOutcome::Works,
        TrialOutcome::Fails,
        TrialOutcome::NotTried,
    ];
    let states = [
        FindingNow::Open,
        FindingNow::Wanted,
        FindingNow::SaidFixed,
        FindingNow::Rejected { is_agreed: true },
        FindingNow::Left,
    ];
    let finding = |state| SeenTrialFinding {
        words: "The total is wrong.".into(),
        state,
        steps: vec!["Open /pay".into()],
        output: Some("12".into()),
        picture: Some("total.png".into()),
    };
    SeenTrial {
        by: Some("Claude Code".into()),
        commit: "1a2b3c4".into(),
        is_old: true,
        at: Some(at(2)),
        about: Some(about_trial()),
        criteria: outcomes.map(criterion).into(),
        findings: states.map(finding).into(),
        gone: 1,
        left_out: 2,
        checked: vec!["Paid with a card".into()],
    }
}

/// With every end that a note can have.
fn seen_notes() -> Vec<SeenNote> {
    let words = || Some("Named after the card.".to_owned());
    let changed = |commit: Option<&str>| NoteEnd::Changed {
        words: words(),
        commit: commit.map(str::to_owned),
    };
    let ends = [
        NoteEnd::Open,
        NoteEnd::Refused(words()),
        NoteEnd::Refused(None),
        NoteEnd::Left(words()),
        changed(Some("1a2b3c4")),
        changed(None),
        NoteEnd::Dropped,
    ];
    let note = |end| SeenNote {
        place: "src/card.rs:3".into(),
        text: "Rename it.".into(),
        end,
    };
    ends.map(note).into()
}

fn rows() -> Vec<Row> {
    let kinds = [
        RowKind::Same,
        RowKind::Added,
        RowKind::Removed,
        RowKind::NoNewline,
        RowKind::Cut,
    ];
    let row = |kind| Row {
        kind,
        old: Some(2),
        new: Some(3),
        text: "let card = 1;".into(),
        named: (kind == RowKind::Added).then(|| "let card<U+200B> = 1;".into()),
    };
    kinds.map(row).into()
}

fn changes() -> Changes {
    let hunk = Hunk {
        named: None,
        header: "@@ -2,3 +3,3 @@".into(),
        lines: rows(),
    };
    let files = [
        (ChangeKind::Modified, ChangeBody::Rows(vec![hunk])),
        (ChangeKind::Renamed, ChangeBody::OnlyRenamed),
        (ChangeKind::Added, ChangeBody::TooLarge),
        (ChangeKind::Removed, ChangeBody::Binary),
        (ChangeKind::Copied, ChangeBody::NoPatch),
        (ChangeKind::Other, ChangeBody::Unreadable),
    ];
    let file = |(kind, body)| FileChange {
        path: "src/card.rs".into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: Some("src/form.rs".into()),
        kind,
        added: 1,
        removed: 1,
        body,
    };
    Changes {
        head: sha(),
        files: files.map(file).into(),
        is_cut: true,
    }
}

pub fn talk() -> Talk {
    let answers = [
        None,
        Some(Answered::Resolved),
        Some(Answered::Fixed {
            commit: sha(),
            in_branch: Some(true),
        }),
        Some(Answered::Rejected("It is on purpose.".into())),
        Some(Answered::Seen),
    ];
    let remarks = answers.map(|answer| Remark {
        by_agent: false,
        id: RemarkId("IC_1".into()),
        author: alex(),
        from_ai: true,
        is_bot: true,
        edited_by: Some(alex()),
        kind: RemarkKind::Thread,
        at: at(1),
        sent: None,
        text: "Why twice?".into(),
        answer,
        open: true,
        edited: Some(at(2)),
        named: Some("Why<U+202E> twice?".into()),
        is_cut: true,
    });
    let kinds = [
        ThreadKind::Lines,
        ThreadKind::Conversation,
        ThreadKind::Review,
    ];
    let thread = |kind| Thread {
        id: ThreadId("PRRT_1".into()),
        kind,
        place: Some(place()),
        lines: rows(),
        about: Some((1, 2)),
        is_resolved: true,
        is_outdated: true,
        unread: 0,
        can: ThreadRights {
            reply: true,
            resolve: true,
            reopen: true,
        },
        remarks: remarks.to_vec(),
    };
    Talk {
        threads: kinds.map(thread).into(),
        has_pending_review: true,
        is_cut: true,
        is_refused: true,
        for_others: vec![(RemarkId("AI_2".into()), "Nobody pays in yen.".into())],
    }
}

fn merge_plan() -> MergePlan {
    let methods = [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase];
    let way = |method| MergeWay {
        method,
        title: "Add card form (#12)".into(),
        body: "Closes PAY-1".into(),
    };
    MergePlan {
        head: sha(),
        base: "main".into(),
        merge: MergeState::Ready,
        clean: Cleanliness::Clean(sha()),
        remarks: Some(Vec::new()),
        ways: methods.map(way).into(),
        has_queue: true,
        is_stacked: true,
        deletes_branch: true,
    }
}

fn log_lines() -> Log {
    let kinds = [
        LineKind::Plain,
        LineKind::Group,
        LineKind::GroupEnd,
        LineKind::Command,
        LineKind::Debug,
        LineKind::Notice,
        LineKind::Warning,
        LineKind::Error,
        LineKind::Action,
        LineKind::Cut,
    ];
    let line = |kind| LogLine {
        at: Some(at(4)),
        kind,
        text: "test failed".into(),
    };
    Log {
        lines: kinds.map(line).into(),
        before: Some(120),
        missing: None,
    }
}

fn failure() -> Failure {
    let job = |from, log| FailedJob {
        id: 9,
        name: "build".into(),
        step: Some(FailedStep {
            number: 4,
            name: "Run tests".into(),
        }),
        finding: Some(Finding {
            text: vec!["test failed".into()],
            place: Some(place()),
            from,
            is_sure: true,
        }),
        lacks_notes: true,
        log,
    };
    let reasons = [
        NoLog::Gone,
        NoLog::StillRunning,
        NoLog::TooLarge,
        NoLog::Failed,
        NoLog::Refused("No.".into()),
    ];
    let without_log = reasons.map(|reason| {
        let missing = Some(reason);
        let log = Log {
            missing,
            ..Log::default()
        };
        job(Source::Annotation, log)
    });
    let jobs = [job(Source::Log(3), log_lines())];
    Failure {
        jobs: jobs.into_iter().chain(without_log).collect(),
        rest: vec![Job {
            id: 9,
            name: "lint".into(),
            state: RunState::Passed,
            seconds: Some(31),
            steps: Vec::new(),
        }],
        tests: FailedTests {
            shown: vec![FailedTest {
                name: "cart::adds".into(),
                elsewhere: vec![FailedIn {
                    run: 4,
                    attempt: 1,
                    branch: "main".into(),
                    at: at(4),
                }],
                more: 1,
            }],
            more: 2,
            compared: 3,
            in_part: 1,
        },
        is_workflow_broken: true,
        state: RunState::Running,
        missing: Some(NoJobs::Failed),
    }
}

fn deployments() -> Vec<Deployment> {
    let commit = |author| NewCommit {
        sha: sha(),
        title: "Add card form".into(),
        author,
    };
    let since = |doubt| {
        Some(NewThere::Since(Shipped {
            from: sha(),
            at: at(5),
            doubt,
            ahead: 3,
            behind: 1,
            commits: vec![commit(Some("lena".into())), commit(None)],
        }))
    };
    let unknown = NewThere::Unknown("You're offline.".into());
    let all = [
        since(None),
        since(Some(Unsure::Running)),
        since(Some(Unsure::Failed)),
        since(Some(Unsure::Ended)),
        since(Some(Unsure::Unread(100))),
        Some(NewThere::First),
        Some(unknown),
        None,
    ];
    let deployment = |new_there| Deployment {
        environment: 5,
        name: "production".into(),
        may_approve: Some(true),
        reviewers: vec!["Alex".into()],
        wait_minutes: 10,
        new_there,
    };
    all.map(deployment).into()
}

fn inputs() -> Vec<Input> {
    let given = || Given {
        raw: "staging".into(),
        shown: "staging".into(),
    };
    let kinds = [
        InputKind::Text,
        InputKind::Yes,
        InputKind::Number,
        InputKind::Choice(vec![given()]),
        InputKind::Environment,
    ];
    let input = |kind| Input {
        name: "target".into(),
        about: "Where it goes".into(),
        kind,
        required: true,
        default: Some(given()),
    };
    kinds.map(input).into()
}

pub fn about_trial() -> AboutTrial {
    AboutTrial {
        has_started: true,
        has_browser: true,
        changed: Some(vec!["src/pay.rs".into()]),
        more_changed: 2,
        lost_pictures: 1,
    }
}
