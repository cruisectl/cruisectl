//! The issues of all repos, as the board shows them.
//!
//! The engine asks every few seconds, and what is due is decided here.

use std::collections::HashMap;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use crate::clean::clean;
use crate::domain::{IssueId, Person, Readiness, Story, StoryKey};
use crate::github::budget::{Api, Pace};
use crate::github::error::Failed;
use crate::github::found::Missing;
use crate::github::prs::{Account, Answer, PageInfo, denied, person};
use crate::github::reader::Reader;
use crate::github::repos::concerns_all;
use crate::github::workflows::owner_and_name;
use crate::ports::{Ask, Fetched, JiraData, Part};

/// GitHub has 10 seconds for each page.
const PER_PAGE: usize = 50;
/// Of each repo. A public one can have thousands.
const MOST_OPEN: usize = 500;
const MOST_CLOSED: usize = 200;
/// How long a closed issue stays on the board.
const SHOWN_AFTER_CLOSE: SignedDuration = SignedDuration::from_hours(14 * 24);
/// Between two looks at all lists.
const PAUSE: Duration = Duration::from_secs(60);
/// Many pages wait longer: this for each of them.
const PAUSE_PER_PAGE: Duration = Duration::from_secs(4);
/// All issues are in one list, since there are no sprints.
const ALL: Part = Part::Stories(None);
const NO_REPO: &str = "The settings name no repo whose issues to show.";
const SWITCHED_OFF: &str = "Issues are switched off. Switch them on in the settings of the repo \
                            on GitHub.";
const NEARLY_USED_UP: &str = "Most of what GitHub allows per hour is used up. \
    The issues are read again later.";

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
        id number title createdAt updatedAt closedAt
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
        ",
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
struct Nodes<T> {
    nodes: Vec<Option<T>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    page_info: PageInfo,
    nodes: Vec<Option<Node>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    number: u64,
    title: String,
    created_at: Timestamp,
    updated_at: Timestamp,
    closed_at: Option<Timestamp>,
    state: String,
    state_reason: Option<String>,
    issue_type: Option<Kind>,
    parent: Option<Named>,
    assigned_actors: Nodes<Account>,
    status: Option<Planning>,
}

#[derive(Debug, Deserialize)]
struct Kind {
    name: String,
}

/// An issue as others name it.
#[derive(Debug, Deserialize)]
pub(super) struct Named {
    number: u64,
    repository: RepoName,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoName {
    name_with_owner: String,
}

impl Named {
    pub fn key(&self) -> StoryKey {
        key(&self.repository.name_with_owner, self.number)
    }
}

/// Such as `shop/pay#12`, which is also how GitHub writes it.
fn key(repo: &str, number: u64) -> StoryKey {
    StoryKey(format!("{}#{number}", clean(repo)))
}

/// What was read last, and when.
#[derive(Debug, Default)]
pub(super) struct Lists {
    last: Option<JiraData>,
    turn: Option<Turn>,
}

#[derive(Debug)]
struct Turn {
    ended: Instant,
    pages: u32,
    missing: Vec<Part>,
    cut: Vec<Part>,
    problems: Vec<String>,
}

impl Turn {
    fn is_due(&self, pace: Pace) -> bool {
        let pause = PAUSE.max(PAUSE_PER_PAGE * self.pages);
        let pause = if pace == Pace::Normal {
            pause
        } else {
            pause * 2
        };
        self.ended.elapsed() >= pause
    }

    /// The answer that has no data, since the caller has it.
    fn nothing_new(&self) -> Fetched {
        Fetched {
            data: None,
            missing: Vec::new(),
            cut: self.cut.clone(),
            problems: self.problems.clone(),
        }
    }
}

/// The repos, and how to read them.
pub(super) struct All<'a> {
    pub on: &'a Reader,
    pub preview: &'a Preview,
    pub repos: &'a [String],
}

impl All<'_> {
    pub async fn fetch(
        &self,
        ask: &Ask,
        is_urgent: bool,
        lists: &mut Lists,
    ) -> Result<Fetched, Failed> {
        if self.repos.is_empty() {
            return Err(Failed::NotSent(NO_REPO.into()));
        }
        let pace = self.on.pace(Api::GraphQl);
        let is_asked = is_urgent || ask.whole || !ask.changed.is_empty();
        if let Some(turn) = lists.turn.as_ref().filter(|_| !is_asked) {
            if pace == Pace::OnlyUser {
                let mut fetched = turn.nothing_new();
                fetched.problems.push(NEARLY_USED_UP.into());
                return Ok(fetched);
            }
            if !turn.is_due(pace) {
                return Ok(turn.nothing_new());
            }
        }
        let mut round = Round::default();
        for repo in self.repos {
            match round.read(self, repo).await {
                Ok(()) => {}
                Err(error) if concerns_all(&error) => return Err(error),
                Err(error) => round.failed(repo, error),
            }
        }
        if round.failures.len() == self.repos.len() {
            return Err(round.none());
        }
        Ok(round.end(self.on.me(), ask, lists))
    }
}

