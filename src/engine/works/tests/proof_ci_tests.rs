//! What CI can say against a proof, also if nobody can read it.

use serde_json::json;

use super::proof_tests::{
    around, clean, job, log, logs_read, look, only, page, seen_by, with_test,
};
use super::review_tests::{finding, office_in, review, says};
use super::*;
use crate::domain::proof::{Opens, ProofState, RunBy, SeenProof, Why};
use crate::domain::{Cleanliness, Gap, NoLog};

const PASSED: &str = "test pays ... ok";
const FAILED: &str = "test pays ... FAILED";

fn without_own_tests() -> Plan {
    Plan {
        has_no_tests: true,
        ..with_test()
    }
}

fn has_log(stage: &Stage, number: u64, log: Log) {
    stage.world.truth().plan.logs.insert(number, log);
}

fn cut(missing: NoLog) -> Log {
    Log {
        lines: Vec::new(),
        before: None,
        missing: Some(missing),
    }
}

/// Nobody can tell, and it says which job is to blame.
fn is_open(proof: &SeenProof, says: &str) {
    assert_eq!(proof.state, ProofState::Missing(Why::NotRead), "{says}");
    let doubt = proof.doubt.as_deref().unwrap_or_default();
    assert!(
        doubt.contains("\"windows\"") && doubt.contains(says),
        "{doubt}"
    );
    assert!(!doubt.contains("here"), "our own run has named it: {doubt}");
}

/// Without this, the limit hides exactly the job that matters.
#[tokio::test(start_paused = true)]
async fn failed_jobs_are_read_first() {
    let (stage, id) = clean(without_own_tests()).await;
    for number in 1..=12 {
        has_log(&stage, number, log(&[PASSED]));
    }
    has_log(&stage, 13, log(&[FAILED]));
    let green = |number| job(&format!("job {number:02}"), CheckState::Passed, number);
    let mut checks: Vec<Check> = (1..=12).map(green).collect();
    checks.push(job("windows", CheckState::Failed, 13));

    let proof = look(&stage, id, checks).await;

    assert_eq!(proof.state, ProofState::Missing(Why::Failed));
}

/// More have failed than one look reads.
#[tokio::test(start_paused = true)]
async fn a_failed_job_is_a_doubt_until_its_log_is_read() {
    let (stage, id) = clean(with_test()).await;
    for number in 1..=4 {
        has_log(&stage, number, log(&["test refunds ... FAILED"]));
    }
    let failed = |number| job(&format!("job {number}"), CheckState::Failed, number);
    let mut checks: Vec<Check> = (1..=3).map(failed).collect();
    checks.push(job("windows", CheckState::Failed, 4));

    let first = look(&stage, id, checks.clone()).await;
    is_open(&first, "still reading");

    let second = look(&stage, id, checks).await;
    assert_eq!((second.state, second.doubt), (seen_by(RunBy::Us), None));
}

#[tokio::test(start_paused = true)]
async fn a_failed_job_that_nobody_can_read_leaves_it_open() {
    for state in [
        CheckState::Failed,
        CheckState::TimedOut,
        CheckState::Cancelled,
    ] {
        for (missing, says) in [
            (Some(NoLog::Gone), "not all of its log"),
            (Some(NoLog::TooLarge), "not all of its log"),
            (None, "can't be read"),
        ] {
            let (stage, id) = clean(with_test()).await;
            if let Some(missing) = missing {
                has_log(&stage, 2, cut(missing));
            }
            let proof = look(&stage, id, vec![job("windows", state, 2)]).await;
            is_open(&proof, says);
        }
        // Another service only says that it failed.
        let (stage, id) = clean(with_test()).await;
        let foreign = Check {
            run: None,
            job: None,
            ..job("windows", state, 2)
        };
        is_open(&look(&stage, id, vec![foreign]).await, "no log that");
    }
}

#[tokio::test(start_paused = true)]
async fn too_many_failed_jobs_leave_it_open() {
    let (stage, id) = clean(with_test()).await;
    let checks: Vec<Check> = (1..=13)
        .map(|number| {
            has_log(&stage, number, log(&["test refunds ... FAILED"]));
            job(
                if number == 13 { "windows" } else { "linux" },
                CheckState::Failed,
                number,
            )
        })
        .collect();
    let mut proof = look(&stage, id, checks.clone()).await;
    for _ in 0..5 {
        proof = look(&stage, id, checks.clone()).await;
    }
    is_open(&proof, "more logs than cruisectl reads");
    assert_eq!(logs_read(&stage), 12);
}

/// Just after the end of a job, GitHub often has no log yet.
#[tokio::test(start_paused = true)]
async fn a_log_that_is_not_ready_is_asked_for_again() {
    for missing in [
        NoLog::Failed,
        NoLog::StillRunning,
        NoLog::Refused("no".into()),
    ] {
        let (stage, id) = clean(with_test()).await;
        has_log(&stage, 2, cut(missing));
        let checks = || vec![job("windows", CheckState::Failed, 2)];
        is_open(&look(&stage, id, checks()).await, "its log can't be read");

        has_log(&stage, 2, log(&[FAILED]));
        let proof = look(&stage, id, checks()).await;
        assert_eq!(proof.state, ProofState::Missing(Why::Failed));
        look(&stage, id, checks()).await;
        assert_eq!(logs_read(&stage), 2, "this one is final");
    }
}

