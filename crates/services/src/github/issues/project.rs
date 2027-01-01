//! The issues of a Project, with its columns, sprints, estimates and order.
//!
//! A Project can have issues of many repos, and also some that the login may not see. The
//! engine asks every few seconds, and what is due is decided here.

pub(super) mod arrival;
mod fields;
pub(super) mod order;

use std::collections::HashSet;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::Offset;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::Instant;

pub(super) use self::fields::{Choice, Chosen};
use self::fields::{Field, Fields, Iteration, Unread, Used};
use super::list::{Issue, Node, Nodes, SHOWN_AFTER_CLOSE, key};
use super::look::{Gaps, Look, NEARLY_USED_UP, TOO_SLOW, about, as_they_were, in_time, pause};
use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use super::{refused, why};
use crate::domain::{BoardKind, Column, Person, Sprint, Status, StatusId, Story, github_project};
use crate::github::answer::Missing;
use crate::github::budget::{Api, Pace};
use crate::github::error::Failed;
use crate::github::prs::PageInfo;
use crate::github::reader::Reader;
use crate::github::repos::concerns_all;
use crate::ports::{Ask, Fetched, JiraData, Part};

/// GitHub has 10 seconds for each page.
const PER_PAGE: usize = 50;
/// A Project can have 50,000 items, and those that are done stay until somebody archives
/// them.
const MOST: usize = 1000;
const NO_ADDRESS: &str = "The settings need the Project as owner and number, such as shop/7.";
pub(super) const NO_ESTIMATES: &str = "The Project has no field for estimates any more.";
const FIELDS_CHANGED: &str = "The fields of the Project changed while they were read. They are \
                              read again soon.";
const LACKS_FIELDS: &str = "GitHub didn't give all fields of the Project.";
const LACKS_SPRINTS: &str = "GitHub didn't give all sprints of the Project.";
const NO_RIGHT: &str = "it has no right to read Projects. Run `gh auth refresh -s project`, or \
                        give your token that right.";

const NO_RIGHT_TO_CHANGE: &str = "it may read Projects, but not change them. Run `gh auth refresh \
                                  -s project`, or give your token that right.";

/// The statuses of the owner are for a Project without a status of its own.
macro_rules! fields {
    ($of_owner:expr, $of_issue:expr) => {
        concat!(
            "query ProjectFields($owner: String!, $number: Int!) {
  repositoryOwner(login: $owner) {
    ...on Organization { __typename ",
            $of_owner,
            " }
    ...on User { __typename ",
            $of_owner,
            " }
    ...on ProjectV2Owner { projectV2(number: $number) {
      id viewerCanUpdate
      fields(first: 100) { nodes {
        ...on ProjectV2FieldCommon { id name dataType }
        ...on ProjectV2SingleSelectField { options { id name } }
        ...on ProjectV2IterationField { configuration {
          iterations { id title startDate duration }
        } }
      } }
    } }
  }
}"
        )
    };
}

/// The values are asked for by the names of their fields, so each page also says whether
/// these are still the same fields.
macro_rules! items {
    ($of_owner:expr, $of_issue:expr) => {
        concat!(
            "query ProjectItems(
  $owner: String!, $number: Int!, $first: Int!, $after: String
  $status: String!, $hasStatus: Boolean!
  $sprint: String!, $hasSprint: Boolean!
  $estimate: String!, $hasEstimate: Boolean!
) {
  repositoryOwner(login: $owner) { ...on ProjectV2Owner { projectV2(number: $number) {
    status: field(name: $status) @include(if: $hasStatus) {
      ...on ProjectV2FieldCommon { id }
    }
    sprint: field(name: $sprint) @include(if: $hasSprint) {
      ...on ProjectV2FieldCommon { id }
    }
    estimate: field(name: $estimate) @include(if: $hasEstimate) {
      ...on ProjectV2FieldCommon { id }
    }
    items(first: $first, after: $after, orderBy: {field: POSITION, direction: ASC}) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes {
        id type
        status: fieldValueByName(name: $status) @include(if: $hasStatus) {
          ...on ProjectV2ItemFieldSingleSelectValue { optionId name }
          ...on ProjectV2ItemIssueFieldValue { issueFieldValue {
            ...on IssueFieldSingleSelectValue { optionId name }
          } }
        }
        sprint: fieldValueByName(name: $sprint) @include(if: $hasSprint) {
          ...on ProjectV2ItemFieldIterationValue { iterationId title startDate duration }
        }
        estimate: fieldValueByName(name: $estimate) @include(if: $hasEstimate) {
          ...on ProjectV2ItemFieldNumberValue { number }
          ...on ProjectV2ItemIssueFieldValue { issueFieldValue {
            ...on IssueFieldNumberValue { value }
          } }
        }
        content {
          __typename
          ...on Issue {
        ",
            $crate::github::issues::list::issue!(),
            "repository { nameWithOwner } ",
            $of_issue,
            "
          }
        }
      }
    }
  } } }
}"
        )
    };
}