/// What one look at all repos has read so far.
#[derive(Default)]
struct Round {
    issues: Vec<Issue>,
    /// `None` as long as no repo has the preview.
    statuses: Option<Vec<Planning>>,
    failures: Vec<Failed>,
    pages: u32,
    missing: Vec<Part>,
    cut: Vec<Part>,
    problems: Vec<String>,
}

/// An issue, and what its repo says about it.
struct Issue {
    node: Node,
    key: StoryKey,
    without: Without,
}

/// One list of a repo, as far as it goes.
#[derive(Default)]
struct Read {
    nodes: Vec<(Node, bool)>,
    has_more: bool,
    /// Whether GitHub didn't give all that we asked for, and what it says about that.
    has_holes: bool,
    why: Option<String>,
}

impl Read {
    /// The first reason counts, as the others are the same most of the time.
    fn lacks(&mut self, why: Option<String>) {
        self.has_holes = true;
        self.why = self.why.take().or(why);
    }
}

impl Round {
    /// Reads the open ones first, so that one that gets closed meanwhile isn't missed.
    async fn read(&mut self, all: &All<'_>, repo: &str) -> Result<(), Failed> {
        let names = owner_and_name(repo)?;
        let mut found = Found::default();
        let epoch = Timestamp::UNIX_EPOCH;
        let open = all.list(names, &mut found, "OPEN", epoch, MOST_OPEN);
        let open = open.await?;
        let now = all.on.now().await.unwrap_or_else(Timestamp::now);
        let since = now - SHOWN_AFTER_CLOSE;
        let closed = all.list(names, &mut found, "CLOSED", since, MOST_CLOSED);
        let mut closed = closed.await?;
        self.pages += found.pages;
        // GitHub also lists those that somebody commented on since.
        closed
            .nodes
            .retain(|(node, _)| node.closed_at.is_none_or(|at| at >= since));
        self.take(repo, found, [open, closed]);
        Ok(())
    }

    fn take(&mut self, repo: &str, found: Found, lists: [Read; 2]) {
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
            if list.has_more {
                self.cut.push(ALL);
                self.problems.push(too_many);
            }
            if list.has_holes {
                self.cut.push(ALL);
                let next = "Open the repo on GitHub to see all of them.";
                let why = list.why.as_deref().unwrap_or(next);
                self.problems.push(format!(
                    "{repo}: GitHub left out something of the {kind}. {why}"
                ));
            }
        }
        if let Some(why) = &found.lacks_statuses {
            self.missing.push(Part::Columns);
            self.problems.push(format!(
                "{repo}: GitHub didn't give the statuses of the issues, so columns can be \
                 missing. {why}"
            ));
        }
        let nodes = lists.into_iter().flat_map(|list| list.nodes);
        let nodes: Vec<_> = nodes.collect();
        let has_preview = found.statuses.is_some() || found.lacks_statuses.is_some();
        if has_preview {
            let statuses = self.statuses.get_or_insert_default();
            let of_issues = nodes.iter().filter_map(|(node, _)| node.status.clone());
            for status in found.statuses.into_iter().flatten().chain(of_issues) {
                if !statuses.contains(&status) {
                    statuses.push(status);
                }
            }
        }
        let issues = nodes.into_iter().map(|(node, is_unread)| Issue {
            key: key(&found.name, node.number),
            without: if is_unread {
                Without::Answer
            } else if has_preview {
                Without::Status
            } else {
                Without::Preview
            },
            node,
        });
        self.issues.extend(issues);
    }

    /// The others go on. What may work in the next round keeps the board as it was, and
    /// a repo that won't open by itself is left out.
    fn failed(&mut self, repo: &str, error: Failed) {
        self.problems.push(format!("{repo}: {error}"));
        if matches!(error, Failed::NoAnswer(_) | Failed::Unreadable(_)) {
            self.missing.push(ALL);
        } else {
            self.cut.push(ALL);
        }
        self.failures.push(error);
    }

    /// Why there is nothing at all. Nobody could tell which repo it's about if the error
    /// didn't say so.
    fn none(mut self) -> Failed {
        match self.failures.swap_remove(0) {
            Failed::NotFound | Failed::MissingRight { .. } | Failed::Refused(_) => {
                Failed::Refused(self.problems.join(" "))
            }
            other => other,
        }
    }

    fn end(self, me: &Person, ask: &Ask, lists: &mut Lists) -> Fetched {
        let Self {
            mut issues,
            statuses,
            pages,
            mut missing,
            mut cut,
            problems,
            ..
        } = self;
        for parts in [&mut missing, &mut cut] {
            parts.sort_unstable();
            parts.dedup();
        }
        // The newest first, whatever the repo.
        issues.sort_by_key(|issue| std::cmp::Reverse(issue.node.created_at));
        // One that got closed between the lists is in both, and there it changed last.
        let mut last_change: HashMap<String, Timestamp> = HashMap::new();
        for Issue { node, .. } in &issues {
            let at = last_change
                .entry(node.id.clone())
                .or_insert(node.updated_at);
            *at = (*at).max(node.updated_at);
        }
        issues.retain(|Issue { node, .. }| {
            let is_last = last_change.get(&node.id) == Some(&node.updated_at);
            is_last && last_change.remove(&node.id).is_some()
        });
        let (board, columns) = status::board(statuses.as_deref());
        let stories = issues.into_iter().zip(0..);
        let data = JiraData {
            me: me.clone(),
            board,
            sprints: Vec::new(),
            columns,
            stories: stories.map(|(issue, rank)| issue.story(me, rank)).collect(),
            denied: Vec::new(),
        };
        let before = lists.turn.as_ref().map(|turn| &turn.missing);
        let is_news = ask.whole || lists.last.as_ref() != Some(&data) || before != Some(&missing);
        lists.last = Some(data.clone());
        lists.turn = Some(Turn {
            ended: Instant::now(),
            pages,
            missing: missing.clone(),
            cut: cut.clone(),
            problems: problems.clone(),
        });
        Fetched {
            data: is_news.then_some(data),
            missing: if is_news { missing } else { Vec::new() },
            cut,
            problems,
        }
    }
}

