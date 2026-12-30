//! What agents have done by themselves with two stories. One pull request is ready for the team,
//! and in the work folder of the other story, a merge waits that nobody has finished.

use jiff::Timestamp;
use uuid::Uuid;

use super::runs::head;
use super::{MAIN, PAGE, REPO, ago, changes, diffs, find, pr_id};
use crate::demo::data::key;
use crate::domain::folder_changes::FolderChanges;
use crate::domain::half_merge::{KeptWork, MergeAt, MergeFolder, MergeStage, WaitingMerge};
use crate::domain::proof::{
    CheckBy, CiJob, CriterionId, Fit, Opens, ProofFile, ProofPage, ProofState, RunBy, Seen,
    SeenCheck, SeenProof, SeenWay, Target, Why,
};
use crate::domain::put_aside::FirstOf;
use crate::domain::work::{
    HowEnded, MessageIs, PastEnd, PastStep, Phase, SeenPlan, SeenTests, Spent, Step, TestsEnd,
    Tried, WorkId, WorkPage, WorkView,
};
use crate::domain::{AboutWork, ChangeBody, Changes, PrId, RowKind, Sha};
use crate::ports::GitHubData;

const WEBHOOKS: u32 = 142;
const ERRORS: u32 = 157;
/// The pull request for the webhooks, and its job with the tests.
const PR: u32 = 88;
pub(super) const ERRORS_PR: u32 = 82;
const TESTS: (&str, u64) = ("unit tests", 502);
const WEBHOOKS_BRANCH: &str = "PAY-142-retry-webhooks";
pub(super) const ERRORS_BRANCH: &str = "PAY-157-improve-errors";
/// When the user dropped the work on the errors, and when agents were ready with the webhooks.
pub(super) const DROPPED: i64 = 2 * 24 * 60;
const READY: i64 = 30;

const CODE: &str = "src/webhook/retry.rs";
const TEST_FILE: &str = "tests/webhook_retry.rs";
const TEST: &str = "a_failed_webhook_is_sent_again";
const ALERT: &str = "self.alerts.raise(";

/// What the user asked for when they had looked at it.
const ORDER: &str = "Wait longer after each failure.";
const PLAN: &str = "\
1. `src/webhook/retry.rs`: send a webhook again after a failure, up to `max_retries` times.
2. Wait before each try, longer every time, with the `backoff` that the client has already.
3. Raise an alert in the existing channel once all tries have failed.
4. `config/shared.toml`: add `max_retries` with 5.";
const OUTPUT: &str = "\
running 18 tests
test a_failed_webhook_is_sent_again ... ok
test a_webhook_is_signed ... ok
test result: ok. 18 passed; 0 failed";
const ERRORS_PLAN: &str = "\
1. `src/import.rs`: name the row and the column in each error of the import.
2. Show all errors of a file at once instead of only the first one.";

pub(in crate::demo) fn all(now: Timestamp) -> Vec<WorkView> {
    let webhooks = WorkView {
        phase: Phase::Clean,
        since: ago(now, READY),
        round: 1,
        pr: Some(pr_id(PR)),
        spent: sum(&webhooks_steps(now)),
        ..work(WEBHOOKS, WEBHOOKS_BRANCH)
    };
    let errors = WorkView {
        since: ago(now, DROPPED),
        pr: Some(pr_id(ERRORS_PR)),
        spent: sum(&errors_steps(now)),
        ..work(ERRORS, ERRORS_BRANCH)
    };
    vec![webhooks, errors]
}

/// One that the user has dropped.
fn work(number: u32, branch: &str) -> WorkView {
    WorkView {
        id: id(number),
        account: None,
        me: Some(super::alex().id),
        story: key(number),
        repo: REPO.into(),
        branch: branch.into(),
        agent: Some("claude".into()),
        phase: Phase::Dropped,
        step: None,
        running: None,
        hold: None,
        wait: None,
        since: Timestamp::MIN,
        round: 0,
        pr: None,
        copilot: None,
        spent: Spent::default(),
        place: None,
        trouble: None,
        last_run: None,
        has_begun: true,
        wrong_words: Vec::new(),
        puts_back: false,
        left: None,
        conflict: Vec::new(),
        part: None,
        parts: Vec::new(),
        was_stopped: false,
        message_is: MessageIs::Order,
    }
}