const FIELDS: [&str; 2] = with_and_without_preview!(fields);
const ITEMS: [&str; 2] = with_and_without_preview!(items);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", bound = "P: Deserialize<'de>")]
struct Answer<P> {
    repository_owner: Option<Owner<P>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", bound = "P: Deserialize<'de>")]
struct Owner<P> {
    planning_statuses: Option<Nodes<Planning>>,
    #[serde(rename = "projectV2")]
    project: Option<P>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WithFields {
    id: String,
    viewer_can_update: Option<bool>,
    fields: Nodes<Field>,
}

#[derive(Debug, Deserialize)]
struct WithItems {
    status: Option<Known>,
    sprint: Option<Known>,
    estimate: Option<Known>,
    items: Items,
}

#[derive(Debug, Deserialize)]
struct Known {
    id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Items {
    total_count: usize,
    page_info: PageInfo,
    nodes: Vec<Option<Item>>,
}

#[derive(Debug, Deserialize)]
struct Item {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    status: Option<Value>,
    sprint: Option<Value>,
    estimate: Option<Value>,
    content: Option<Content>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "__typename")]
enum Content {
    Issue(Box<OnProject>),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
struct OnProject {
    repository: super::list::RepoName,
    #[serde(flatten)]
    node: Node,
}

/// What a Project had at the last look.
#[derive(Debug)]
pub(super) struct Plan {
    at: Timestamp,
    /// In UTC, as the days of a sprint.
    today: Date,
    fields: Fields,
    /// Of the owner and the issues, `None` without the preview.
    statuses: Option<Vec<Planning>>,
    cards: Vec<Card>,
    /// Why an older board says more than this one, if it was read as a whole.
    lacks: Option<Failed>,
    is_cut: bool,
    problems: Vec<String>,
}

/// An issue, and what the Project says about it.
#[derive(Debug)]
struct Card {
    issue: Issue,
    choice: Option<Choice>,
    iteration: Option<Iteration>,
    points: Option<f32>,
}

/// The field whose choices are the columns of a Project.
pub(super) struct StatusField {
    /// The ID of the Project.
    pub project: String,
    pub id: String,
    /// As GitHub has it, not for the screen.
    pub name: String,
    pub choices: Vec<Choice>,
    /// Whether the login surely may not change the Project.
    pub is_locked: bool,
}

/// Where a Project has its estimates.
#[derive(Clone, Debug)]
pub(super) struct EstimateField {
    /// The ID of the Project.
    pub project: String,
    /// Whether GitHub says that this login can't change the Project.
    pub is_read_only: bool,
    pub id: String,
    /// As GitHub has it, not for the screen.
    pub name: String,
}

/// A Project, and how to read it.
pub(super) struct Project<'a> {
    pub on: &'a Reader,
    pub preview: &'a Preview,
    /// With its owner and number, such as `shop/7`.
    pub name: &'a str,
}

impl Project<'_> {
    /// Reads the Project if its turn has come. What was read stays in `known`.
    pub async fn fetch(
        &self,
        ask: &Ask,
        is_urgent: bool,
        known: &mut Option<Look<Plan>>,
    ) -> Result<Fetched, Failed> {
        let mut pace = self.on.pace(Api::GraphQl);
        if is_urgent {
            // The user waits for it, so that is what the rest of the limit is for.
            pace = Pace::Normal;
        }
        if let Some(look) = known {
            let has_changed = !ask.changed.is_empty();
            look.is_urgent |= is_urgent || has_changed;
            look.is_outdated |= has_changed;
        }
        let is_due = known.as_ref().map_or(pace != Pace::OnlyUser, |look| {
            look.is_due(pause(pace, look.pages))
        });
        if is_due {
            let mut pages = 0;
            let read = in_time(self.on, async |on, ends| {
                self.read(&on, ends, &mut pages).await
            });
            let old = known.as_ref().and_then(|look| look.list.as_ref());
            let has_whole = old.is_some_and(|plan| plan.lacks.is_none());
            let read = match read.await {
                Err(error) if concerns_all(&error) => return Err(error),
                Err(error) => Err(in_our_words(error)),
                Ok(plan) => match &plan.lacks {
                    Some(error) if has_whole => Err(error.clone()),
                    _ => Ok(plan),
                },
            };
            *known = Some(Look::after(known.take(), pages, read));
        }
        let Some(look) = known else {
            return Err(Failed::NotSent(NEARLY_USED_UP.into()));
        };
        let failure = look.failure.as_ref();
        let Some(plan) = &look.list else {
            return Err(failure.cloned().unwrap_or(Failed::NotFound));
        };
        let mut fetched = plan.fetched(self.on.me(), look.is_outdated);
        if let Some(error) = failure {
            let next = as_they_were(plan.at);
            let problem = format!("{} {next}", about(self.name, error));
            fetched.problems.push(problem);
        }
        if pace == Pace::OnlyUser {
            fetched.problems.push(NEARLY_USED_UP.into());
        }
        Ok(fetched)
    }