/// GitHub can break off in the middle, and later say nothing at all.
#[tokio::test(start_paused = true)]
async fn a_failure_that_was_read_once_stays() {
    let (stage, id) = clean(with_test()).await;
    let checks = || vec![job("windows", CheckState::Failed, 2)];
    let half = Log {
        missing: Some(NoLog::Failed),
        ..log(&[FAILED])
    };
    for log in [half, cut(NoLog::Failed)] {
        has_log(&stage, 2, log);
        let proof = look(&stage, id, checks()).await;
        assert_eq!(proof.state, ProofState::Missing(Why::Failed));
    }
    assert_eq!(logs_read(&stage), 2);
}

/// It may stay, but nobody should take it for sure.
#[tokio::test(start_paused = true)]
async fn a_failure_that_no_log_explains_stands_beside_the_proof() {
    let failed = CheckState::Failed;
    for (state, line, says) in [
        (
            failed,
            "Killed",
            Some("doesn't clearly name a test that failed"),
        ),
        (
            failed,
            "✖ 3 problems (3 errors, 0 warnings)",
            Some("doesn't clearly name"),
        ),
        (failed, "BUILD FAILED", Some("doesn't clearly name")),
        (failed, "test refunds ... FAILED", None),
        (
            CheckState::Cancelled,
            "test refunds ... FAILED",
            Some("was cancelled"),
        ),
        (
            CheckState::TimedOut,
            "test refunds ... FAILED",
            Some("took too long"),
        ),
        (CheckState::StartupFailure, "", Some("couldn't start")),
        (CheckState::Stale, "", Some("Nobody knows how")),
        (CheckState::Running, "", Some("CI still runs.")),
        (CheckState::Skipped, "", None),
        (CheckState::Passed, "", None),
    ] {
        let (stage, id) = clean(with_test()).await;
        has_log(&stage, 2, log(&[line]));

        let proof = look(&stage, id, vec![job("windows", state, 2)]).await;

        assert_eq!(proof.state, seen_by(RunBy::Us), "{state:?} {line}");
        match (proof.doubt, says) {
            (None, None) => {}
            (Some(doubt), Some(says)) if doubt.contains(says) => {}
            other => panic!("{state:?} {line}: {other:?}"),
        }
    }
}