/// A fixed one, so the demo is the same every time.
fn id(number: u32) -> WorkId {
    WorkId(Uuid::from_u128(number.into()))
}

/// Only an agent costs something.
fn spent(minutes: u64, cents: Option<u64>) -> Spent {
    Spent {
        seconds: minutes * 60,
        micro_dollars: cents.map(|cents| cents * 10_000),
        ..Spent::default()
    }
}

pub(super) fn page_of(work: WorkId, now: Timestamp) -> Option<WorkPage> {
    if work == id(WEBHOOKS) {
        return Some(webhooks_page(now));
    }
    (work == id(ERRORS)).then(|| errors_page(now))
}

/// Of all steps together.
fn sum(steps: &[PastStep]) -> Spent {
    let ends = steps.iter().filter_map(|step| step.end.as_ref()?.spent);
    ends.fold(Spent::default(), Spent::plus)
}

fn webhooks_steps(now: Timestamp) -> Vec<PastStep> {
    use HowEnded::Done;
    // The first seven are of the day before, and then the user asked for more.
    let mut steps = steps(
        now,
        &[
            (Step::Folder, 1650, 1649, Done),
            (Step::Plan, 1649, 1642, Done),
            (Step::Build, 1642, 1619, Done),
            (Step::Test, 1619, 1615, Done),
            (Step::Push, 1615, 1614, Done),
            (Step::Open, 1614, 1613, Done),
            (Step::Review, 1613, 1608, Done),
            (Step::Fix, 62, 45, Done),
            (Step::Test, 45, 40, Done),
            (Step::Push, 36, 35, Done),
            (Step::Review, 35, READY, Done),
        ],
    );
    let fixes = steps.iter_mut().filter(|step| step.step == Step::Fix);
    for fix in fixes {
        fix.tried = Some(Tried {
            about: vec![format!("your words \"{ORDER}\"")],
            fixed: 1,
            rejected: 0,
        });
    }
    steps
}

fn webhooks_page(now: Timestamp) -> WorkPage {
    WorkPage {
        title: Some("Retry failed webhooks".into()),
        steps: webhooks_steps(now),
        plan: Some(plan(PLAN, ago(now, 1642))),
        tests: Some(SeenTests {
            command: Some("cargo test".into()),
            is_setup: false,
            how: TestsEnd::Passed,
            output: OUTPUT.into(),
            failed_at: None,
            blocked: Vec::new(),
            is_memory_open: false,
            at: ago(now, 40),
        }),
        folder: Some(folder_of(WEBHOOKS_BRANCH)),
        ..WorkPage::default()
    }
}

/// GitHub saw that the main branch has changed the same lines.
fn errors_steps(now: Timestamp) -> Vec<PastStep> {
    use HowEnded::{Done, Found};
    let conflict = Found(format!("conflicts in {}", diffs::IMPORT_FILE));
    steps(
        now,
        &[
            (Step::Folder, DROPPED + 300, DROPPED + 299, Done),
            (Step::Plan, DROPPED + 299, DROPPED + 291, Done),
            (Step::Build, DROPPED + 291, DROPPED + 270, Done),
            (Step::Test, DROPPED + 270, DROPPED + 266, Done),
            (Step::Push, DROPPED + 266, DROPPED + 265, Done),
            (Step::Open, DROPPED + 265, DROPPED + 264, Done),
            (Step::Review, DROPPED + 264, DROPPED + 259, Done),
            (Step::MergeMain, DROPPED + 20, DROPPED + 19, conflict),
        ],
    )
}

