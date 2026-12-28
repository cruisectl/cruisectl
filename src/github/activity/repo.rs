//! One repo, page by page.

use std::collections::{HashMap, VecDeque};

use serde::Deserialize;
use serde_json::json;

use super::approvals::{At, Deployment, Waiting, waiting};
use super::commits::OnMain;
use super::prs::{Basic, MyPr, is_me};
use super::{Asking, is_explained, note};
use crate::domain::PrId;
use crate::domain::report::{Missing as Lacks, Unread};
use crate::github::answer::{Denied, Missing};
use crate::github::error::{Failed, unreadable};
use crate::github::named_issues::CLOSES;
use crate::github::one::{Gather, Listing, Next};
use crate::github::prs::denied;
use crate::github::workflows::owner_and_name;
use crate::ports::GitHubActivity;

/// Each one comes with all that happened in it, and GitHub has 10 seconds for a page.
const PRS_PER_PAGE: usize = 10;
const MOST_PRS: usize = 100;
/// Of commits, merges and deployments.
pub(super) const PER_PAGE: usize = 50;
pub(super) const MOST: usize = 500;
pub(super) const TOO_MANY: &str = "There are more than cruisectl reads, so the oldest are missing.";
pub(super) const LEFT_OUT: &str = "GitHub left out a part of its answer.";

/// How GitHub takes a time. It knows no parts of a second.
pub(super) const TIME: &str = "%Y-%m-%dT%H:%M:%SZ";

const DONE_IN_PRS: &str = concat!(
    "query DoneInPrs(
  $owner: String!, $name: String!, $search: String!, $me: String!
  $first: Int!, $after: String
  $later: String!, $count_later: Boolean!, $closes: Boolean!
) {
  viewer { id }
  repository(owner: $owner, name: $name) { nameWithOwner }
  prs: search(type: ISSUE_ADVANCED, query: $search, first: $first, after: $after) {
    totalCount: issueCount
    pageInfo { hasNextPage endCursor }
    nodes { ...on PullRequest { ...Basic ...Inside } }
  }
  later: search(type: ISSUE_ADVANCED, query: $later, first: 1) @include(if: $count_later) {
    issueCount
  }
}
",
    super::prs::inside!(),
    super::prs::basic!(),
    super::commits::made!(),
    crate::github::one::said::who!()
);

