//! The issues of a Project, with its columns, sprints, estimates and order.
//!
//! A Project can have issues of many repos, and also some that the login may not see. The
//! engine asks every few seconds, and what is due is decided here.

mod fields;

use std::collections::HashSet;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::Offset;
use serde::Deserialize;
use serde_json::{Value, json};

use self::fields::{Choice, Field, Fields, Iteration, Used};
use super::list::{Issue, Node, Nodes, SHOWN_AFTER_CLOSE, key};
use super::look::{Gaps, Look, NEARLY_USED_UP, about, as_they_were, in_time, pause};
use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use super::{reason, why};
use crate::domain::{BoardKind, Column, Person, Sprint, Status, StatusId, Story};
use crate::github::budget::{Api, Pace};
use crate::github::error::Failed;
use crate::github::found::Missing;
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
const FIELDS_CHANGED: &str = "The fields of the Project changed while they were read. They are \
                              read again soon.";
const LACKS_FIELDS: &str = "GitHub didn't give all fields of the Project.";
/// Reading needs less, but changes come with the same words.
const NO_RIGHT: &str = "it has no right to read Projects. Run `gh auth refresh -s project`, or \
                        give your token that right.";

/// The statuses of the owner are for a Project without a status of its own.
macro_rules! fields {
    ($of_owner:expr, $of_issue:expr) => {
        concat!(
            "query ProjectFields($owner: String!, $number: Int!) {
  repositoryOwner(login: $owner) {
    ...on Organization { login ",
            $of_owner,
            " }
    ...on User { login ",
            $of_owner,
            " }
    ...on ProjectV2Owner { projectV2(number: $number) {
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
      pageInfo { hasNextPage endCursor }
      nodes {
        type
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
struct WithFields {
    fields: Nodes<Field>,
}

#[derive(Debug, Deserialize)]
struct WithItems {
    status: Option<Known>,
    sprint: Option<Known>,
    estimate: Option<Known>,
    items: Page,
}

#[derive(Debug, Deserialize)]
struct Known {
    id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    nodes: Vec<Option<Item>>,
}

#[derive(Debug, Deserialize)]
struct Item {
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
            let read = in_time(self.on, async |on| self.read(&on, &mut pages).await);
            match read.await {
                Err(error) if concerns_all(&error) => return Err(error),
                read => *known = Some(Look::after(known.take(), pages, read)),
            }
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

    async fn read(&self, on: &Reader, pages: &mut u32) -> Result<Plan, Failed> {
        let address = self.name.split_once('/').and_then(|(owner, number)| {
            let number = number.parse::<i32>().ok().filter(|number| *number > 0)?;
            (!owner.is_empty()).then_some((owner, number))
        });
        let (owner, number) = address.ok_or_else(|| Failed::Refused(NO_ADDRESS.into()))?;
        *pages += 1;
        let (fields, statuses) = self.fields(on, owner, number).await?;
        let read = self.items(on, (owner, number), &fields, pages).await?;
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
        // Items that a company hides are no fields.
        let missing = missing.filter(|missing| matches!(missing, Missing::Denied(_)));
        let lacks = |path: &str| why(missing.as_ref(), &format!("repositoryOwner.{path}"));
        // Without all of them, a Project with a status would look like one without.
        if let Some(why) = lacks("projectV2.fields") {
            return Err(why);
        }
        let fields: Option<Vec<_>> = project.fields.nodes.into_iter().collect();
        let fields = fields.ok_or_else(|| Failed::NoAnswer(LACKS_FIELDS.into()))?;
        let fields = Fields::of(fields);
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
        on: &Reader,
        (owner, number): (&str, i32),
        fields: &Fields,
        pages: &mut u32,
    ) -> Result<Read, Failed> {
        let name =
            |field: &Option<Used>| field.as_ref().map_or(String::new(), |it| it.name.clone());
        let mut read = Read::default();
        let mut after: Option<String> = None;
        let mut count = 0;
        loop {
            *pages += 1;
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
            let (answer, missing) = asked.await?.split();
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
                return Err(Failed::NoAnswer(FIELDS_CHANGED.into()));
            }
            read.gaps.note(missing, None);
            let list = page.items;
            let is_empty = list.nodes.is_empty();
            for (index, item) in list.nodes.into_iter().enumerate() {
                count += 1;
                match item {
                    Some(item) => {
                        let path = format!("{PROJECT}.items.nodes.{index}");
                        read.add(item, missing, &path)?;
                    }
                    None => read.gaps.add(None),
                }
            }
            if !list.page_info.has_next_page {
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

/// The Project of an answer. GitHub also says nothing at all if the login may not see it.
fn project<P>(
    answer: Answer<P>,
    missing: Option<&Missing>,
) -> Result<(P, Option<Nodes<Planning>>), Failed> {
    let found = answer
        .repository_owner
        .and_then(|owner| Some((owner.project?, owner.planning_statuses)));
    found.ok_or_else(|| match why(missing, PROJECT) {
        Some(Failed::MissingRight { needs }) if needs.contains("scope") => Failed::MissingRight {
            needs: NO_RIGHT.into(),
        },
        why => why.unwrap_or(Failed::NotFound),
    })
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
    gaps: Gaps,
}

impl Read {
    fn add(&mut self, item: Item, missing: Option<&Missing>, path: &str) -> Result<(), Failed> {
        let issue = match (item.content, &*item.kind) {
            (Some(Content::Issue(issue)), _) => issue,
            // The board shows those of its stories.
            (_, "PULL_REQUEST") => return Ok(()),
            (_, "DRAFT_ISSUE") => {
                self.drafts += 1;
                return Ok(());
            }
            _ => {
                // Otherwise GitHub gives another reason, which the gaps have.
                let is_hidden = reason(missing, &format!("{path}.content")).is_none();
                self.hidden += usize::from(is_hidden);
                return Ok(());
            }
        };
        let is_unread = |name: &str| reason(missing, &format!("{path}.{name}")).is_some();
        let own = "content.status";
        let without = if is_unread("status") || (issue.node.status.is_none() && is_unread(own)) {
            Without::Answer
        } else {
            Without::Status
        };
        self.cards.push(Card {
            choice: value(item.status)?,
            iteration: value(item.sprint)?,
            points: value::<Number>(item.estimate)?.map(|it| it.number),
            issue: Issue {
                key: key(&issue.repository.name_with_owner, issue.node.number),
                node: issue.node,
                without,
            },
        });
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct Number {
    /// A field of the issue itself names it differently from one of the Project.
    #[serde(alias = "value")]
    number: f32,
}

/// The value of a field, which is one of the Project or of the issue itself. It's empty if
/// the field got another kind meanwhile.
fn value<T: serde::de::DeserializeOwned>(value: Option<Value>) -> Result<Option<T>, Failed> {
    let value = value.map(|mut value| match value.get_mut("issueFieldValue") {
        Some(inner) => inner.take(),
        None => value,
    });
    let is_there = |value: &Value| value.as_object().is_some_and(|it| !it.is_empty());
    let Some(value) = value.filter(is_there) else {
        return Ok(None);
    };
    let read = serde_json::from_value(value);
    read.map_err(|_| Failed::Unreadable("GitHub gave a field that cruisectl can't read.".into()))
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
        if read.gaps.are_there {
            let next = "Open the Project on GitHub to see all of it.";
            let why = read.gaps.why.as_deref().unwrap_or(next);
            problems.push(format!(
                "{name}: GitHub left out something, so issues, statuses, sprints or estimates can \
                 be missing. {why}"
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
        let since = at - SHOWN_AFTER_CLOSE;
        cards.retain(|card| card.issue.node.closed_at.is_none_or(|at| at >= since));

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
            today: Offset::UTC.to_datetime(at).date(),
            is_cut: read.has_more || read.gaps.are_there || read.hidden > 0,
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
            let story = card.story(me, rank, self.today);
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

    /// Those that aren't over, the earliest first. None at all if no open issue is in one:
    /// a field that nobody uses would leave the board empty.
    fn sprints(&self) -> Vec<Sprint> {
        let is_used = |card: &Card| card.is_open() && card.sprint(self.today).is_some();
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
                choices.insert(choices.len().saturating_sub(1), new);
            }
        }
        let columns = choices
            .into_iter()
            .map(|it| status::column(&it.name, vec![it.id]));
        let mut columns: Vec<_> = columns.collect();
        let open: Vec<StatusId> = status::open_ones().into();
        if self.has_backlog_column() {
            columns[0].statuses.extend(open);
        } else {
            columns.insert(0, status::column("No status", open));
        }
        if let Some(last) = columns.last_mut() {
            last.statuses.extend(status::closed_ones());
        }
        (BoardKind::BacklogColumn, columns)
    }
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
