//! The issues of all repos, as the board shows them.
//!
//! The engine asks every few seconds, and what is due is decided here.

use std::collections::HashMap;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::look::{
    Gaps, Look, NEARLY_USED_UP, about, as_they_were, in_time, may_work_later, pause,
};
use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use super::{reason, refused};
use crate::clean::clean;
use crate::domain::{IssueId, IssueParts, Person, Readiness, Story, StoryKey};
use crate::github::answer::Missing;
use crate::github::budget::{Api, Pace};
use crate::github::error::Failed;
use crate::github::prs::{Account, Answer, PageInfo, denied, person};
use crate::github::reader::Reader;
use crate::github::repos::concerns_all;
use crate::ports::{Ask, Fetched, JiraData, Part};

/// GitHub has 10 seconds for each page.
const PER_PAGE: usize = 50;
/// Of each repo. A public one can have thousands.
const MOST_OPEN: usize = 500;
const MOST_CLOSED: usize = 200;
/// How long a closed issue stays on the board.
pub(super) const SHOWN_AFTER_CLOSE: SignedDuration = SignedDuration::from_hours(14 * 24);
/// All issues are in one list, since there are no sprints.
const ALL: Part = Part::Stories(None);
/// No further repo starts after this time, so that what is there gets shown. The others
/// come in the next round.
const ROUND: Duration = Duration::from_secs(15);
const NO_OWNER: &str = "The settings need it with its owner, such as shop/pay.";
const NO_REPO: &str = "The settings name no repo whose issues to show.";
pub(super) const SWITCHED_OFF: &str = "Issues are switched off. Switch them on in the settings of the repo \
                            on GitHub.";
/// What a card shows of an issue.
macro_rules! issue {
    () => {
        "id number title createdAt updatedAt closedAt
        state stateReason
        issueType { name }
        parent { number repository { nameWithOwner } }
        assignedActors(first: 10) { nodes {
          __typename
          ...on User { databaseId login }
          ...on Bot { databaseId login }
          ...on Mannequin { databaseId login }
          ...on Organization { databaseId login }
        } }
        labels(first: 100) { nodes { name } }
        milestone { title }
        "
    };
}
pub(super) use issue;

/// In this order, an issue that changes meanwhile doesn't jump to another page.
macro_rules! issues {
    ($of_repo:expr, $of_issue:expr) => {
        concat!(
            "query Issues(
  $owner: String!, $name: String!, $first: Int!, $after: String
  $states: [IssueState!], $since: DateTime
) {
  repository(owner: $owner, name: $name) {
    nameWithOwner
    hasIssuesEnabled
    ",
            $of_repo,
            "
    issues(
      states: $states, filterBy: {since: $since}, first: $first, after: $after,
      orderBy: {field: CREATED_AT, direction: DESC}
    ) {
      pageInfo { hasNextPage endCursor }
      nodes {
        ",
            $crate::github::issues::list::issue!(),
            $of_issue,
            "
      }
    }
  }
}"
        )
    };
}

const ISSUES: [&str; 2] = with_and_without_preview!(issues);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WithList {
    name_with_owner: String,
    has_issues_enabled: bool,
    planning_statuses: Option<Nodes<Planning>>,
    issues: List,
}