    /// Whether it can be read.
    pub async fn check(&self) -> Result<(), Failed> {
        let (owner, number) = self.address()?;
        let fields = self.fields(self.on, owner, number).await;
        fields.map(drop).map_err(in_our_words)
    }

    /// `None` if it has none, or none with choices.
    pub async fn status_field(&self) -> Result<Option<StatusField>, Failed> {
        let (owner, number) = self.address()?;
        let fields = self.fields(self.on, owner, number).await;
        let (fields, _) = fields.map_err(in_our_words)?;
        Ok(fields.status.map(|used| StatusField {
            project: fields.project,
            id: used.id,
            name: used.name,
            choices: fields.choices,
            is_locked: fields.is_locked,
        }))
    }

    /// The field for estimates, if there is one.
    pub async fn estimate_field(&self, on: &Reader) -> Result<Option<EstimateField>, Failed> {
        let (owner, number) = self.address()?;
        let fields = self.fields(on, owner, number).await;
        let (fields, _) = fields.map_err(in_our_words)?;
        Ok(fields.estimate.map(|used| EstimateField {
            project: fields.project,
            is_read_only: fields.is_locked,
            id: used.id,
            name: used.name,
        }))
    }

    fn address(&self) -> Result<(&str, i32), Failed> {
        github_project(self.name).ok_or_else(|| Failed::Refused(NO_ADDRESS.into()))
    }

    async fn read(&self, on: &Reader, ends: Instant, pages: &mut u32) -> Result<Plan, Failed> {
        let (owner, number) = self.address()?;
        *pages += 1;
        let (fields, statuses) = self.fields(on, owner, number).await?;
        let read = self
            .items((on, ends), (owner, number), &fields, pages)
            .await?;
        let now = self.on.now().await.unwrap_or_else(Timestamp::now);
        Ok(Plan::of(self.name, now, fields, statuses, read))
    }