/// A job that was stopped can have been about to fail.
#[tokio::test(start_paused = true)]
async fn a_job_that_was_stopped_proves_nothing_by_itself() {
    for state in [CheckState::Cancelled, CheckState::TimedOut] {
        let (stage, id) = clean(without_own_tests()).await;
        has_log(&stage, 2, log(&[PASSED]));
        let proof = look(&stage, id, vec![job("windows", state, 2)]).await;
        assert_eq!(proof.state, ProofState::Missing(Why::NotRead), "{state:?}");

        has_log(&stage, 3, log(&[FAILED]));
        let proof = look(&stage, id, vec![job("linux", state, 3)]).await;
        assert_eq!(proof.state, ProofState::Missing(Why::Failed), "{state:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn checks_that_nobody_has_read_stand_beside_the_proof() {
    let (stage, id) = clean(with_test()).await;
    let mut around = around(&stage, id, Vec::new());
    let pr = around.pr.as_mut().expect("a pull request");
    pr.clean = Cleanliness::Unknown(vec![Gap::ChecksNotReadable]);

    let proof = only(page(&stage, id, around).await);

    assert_eq!(proof.state, seen_by(RunBy::Us));
    let doubt = proof.doubt.expect("a doubt");
    assert!(doubt.contains("all checks"), "{doubt}");
}

/// Our own run leaves out some that only CI can run.
#[tokio::test(start_paused = true)]
async fn ci_shows_what_was_left_out_here() {
    let (stage, id) = clean(with_test()).await;
    let left_out = r#"UPDATE proofs SET json = replace(json, '"end":"Passed"', '"end":"Skipped"')"#;
    stage.damage(left_out);
    let proof = look(&stage, id, Vec::new()).await;
    assert_eq!(proof.state, ProofState::Missing(Why::Skipped));

    has_log(&stage, 1, log(&[PASSED]));
    let proof = look(&stage, id, vec![job("build", CheckState::Passed, 1)]).await;

    assert!(proof.holds(), "{:?}", proof.state);
}

/// `pytest || true` ends well whatever its tests say.
#[tokio::test(start_paused = true)]
async fn a_test_that_failed_here_is_no_proof() {
    for has_passed in [true, false] {
        let (stage, id) = clean(with_test()).await;
        stage.damage(
            r#"UPDATE proofs SET json = replace(json, '"end":"Passed"', '"end":"Failed"')"#,
        );
        if !has_passed {
            stage.damage(
                r#"UPDATE proofs SET json = replace(json, '"passed":true', '"passed":false')"#,
            );
        }
        has_log(&stage, 1, log(&[PASSED]));

        let proof = look(&stage, id, vec![job("build", CheckState::Passed, 1)]).await;

        assert_eq!(proof.state, ProofState::Missing(Why::Failed));
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_run_here_stands_beside_a_proof_of_ci() {
    let (stage, id) = clean(with_test()).await;
    stage.damage(r#"UPDATE proofs SET json = replace(json, '"passed":true', '"passed":false')"#);
    has_log(&stage, 1, log(&[PASSED]));

    let proof = look(&stage, id, vec![job("build", CheckState::Passed, 1)]).await;

    assert!(proof.holds());
    let doubt = proof.doubt.expect("a doubt");
    assert!(doubt.contains("here didn't pass"), "{doubt}");
}

/// It may have ended before the other cases of the test.
#[tokio::test(start_paused = true)]
async fn a_failed_run_here_proves_nothing() {
    let (stage, id) = clean(with_test()).await;
    stage.damage(r#"UPDATE proofs SET json = replace(json, '"passed":true', '"passed":false')"#);

    let proof = look(&stage, id, Vec::new()).await;

    assert_eq!(proof.state, ProofState::Missing(Why::NotSeen));
    let doubt = proof.doubt.expect("a reason");
    assert!(doubt.contains("here didn't pass"), "{doubt}");
}

/// GitHub's page is from before our push, and its commit isn't one of a colleague.
#[tokio::test(start_paused = true)]
async fn after_our_own_push_the_commit_before_proves_nothing() {
    let mut finding = finding("It forgets yen", "high");
    finding["criterion"] = json!(1);
    let turns = [
        review("met", &json!([finding]), &json!([])),
        Turn::fixes("+yen"),
        says("gone"),
    ];
    let (stage, id) = office_in(with_test(), turns).await;
    stage.until_step(id, Step::Fix).await;
    let before = stage.work(id).pushed.expect("a push");
    stage.until_step(id, Step::Review).await;
    let work = stage.work(id);
    assert!(work.head == work.pushed && work.head.as_ref() != Some(&before));
    has_log(&stage, 1, log(&[PASSED]));
    let shown = |head: &Sha| {
        let mut around = around(&stage, id, vec![job("build", CheckState::Passed, 1)]);
        around.pr.as_mut().expect("a pull request").head = head.clone();
        page(&stage, id, around)
    };

    let now = shown(&before).await;
    assert_eq!(now.commit, work.head);
    assert_eq!(only(now).state, ProofState::Old);

    // Nobody knows whose commit it is.
    stage.world.truth().plan.has_no_commits = true;
    let looks = stage.world.truth().history_looks;
    let again = shown(&before).await;
    assert_eq!(again.commit, work.head, "it is asked once");
    assert_eq!(stage.world.truth().history_looks, looks);
    let another = Sha("another".into());
    assert_eq!(shown(&another).await.commit, Some(another));
}

#[tokio::test(start_paused = true)]
async fn without_the_history_nobody_knows_whose_commit_it_is() {
    let (stage, id) = clean(with_test()).await;
    stage.world.truth().plan.has_no_commits = true;
    let mut around = around(&stage, id, Vec::new());
    around.pr.as_mut().expect("a pull request").head = Sha("another".into());

    let proof = only(page(&stage, id, around).await);

    assert_eq!(proof.state, ProofState::Missing(Why::NotRead));
    let doubt = proof.doubt.expect("a reason");
    assert!(doubt.contains("newest commit"), "{doubt}");
}

/// Two jobs can have one name.
#[tokio::test(start_paused = true)]
async fn enter_opens_the_check_that_the_state_is_about() {
    let turn = Turn::answers(json!({
        "criteria": [{
            "number": 1,
            "answer": "met",
            "words": "Look there",
            "proof": { "kind": "check", "path": null, "line": null, "name": "build" },
        }],
        "description": "fits",
        "findings": [],
        "earlier": [],
        "checked": ["The form"],
    }));
    let (stage, id) = office_in(super::review_tests::plan(), [turn]).await;
    stage.until_phase(id, Phase::Clean).await;
    let build = |state, number| job("build", state, number);
    for (first, second, opened) in [
        (CheckState::Passed, CheckState::Failed, Some(2)),
        (CheckState::Failed, CheckState::Passed, Some(1)),
        (CheckState::Passed, CheckState::Skipped, Some(2)),
        (CheckState::Passed, CheckState::Running, Some(2)),
        (CheckState::Running, CheckState::Skipped, Some(2)),
        (CheckState::Passed, CheckState::Passed, Some(1)),
    ] {
        let proof = look(&stage, id, vec![build(first, 1), build(second, 2)]).await;
        let log = match proof.opens {
            Some(Opens::Log { job, .. }) => Some(job),
            _ => None,
        };
        assert_eq!(log, opened, "{first:?} {second:?}");
    }
    let foreign = Check {
        run: None,
        job: None,
        ..build(CheckState::Failed, 2)
    };
    let proof = look(&stage, id, vec![build(CheckState::Passed, 1), foreign]).await;
    assert_eq!(proof.opens, None, "a green log says nothing about it");
}