#[derive(Debug, Deserialize)]
pub(super) struct Nodes<T> {
    pub nodes: Vec<Option<T>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    page_info: PageInfo,
    nodes: Vec<Option<Node>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Node {
    pub id: String,
    pub number: u64,
    title: String,
    created_at: Timestamp,
    pub updated_at: Timestamp,
    pub closed_at: Option<Timestamp>,
    pub state: String,
    state_reason: Option<String>,
    issue_type: Option<Kind>,
    parent: Option<Named>,
    assigned_actors: Nodes<Account>,
    /// GitHub allows 100.
    labels: Option<Nodes<Kind>>,
    milestone: Option<Milestone>,
    pub status: Option<Planning>,
}

impl Node {
    /// Whether GitHub left out a label or somebody it's assigned to, with a reason or
    /// without one.
    pub fn lacks_parts(&self) -> bool {
        let labels = self.labels.as_ref().map(|labels| &labels.nodes);
        self.assigned_actors.nodes.iter().any(Option::is_none)
            || labels.is_none_or(|labels| labels.iter().any(Option::is_none))
    }
}

/// The type of an issue, or a label.
#[derive(Debug, Deserialize)]
struct Kind {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Milestone {
    title: String,
}

/// An issue as others name it.
#[derive(Debug, Deserialize)]
pub(super) struct Named {
    number: u64,
    repository: RepoName,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RepoName {
    pub name_with_owner: String,
}

impl Named {
    pub fn key(&self) -> StoryKey {
        key(&self.repository.name_with_owner, self.number)
    }
}

/// Such as `shop/pay#12`, which is also how GitHub writes it.
pub(super) fn key(repo: &str, number: u64) -> StoryKey {
    StoryKey(format!("{}#{number}", clean(repo)))
}

/// What was read last of each repo, and what the caller has.
#[derive(Debug, Default)]
pub(super) struct Lists {
    looks: HashMap<String, Look<RepoList>>,
}

/// The issues of a repo, and what they lack.
#[derive(Debug)]
struct RepoList {
    at: Timestamp,
    /// Those that were read later come later.
    issues: Vec<Issue>,
    /// `None` if the repo doesn't have the preview.
    statuses: Option<Vec<Planning>>,
    lacks_statuses: bool,
    is_cut: bool,
    problems: Vec<String>,
}

impl Lists {
    /// Another look is due at all repos that have these issues, or at all of them if
    /// nobody knows where one is.
    fn have_changed(&mut self, changed: &[IssueId]) {
        for id in changed {
            let has_it = |look: &Look<RepoList>| {
                let issues = look.list.iter().flat_map(|list| &list.issues);
                issues.into_iter().any(|issue| issue.node.id == id.0)
            };
            let is_known = self.looks.values().any(has_it);
            for look in self.looks.values_mut() {
                if !is_known || has_it(look) {
                    look.is_urgent = true;
                    look.is_outdated = true;
                }
            }
        }
    }

    /// The repos whose turn it is, those first that waited longest.
    fn due<'a>(&self, repos: &'a [String], pace: Pace) -> Vec<&'a String> {
        let pages: u32 = self.looks.values().map(|look| look.pages).sum();
        let pause = pause(pace, pages);
        let is_due = |repo: &&String| {
            let look = self.looks.get(*repo);
            look.map_or(pause.is_some(), |look| look.is_due(pause))
        };
        let mut due: Vec<_> = repos.iter().filter(is_due).collect();
        due.sort_by_key(|repo| self.looks.get(*repo).map(|look| look.ended));
        due
    }

    fn take(&mut self, repo: &str, pages: u32, read: Result<RepoList, Failed>) {
        let before = self.looks.remove(repo);
        let look = Look::after(before, pages, read);
        self.looks.insert(repo.into(), look);
    }

    /// Why there is nothing new at all, if no repo could be read. Nobody could tell which
    /// repo it's about if the error didn't say so.
    fn failure(&self, repos: &[String]) -> Option<Failed> {
        let looks = || {
            repos
                .iter()
                .filter_map(|repo| Some((repo, self.looks.get(repo)?)))
        };
        if looks().any(|(_, look)| look.failure.is_none()) {
            return None;
        }
        let failures = || looks().filter_map(|(repo, look)| Some((repo, look.failure.as_ref()?)));
        let (_, first) = failures().next()?;
        let is_about_repo = |error: &Failed| {
            matches!(
                error,
                Failed::NotFound | Failed::MissingRight { .. } | Failed::Refused(_)
            )
        };
        if !is_about_repo(first) {
            return Some(first.clone());
        }
        let texts = failures().map(|(repo, error)| about(repo, error));
        Some(Failed::Refused(texts.collect::<Vec<_>>().join(" ")))
    }
}

/// The repos, and how to read them.
pub(super) struct All<'a> {
    pub on: &'a Reader,
    pub preview: &'a Preview,
    pub repos: &'a [String],
}