    /// The fields that the board needs, and the statuses of the owner.
    async fn fields(
        &self,
        on: &Reader,
        owner: &str,
        number: i32,
    ) -> Result<(Fields, Option<Vec<Planning>>), Failed> {
        let variables = json!({"owner": owner, "number": number});
        let asked = self
            .preview
            .ask::<Answer<WithFields>>(on, FIELDS, variables);
        let (answer, missing) = asked.await?.split();
        let (project, statuses) = project(answer, missing.as_ref())?;
        let lacks = |path: &str| {
            let why = refused(missing.as_ref(), &format!("repositoryOwner.{path}"));
            why.map(|why| lacking(LACKS_FIELDS, &why))
        };
        // Without all of them, a Project with a status would look like one without.
        if let Some(why) = lacks("projectV2.fields") {
            return Err(why);
        }
        let fields: Option<Vec<_>> = project.fields.nodes.into_iter().collect();
        let fields = fields.ok_or_else(|| Failed::NoAnswer(LACKS_FIELDS.into()))?;
        let fields = Fields {
            project: project.id,
            is_locked: project.viewer_can_update == Some(false),
            ..Fields::of(fields)
        };
        if fields.status.is_some() {
            return Ok((fields, None));
        }
        if let Some(why) = lacks("planningStatuses") {
            return Err(why);
        }
        let Some(statuses) = statuses else {
            return Ok((fields, None));
        };
        let statuses: Option<Vec<_>> = statuses.nodes.into_iter().collect();
        let statuses = statuses.ok_or_else(|| Failed::NoAnswer(LACKS_FIELDS.into()))?;
        Ok((fields, Some(statuses)))
    }

