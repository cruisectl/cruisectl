//! What a deployment would bring to its environment, compared with the last one there
//! that worked.

use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use crate::domain::{Deployment, NewCommit, NewThere, Sha, Shipped, Unsure};
use crate::github::answer::GitHubAnswer;
use crate::github::error::Failed;
use crate::github::log_text::tidy;
use crate::github::prs::Answer;
use crate::github::reader::Reader;
use crate::github::workflows::{owner_and_name, whole};

#[cfg(test)]
mod tests;

/// So many environments are compared. Each costs up to four requests.
const MOST: usize = 5;
/// The approval doesn't wait longer for it.
const LIMIT: Duration = Duration::from_secs(10);
/// So many commits are named, as many as GitHub has on a page.
const PAGE: usize = 100;
const NONE_WORKED: &str = "GitHub doesn't say which deployment there worked last.";
const TOO_MANY: &str = "The run waits for too many environments to look at all of them.";
const NOT_COMPARED: &str = "GitHub can't compare it with the commit that is there now.";

/// So many of the newest deployments are read.
const NEWEST: usize = 100;
/// After this time GitHub ends a run, also one that still waits for an approval. Other
/// tools may never say how a deployment of theirs ended.
const LONGEST_RUN: SignedDuration = SignedDuration::from_hours(35 * 24);

/// GitHub adds a state each time, and calls a deployment inactive once another one took
/// its place. So one of all its states says whether it worked. The deployment itself is
/// made when its run begins to wait, so only the state says when it went out.
const DEPLOYED: &str = "query Deployed(
  $owner: String!, $name: String!, $environment: String!, $first: Int!
) {
  repository(owner: $owner, name: $name) {
    deployments(
      environments: [$environment], first: $first,
      orderBy: {field: CREATED_AT, direction: DESC}
    ) {
      pageInfo { hasNextPage }
      nodes {
        commitOid createdAt
        statuses(first: 50) { pageInfo { hasNextPage } nodes { state createdAt } }
      }
    }
  }
}";