/// What the lists of a repo say about the repo itself.
#[derive(Default)]
struct Found {
    name: String,
    statuses: Option<Vec<Planning>>,
    /// Why they are missing, although the repo may have some.
    lacks_statuses: Option<String>,
    pages: u32,
}

impl All<'_> {
    async fn list(
        &self,
        (owner, name): (&str, &str),
        found: &mut Found,
        state: &str,
        since: Timestamp,
        most: usize,
    ) -> Result<Read, Failed> {
        let mut read = Read::default();
        let mut after: Option<String> = None;
        // Also those that GitHub left out.
        let mut count = 0;
        loop {
            found.pages += 1;
            let variables = json!({
                "owner": owner,
                "name": name,
                "states": [state],
                "since": since,
                "first": PER_PAGE,
                "after": after,
            });
            let asked = self
                .preview
                .ask::<Answer<WithList>>(self.on, ISSUES, variables);
            let (answer, missing) = asked.await?.split();
            let missing = missing.as_ref();
            let repo = answer.repository;
            if !repo.has_issues_enabled {
                return Err(Failed::Refused(SWITCHED_OFF.into()));
            }
            found.name = repo.name_with_owner;
            match repo.planning_statuses {
                Some(list) => found.statuses = Some(list.nodes.into_iter().flatten().collect()),
                None => {
                    let why = denied(missing, "repository.planningStatuses");
                    let why = why.first().map(|denied| denied.why.to_string());
                    found.lacks_statuses = found.lacks_statuses.take().or(why);
                }
            }
            let is_empty = repo.issues.nodes.is_empty();
            count += repo.issues.nodes.len();
            for (index, node) in repo.issues.nodes.into_iter().enumerate() {
                let path = format!("repository.issues.nodes.{index}");
                let why = denied(missing, &path);
                if let Some(first) = why.first() {
                    read.lacks(Some(first.why.to_string()));
                } else if node.is_none() {
                    read.lacks(None);
                }
                let is_unread = !denied(missing, &format!("{path}.status")).is_empty();
                read.nodes.extend(node.map(|node| (node, is_unread)));
            }
            if matches!(missing, Some(Missing::Items)) {
                read.lacks(None);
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
                read.lacks(None);
                return Ok(read);
            }
            after = next;
        }
    }
}

impl Issue {
    fn story(self, me: &Person, rank: u32) -> Story {
        let Self { node, key, without } = self;
        let reason = node.state_reason.as_deref();
        let people = node.assigned_actors.nodes.iter().flatten();
        let mut people: Vec<_> = people.map(|account| person(Some(account))).collect();
        // There is room for one, and whether it's the user matters most.
        people.sort_by_key(|person| person.id != me.id);
        Story {
            id: IssueId(node.id),
            key,
            title: clean(&node.title),
            kind: node.issue_type.map_or("Issue".into(), |it| clean(&it.name)),
            status: status::of(node.status.as_ref(), without, &node.state, reason),
            epic: node.parent.map(|parent| parent.key()),
            sub_task_of: None,
            assignee: people.into_iter().next(),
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
        }
    }
}

#[cfg(test)]
mod tests;
