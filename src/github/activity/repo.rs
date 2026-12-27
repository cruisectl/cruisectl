//! One repo, page by page.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::json;

use super::approvals::{Deployment, Waiting, waiting};
use super::commits::OnMain;
use super::prs::{Basic, MyPr, is_me};
use super::{Asking, note};
use crate::domain::PrId;
use crate::domain::report::{Missing as Lacks, Unread};
use crate::github::error::{Failed, unreadable};
use crate::github::found::Missing;
use crate::github::one::{Gather, Listing, Next};
use crate::github::prs::denied;
use crate::github::workflows::owner_and_name;
use crate::ports::GitHubActivity;

/// Each one comes with all that happened in it, and GitHub has 10 seconds for a page.
const PRS_PER_PAGE: usize = 10;
const MOST_PRS: usize = 100;
/// Of commits, merges and deployments.
const PER_PAGE: usize = 50;
const MOST: usize = 500;
const TOO_MANY: &str = "There are more than cruisectl reads, so the oldest are missing.";
pub(super) const LEFT_OUT: &str = "GitHub left out a part of its answer.";

/// How GitHub takes a time. It knows no parts of a second.
const TIME: &str = "%Y-%m-%dT%H:%M:%SZ";

const DONE_IN_PRS: &str = concat!(
    "query DoneInPrs(
  $owner: String!, $name: String!, $search: String!, $me: String!
  $first: Int!, $after: String
) {
  viewer { id }
  repository(owner: $owner, name: $name) { nameWithOwner }
  prs: search(type: ISSUE_ADVANCED, query: $search, first: $first, after: $after) {
    totalCount: issueCount
    pageInfo { hasNextPage endCursor }
    nodes { ...on PullRequest { ...Basic ...Inside } }
  }
}
",
    super::prs::inside!(),
    super::prs::basic!(),
    super::commits::made!(),
    crate::github::one::said::who!()
);

/// Those that changed last come first, so that nobody has to read all of them.
const DONE_IN_REPO: &str = concat!(
    "query DoneInRepo(
  $owner: String!, $name: String!, $me: ID!, $since: GitTimestamp!, $first: Int!
  $commits: String, $with_commits: Boolean!
  $merged: String, $with_merged: Boolean!
  $deployments: String, $with_deployments: Boolean!
) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef @include(if: $with_commits) { target { ...on Commit {
      commits: history(first: $first, after: $commits, since: $since, author: {id: $me}) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes {
          ...Made
          associatedPullRequests(first: 5) { nodes { number repository { nameWithOwner } } }
        }
      }
    } } }
    merged: pullRequests(
      states: MERGED, first: $first, after: $merged
      orderBy: {field: UPDATED_AT, direction: DESC}
    ) @include(if: $with_merged) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes { ...Basic }
    }
    deployments(
      first: $first, after: $deployments, orderBy: {field: CREATED_AT, direction: DESC}
    ) @include(if: $with_deployments) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes {
        environment createdAt
        statuses(first: 50) { totalCount nodes { state createdAt logUrl } }
      }
    }
  }
}
",
    super::prs::basic!(),
    super::commits::made!(),
    crate::github::one::said::who!()
);

#[derive(Debug, Deserialize)]
struct InPrs {
    viewer: Viewer,
    repository: Option<Named>,
    prs: Option<Listing<MyPr>>,
}

#[derive(Debug, Deserialize)]
struct Viewer {
    id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Named {
    pub name_with_owner: String,
}

#[derive(Debug, Deserialize)]
struct InRepo {
    repository: Option<Others>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Others {
    default_branch_ref: Option<Branch>,
    merged: Option<Listing<Basic>>,
    deployments: Option<Listing<Deployment>>,
}

#[derive(Debug, Deserialize)]
struct Branch {
    target: Option<Target>,
}

#[derive(Debug, Deserialize)]
struct Target {
    commits: Option<Listing<OnMain>>,
}

/// What to ask about next.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Prs,
    Others,
    Over,
}

/// What was read about one repo so far.
pub(super) struct Repo<'a> {
    /// As the settings have it, which is how the rest of cruisectl knows it.
    id: &'a str,
    /// The search doesn't find anything under an earlier name.
    name: String,
    /// The ID of the user, of the kind that only GraphQL has.
    me: Option<String>,
    step: Step,
    prs: Gather<MyPr>,
    commits: Gather<OnMain>,
    merged: Gather<Basic>,
    deployments: Gather<Deployment>,
    unread: Vec<Unread>,
}