impl All<'_> {
    /// Reads the repos whose turn it is. What was read stays in `lists`, also if the
    /// round ends early.
    pub async fn fetch(
        &self,
        ask: &Ask,
        is_urgent: bool,
        lists: &mut Lists,
    ) -> Result<Fetched, Failed> {
        if self.repos.is_empty() {
            return Err(Failed::NotSent(NO_REPO.into()));
        }
        let started = Instant::now();
        let mut pace = self.on.pace(Api::GraphQl);
        if is_urgent {
            for look in lists.looks.values_mut() {
                look.is_urgent = true;
            }
            // The user waits for it, so that is what the rest of the limit is for.
            pace = Pace::Normal;
        }
        lists.have_changed(&ask.changed);
        for repo in lists.due(self.repos, pace) {
            if started.elapsed() >= ROUND {
                break;
            }
            let mut pages = 0;
            let read = in_time(self.on, async |on, _| {
                self.read(&on, repo, &mut pages).await
            });
            match read.await {
                Err(error) if concerns_all(&error) => return Err(error),
                read => lists.take(repo, pages, read),
            }
        }
        let is_used_up = pace == Pace::OnlyUser;
        if is_used_up && lists.looks.is_empty() {
            return Err(Failed::NotSent(NEARLY_USED_UP.into()));
        }
        if let Some(failure) = lists.failure(self.repos) {
            return Err(failure);
        }
        let mut fetched = Board::of(self.repos, &lists.looks).fetched(self.on.me());
        if is_used_up {
            fetched.problems.push(NEARLY_USED_UP.into());
        }
        Ok(fetched)
    }

    /// Reads the open ones first, so that one that gets closed meanwhile isn't missed.
    async fn read(&self, on: &Reader, repo: &str, pages: &mut u32) -> Result<RepoList, Failed> {
        let names = names(repo)?;
        let mut about = About::default();
        let epoch = Timestamp::UNIX_EPOCH;
        let open = self.list(on, names, &mut about, pages, ("OPEN", epoch, MOST_OPEN));
        let open = open.await?;
        let now = self.on.now().await.unwrap_or_else(Timestamp::now);
        let since = now - SHOWN_AFTER_CLOSE;
        let closed = self.list(on, names, &mut about, pages, ("CLOSED", since, MOST_CLOSED));
        let mut closed = closed.await?;
        // GitHub also lists those that somebody commented on since.
        closed
            .nodes
            .retain(|(node, _)| node.closed_at.is_none_or(|at| at >= since));
        Ok(RepoList::of(repo, now, about, [open, closed]))
    }

    /// Whether the issues of this repo can be read.
    pub async fn check(&self, repo: &str) -> Result<(), Failed> {
        let which = ("OPEN", Timestamp::UNIX_EPOCH, None);
        let (_, missing) = self.page(self.on, names(repo)?, which, 1).await?;
        refused(missing.as_ref(), "repository.issues").map_or(Ok(()), Err)
    }

    /// The first ones in this state that changed since then, after the end of another page.
    async fn page(
        &self,
        on: &Reader,
        (owner, name): (&str, &str),
        (state, since, after): (&str, Timestamp, Option<&str>),
        first: usize,
    ) -> Result<(WithList, Option<Missing>), Failed> {
        let variables = json!({
            "owner": owner,
            "name": name,
            "states": [state],
            "since": since,
            "first": first,
            "after": after,
        });
        let asked = self.preview.ask::<Answer<WithList>>(on, ISSUES, variables);
        let (answer, missing) = asked.await?.split();
        let repo = answer.repository;
        if !repo.has_issues_enabled {
            return Err(Failed::Refused(SWITCHED_OFF.into()));
        }
        Ok((repo, missing))
    }

    /// The issues in this state that changed since then, but at most so many.
    async fn list(
        &self,
        on: &Reader,
        names: (&str, &str),
        about: &mut About,
        pages: &mut u32,
        (state, since, most): (&str, Timestamp, usize),
    ) -> Result<Read, Failed> {
        const STATUSES: &str = "repository.planningStatuses";
        let mut read = Read::default();
        let mut after: Option<String> = None;
        // Also those that GitHub left out.
        let mut count = 0;
        loop {
            *pages += 1;
            let which = (state, since, after.as_deref());
            let (repo, missing) = self.page(on, names, which, PER_PAGE).await?;
            let missing = missing.as_ref();
            about.name = repo.name_with_owner;
            let why = match &repo.planning_statuses {
                None => reason(missing, STATUSES),
                Some(list) => {
                    let why = denied(missing, STATUSES).into_iter().next();
                    let why = why.map(|denied| denied.why.to_string());
                    let is_whole = list.nodes.iter().all(Option::is_some);
                    why.or((!is_whole).then(String::new))
                }
            };
            about.lacks_statuses = about.lacks_statuses.take().or(why);
            if let Some(list) = repo.planning_statuses {
                about.statuses = Some(list.nodes.into_iter().flatten().collect());
            }
            read.gaps.note(missing, Some(STATUSES));
            let is_empty = repo.issues.nodes.is_empty();
            count += repo.issues.nodes.len();
            for (index, node) in repo.issues.nodes.into_iter().enumerate() {
                let Some(node) = node else {
                    read.gaps.add(None);
                    continue;
                };
                if node.lacks_parts() {
                    read.gaps.add(None);
                }
                let path = format!("repository.issues.nodes.{index}.status");
                let is_unread = node.status.is_none() && refused(missing, &path).is_some();
                read.nodes.push((node, is_unread));
            }
            if !repo.issues.page_info.has_next_page {
                return Ok(read);
            }
            if count >= most {
                read.has_more = true;
                read.nodes.truncate(most);
                return Ok(read);
            }
            let next = repo.issues.page_info.end_cursor;
            let next = next.filter(|next| !is_empty && after.as_ref() != Some(next));
            if next.is_none() {
                // There are more, but GitHub doesn't say how to get them.
                read.gaps.add(None);
                return Ok(read);
            }
            after = next;
        }
    }
}

