//! What a deployment would bring to its environment, compared with the last one there
//! that worked.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use crate::domain::{Deployment, NewCommit, NewThere, Sha, Shipped};
use crate::github::error::Failed;
use crate::github::found::Found;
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
const NONE_WORKED: &str = "GitHub names no deployment that surely worked among the newest ones.";
const TOO_MANY: &str = "The run waits for too many environments to look at all of them.";
const NOT_COMPARED: &str = "GitHub can't compare it with the commit that is there now.";

/// GitHub adds a state each time, and calls a deployment inactive once another one took
/// its place. So one of all its states says whether it worked.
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
        statuses(first: 20) { pageInfo { hasNextPage } nodes { state } }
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
struct RawStatus {
    state: String,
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
        "first": 30,
    });
    let read = on.ask::<Answer<WithDeployments>>(DEPLOYED, variables);
    let list = whole(read.await?)?.repository.deployments;
    let Some(last) = last_that_worked(list)? else {
        return Ok(NewThere::First);
    };
    let from = Sha(last.commit_oid);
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
        at: last.created_at,
        ahead: new.ahead,
        behind: new.behind,
        commits: new.commits.clone(),
    }))
}

/// `None` if there is surely none. An error means that a newer one, or any at all, could
/// have worked.
fn last_that_worked(list: List<RawDeployment>) -> Result<Option<RawDeployment>, Failed> {
    let unclear = || Err(Failed::Refused(NONE_WORKED.into()));
    for deployment in list.nodes {
        let Some(deployment) = deployment else {
            return unclear();
        };
        let states = &deployment.statuses;
        let mut known = states.nodes.iter().flatten();
        if known.any(|status| status.state == "SUCCESS") {
            return Ok(Some(deployment));
        }
        if states.page_info.has_next_page || states.nodes.iter().any(Option::is_none) {
            return unclear();
        }
    }
    if list.page_info.has_next_page {
        return unclear();
    }
    Ok(None)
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
) -> Result<Arc<Found<RawComparison>>, Failed> {
    let (size, number) = (PAGE.to_string(), number.to_string());
    let query = [("per_page", &size[..]), ("page", &number)];
    match on.get::<RawComparison>(at, &query).await {
        Err(Failed::NotFound) => Err(Failed::Refused(NOT_COMPARED.into())),
        read => Ok(read?.into_inner()),
    }
}

/// A page is always a part, and the counts tell of how much.
fn value(found: &Found<RawComparison>) -> &RawComparison {
    let (Found::Whole(value) | Found::Part(value, _)) = found;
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