fn errors_page(now: Timestamp) -> WorkPage {
    WorkPage {
        title: Some("Improve errors".into()),
        steps: errors_steps(now),
        plan: Some(plan(ERRORS_PLAN, ago(now, DROPPED + 291))),
        folder: Some(folder_of(ERRORS_BRANCH)),
        ..WorkPage::default()
    }
}

/// Each with the minutes since its begin and its end.
fn steps(now: Timestamp, all: &[(Step, i64, i64, HowEnded)]) -> Vec<PastStep> {
    let step = |(number, (step, began, ended, how)): (u128, &(Step, i64, i64, HowEnded))| {
        let minutes = u64::try_from(began - ended).unwrap_or_default();
        PastStep {
            id: Uuid::from_u128(number),
            step: *step,
            began: ago(now, *began),
            tried: None,
            end: Some(PastEnd {
                at: ago(now, *ended),
                how: how.clone(),
                spent: Some(spent(minutes, step.needs_agent().then_some(minutes * 6))),
            }),
        }
    };
    (1..).zip(all).map(step).collect()
}

fn plan(text: &str, at: Timestamp) -> SeenPlan {
    SeenPlan {
        text: text.into(),
        at,
        is_old: false,
    }
}

/// Nobody has such a folder.
fn folder_of(branch: &str) -> String {
    format!("/demo/work/{REPO}/{branch}")
}

/// Two criteria have a proof, but one of these isn't what was planned, and one has none.
pub(super) fn proofs_of(work: WorkId, data: &GitHubData) -> Option<ProofPage> {
    if work != id(WEBHOOKS) {
        return None;
    }
    let pr = find(data, &pr_id(PR))?;
    let changes = changes::of(pr)?;
    let (check, job) = TESTS;
    let tested = SeenProof {
        target: Some(Target::Test {
            path: TEST_FILE.into(),
            name: TEST.into(),
        }),
        state: ProofState::Holds {
            where_seen: Seen::Test {
                line: line_with(&changes, TEST_FILE, TEST)?,
                by: RunBy::Ci(CiJob {
                    check: check.into(),
                    job: Some(job),
                    url: Some(format!("{PAGE}/actions/runs/5/job/{job}")),
                }),
            },
        },
        words: Some("The test lets two tries fail and sees the third one arrive.".into()),
        opens: Some(Opens::File),
        ..proof(
            "Retry up to 5 times",
            "a webhook that fails is sent again",
            Some(Fit::Fits),
        )
    };
    let unsure = SeenProof {
        words: Some(
            "The code waits for `backoff(attempt)`, but no test shows that it gets longer.".into(),
        ),
        ..proof(
            "Wait longer after each failure",
            "each pause is longer than the one before",
            None,
        )
    };
    let changed = SeenProof {
        target: Some(Target::Change {
            path: CODE.into(),
            line: line_with(&changes, CODE, ALERT)?,
        }),
        state: ProofState::Holds {
            where_seen: Seen::Change,
        },
        words: Some("After the last try, it raises an alert in the existing channel.".into()),
        opens: Some(Opens::File),
        ..proof(
            "Alert when all retries fail",
            "a webhook that never arrives raises one alert",
            Some(Fit::OtherKind),
        )
    };
    Some(ProofPage {
        criteria: Some(vec![tested, unsure, changed]),
        commit: Some(pr.head.clone()),
        unread: Vec::new(),
    })
}

/// One that the reviewer can't tell anything about, although a test was planned that `shows`
/// this.
fn proof(criterion: &str, shows: &str, fit: Option<Fit>) -> SeenProof {
    SeenProof {
        criterion: CriterionId::of(criterion),
        text: criterion.into(),
        target: None,
        state: ProofState::Missing(Why::Unsure),
        words: None,
        doubt: None,
        disputes: Vec::new(),
        check: Some(SeenCheck::Planned {
            way: SeenWay::Test {
                shows: shows.into(),
                path: Some(TEST_FILE.into()),
            },
            by: CheckBy::Agents,
            fit,
        }),
        opens: None,
    }
}