impl<'a> Repo<'a> {
    pub fn new(id: &'a str) -> Self {
        Self {
            id,
            name: id.into(),
            me: None,
            step: Step::Prs,
            prs: Gather::default(),
            commits: Gather::default(),
            merged: Gather::default(),
            deployments: Gather::default(),
            unread: Vec::new(),
        }
    }

    pub fn has_answered(&self) -> bool {
        self.me.is_some()
    }

    pub fn is_over(&self) -> bool {
        self.step == Step::Over
    }

    /// The question of now has no answer, and won't be asked again.
    pub fn fail(&mut self, why: &Failed) {
        note(&mut self.unread, Lacks::Something, self.id, why);
        self.step = match self.step {
            Step::Prs if self.has_answered() => Step::Others,
            _ => Step::Over,
        };
    }

    /// Reads one page.
    pub async fn ask(&mut self, asking: &Asking<'_>) -> Result<(), Failed> {
        match self.step {
            Step::Prs => self.ask_for_prs(asking).await,
            Step::Others => self.ask_for_others(asking).await,
            Step::Over => Ok(()),
        }
    }

    async fn ask_for_prs(&mut self, asking: &Asking<'_>) -> Result<(), Failed> {
        let (owner, name) = owner_and_name(&self.name)?;
        let start = asking.time.start.strftime(TIME);
        let search = format!(
            "repo:{} is:pr updated:>={start} (involves:@me OR reviewed-by:@me) sort:created-desc",
            self.name
        );
        let variables = json!({
            "owner": owner,
            "name": name,
            "search": search,
            "me": asking.on.me().name,
            "first": PRS_PER_PAGE,
            "after": cursor(&self.prs),
        });
        let asked = asking.on.ask::<InPrs>(DONE_IN_PRS, variables).await?;
        let (answer, missing) = asked.split();
        let Some(repo) = answer.repository else {
            return Err(refusal(missing.as_ref()));
        };
        if !repo.name_with_owner.eq_ignore_ascii_case(&self.name) {
            // It is asked once more, under the name of today.
            self.name = repo.name_with_owner;
            return Ok(());
        }
        self.me = Some(answer.viewer.id);
        self.note_missing(missing.as_ref(), kinds_in_prs);
        self.prs.add(answer.prs);
        if self.prs.next() == Next::End || self.prs.items.len() >= MOST_PRS {
            self.step = Step::Others;
        }
        Ok(())
    }

    async fn ask_for_others(&mut self, asking: &Asking<'_>) -> Result<(), Failed> {
        let (owner, name) = owner_and_name(&self.name)?;
        let [commits, merged, deployments] = self.others(asking);
        let variables = json!({
            "owner": owner,
            "name": name,
            "me": self.me,
            "since": asking.time.start.strftime(TIME).to_string(),
            "first": PER_PAGE,
            "commits": cursor(&self.commits),
            "with_commits": commits == More::Next,
            "merged": cursor(&self.merged),
            "with_merged": merged == More::Next,
            "deployments": cursor(&self.deployments),
            "with_deployments": deployments == More::Next,
        });
        let asked = asking.on.ask::<InRepo>(DONE_IN_REPO, variables).await?;
        let (answer, missing) = asked.split();
        let Some(answer) = answer.repository else {
            return Err(refusal(missing.as_ref()));
        };
        self.note_missing(missing.as_ref(), kinds_in_repo);
        if commits == More::Next {
            // An empty repo has no branch, and no commits either.
            let target = answer.default_branch_ref.and_then(|branch| branch.target);
            self.commits.add(target.and_then(|target| target.commits));
        }
        if merged == More::Next {
            self.merged.add(answer.merged);
        }
        if deployments == More::Next {
            self.deployments.add(answer.deployments);
        }
        if !self.others(asking).contains(&More::Next) {
            self.step = Step::Over;
        }
        Ok(())
    }

    /// Whether to go on with commits, merges and deployments.
    fn others(&self, asking: &Asking<'_>) -> [More; 3] {
        let start = asking.time.start;
        [
            more(&self.commits, |_| false),
            more(&self.merged, |pr| pr.updated_at < start),
            more(&self.deployments, |deployment| {
                deployment.created_at < start
            }),
        ]
    }

    fn note_missing(&mut self, missing: Option<&Missing>, kinds: fn(&str) -> &'static [Lacks]) {
        match missing {
            None => {}
            Some(Missing::Items) => {
                let why = Failed::Sso { link: None };
                note(&mut self.unread, Lacks::Something, self.id, &why);
            }
            Some(Missing::Denied(all)) => {
                for denied in all {
                    for what in kinds(&denied.path) {
                        note(&mut self.unread, *what, self.id, &denied.why);
                    }
                }
            }
        }
    }