/// The owner and the name of a repo.
pub(super) fn names(repo: &str) -> Result<(&str, &str), Failed> {
    let names = repo.split_once('/');
    names.ok_or_else(|| Failed::Refused(NO_OWNER.into()))
}

/// What the lists of a repo say about the repo itself.
#[derive(Default)]
struct About {
    name: String,
    statuses: Option<Vec<Planning>>,
    /// Why some are missing or all of them, although the repo may have them.
    lacks_statuses: Option<String>,
}

/// One list of a repo, as far as it goes. With each issue it says whether GitHub refused
/// to give the status.
#[derive(Default)]
struct Read {
    nodes: Vec<(Node, bool)>,
    has_more: bool,
    gaps: Gaps,
}

/// An issue, and what its repo says about it.
#[derive(Debug)]
pub(super) struct Issue {
    pub node: Node,
    pub key: StoryKey,
    pub without: Without,
}

impl RepoList {
    fn of(repo: &str, at: Timestamp, about: About, lists: [Read; 2]) -> Self {
        let mut is_cut = false;
        let mut problems = Vec::new();
        let too_many = [
            format!(
                "{repo} has more than {MOST_OPEN} open issues. \
                 Only the newest {MOST_OPEN} are shown."
            ),
            format!(
                "{repo} has more than {MOST_CLOSED} closed issues that changed in the last two \
                 weeks. Some of them aren't shown."
            ),
        ];
        let kinds = ["open issues", "closed issues"];
        for ((list, too_many), kind) in lists.iter().zip(too_many).zip(kinds) {
            is_cut |= list.has_more || list.gaps.are_there;
            problems.extend(list.has_more.then_some(too_many));
            if list.gaps.are_there {
                let next = "Open the repo on GitHub to see all of them.";
                let why = list.gaps.why.as_deref().unwrap_or(next);
                problems.push(format!(
                    "{repo}: GitHub left out something of the {kind}. {why}"
                ));
            }
        }
        if let Some(why) = &about.lacks_statuses {
            let text = format!(
                "{repo}: GitHub didn't give all statuses of the issues, so columns can be \
                 missing. {why}"
            );
            problems.push(text.trim_end().into());
        }
        let nodes: Vec<_> = lists.into_iter().flat_map(|list| list.nodes).collect();
        let has_preview = about.statuses.is_some() || about.lacks_statuses.is_some();
        let statuses = has_preview.then(|| {
            let of_issues = nodes.iter().filter_map(|(node, _)| node.status.clone());
            let of_repo = about.statuses.into_iter().flatten();
            of_repo.chain(of_issues).collect()
        });
        let issues = nodes.into_iter().map(|(node, is_unread)| Issue {
            key: key(&about.name, node.number),
            without: if is_unread {
                Without::Answer
            } else if has_preview {
                Without::Status
            } else {
                Without::Preview
            },
            node,
        });
        Self {
            at,
            issues: issues.collect(),
            statuses,
            lacks_statuses: about.lacks_statuses.is_some(),
            is_cut,
            problems,
        }
    }
}

/// What all repos have together.
struct Board<'a> {
    issues: Vec<&'a Issue>,
    /// `None` as long as no repo has the preview.
    statuses: Option<Vec<Planning>>,
    missing: Vec<Part>,
    cut: Vec<Part>,
    problems: Vec<String>,
}