    async fn items(
        &self,
        (on, ends): (&Reader, Instant),
        (owner, number): (&str, i32),
        fields: &Fields,
        pages: &mut u32,
    ) -> Result<Read, Failed> {
        let name =
            |field: &Option<Used>| field.as_ref().map_or(String::new(), |it| it.name.clone());
        let mut read = Read::default();
        let mut after: Option<String> = None;
        let mut count = 0;
        let mut seen = HashSet::new();
        let mut nulls = 0;
        let mut pages_read = 0;
        loop {
            *pages += 1;
            pages_read += 1;
            let variables = json!({
                "owner": owner,
                "number": number,
                "first": PER_PAGE,
                "after": after,
                "status": name(&fields.status),
                "hasStatus": fields.status.is_some(),
                "sprint": name(&fields.sprint),
                "hasSprint": fields.sprint.is_some(),
                "estimate": name(&fields.estimate),
                "hasEstimate": fields.estimate.is_some(),
            });
            let asked = self.preview.ask::<Answer<WithItems>>(on, ITEMS, variables);
            let (answer, missing) = match asked.await {
                Ok(found) => found.split(),
                // The next look would begin with the first page again and get no further.
                Err(Failed::NoAnswer(_) | Failed::NotSent(_))
                    if pages_read > 1 && Instant::now() >= ends =>
                {
                    read.is_slow = true;
                    return Ok(read);
                }
                Err(error) => return Err(error),
            };
            let missing = missing.as_ref();
            let (page, _) = project(answer, missing)?;
            let is_same = |used: &Option<Used>, now: Option<Known>| {
                let now = now.and_then(|known| known.id);
                used.as_ref()
                    .is_none_or(|used| Some(&used.id) == now.as_ref())
            };
            // Otherwise all cards would lose what the field said.
            if !(is_same(&fields.status, page.status)
                && is_same(&fields.sprint, page.sprint)
                && is_same(&fields.estimate, page.estimate))
            {
                let names = ["status", "sprint", "estimate"];
                let mut why = names.iter().filter_map(|name| {
                    let path = format!("{PROJECT}.{name}");
                    refused(missing, &path)
                });
                return Err(why.next().map_or_else(
                    || Failed::NoAnswer(FIELDS_CHANGED.into()),
                    |why| lacking(LACKS_FIELDS, &why),
                ));
            }
            read.gaps.note(missing, None);
            let list = page.items;
            let is_empty = list.nodes.is_empty();
            for (index, item) in list.nodes.into_iter().enumerate() {
                count += 1;
                match item {
                    Some(item) => {
                        let path = format!("{PROJECT}.items.nodes.{index}");
                        seen.insert(item.id.clone());
                        read.add(item, fields, missing, &path);
                    }
                    None => {
                        nulls += 1;
                        read.gaps.add(None);
                    }
                }
            }
            if !list.page_info.has_next_page {
                // One that somebody moves up between two pages is on neither.
                if pages_read > 1 && seen.len() + nulls < list.total_count {
                    read.gaps.add(Some(MOVED.into()));
                }
                return Ok(read);
            }
            if count >= MOST {
                read.has_more = true;
                return Ok(read);
            }
            let next = list.page_info.end_cursor;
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

const PROJECT: &str = "repositoryOwner.projectV2";
const MOVED: &str = "Somebody may have changed the order meanwhile. It is read again soon.";

/// The Project of an answer. GitHub also says nothing at all if the login may not see it.
fn project<P>(
    answer: Answer<P>,
    missing: Option<&Missing>,
) -> Result<(P, Option<Nodes<Planning>>), Failed> {
    let found = answer
        .repository_owner
        .and_then(|owner| Some((owner.project?, owner.planning_statuses)));
    found.ok_or_else(|| why(missing, PROJECT).unwrap_or(Failed::NotFound))
}

/// Says what to do if the login lacks the right for Projects. GitHub names the rights that
/// would do, and then those that are there.
fn in_our_words(error: Failed) -> Failed {
    with_right(error, NO_RIGHT)
}

/// The same for a change. Reading needs less, so a login can have the right for only that.
pub(super) fn to_change(error: Failed) -> Failed {
    with_right(error, NO_RIGHT_TO_CHANGE)
}

fn with_right(error: Failed, words: &str) -> Failed {
    let is_about_projects = |needs: &str| {
        let (_, scopes) = needs.split_once("following scopes:").unwrap_or_default();
        let (needed, _) = scopes.split_once(']').unwrap_or((scopes, ""));
        needed.contains("project")
    };
    match error {
        Failed::MissingRight { needs } if is_about_projects(&needs) => Failed::MissingRight {
            needs: words.into(),
        },
        error => error,
    }
}

/// An answer that is there, but lacks something that all the others depend on. That says
/// nothing about the right to read the Project.
fn lacking(what: &str, why: &Failed) -> Failed {
    Failed::NoAnswer(format!("{what} {why}"))
}

/// The items of a Project, as far as they go.
#[derive(Default)]
struct Read {
    cards: Vec<Card>,
    /// Notes that nobody made an issue of yet.
    drafts: usize,
    /// GitHub says only that they are there.
    hidden: usize,
    has_more: bool,
    /// The time was over before the last page.
    is_slow: bool,
    gaps: Gaps,
    /// Why some sprints are unknown.
    lacks_sprints: Option<Failed>,
}

impl Read {
    fn add(&mut self, item: Item, fields: &Fields, missing: Option<&Missing>, path: &str) {
        let issue = match (item.content, &*item.kind) {
            (Some(Content::Issue(issue)), _) => issue,
            // The board shows those of its stories.
            (_, "PULL_REQUEST") => return,
            (_, "DRAFT_ISSUE") => {
                self.drafts += 1;
                return;
            }
            _ => {
                // Otherwise GitHub gives another reason, which the gaps have.
                let is_hidden = refused(missing, &format!("{path}.content")).is_none();
                self.hidden += usize::from(is_hidden);
                return;
            }
        };
        let refused = |name: &str| refused(missing, &format!("{path}.{name}"));
        let choice = value::<Chosen>(item.status).and_then(|chosen| match chosen {
            Some(chosen) => chosen.choice(&fields.choices),
            None => Ok(None),
        });
        let iteration = value(item.sprint);
        let points = value::<Number>(item.estimate);
        let is_unread = choice.is_err()
            || refused("status").is_some()
            || (issue.node.status.is_none() && refused("content.status").is_some());
        let without = if is_unread {
            Without::Answer
        } else {
            Without::Status
        };
        let lacks_sprint = match &iteration {
            Ok(Some(_)) => None,
            Ok(None) if fields.sprint.is_none() => None,
            Ok(None) => refused("sprint").map(|why| lacking(LACKS_SPRINTS, &why)),
            Err(Unread) => Some(Failed::NoAnswer(LACKS_SPRINTS.into())),
        };
        self.lacks_sprints = self.lacks_sprints.take().or(lacks_sprint);
        let is_unknown = choice.is_err() || iteration.is_err() || points.is_err();
        if is_unknown || issue.node.lacks_parts() {
            self.gaps.add(None);
        }
        self.cards.push(Card {
            choice: choice.unwrap_or_default(),
            iteration: iteration.unwrap_or_default(),
            points: points.unwrap_or_default().and_then(|it| it.number),
            issue: Issue {
                key: key(&issue.repository.name_with_owner, issue.node.number),
                node: issue.node,
                without,
            },
        });
    }
}

#[derive(Debug, Deserialize)]
struct Number {
    /// A field of the issue itself names it differently from one of the Project.
    #[serde(alias = "value")]
    number: Option<f32>,
}

/// The value of a field, which is one of the Project or of the issue itself. It's empty if
/// the field got another kind meanwhile.
pub(super) fn value<T: DeserializeOwned>(value: Option<Value>) -> Result<Option<T>, Unread> {
    let value = value.map(|mut value| match value.get_mut("issueFieldValue") {
        Some(inner) => inner.take(),
        None => value,
    });
    let is_there = |value: &Value| value.as_object().is_some_and(|it| !it.is_empty());
    let Some(value) = value.filter(is_there) else {
        return Ok(None);
    };
    serde_json::from_value(value).map_err(|_| Unread)
}

impl Plan {
    fn of(
        name: &str,
        at: Timestamp,
        fields: Fields,
        of_owner: Option<Vec<Planning>>,
        read: Read,
    ) -> Self {
        let mut problems = Vec::new();
        if read.has_more {
            problems.push(format!(
                "{name} has more than {MOST} items. Only the first {MOST} are read. Archive those \
                 on GitHub that are done."
            ));
        }
        if read.is_slow {
            problems.push(format!(
                "{name}: {TOO_SLOW} The board has only what came until then."
            ));
        }
        if read.gaps.are_there {
            let next = "Open the Project on GitHub to see all of it.";
            let why = read.gaps.why.as_deref().unwrap_or(next);
            problems.push(format!(
                "{name}: GitHub left out something, so issues or parts of them can be missing. {why}"
            ));
        }
        match read.hidden {
            0 => {}
            1 => problems.push(format!(
                "{name} has an item that your login may not see, so it isn't shown."
            )),
            many => problems.push(format!(
                "{name} has {many} items that your login may not see, so they aren't shown."
            )),
        }
        match read.drafts {
            0 => {}
            1 => problems.push(format!(
                "{name} has a draft, which isn't shown. Turn it into an issue on GitHub to see it \
                 here."
            )),
            many => problems.push(format!(
                "{name} has {many} drafts, which aren't shown. Turn them into issues on GitHub to \
                 see them here."
            )),
        }
        let mut cards = read.cards;
        // One that somebody moves meanwhile can come twice, and the later one is newer.
        let mut seen = HashSet::new();
        cards.reverse();
        cards.retain(|card| seen.insert(card.issue.node.id.clone()));
        cards.reverse();
        let today = Offset::UTC.to_datetime(at).date();
        let since = at - SHOWN_AFTER_CLOSE;
        // A sprint shows all that was done in it, however long it takes.
        cards.retain(|card| {
            is_recent(card.issue.node.closed_at, since) || card.sprint(today).is_some()
        });

        let of_issues = cards
            .iter()
            .filter_map(|card| card.issue.node.status.clone());
        let of_issues: Vec<_> = of_issues.collect();
        let has_preview = of_owner.is_some() || !of_issues.is_empty();
        let statuses = has_preview.then(|| {
            let mut all = of_owner.unwrap_or_default();
            for status in of_issues {
                if !all.iter().any(|known| known.is(&status)) {
                    all.push(status);
                }
            }
            all
        });
        for card in &mut cards {
            if fields.status.is_some() {
                // The Project can say something else than the issue, and its board counts.
                card.issue.node.status = None;
            } else if !has_preview && card.issue.without == Without::Status {
                card.issue.without = Without::Preview;
            }
        }
        Self {
            at,
            today,
            is_cut: read.has_more || read.is_slow || read.gaps.are_there || read.hidden > 0,
            lacks: if read.is_slow {
                Some(Failed::NoAnswer(TOO_SLOW.into()))
            } else {
                read.lacks_sprints
            },
            fields,
            statuses,
            cards,
            problems,
        }
    }

    fn fetched(&self, me: &Person, is_outdated: bool) -> Fetched {
        let sprints = self.sprints();
        let (mut board, mut columns) = self.columns();
        if !sprints.is_empty() {
            board = BoardKind::Sprints;
            if self.fields.status.is_some() && !self.has_backlog_column() {
                // The backlog is a list of its own then.
                let without = columns.remove(0).statuses;
                columns[0].statuses.extend(without);
            }
        }
        let stories = self.cards.iter().zip(0..).filter_map(|(card, rank)| {
            let mut story = card.story(me, rank, self.today);
            if self.fields.status.is_some() && card.choice.is_none() {
                story.status.id = story.status.id.on_project();
            }
            // It would be in the backlog, where nobody looks for it.
            let is_old = !sprints.is_empty() && story.sprint.is_none() && !card.is_open();
            (!is_old).then_some(story)
        });
        let stories: Vec<_> = stories.collect();
        let mut lists = vec![Part::Stories(None)];
        lists.extend(sprints.iter().map(|sprint| Part::Stories(Some(sprint.id))));
        let when = |is_so: bool| if is_so { lists.clone() } else { Vec::new() };
        Fetched {
            missing: when(is_outdated),
            cut: when(self.is_cut),
            data: Some(JiraData {
                me: me.clone(),
                board,
                sprints,
                columns,
                stories,
                denied: Vec::new(),
            }),
            problems: self.problems.clone(),
        }
    }

    /// Those that aren't over, the earliest first. None at all if no issue is or was in one:
    /// a field that nobody uses would leave the board empty.
    fn sprints(&self) -> Vec<Sprint> {
        // A new sprint begins without issues, and somebody has to put the first one there.
        let is_used = |card: &Card| card.iteration.is_some();
        if !self.cards.iter().any(is_used) {
            return Vec::new();
        }
        let mut all: Vec<&Iteration> = Vec::new();
        let of_cards = self.cards.iter().filter_map(|card| card.iteration.as_ref());
        for iteration in self.fields.iterations.iter().chain(of_cards) {
            if !all.iter().any(|known| known.is(iteration)) {
                all.push(iteration);
            }
        }
        all.sort_by_key(|iteration| iteration.starts());
        let sprints = all.into_iter().filter_map(|it| it.sprint(self.today));
        sprints.collect()
    }

    fn has_backlog_column(&self) -> bool {
        let first = self.fields.choices.first();
        first.is_some_and(|first| first.shown().name.trim().to_lowercase() == "backlog")
    }

    /// The columns without sprints. The first one is the backlog.
    fn columns(&self) -> (BoardKind, Vec<Column>) {
        if self.fields.status.is_none() {
            return status::board(self.statuses.as_deref());
        }
        let mut choices: Vec<Status> = self.fields.choices.iter().map(Choice::shown).collect();
        // Somebody can add one while the issues are read.
        let of_cards = self.cards.iter().filter_map(|card| card.choice.as_ref());
        for new in of_cards.map(Choice::shown) {
            if !choices.iter().any(|known| known.id == new.id) {
                // Before the last one, which is for what is done, but never before the backlog.
                let last = choices.len().saturating_sub(1);
                choices.insert(last.max(usize::from(self.has_backlog_column())), new);
            }
        }
        let columns = choices
            .into_iter()
            .map(|it| status::column(&it.name, vec![it.id]));
        let mut columns: Vec<_> = columns.collect();
        let ours = |ids: [StatusId; 3]| ids.map(|id| id.on_project());
        let open: Vec<StatusId> = ours(status::open_ones()).into();
        if self.has_backlog_column() {
            columns[0].statuses.extend(open);
        } else {
            columns.insert(0, status::column("No status", open));
        }
        if let Some(last) = columns.last_mut() {
            last.statuses.extend(ours(status::closed_ones()));
        }
        (BoardKind::BacklogColumn, columns)
    }
}

/// Whether the board still shows an issue that was closed then, if at all.
fn is_recent(closed_at: Option<Timestamp>, since: Timestamp) -> bool {
    closed_at.is_none_or(|at| at >= since)
}

impl Card {
    fn is_open(&self) -> bool {
        self.issue.node.state == "OPEN"
    }

    fn sprint(&self, today: Date) -> Option<Sprint> {
        self.iteration.as_ref()?.sprint(today)
    }

    fn story(&self, me: &Person, rank: u32, today: Date) -> Story {
        let mut story = self.issue.story(me, rank);
        if let Some(choice) = &self.choice {
            story.status = choice.shown();
        }
        story.sprint = self.sprint(today).map(|sprint| sprint.id);
        story.points = self.points;
        story
    }
}

#[cfg(test)]
mod tests;