#[derive(Deserialize)]
struct WithDeployments {
    deployments: List<RawDeployment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct List<T> {
    page_info: PageInfo,
    nodes: Vec<Option<T>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDeployment {
    commit_oid: String,
    created_at: Timestamp,
    statuses: List<RawStatus>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawStatus {
    state: String,
    created_at: Timestamp,
}

/// A deployment with all of its states.
struct Known {
    commit: Sha,
    states: Vec<RawStatus>,
}

/// The one that went out last.
struct Last {
    commit: Sha,
    at: Timestamp,
    doubt: Option<Unsure>,
}

#[derive(Deserialize)]
struct RawComparison {
    ahead_by: usize,
    behind_by: usize,
    total_commits: usize,
    /// The oldest first.
    commits: Vec<RawCommit>,
}

#[derive(Deserialize)]
struct RawCommit {
    sha: String,
    commit: RawText,
    author: Option<RawAuthor>,
}

#[derive(Deserialize)]
struct RawText {
    message: String,
    author: Option<RawName>,
}

#[derive(Deserialize)]
struct RawAuthor {
    login: Option<String>,
}

#[derive(Deserialize)]
struct RawName {
    name: Option<String>,
}

/// Two commits never differ in another way than before, so this is kept.
struct Difference {
    ahead: usize,
    behind: usize,
    commits: Vec<NewCommit>,
}

/// Says for each environment what the commit would change there. The user can decide
/// without it, so whatever goes wrong here is only told, and nobody waits long.
pub async fn add(on: &Reader, repo: &str, head: &Sha, waiting: &mut [Deployment], end: Instant) {
    let end = end.min(Instant::now() + LIMIT);
    let on = on.until(end);
    for (index, deployment) in waiting.iter_mut().enumerate() {
        let new = if index < MOST {
            read(&on, repo, head, &deployment.name).await
        } else {
            Err(Failed::Refused(TOO_MANY.into()))
        };
        let unknown = |why: Failed| NewThere::Unknown(why.to_string());
        deployment.new_there = Some(new.unwrap_or_else(unknown));
    }
}

async fn read(on: &Reader, repo: &str, head: &Sha, environment: &str) -> Result<NewThere, Failed> {
    let (owner, name) = owner_and_name(repo)?;
    let variables = json!({
        "owner": owner,
        "name": name,
        "environment": environment,
        "first": NEWEST,
    });
    let read = on.ask::<Answer<WithDeployments>>(DEPLOYED, variables);
    let list = whole(read.await?)?.repository.deployments;
    let Some(last) = last_that_worked(list)? else {
        return Ok(NewThere::First);
    };
    let from = last.commit;
    let new = if from == *head {
        Arc::new(Difference {
            ahead: 0,
            behind: 0,
            commits: Vec::new(),
        })
    } else {
        difference(on, [owner, name], &from, head).await?
    };
    Ok(NewThere::Since(Shipped {
        from,
        at: last.at,
        doubt: last.doubt,
        ahead: new.ahead,
        behind: new.behind,
        commits: new.commits.clone(),
    }))
}

impl Known {
    /// An error means that something about it is missing.
    fn new(raw: Option<RawDeployment>) -> Result<Self, Failed> {
        let states = raw.and_then(|raw| {
            let is_whole = !raw.statuses.page_info.has_next_page;
            let states: Option<Vec<_>> = raw.statuses.nodes.into_iter().collect();
            let commit = Sha(raw.commit_oid);
            Some(Self {
                commit,
                states: states.filter(|_| is_whole)?,
            })
        });
        states.ok_or_else(unclear)
    }

    /// When it last had one of these states.
    fn last(&self, wanted: &[&str]) -> Option<Timestamp> {
        let states = self.states.iter();
        let states = states.filter(|status| wanted.contains(&&status.state[..]));
        states.map(|status| status.created_at).max()
    }

    /// Whether it can have changed something after this time, and hasn't ended.
    fn is_running(&self, at: Timestamp) -> bool {
        let ended = self.last(&["SUCCESS", "FAILURE", "ERROR", "INACTIVE"]);
        let began = self.last(&["IN_PROGRESS"]);
        let began = began.filter(|began| ended < Some(*began));
        began.is_some_and(|began| at.duration_since(began) < LONGEST_RUN)
    }

    /// Whether it was taken down after it worked at this time, or lost its place. Both can
    /// have the same second.
    fn is_gone(&self, at: Timestamp) -> bool {
        self.last(&["INACTIVE"]) >= Some(at)
    }

    /// Whether it failed after this time. One that was rejected never began.
    fn failed_after(&self, at: Timestamp) -> bool {
        let has_begun = self.last(&["WAITING"]).is_none() || self.last(&["IN_PROGRESS"]).is_some();
        has_begun && self.last(&["FAILURE", "ERROR"]) > Some(at)
    }
}

fn unclear() -> Failed {
    Failed::Refused(NONE_WORKED.into())
}

/// `None` if there is surely none. An error means that one could have worked of which
/// nobody knows.
fn last_that_worked(list: List<RawDeployment>) -> Result<Option<Last>, Failed> {
    let is_cut = list.page_info.has_next_page;
    let count = list.nodes.len();
    let oldest = list.nodes.iter().flatten().map(|raw| raw.created_at).min();
    let known = list.nodes.into_iter().map(Known::new);
    let known = known.collect::<Result<Vec<_>, _>>()?;
    let worked = known.iter();
    let worked = worked.filter_map(|its| Some((its.last(&["SUCCESS"])?, its)));
    // The newest one is first in the list, and the last of equals counts.
    let last = worked
        .rev()
        .max_by_key(|(at, its)| (*at, !its.is_gone(*at)));
    let Some((at, last)) = last else {
        return if is_cut { Err(unclear()) } else { Ok(None) };
    };
    let can_be_later = |oldest: Timestamp| at.duration_since(oldest) < LONGEST_RUN;
    let doubt = if known.iter().any(|its| its.is_running(at)) {
        Some(Unsure::Running)
    } else if known.iter().any(|its| its.failed_after(at)) {
        Some(Unsure::Failed)
    } else if last.is_gone(at) {
        Some(Unsure::Ended)
    } else if is_cut && oldest.is_some_and(can_be_later) {
        Some(Unsure::Unread(count))
    } else {
        None
    };
    Ok(Some(Last {
        commit: last.commit.clone(),
        at,
        doubt,
    }))
}

async fn difference(
    on: &Reader,
    [owner, name]: [&str; 2],
    from: &Sha,
    head: &Sha,
) -> Result<Arc<Difference>, Failed> {
    let range = format!("{}...{}", from.0, head.0);
    let at = ["repos", owner, name, "compare", &range];
    if let Some(known) = on.kept::<Difference>(&at, "") {
        return Ok(known);
    }
    let first = page(on, &at, 1).await?;
    let first = value(&first);
    let (ahead, behind) = (first.ahead_by, first.behind_by);
    let mut commits: Vec<NewCommit> = Vec::new();
    // The first page has the oldest ones, and the last one isn't always full.
    let last = first.total_commits.div_ceil(PAGE);
    if last <= 1 {
        commits.extend(first.commits.iter().rev().map(new_commit));
    } else {
        for number in [last, last - 1] {
            let page = page(on, &at, number).await?;
            commits.extend(value(&page).commits.iter().rev().map(new_commit));
        }
        commits.truncate(PAGE);
    }
    let texts = commits.iter().map(|commit| commit.title.len());
    let size = texts.sum::<usize>() + commits.len() * size_of::<NewCommit>();
    let read = Arc::new(Difference {
        ahead,
        behind,
        commits,
    });
    on.keep(&at, "", read.clone(), size);
    Ok(read)
}

async fn page(
    on: &Reader,
    at: &[&str],
    number: usize,
) -> Result<Arc<GitHubAnswer<RawComparison>>, Failed> {
    let (size, number) = (PAGE.to_string(), number.to_string());
    let query = [("per_page", &size[..]), ("page", &number)];
    match on.get::<RawComparison>(at, &query).await {
        Err(Failed::NotFound) => Err(Failed::Refused(NOT_COMPARED.into())),
        read => Ok(read?.into_inner()),
    }
}

/// A page is always a part, and the counts tell of how much.
fn value(found: &GitHubAnswer<RawComparison>) -> &RawComparison {
    let (GitHubAnswer::Whole(value) | GitHubAnswer::Part(value, _)) = found;
    value
}

fn new_commit(raw: &RawCommit) -> NewCommit {
    let login = raw.author.as_ref().and_then(|author| author.login.as_ref());
    let name = raw.commit.author.as_ref();
    let name = name.and_then(|author| author.name.as_ref());
    NewCommit {
        sha: Sha(tidy(&raw.sha)),
        title: tidy(raw.commit.message.lines().next().unwrap_or_default()),
        author: login.or(name).map(|author| tidy(author)),
    }
}