impl<'a> Board<'a> {
    fn of(repos: &[String], looks: &'a HashMap<String, Look<RepoList>>) -> Self {
        let mut board = Self {
            issues: Vec::new(),
            statuses: None,
            missing: Vec::new(),
            cut: Vec::new(),
            problems: Vec::new(),
        };
        let mut waiting = 0;
        for repo in repos {
            match looks.get(repo) {
                Some(look) => board.add(repo, look),
                None => waiting += 1,
            }
        }
        if waiting > 0 {
            board.missing.push(ALL);
            let text = if waiting == 1 {
                "The issues of one repo aren't read yet. They come next.".into()
            } else {
                format!("The issues of {waiting} repos aren't read yet. They come next.")
            };
            board.problems.push(text);
        }
        for parts in [&mut board.missing, &mut board.cut] {
            parts.sort_unstable();
            parts.dedup();
        }
        board.only_newest();
        board
    }

    fn add(&mut self, repo: &str, look: &'a Look<RepoList>) {
        if let Some(error) = &look.failure {
            let next = match &look.list {
                Some(list) => as_they_were(list.at),
                None if may_work_later(error) => {
                    self.missing.push(ALL);
                    "Until that works, changes in the other repos may not be shown either.".into()
                }
                None => {
                    self.cut.push(ALL);
                    "Its issues aren't shown.".into()
                }
            };
            self.problems.push(format!("{} {next}", about(repo, error)));
        }
        let Some(list) = &look.list else {
            return;
        };
        if look.is_outdated {
            self.missing.push(ALL);
        }
        if list.lacks_statuses {
            self.missing.push(Part::Columns);
        }
        if list.is_cut {
            self.cut.push(ALL);
        }
        self.problems.extend(list.problems.iter().cloned());
        self.issues.extend(&list.issues);
        if let Some(statuses) = &list.statuses {
            let known = self.statuses.get_or_insert_default();
            for status in statuses {
                // It can have another name by now.
                if !known.iter().any(|old| old.is(status)) {
                    known.push(status.clone());
                }
            }
        }
    }

    /// One that got closed between the lists is in both. The newest first, whatever the
    /// repo.
    fn only_newest(&mut self) {
        let mut newest: HashMap<&str, &Issue> = HashMap::new();
        for issue in &self.issues {
            let known = newest.entry(&issue.node.id).or_insert(issue);
            // GitHub's times have whole seconds, and what was read later comes later.
            if issue.node.updated_at >= known.node.updated_at {
                *known = issue;
            }
        }
        self.issues = newest.into_values().collect();
        self.issues.sort_by_key(|issue| {
            let created = std::cmp::Reverse(issue.node.created_at);
            (created, std::cmp::Reverse(issue.node.number), &issue.key)
        });
    }

    fn fetched(self, me: &Person) -> Fetched {
        let (board, columns) = status::board(self.statuses.as_deref());
        let stories = self.issues.iter().zip(0..);
        let data = JiraData {
            me: me.clone(),
            board,
            sprints: Vec::new(),
            columns,
            stories: stories.map(|(issue, rank)| issue.story(me, rank)).collect(),
            denied: Vec::new(),
        };
        Fetched {
            data: Some(data),
            missing: self.missing,
            cut: self.cut,
            problems: self.problems,
        }
    }
}

impl Issue {
    pub fn story(&self, me: &Person, rank: u32) -> Story {
        let node = &self.node;
        let reason = node.state_reason.as_deref();
        let people = node.assigned_actors.nodes.iter().flatten();
        let mut people: Vec<_> = people.map(|account| person(Some(account))).collect();
        // A card names one, and whether it's the user matters most.
        people.sort_by_key(|person| person.id != me.id);
        let mut people = people.into_iter();
        let labels = node
            .labels
            .iter()
            .flat_map(|labels| &labels.nodes)
            .flatten();
        let milestone = node.milestone.as_ref();
        let kind = node.issue_type.as_ref();
        let kind = kind.map_or("Issue".into(), |it| clean(&it.name));
        Story {
            id: IssueId(node.id.clone()),
            key: self.key.clone(),
            title: clean(&node.title),
            kind,
            status: status::of(node.status.as_ref(), self.without, &node.state, reason),
            epic: node.parent.as_ref().map(Named::key),
            sub_task_of: None,
            assignee: people.next(),
            points: None,
            sprint: None,
            rank,
            // These are only read for a story that is opened.
            description: String::new(),
            criteria: Vec::new(),
            comments: Vec::new(),
            readiness: Readiness::Unknown,
            updated: Some(node.updated_at),
            mark: None,
            on_github: Some(Box::new(IssueParts {
                labels: labels.map(|label| clean(&label.name)).collect(),
                milestone: milestone.map(|milestone| clean(&milestone.title)),
                also_assigned: people.collect(),
                is_closed: node.state == "CLOSED",
            })),
        }
    }
}

#[cfg(test)]
mod tests;