    /// Adds all that was done here. Returns the runs that waited for a yes, which have to be
    /// asked for each by itself.
    pub fn tell(mut self, asking: &Asking<'_>, all: &mut GitHubActivity) -> Vec<Waiting> {
        self.note_ends(asking);
        let is_explained = !self.unread.is_empty();
        let mut unread = std::mem::take(&mut self.unread);
        let id = |number| PrId {
            repo: self.id.into(),
            number,
        };
        // The numbers of those whose commits are all known, or whose merge is.
        let mut known = HashMap::new();
        for pr in &self.prs.items {
            let id = id(pr.basic.number);
            let is_new = known.insert(id.number, pr.has_all_commits()).is_none();
            // A list can shift while its pages are read.
            if is_new {
                pr.tell(asking, id, is_explained, all, &mut unread);
            }
        }
        let is_mine = |pr: &&Basic| is_me(pr.merged_by.as_ref(), asking);
        for pr in self.merged.items.iter().filter(is_mine) {
            if known.insert(pr.number, true).is_none() {
                let id = id(pr.number);
                let merge = pr.merge(asking, &id);
                if merge.is_some() {
                    all.prs.push(pr.active(id, Vec::new()));
                }
                all.facts.items.extend(merge);
            }
        }
        for commit in &self.commits.items {
            let is_part = commit
                .came_with(&self.name)
                .any(|pr| known.get(&pr) == Some(&true));
            if !is_part {
                let item = commit.made.item(asking, self.id);
                all.facts.items.extend(item);
            }
        }
        all.facts.unread.extend(unread);
        waiting(
            self.deployments.items,
            asking,
            self.id,
            &self.name,
            &mut all.facts.unread,
        )
    }

    /// Says where a list wasn't read to its end.
    fn note_ends(&mut self, asking: &Asking<'_>) {
        let [commits, merged, deployments] = self.others(asking);
        let is_explained = !self.unread.is_empty();
        let mut note = |what, why: &str| note(&mut self.unread, what, self.id, why);
        let read = self.prs.items.len();
        if self.prs.next() != Next::End && read >= MOST_PRS {
            let all = self.prs.total;
            let why =
                format!("Of {all} that changed since then, only the newest {read} were read.");
            note(Lacks::PullRequests, &why);
        } else if !self.prs.is_whole() && !is_explained {
            note(Lacks::PullRequests, LEFT_OUT);
        }
        for (what, more) in [
            (Lacks::Commits, commits),
            (Lacks::PullRequests, merged),
            (Lacks::Deployments, deployments),
        ] {
            if more == More::TooMany {
                note(what, TOO_MANY);
            }
        }
    }
}

/// How a list goes on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum More {
    Next,
    TooMany,
    /// There is nothing else, or it is too old.
    Nothing,
}

fn more<T>(list: &Gather<T>, is_old: impl Fn(&T) -> bool) -> More {
    if list.next() == Next::End || list.items.last().is_some_and(is_old) {
        More::Nothing
    } else if list.items.len() >= MOST {
        More::TooMany
    } else {
        More::Next
    }
}

fn cursor<T>(list: &Gather<T>) -> Option<String> {
    match list.next() {
        Next::Page(after) => after,
        Next::End => None,
    }
}

/// Why GitHub doesn't give the repo at all.
fn refusal(missing: Option<&Missing>) -> Failed {
    let why = denied(missing, "repository");
    let why = why.first().map(|denied| denied.why.clone());
    why.unwrap_or_else(unreadable)
}

/// What a part of the answer about pull requests is needed for.
fn kinds_in_prs(path: &str) -> &'static [Lacks] {
    // Such as `prs.nodes.0.reviews.nodes.0`.
    match path.split('.').nth(3) {
        Some("commits") => &[Lacks::Commits],
        Some("reviews") => &[Lacks::Reviews, Lacks::Answers],
        Some("comments") => &[Lacks::Answers],
        _ => &[Lacks::PullRequests],
    }
}

fn kinds_in_repo(path: &str) -> &'static [Lacks] {
    match path.split('.').nth(1) {
        Some("defaultBranchRef") => &[Lacks::Commits],
        Some("merged") => &[Lacks::PullRequests],
        Some("deployments") => &[Lacks::Deployments],
        _ => &[Lacks::Something],
    }
}
