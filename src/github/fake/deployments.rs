//! A made-up run that waits before it goes on.

use serde_json::{Value, json};

use super::{Data, Reply};

pub(crate) const RUN: &str = "/repos/shop/pay/actions/runs/9";
pub(crate) const PENDING: &str = "/repos/shop/pay/actions/runs/9/pending_deployments";
pub(crate) const APPROVALS: &str = "/repos/shop/pay/actions/runs/9/approvals";

/// The run 9, in its second attempt. Alex started it first, and then Lena.
pub(crate) fn run() -> Value {
    json!({
        "id": 9,
        "run_attempt": 2,
        "status": "waiting",
        "conclusion": null,
        "head_sha": "a1b2c3d4e5",
        "head_commit": {"id": "a1b2c3d4e5", "message": "Add card form\n\nWith a test."},
        "actor": {"id": 101, "login": "alex"},
        "triggering_actor": {"id": 102, "login": "lena"},
    })
}

pub(crate) fn user(login: &str) -> Value {
    json!({"type": "User", "reviewer": {"id": 1, "login": login, "type": "User"}})
}

pub(crate) fn team(name: &str) -> Value {
    json!({"type": "Team", "reviewer": {"id": 2, "name": name, "slug": "a-team"}})
}

/// An environment that the run waits for, and whether the user may approve it.
pub(crate) fn waiting(id: u64, name: &str, may_approve: bool, reviewers: &[Value]) -> Value {
    json!({
        "environment": {"id": id, "name": name, "node_id": "EN_1"},
        "wait_timer": 0,
        "wait_timer_started_at": null,
        "current_user_can_approve": may_approve,
        "reviewers": reviewers,
    })
}

/// What this person said about the environments with these IDs.
pub(crate) fn answer(by: u64, state: &str, comment: &str, environments: &[u64]) -> Value {
    let environment = |id: &u64| json!({"id": id, "name": format!("environment-{id}")});
    let environments: Vec<Value> = environments.iter().map(environment).collect();
    json!({
        "state": state,
        "comment": comment,
        "user": {"id": by, "login": format!("user-{by}")},
        "environments": environments,
    })
}

/// A deployment to an environment, and all the states it has had, the newest first. The
/// first of them came with the deployment, and each of the others an hour later.
pub(crate) fn deployed(commit: &str, day: u32, states: &[&str]) -> Value {
    let hours = (10..10 + states.len()).rev();
    let state = |(state, hour): (&&str, usize)| json!({"state": state, "createdAt": format!("2026-12-{day:02}T{hour}:00:00Z")});
    let states: Vec<Value> = states.iter().zip(hours).map(state).collect();
    json!({
        "commitOid": commit,
        "createdAt": format!("2026-12-{day:02}T10:00:00Z"),
        "statuses": {"pageInfo": {"hasNextPage": false}, "nodes": states},
    })
}

/// How a commit differs from another one, with the oldest commit first.
pub(crate) fn compared(behind: usize, commits: &[Value]) -> Value {
    json!({
        "status": "diverged",
        "ahead_by": commits.len(),
        "behind_by": behind,
        "total_commits": commits.len(),
        "commits": commits,
    })
}

pub(crate) fn commit(sha: &str, message: &str, login: Option<&str>) -> Value {
    json!({
        "sha": sha,
        "commit": {"message": message, "author": {"name": "Alex Weber"}},
        "author": login.map(|login| json!({"id": 1, "login": login})),
    })
}

impl Data {
    /// The deployments to every environment, the newest first.
    pub(crate) fn deployed(self, deployments: &[Value]) -> Self {
        let list = json!({"repository": {"deployments": {
            "pageInfo": {"hasNextPage": false},
            "nodes": deployments,
        }}});
        self.query("Deployed", Reply::graph(&list, &[]))
    }

    /// The run as it is now, and what it waits for.
    pub(crate) fn waits(self, run: Value, waiting: &[Value]) -> Self {
        self.page(RUN, run).page(PENDING, json!(waiting))
    }
}
