//! Deployments that the user approved.
//!
//! GitHub says who approved something, but not when. So this looks for deployments that
//! waited during that time, and nobody gets to see a day that is only a guess.

use jiff::Timestamp;
use serde::Deserialize;
use tokio::time::Instant;

use super::repo::LEFT_OUT;
use super::{Asking, ends_all, note};
use crate::clean::clean;
use crate::domain::report::{Done, Missing, Unread};
use crate::github::error::Failed;
use crate::github::found::Found;
use crate::github::prs::Part;
use crate::github::workflows::owner_and_name;
use crate::ports::GitHubActivity;

/// Of each repo. Every one is a question of its own.
const MOST_RUNS: usize = 20;
const RUNS: &str = "/actions/runs/";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Deployment {
    environment: Option<String>,
    pub created_at: Timestamp,
    statuses: Option<Part<Status>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    state: String,
    created_at: Timestamp,
    /// It leads to a job of the run.
    log_url: Option<String>,
}

impl Deployment {
    /// Whether somebody can have said yes in this time.
    fn has_waited(&self, asking: &Asking<'_>) -> bool {
        let statuses = || self.statuses.iter().flat_map(|x| x.nodes.iter().flatten());
        let is_waiting = |status: &&Status| status.state == "WAITING";
        statuses().filter(is_waiting).any(|waiting| {
            let others = statuses().filter(|status| !is_waiting(status));
            let ends = others.map(|status| status.created_at);
            let end = ends.filter(|at| *at >= waiting.created_at).min();
            let is_after = end.is_some_and(|end| end >= asking.time.start);
            is_after && waiting.created_at < asking.time.end
        })
    }

    /// The number of its run, and where people see it.
    fn run(&self) -> Option<(u64, String)> {
        let mut statuses = self.statuses.iter().flat_map(|x| x.nodes.iter().flatten());
        statuses.find_map(|status| {
            let (repo, rest) = status.log_url.as_ref()?.split_once(RUNS)?;
            let run = rest.split('/').next()?.parse().ok()?;
            Some((run, format!("{repo}{RUNS}{run}")))
        })
    }
}

/// A run that waited for a yes.
pub(super) struct Waiting {
    /// As the settings have it.
    repo: String,
    /// As GitHub has it today.
    name: String,
    run: u64,
    link: String,
    environments: Vec<String>,
}

pub(super) fn waiting(
    deployments: Vec<Deployment>,
    asking: &Asking<'_>,
    repo: &str,
    name: &str,
    unread: &mut Vec<Unread>,
) -> Vec<Waiting> {
    let mut all: Vec<Waiting> = Vec::new();
    for deployment in deployments {
        if !deployment.has_waited(asking) {
            continue;
        }
        let run = deployment.run();
        let environment = clean(&deployment.environment.unwrap_or_default());
        let Some((run, link)) = run else {
            let why =
                format!("GitHub doesn't say which run a deployment to {environment} belongs to.");
            note(unread, Missing::Deployments, repo, &why);
            continue;
        };
        match all.iter_mut().find(|known| known.run == run) {
            Some(known) => known.environments.push(environment),
            None => all.push(Waiting {
                repo: repo.into(),
                name: name.into(),
                run,
                link,
                environments: vec![environment],
            }),
        }
    }
    if all.len() > MOST_RUNS {
        let why = format!(
            "Of {} runs that waited for a yes, only {MOST_RUNS} were read.",
            all.len()
        );
        note(unread, Missing::Deployments, repo, &why);
        all.truncate(MOST_RUNS);
    }
    all
}

#[derive(Debug, Deserialize)]
struct Approval {
    state: String,
    user: Option<User>,
    environments: Vec<Environment>,
}

#[derive(Debug, Deserialize)]
struct User {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct Environment {
    name: String,
}

pub(super) async fn read(
    asking: &Asking<'_>,
    end: Instant,
    runs: Vec<Waiting>,
    all: &mut GitHubActivity,
) -> Result<(), Failed> {
    let mut stopped: Option<Failed> = None;
    for run in runs {
        let read = match &stopped {
            Some(why) => Err(why.clone()),
            None => one(asking, &run, all).await,
        };
        let Err(why) = read else {
            continue;
        };
        if matches!(why, Failed::Login(_)) {
            return Err(why);
        }
        note(&mut all.facts.unread, Missing::Deployments, &run.repo, &why);
        if ends_all(&why, end) {
            stopped = Some(why);
        }
    }
    Ok(())
}

async fn one(
    asking: &Asking<'_>,
    waiting: &Waiting,
    all: &mut GitHubActivity,
) -> Result<(), Failed> {
    let (owner, name) = owner_and_name(&waiting.name)?;
    let run = waiting.run.to_string();
    let at = ["repos", owner, name, "actions", "runs", &run, "approvals"];
    let answer = asking.on.get::<Vec<Approval>>(&at, &[]).await?.into_inner();
    let approvals = match &*answer {
        Found::Whole(approvals) => approvals,
        Found::Part(approvals, _) => {
            let unread = &mut all.facts.unread;
            note(unread, Missing::Deployments, &waiting.repo, LEFT_OUT);
            approvals
        }
    };
    for approval in approvals {
        let by = approval.user.as_ref().map(|user| user.id.to_string());
        if approval.state != "approved" || by.as_deref() != Some(&asking.on.me().id) {
            continue;
        }
        // The same run can have waited for another one on another day.
        let has_waited = |name: &String| {
            let mut known = waiting.environments.iter();
            known.any(|known| known.to_lowercase() == name.to_lowercase())
        };
        let names = approval.environments.iter().map(|one| clean(&one.name));
        let environments: Vec<String> = names.filter(has_waited).collect();
        if environments.is_empty() {
            continue;
        }
        let done = Done::Deployed {
            repo: waiting.repo.clone(),
            run: waiting.run,
            environments,
        };
        let item = asking.item(None, done, waiting.link.clone());
        all.facts.items.extend(item);
    }
    Ok(())
}
