//! Why the runs failed, and the logs of their jobs.

use jiff::SignedDuration;

use super::MAIN;
use crate::domain::{
    FailedIn, FailedJob, FailedStep, FailedTest, FailedTests, Failure, FilePlace, Finding, Job,
    LineKind, Log, LogLine, NoLog, Run, RunState, Source,
};

/// The log of a step that failed.
struct Made {
    log: &'static str,
    /// The start of the message, and how many lines it has.
    message: (&'static str, usize),
    place: (&'static str, u32),
    is_sure: bool,
    /// The failed test, and the run of the main branch in which it failed as well.
    test: (&'static str, Option<u64>),
}

const DATES: Made = Made {
    log: "\
##[group]Run cargo test --locked
cargo test --locked
##[endgroup]
   Compiling billing-api v2.14.0
    Finished `test` profile in 41.20s
     Running unittests src/lib.rs
running 48 tests
audit::keeps_every_entry ... ok
export::names_all_columns ... ok
invoice::adds_up_the_lines ... ok
invoice::rounds_to_cents ... ok
parse_date_utc FAILED
  expected 2026-03-29T01:00
  got      2026-03-29T02:00
thread panicked at src/date.rs:41:5
refund::never_exceeds_the_payment ... ok
webhook::is_sent_again_after_a_timeout ... ok
test result: FAILED. 47 passed; 1 failed; 0 ignored
##[error]Process completed with exit code 101.",
    message: ("parse_date_utc FAILED", 3),
    place: ("src/date.rs", 41),
    is_sure: true,
    test: ("parse_date_utc", None),
};

const CHECKOUT: Made = Made {
    log: "\
##[group]Run npx playwright test
npx playwright test
##[endgroup]
Running 23 tests using 2 workers
  ok  1 cart.spec.ts:12 adds an item (2.1s)
  ok  2 cart.spec.ts:31 removes an item (1.8s)
##[warning]Retry 1 of 2 for checkout.spec.ts
Timed out waiting for #pay-button
  after 30s, checkout.spec.ts:88
  ok  4 login.spec.ts:9 keeps the session (3.0s)
1 failed, 22 passed (4.2m)
##[error]Process completed with exit code 1.",
    message: ("Timed out waiting for #pay-button", 2),
    place: ("checkout.spec.ts", 88),
    is_sure: false,
    test: ("checkout.spec.ts › pays by card", Some(9)),
};

const ALL_PASSED: &str = "\
##[group]Run cargo test --locked
cargo test --locked
##[endgroup]
   Compiling billing-api v2.14.0
    Finished `test` profile in 40.75s
     Running unittests src/lib.rs
running 48 tests
audit::keeps_every_entry ... ok
export::names_all_columns ... ok
invoice::adds_up_the_lines ... ok
refund::never_exceeds_the_payment ... ok
webhook::is_sent_again_after_a_timeout ... ok
test result: ok. 48 passed; 0 failed; 0 ignored";

const SO_FAR: &str = "\
##[group]Set up job
Image: ubuntu-24.04
##[group]Check out
HEAD is now at 9b27e4d Rename export columns";

pub(super) fn of(run: &Run) -> Failure {
    let has_failed = |job: &&Job| job.state.has_failed();
    let (failed, rest): (Vec<&Job>, Vec<&Job>) = run.known_jobs().iter().partition(has_failed);
    let rest = rest.into_iter().filter(|_| !run.state.has_failed());
    Failure {
        jobs: failed.into_iter().map(failed_job).collect(),
        rest: rest.map(in_short).collect(),
        tests: tests(run),
        is_workflow_broken: false,
        is_running: run.state == RunState::Running,
        missing: None,
    }
}

/// As if two other runs with failed tests had been read before.
fn tests(run: &Run) -> FailedTests {
    let failed = run.known_jobs().iter().filter_map(made);
    let shown = failed.map(|made| {
        let (name, other) = made.test;
        let elsewhere = other.map(|other| FailedIn {
            run: other,
            attempt: 1,
            branch: MAIN.into(),
            at: run.at - SignedDuration::from_hours(24),
        });
        FailedTest {
            name: name.into(),
            elsewhere: elsewhere.into_iter().collect(),
            more: 0,
        }
    });
    FailedTests {
        shown: shown.collect(),
        more: 0,
        compared: 2,
    }
}

fn in_short(job: &Job) -> Job {
    Job {
        steps: Vec::new(),
        ..job.clone()
    }
}

fn failed_job(job: &Job) -> FailedJob {
    let mut steps = job.steps.iter();
    let step = steps.find(|step| step.state == RunState::Failed);
    let log = log(job);
    let finding = made(job).and_then(|made| made.finding(&log));
    let (finding, log) = log.around(finding);
    FailedJob {
        id: job.id,
        name: job.name.clone(),
        step: step.map(|step| FailedStep {
            number: step.number,
            name: step.name.clone(),
        }),
        finding,
        lacks_notes: false,
        log,
    }
}

impl Made {
    fn finding(&self, log: &Log) -> Option<Finding> {
        let (start, count) = self.message;
        let at = log.lines.iter().position(|line| line.text == start)?;
        let text = log.lines.iter().skip(at).take(count);
        let (path, line) = self.place;
        Some(Finding {
            text: text.map(|line| line.text.clone()).collect(),
            place: Some(FilePlace {
                path: path.into(),
                line: Some(line),
            }),
            from: Source::Log(at),
            is_sure: self.is_sure,
        })
    }
}

fn made(job: &Job) -> Option<Made> {
    match job.name.as_str() {
        "unit tests" if job.state.has_failed() => Some(DATES),
        "checkout flow" => Some(CHECKOUT),
        _ => None,
    }
}

/// Only the logs of jobs that failed, still run or test something are made up.
pub(super) fn log(job: &Job) -> Log {
    let of = |text: &str, missing| Log {
        lines: text.lines().map(line).collect(),
        before: Some(0),
        missing,
    };
    match made(job) {
        Some(made) => of(made.log, None),
        None if job.state == RunState::Passed && job.name == "unit tests" => of(ALL_PASSED, None),
        None if job.state == RunState::Running => of(SO_FAR, Some(NoLog::StillRunning)),
        None => Log {
            missing: Some(NoLog::Gone),
            ..Log::default()
        },
    }
}

fn line(text: &str) -> LogLine {
    let marks = [
        ("##[group]", LineKind::Group),
        ("##[endgroup]", LineKind::GroupEnd),
        ("##[warning]", LineKind::Warning),
        ("##[error]", LineKind::Error),
    ];
    let mut marked = marks.into_iter();
    let marked = marked.find_map(|(mark, kind)| Some((kind, text.strip_prefix(mark)?)));
    let (kind, text) = marked.unwrap_or((LineKind::Plain, text));
    LogLine {
        at: None,
        kind,
        text: text.into(),
    }
}
