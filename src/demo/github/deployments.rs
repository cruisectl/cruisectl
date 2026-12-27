//! What a run waits for.

use jiff::ToSpan;

use crate::domain::{Deployment, Deployments, NewCommit, NewThere, Run, RunState, Sha, Shipped};

const PRODUCTION: u64 = 7;
const TITLE: &str = "Release 2.14.0";
const RELEASED_BY: &str = "lena";
/// What went to production the last time.
const DEPLOYED: &str = "91c4e07b3da852f6e0174bd98a26fc35d7104e6b";
const EARLIER: [(&str, &str, &str); 2] = [
    (
        "6be0d13f27a94c85be3106d7f94a20c8e15b73d2",
        "Retry failed exports once",
        "jonas",
    ),
    (
        "c07f5a48e91d36b2740ac8e5d13f96b0842e7c1d",
        "Show the currency in the invoice list",
        "alex",
    ),
];

pub(super) fn of(run: &Run) -> Deployments {
    let production = Deployment {
        environment: PRODUCTION,
        name: "production".into(),
        may_approve: Some(true),
        reviewers: vec!["alex".into(), "jonas".into()],
        wait_minutes: 0,
        new_there: Some(NewThere::Since(new_since_last_time(run))),
    };
    let is_waiting = run.state == RunState::WaitingForApproval;
    Deployments {
        attempt: run.attempt,
        head: run.head.clone(),
        title: TITLE.into(),
        started_by: Some(RELEASED_BY.into()),
        is_mine: false,
        waiting: is_waiting.then_some(production).into_iter().collect(),
    }
}

fn new_since_last_time(run: &Run) -> Shipped {
    let commit = |(sha, title, author): (&str, &str, &str)| NewCommit {
        sha: Sha(sha.into()),
        title: title.into(),
        author: Some(author.into()),
    };
    let release = commit((&run.head.0, TITLE, RELEASED_BY));
    let commits: Vec<NewCommit> = [release].into_iter().chain(EARLIER.map(commit)).collect();
    Shipped {
        from: Sha(DEPLOYED.into()),
        at: run.at - 72.hours(),
        doubt: None,
        ahead: commits.len(),
        behind: 0,
        commits,
    }
}