/// The newest deployments come first, so that nobody has to read all of them.
const DONE_IN_REPO: &str = concat!(
    "query DoneInRepo(
  $owner: String!, $name: String!, $me: ID!, $since: GitTimestamp!, $first: Int!
  $commits: String, $with_commits: Boolean!
  $merges: String!, $merged: String, $with_merged: Boolean!
  $deployments: String, $with_deployments: Boolean!, $closes: Boolean!
) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef @include(if: $with_commits) { target { ...on Commit {
      commits: history(first: $first, after: $commits, since: $since, author: {id: $me}) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes {
          ...Made
          parents(first: 1) { totalCount }
          associatedPullRequests(first: 5) { nodes { number repository { nameWithOwner } } }
        }
      }
    } } }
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
  merged: search(
    type: ISSUE_ADVANCED, query: $merges, first: $first, after: $merged
  ) @include(if: $with_merged) {
    totalCount: issueCount
    pageInfo { hasNextPage endCursor }
    nodes { ...on PullRequest { ...Basic } }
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
    later: Option<Count>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Count {
    issue_count: usize,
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
    merged: Option<Listing<Basic>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Others {
    default_branch_ref: Option<Branch>,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Question {
    Prs,
    Others,
}

/// What was read about one repo so far.
pub(super) struct Repo<'a> {
    /// As the settings have it, which is how the rest of cruisectl knows it.
    id: &'a str,
    /// The search doesn't find anything under an earlier name.
    name: String,
    /// The ID of the user, of the kind that only GraphQL has.
    me: Option<String>,
    /// They take turns, so that many pull requests leave time for the rest.
    open: VecDeque<Question>,
    /// Those that were opened by the end of that time.
    prs: Gather<MyPr>,
    /// Those that were opened after it. Their commits can be older. `None` if there are
    /// none, or if nobody asked yet.
    later: Option<Gather<MyPr>>,
    commits: Gather<OnMain>,
    /// An empty repo has none, and no commits either.
    has_branch: bool,
    merged: Gather<Basic>,
    deployments: Gather<Deployment>,
    lacks_deployments: bool,
    unread: Vec<Unread>,
}

/// What is known about a pull request whose commits are on the default branch.
struct Known {
    /// Whether all of its commits were read and belong to somebody.
    has_all: bool,
    /// The commit that its merge made.
    merge: Option<String>,
}

impl<'a> Repo<'a> {
    pub fn new(id: &'a str) -> Self {
        Self {
            id,
            name: id.into(),
            me: None,
            open: [Question::Prs, Question::Others].into(),
            prs: Gather::default(),
            later: None,
            commits: Gather::default(),
            has_branch: true,
            merged: Gather::default(),
            deployments: Gather::default(),
            lacks_deployments: false,
            unread: Vec::new(),
        }
    }

    pub fn has_answered(&self) -> bool {
        self.me.is_some()
    }

    pub fn is_over(&self) -> bool {
        self.open.is_empty()
    }

    /// The question of now has no answer, and won't be asked again.
    pub fn fail(&mut self, why: &Failed) {
        note(&mut self.unread, Lacks::Something, self.id, why);
        self.open.pop_front();
        if !self.has_answered() {
            self.open.clear();
        }
    }

    /// Reads one page.
    pub async fn ask(&mut self, asking: &Asking<'_>) -> Result<(), Failed> {
        let Some(question) = self.open.front().copied() else {
            return Ok(());
        };
        let goes_on = match question {
            Question::Prs => self.ask_for_prs(asking).await?,
            Question::Others => self.ask_for_others(asking).await?,
        };
        // Without an answer yet, it is asked once more under another name.
        if self.has_answered() {
            self.open.pop_front();
            self.open.extend(goes_on.then_some(question));
        }
        Ok(())
    }

    /// Returns whether there is more to ask for.
    async fn ask_for_prs(&mut self, asking: &Asking<'_>) -> Result<bool, Failed> {
        let (owner, name) = owner_and_name(&self.name)?;
        let start = asking.time.start.strftime(TIME);
        let end = asking.time.end.strftime(TIME);
        let all = format!(
            "repo:{} is:pr updated:>={start} (involves:@me OR reviewed-by:@me)",
            self.name
        );
        // Much can have been opened since. What is nearest to that time comes first.
        let by_then = format!("{all} created:<={end} sort:created-desc");
        let later = format!("{all} created:>{end} sort:created-asc");
        let (search, after) = match &self.later {
            Some(list) if self.prs.next() == Next::End => (&later, cursor(list)),
            _ => (&by_then, cursor(&self.prs)),
        };
        let variables = json!({
            "owner": owner,
            "name": name,
            "search": search,
            "me": asking.on.me().name,
            "first": PRS_PER_PAGE.min(MOST_PRS - self.count_prs()),
            "after": after,
            "later": later,
            "count_later": !self.has_answered(),
            "closes": asking.issues,
        });
        let asked = asking.on.ask::<InPrs>(DONE_IN_PRS, variables).await?;
        let (answer, missing) = asked.split();
        let Some(repo) = answer.repository else {
            return Err(refusal(missing.as_ref()));
        };
        if !repo.name_with_owner.eq_ignore_ascii_case(&self.name) {
            // It is asked once more, under the name of today.
            self.name = repo.name_with_owner;
            return Ok(true);
        }
        self.note_missing(missing.as_ref(), kinds_in_prs);
        match &mut self.later {
            Some(list) if self.prs.next() == Next::End => list.add(answer.prs),
            _ => self.prs.add(answer.prs),
        }
        if !self.has_answered() {
            self.me = Some(answer.viewer.id);
            let count = answer.later.map(|later| later.issue_count);
            self.later = (count != Some(0)).then(|| {
                let mut later = Gather::default();
                later.total = count.unwrap_or_default();
                later
            });
        }
        Ok(self.has_more_prs() && self.count_prs() < MOST_PRS)
    }

    fn count_prs(&self) -> usize {
        self.prs.items.len() + self.later.as_ref().map_or(0, |later| later.items.len())
    }

    fn has_more_prs(&self) -> bool {
        let later = self.later.as_ref();
        self.prs.next() != Next::End || later.is_some_and(|later| later.next() != Next::End)
    }

    /// Returns whether there is more to ask for.
    async fn ask_for_others(&mut self, asking: &Asking<'_>) -> Result<bool, Failed> {
        let (owner, name) = owner_and_name(&self.name)?;
        let [commits, merged, deployments] = self.others(asking);
        let start = asking.time.start.strftime(TIME).to_string();
        let end = asking.time.end.strftime(TIME);
        let merges = format!(
            "repo:{} is:pr is:merged merged:{start}..{end} sort:created-desc",
            self.name
        );
        let variables = json!({
            "owner": owner,
            "name": name,
            "me": self.me,
            "since": start,
            "first": PER_PAGE,
            "commits": cursor(&self.commits),
            "with_commits": commits == More::Next,
            "merges": merges,
            "merged": cursor(&self.merged),
            "with_merged": merged == More::Next,
            "deployments": cursor(&self.deployments),
            "with_deployments": deployments == More::Next,
            "closes": asking.issues,
        });
        let asked = asking.on.ask::<InRepo>(DONE_IN_REPO, variables).await?;
        let (answer, missing) = asked.split();
        let Some(repo) = answer.repository else {
            return Err(refusal(missing.as_ref()));
        };
        self.note_missing(missing.as_ref(), kinds_in_repo);
        if commits == More::Next {
            match repo.default_branch_ref {
                Some(branch) => {
                    let target = branch.target;
                    self.commits.add(target.and_then(|target| target.commits));
                }
                None => self.has_branch = false,
            }
        }
        if merged == More::Next {
            self.merged.add(answer.merged);
        }
        if deployments == More::Next {
            let page = repo.deployments;
            // The list can stop before its end, so its number says nothing then.
            let mut nodes = page.iter().flat_map(|page| &page.nodes);
            self.lacks_deployments |= nodes.any(Option::is_none);
            self.deployments.add(page);
        }
        Ok(self.others(asking).contains(&More::Next))
    }

    /// Whether to go on with commits, merges and deployments.
    fn others(&self, asking: &Asking<'_>) -> [More; 3] {
        let start = asking.time.start;
        let commits = more(&self.commits, |_| false);
        [
            if self.has_branch {
                commits
            } else {
                More::Nothing
            },
            more(&self.merged, |_| false),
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
                // What a pull request closes says nothing about what was done.
                let is_issue = |denied: &&Denied| denied.path.contains(CLOSES);
                for denied in all.iter().filter(|denied| !is_issue(denied)) {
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
        let of_repo = std::mem::take(&mut self.unread);
        let mut unread = of_repo.clone();
        let id = |number| PrId {
            repo: self.id.into(),
            number,
        };
        let mut known = HashMap::new();
        let later = self.later.iter().flat_map(|later| &later.items);
        for pr in self.prs.items.iter().chain(later) {
            let id = id(pr.basic.number);
            // A list can shift while its pages are read.
            if known.contains_key(&id.number) {
                continue;
            }
            let about = Known {
                has_all: pr.has_all_commits(),
                merge: pr.basic.merge_commit(),
            };
            known.insert(id.number, about);
            pr.tell(asking, id, &of_repo, all, &mut unread);
        }
        let is_mine = |pr: &&Basic| is_me(pr.merged_by.as_ref(), asking);
        for pr in self.merged.items.iter().filter(is_mine) {
            if known.contains_key(&pr.number) {
                continue;
            }
            let id = id(pr.number);
            let merge = pr.merge(asking, &id);
            if merge.is_some() {
                all.prs.push(pr.active(asking, id, Vec::new()));
            }
            all.facts.items.extend(merge);
            // Nobody read its commits, and some can be of the user.
            let about = Known {
                has_all: false,
                merge: pr.merge_commit(),
            };
            known.insert(pr.number, about);
        }
        for commit in &self.commits.items {
            let is_told = commit.came_with(&self.name).any(|pr| {
                let is_told = |pr: &Known| pr.has_all || commit.is_merge(pr.merge.as_deref());
                known.get(&pr).is_some_and(is_told)
            });
            if !is_told && is_me(commit.made.user(), asking) {
                let item = commit.made.item(asking, self.id);
                all.facts.items.extend(item);
            }
        }
        let is_explained = is_explained(Lacks::Deployments, &of_repo);
        let place = At {
            repo: self.id,
            name: &self.name,
        };
        let deployments = self.deployments.items;
        let waiting = waiting(deployments, asking, &place, is_explained, &mut unread);
        all.facts.unread.extend(unread);
        waiting
    }

    /// Says where a list wasn't read to its end.
    fn note_ends(&mut self, asking: &Asking<'_>) {
        let [commits, merged, deployments] = self.others(asking);
        let start = asking.time.start;
        if self.count_prs() >= MOST_PRS && self.has_more_prs() {
            let all = self.prs.total + self.later.as_ref().map_or(0, |later| later.total);
            let why = format!(
                "Of {all} pull requests that changed since the first day of the report, only {} \
                 were read.",
                self.count_prs()
            );
            note(&mut self.unread, Lacks::PullRequests, self.id, &why);
        }
        let lacks_prs = self.prs.lacks_some()
            || self.later.as_ref().is_some_and(Gather::lacks_some)
            || self.merged.lacks_some();
        // One that ends although it has more, and not because the rest is too old.
        let last = self.deployments.items.last();
        let ends_early = self.deployments.next() == Next::End
            && self.deployments.lacks_some()
            && last.is_none_or(|last| last.created_at >= start);
        for (what, more, lacks) in [
            (Lacks::Commits, commits, self.commits.lacks_some()),
            (Lacks::PullRequests, merged, lacks_prs),
            (
                Lacks::Deployments,
                deployments,
                self.lacks_deployments || ends_early,
            ),
        ] {
            let why = if more == More::TooMany {
                TOO_MANY
            } else if lacks && !is_explained(what, &self.unread) {
                LEFT_OUT
            } else {
                continue;
            };
            note(&mut self.unread, what, self.id, why);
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

pub(super) fn cursor<T>(list: &Gather<T>) -> Option<String> {
    match list.next() {
        Next::Page(after) => after,
        Next::End => None,
    }
}

/// Why GitHub doesn't give the repo at all.
pub(super) fn refusal(missing: Option<&Missing>) -> Failed {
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
    let path = path.strip_prefix("repository.").unwrap_or(path);
    match path.split('.').next() {
        Some("defaultBranchRef") => &[Lacks::Commits],
        Some("merged") => &[Lacks::PullRequests],
        Some("deployments") => &[Lacks::Deployments],
        _ => &[Lacks::Something],
    }
}