/// The part of the file that the demo has.
pub(super) fn proof_of(
    work: WorkId,
    criterion: &CriterionId,
    data: &GitHubData,
) -> Option<ProofFile> {
    let criteria = proofs_of(work, data)?.criteria?;
    let proof = criteria.into_iter().find(|x| x.criterion == *criterion)?;
    let pr = find(data, &pr_id(PR))?;
    let changes = changes::of(pr)?;
    let (path, line) = match proof.target? {
        Target::Change { path, line } => (path, line),
        Target::Test { path, name } => {
            let line = line_with(&changes, &path, &name)?;
            (path, line)
        }
        Target::Check { .. } => return None,
    };
    let lines = lines_of(&changes, &path);
    Some(ProofFile {
        path,
        commit: pr.head.clone(),
        line: Some(line),
        before: lines.first()?.0.checked_sub(1)?,
        lines: lines.into_iter().map(|(_, text)| text).collect(),
        after: 0,
    })
}

/// Those that the changes show, as they are after the change.
fn lines_of(changes: &Changes, path: &str) -> Vec<(u32, String)> {
    let file = changes.files.iter().find(|file| file.path == path);
    let Some(ChangeBody::Rows(hunks)) = file.map(|file| &file.body) else {
        return Vec::new();
    };
    let rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    rows.filter(|row| row.kind != RowKind::Removed)
        .filter_map(|row| Some((row.new?, row.text.clone())))
        .collect()
}

fn line_with(changes: &Changes, path: &str, text: &str) -> Option<u32> {
    let lines = lines_of(changes, path).into_iter();
    let mut its = lines.filter(|(_, line)| line.contains(text));
    its.next().map(|(number, _)| number)
}

/// What the question says before the pull request goes to the team.
pub(super) fn about(pr: &PrId, data: &GitHubData) -> Option<AboutWork> {
    if *pr != pr_id(PR) {
        return None;
    }
    let mut about = AboutWork::default();
    about.take_proofs(Ok(proofs_of(id(WEBHOOKS), data)?));
    Some(about)
}

/// The inner one is `None` if there is no merge of the main branch.
pub(super) fn merge_at(at: &MergeAt, now: Timestamp) -> Option<MergeFolder> {
    if at.repo != REPO || at.branch != ERRORS_BRANCH {
        return None;
    }
    let kept = KeptWork {
        id: Sha("7d04be91c3f8a26e5b17d90c4e2f6a83b1c5d7e9".into()),
        title: "Name the column in the errors of the import".into(),
        date: Some(ago(now, DROPPED + 5 * 60)),
        others: 0,
        is_on_branch: false,
    };
    Some(MergeFolder {
        path: folder_of(ERRORS_BRANCH),
        waiting: Some(WaitingMerge {
            stage: MergeStage::InConflict,
            files: first_of([diffs::IMPORT_FILE.to_string()]),
            commits: 0,
            in_the_way: None,
        }),
        kept: Ok(first_of([kept])),
    })
}

/// As the merge has left them, with its marks.
pub(super) fn changes_of(work: WorkId) -> Option<FolderChanges> {
    (work == id(ERRORS)).then(|| FolderChanges {
        repo: REPO.into(),
        branch: ERRORS_BRANCH.into(),
        from: head(MAIN),
        changes: Changes {
            // Made up, as the files are.
            head: Sha::of_files("e19a40c7d2b85f63a07e4d1c98b2f5306ad7c4e8"),
            files: vec![changes::file(diffs::IMPORT_FILE, diffs::IMPORT_IN_CONFLICT)],
            is_cut: false,
        },
        left_out: first_of([]),
    })
}

/// All that there are.
pub(super) fn first_of<T, const N: usize>(first: [T; N]) -> FirstOf<T> {
    FirstOf {
        first: first.into(),
        total: N,
    }
}
