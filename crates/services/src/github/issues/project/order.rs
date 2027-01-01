//! Gives issues another place on a Project, or another sprint.
//!
//! A Project has one order for all its items, and each sprint shows a part of it. GitHub has
//! no way to say "only if it's still where I read it", so the whole order is read right
//! before a change.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::mem;
use std::sync::LazyLock;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::Offset;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use super::fields::{Fields, Iteration};
use super::{
    Answer, FIELDS_CHANGED, Known, LACKS_SPRINTS, MOST, PROJECT, Project, in_our_words, is_recent,
    lacking, project, to_change, value,
};
use crate::domain::{BoardKind, IssueId, Spot, Sprint, StoryKey, list_name};
use crate::github::answer::{GitHubAnswer, Missing};
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::issues::list::{RepoName, SHOWN_AFTER_CLOSE, key};
use crate::github::issues::moves::{Aim, gone, is_still, unreadable_project};
use crate::github::issues::refused;
use crate::github::issues::talk::{FRESH, READ};
use crate::github::prs::PageInfo;
use crate::github::reader::{Hands, Reader};
use crate::ports::{
    LOOK_FIRST, Moving, Place, PortError, RankMove, Refusal, SprintMove, Unplanned,
};

const PER_PAGE: usize = 100;
/// So many issues get their sprint with one request. GitHub gives up after 10 seconds.
const BATCH: usize = 5;
/// After this time nothing is sent any more. The engine waits for 20 seconds, and after that
/// nobody would know what happened.
const SEND: Duration = Duration::from_secs(14);
const NO_SPRINT: &str =
    "This sprint is over or isn't in the Project any more, so nothing can go into it.";
const WAS_OVER: &str = "Its sprint is over or isn't in the Project any more. Sync to see where the issue \
                        is now.";
const STAYS_CLOSED: &str = "It's closed, and the backlog has only open issues, so it stays in its \
                            sprint.";
const TOO_LONG: &str = "GitHub didn't give the whole Project in time. If that happens again, archive \
                        in the Project what is done.";
/// After the reason why an issue didn't get its sprint.
const PLACE_CHANGED: &str = "Its place in the Project may have changed.";
const NO_FIELD: &str = "The Project has no field for sprints any more. Sync to see what it has.";
const TOO_SLOW: &str = "Not tried, because GitHub took too long for the others. Move it again.";
const NOT_TRIED: &str = "Not tried, because GitHub didn't answer for the issues before it.";

const ORDER: &str = "query ProjectOrder(
  $owner: String!, $number: Int!, $first: Int!, $after: String
  $sprint: String!, $hasSprint: Boolean!
) {
  repositoryOwner(login: $owner) { ...on ProjectV2Owner { projectV2(number: $number) {
    sprint: field(name: $sprint) @include(if: $hasSprint) {
      ...on ProjectV2FieldCommon { id }
    }
    items(first: $first, after: $after, orderBy: {field: POSITION, direction: ASC}) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes {
        id type
        sprint: fieldValueByName(name: $sprint) @include(if: $hasSprint) {
          ...on ProjectV2ItemFieldIterationValue { iterationId title startDate duration }
        }
        content {
          __typename
          ...on Issue { id number state closedAt repository { nameWithOwner } }
        }
      }
    }
  } } }
}";

const SPRINTS_NOW: &str = "query SprintsNow($items: [ID!]!, $sprint: String!) {
  nodes(ids: $items) { ...on ProjectV2Item {
    id isArchived
    sprint: fieldValueByName(name: $sprint) {
      ...on ProjectV2ItemFieldIterationValue { iterationId title startDate duration }
    }
  } }
}";

/// Without `$after`, the item goes to the top.
const RANK: &str = "mutation Rank($project: ID!, $item: ID!, $after: ID) {
  made: updateProjectV2ItemPosition(input: {
    projectId: $project, itemId: $item, afterId: $after
  }) { clientMutationId }
}";

/// The changes for one issue, two, and so on.
static PLAN: LazyLock<Vec<String>> =
    LazyLock::new(|| (1..=BATCH).map(|count| planning(count, true)).collect());
/// The same to take them out of their sprint.
static UNPLAN: LazyLock<Vec<String>> =
    LazyLock::new(|| (1..=BATCH).map(|count| planning(count, false)).collect());

/// A request for so many issues. GitHub makes its changes one after another, so an issue can
/// go behind the one before it.
fn planning(count: usize, has_sprint: bool) -> String {
    let (name, sprint) = if has_sprint {
        ("Plan", ", $sprint: String!")
    } else {
        ("Unplan", "")
    };
    let mut text = format!("mutation {name}($project: ID!, $field: ID!{sprint}");
    for at in 0..count {
        let _ = write!(
            text,
            ", $item{at}: ID!, $moves{at}: Boolean!, $after{at}: ID"
        );
    }
    text += ") {\n";
    for at in 0..count {
        let input = format!("projectId: $project, itemId: $item{at}, fieldId: $field");
        let set = if has_sprint {
            format!(
                "updateProjectV2ItemFieldValue(input: {{{input}, value: {{iterationId: $sprint}}}})"
            )
        } else {
            format!("clearProjectV2ItemFieldValue(input: {{{input}}})")
        };
        let _ = writeln!(text, "  set{at}: {set} {{ projectV2Item {{ id }} }}");
        let input = format!("projectId: $project, itemId: $item{at}, afterId: $after{at}");
        let _ = writeln!(
            text,
            "  place{at}: updateProjectV2ItemPosition(input: {{{input}}}) @include(if: $moves{at}) \
             {{ clientMutationId }}"
        );
    }
    text + "}"
}

#[derive(Debug, Deserialize)]
struct Page {
    sprint: Option<Known>,
    items: Items,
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
    sprint: Option<Value>,
    content: Option<Content>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "__typename")]
enum Content {
    Issue(Found),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    id: String,
    number: u64,
    state: String,
    closed_at: Option<Timestamp>,
    repository: RepoName,
}

#[derive(Debug, Deserialize)]
struct Now {
    nodes: Vec<Option<ItemNow>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemNow {
    id: String,
    is_archived: bool,
    sprint: Option<Value>,
}

/// Everything on the Project in its order, as far as the board shows it.
struct Order {
    fields: Fields,
    today: Date,
    places: Vec<OneItem>,
    /// Something is there that GitHub doesn't tell.
    has_gaps: bool,
    /// It came on several pages, so what the first one said is older.
    is_long: bool,
    /// Whether the board has sprints and a backlog.
    has_sprints: bool,
    /// Until then, this counts as true.
    latest: Instant,
}

struct OneItem {
    id: String,
    /// `None` for pull requests, drafts and what the login may not see.
    issue: Option<OneIssue>,
    /// It can be an issue, but GitHub doesn't say which.
    is_hidden: bool,
}

struct OneIssue {
    id: String,
    key: StoryKey,
    /// Also one that is over.
    iteration: Option<Iteration>,
    is_open: bool,
    is_recent: bool,
}

/// A change of ours. GitHub's pages can lag behind it.
struct Made {
    item: String,
    sprint: Option<Iteration>,
    /// `None` if the item kept its place.
    after: Option<String>,
}

/// Ranks the issue if it is still where the user saw it.
pub(in crate::github::issues) async fn rank(
    hands: &Hands<'_>,
    on: &Project<'_>,
    change: &RankMove,
) -> Result<(), PortError> {
    let order = Order::read(on, Instant::now() + READ).await;
    let order = order.map_err(not_sent)?;
    let found = order.find(&change.id, &change.key);
    let (at, issue) = found.map_err(not_sent)?;
    let (key, sprint) = (&issue.key, order.sprint_of(issue));
    let list = order.list(sprint, at).into_iter();
    let list: Vec<_> = list.map(|(_, issue)| issue.key.clone()).collect();
    let now = Spot::among(&list, sprint, key).unwrap_or_default();
    if order.has_lost(change.expected.sprint) {
        return Err(PortError::Refused(WAS_OVER.into()));
    }
    if !change.expected.is_same_place(&now) {
        let now = now.name(&order.list_name(sprint));
        return Err(PortError::Changed { now });
    }
    let Some(place) = change.place.now(&list, key)? else {
        return Ok(());
    };
    if place.is_at(&now) {
        return Ok(());
    }
    let variables = json!({
        "project": order.fields.project,
        "item": order.places[at].id,
        "after": order.behind(&place),
    });
    let sent = hands.change_until(order.latest, RANK, variables).await;
    sent.map(drop).map_err(|error| of_change(to_change(error)))
}

/// Puts the issues into another sprint, or into the backlog.
pub(in crate::github::issues) async fn set_sprint(
    hands: &Hands<'_>,
    on: &Project<'_>,
    change: &SprintMove,
) -> Result<Vec<Refusal>, Unplanned> {
    let mut planning = Planning {
        ends: Instant::now() + SEND,
        order: None,
        queue: change.stories.iter().collect(),
        refused: Vec::new(),
        made: Vec::new(),
    };
    while !planning.queue.is_empty() {
        if let Err(error) = planning.next(hands, on, change.to).await {
            planning.stopped_by(error)?;
        }
    }
    let mut refused = planning.refused;
    // In the order that the user knows.
    let place = |key: &StoryKey| change.stories.iter().position(|story| story.key == *key);
    refused.sort_by_key(|story| place(&story.key));
    Ok(refused)
}

/// How far a change of several issues has come.
struct Planning<'a> {
    ends: Instant,
    order: Option<Order>,
    queue: Vec<&'a Moving>,
    refused: Vec<Refusal>,
    made: Vec<Made>,
}

impl<'a> Planning<'a> {
    /// Compares the next issues with where they should still be, and moves them.
    async fn next(
        &mut self,
        hands: &Hands<'_>,
        on: &Project<'_>,
        to: Option<u64>,
    ) -> Result<(), PortError> {
        let mut order = match self.order.take() {
            Some(order) => order,
            None => {
                let ends = self.ends.min(Instant::now() + READ);
                let order = Order::read(on, ends).await;
                let mut order = order.map_err(not_sent)?;
                self.made.iter().for_each(|made| order.has(made));
                order
            }
        };
        let Some(field) = order.fields.sprint.as_ref().map(|used| used.id.clone()) else {
            return Err(PortError::Refused(NO_FIELD.into()));
        };
        let gone = || PortError::Never(NO_SPRINT.into());
        let sprint = to.map(|to| order.iteration(to).ok_or_else(gone));
        let sprint = sprint.transpose()?;
        let mut variables = Map::new();
        variables.insert("project".into(), json!(order.fields.project));
        variables.insert("field".into(), json!(field));
        if let Some(sprint) = &sprint {
            variables.insert("sprint".into(), json!(sprint.id()));
        }

        let count = BATCH.min(self.queue.len());
        let mut latest = order.latest;
        if order.is_long {
            let ends = self.ends.min(Instant::now() + READ);
            let on = on.on.until(ends);
            let looked = order.look_again(&on, &self.queue[..count]).await;
            looked.map_err(not_sent)?;
            // The places can be older. At worst, that makes an order which somebody corrects.
            latest = Instant::now() + FRESH;
        }
        let latest = latest.min(self.ends);
        let mut batch: Vec<(&'a Moving, Made)> = Vec::new();
        for story in self.queue.drain(..count) {
            let at = match order.compare(story, to) {
                Ok(at) => at,
                Err(why) => {
                    let key = story.key.clone();
                    self.refused.push(Refusal { key, why });
                    continue;
                }
            };
            if story.expected == to {
                continue;
            }
            let made = Made {
                item: order.places[at].id.clone(),
                sprint: sprint.clone(),
                after: order.end_of(to, at),
            };
            let index = batch.len();
            variables.insert(format!("item{index}"), json!(made.item));
            variables.insert(format!("moves{index}"), json!(made.after.is_some()));
            variables.insert(format!("after{index}"), json!(made.after));
            order.has(&made);
            batch.push((story, made));
        }
        if batch.is_empty() {
            self.order = Some(order);
            return Ok(());
        }
        let all = if sprint.is_some() { &PLAN } else { &UNPLAN };
        let mutation = &LazyLock::force(all)[batch.len() - 1];
        let sent = hands.change_until(latest, mutation, variables.into()).await;
        let error = match sent {
            Ok(answer) => {
                let is_as_noted = self.note(batch, answer)?;
                self.order = is_as_noted.then_some(order);
                return Ok(());
            }
            Err(error) => error,
        };
        let is_old = matches!(error, Failed::NotSent(_)) && Instant::now() >= latest;
        let error = of_change(to_change(error));
        if is_unknown(&error) {
            return Err(error);
        }
        // GitHub made none of these.
        let batch = batch.into_iter().map(|(story, _)| story);
        self.queue.splice(..0, batch);
        // If they waited too long for their turn, they are compared again.
        if is_old { Ok(()) } else { Err(error) }
    }

    /// Notes what GitHub made of these. An issue that has its sprint but not its place counts
    /// as moved: the next sync shows where it is. Returns whether GitHub took all of them.
    fn note(
        &mut self,
        batch: Vec<(&'a Moving, Made)>,
        answer: GitHubAnswer<Value>,
    ) -> Result<bool, PortError> {
        let (data, missing) = answer.split();
        let mut unclear = None;
        let mut is_whole = true;
        for (at, (story, mut made)) in batch.into_iter().enumerate() {
            let name = format!("set{at}");
            let has_place = made.after.is_some() && !data[format!("place{at}")].is_null();
            if data[&name]["projectV2Item"]["id"].is_string() {
                if made.after.is_some() && !has_place {
                    is_whole = false;
                    made.after = None;
                }
                self.made.push(made);
                continue;
            }
            is_whole = false;
            // An error that comes with a result isn't about the change, which was made.
            let is_refused = data[&name].is_null();
            let why = refused(missing.as_ref(), &name).filter(|_| is_refused);
            let why = why.unwrap_or_else(unreadable);
            match of_change(to_change(why)) {
                error if is_unknown(&error) => unclear = Some(error),
                error => {
                    let key = story.key.clone();
                    let mut why = error.to_string();
                    if has_place {
                        why = format!("{} {PLACE_CHANGED}", sentence(&why));
                    }
                    self.refused.push(Refusal { key, why });
                }
            }
        }
        unclear.map_or(Ok(is_whole), Err)
    }

    /// The error is about the issues in the queue. If it leaves open what happened, they are
    /// those that surely stayed.
    fn stopped_by(&mut self, error: PortError) -> Result<(), Unplanned> {
        let is_unknown = is_unknown(&error);
        if self.made.is_empty() && !is_unknown {
            return Err(Unplanned {
                error,
                refused: mem::take(&mut self.refused),
            });
        }
        let why = if is_unknown {
            NOT_TRIED.into()
        } else if Instant::now() >= self.ends {
            TOO_SLOW.into()
        } else {
            error.to_string()
        };
        let rest = self.queue.drain(..).map(|story| Refusal {
            key: story.key.clone(),
            why: why.clone(),
        });
        self.refused.extend(rest);
        if is_unknown {
            let refused = mem::take(&mut self.refused);
            return Err(Unplanned { error, refused });
        }
        Ok(())
    }
}

/// Whether GitHub may have made the change nevertheless.
fn is_unknown(error: &PortError) -> bool {
    matches!(error, PortError::NoAnswer(_) | PortError::Other(_))
}

/// For what is read before a change.
fn not_sent(failed: Failed) -> PortError {
    of_change(failed.before_change())
}

impl Order {
    async fn read(project: &Project<'_>, ends: Instant) -> Result<Self, Failed> {
        let read = Self::read_all(project, ends).await;
        read.map_err(|error| unreadable_project(project.name, in_our_words(error), Aim::Move))
    }

    async fn read_all(of: &Project<'_>, ends: Instant) -> Result<Self, Failed> {
        let on = &of.on.until(ends);
        let (owner, number) = of.address()?;
        let (fields, _) = of.fields(on, owner, number).await?;
        let now = on.now().await.unwrap_or_else(Timestamp::now);
        let since = now - SHOWN_AFTER_CLOSE;
        let sprint = fields.sprint.as_ref();
        let mut places = Vec::new();
        let mut has_gaps = false;
        let mut is_long = false;
        let mut total;
        let mut after: Option<String> = None;
        loop {
            let variables = json!({
                "owner": owner,
                "number": number,
                "first": PER_PAGE,
                "after": after,
                "sprint": sprint.map_or("", |sprint| &sprint.name),
                "hasSprint": sprint.is_some(),
            });
            let asked = on.ask::<Answer<Page>>(ORDER, variables).await;
            let asked = asked.map_err(|error| {
                if is_long && Instant::now() >= ends {
                    Failed::NoAnswer(TOO_LONG.into())
                } else {
                    error
                }
            });
            let (answer, missing) = asked?.split();
            let missing = missing.as_ref();
            let (page, _) = project(answer, missing)?;
            let of_page = page.sprint.and_then(|known| known.id);
            if sprint.is_some_and(|sprint| Some(&sprint.id) != of_page.as_ref()) {
                return Err(Failed::NoAnswer(FIELDS_CHANGED.into()));
            }
            has_gaps |= missing.is_some_and(Missing::lacks_items);
            for (index, item) in page.items.nodes.into_iter().enumerate() {
                let path = format!("{PROJECT}.items.nodes.{index}");
                match item {
                    Some(item) => {
                        let item = OneItem::of(item, since, missing, &path)?;
                        has_gaps |= item.is_hidden;
                        places.push(item);
                    }
                    None => has_gaps = true,
                }
            }
            total = page.items.total_count;
            if !page.items.page_info.has_next_page {
                break;
            }
            is_long = true;
            after = page.items.page_info.end_cursor;
            // The board has no more either.
            if places.len() >= MOST || after.is_none() {
                has_gaps = true;
                break;
            }
        }
        // One that somebody moves meanwhile can come twice, and the later one is newer.
        let mut seen = HashSet::new();
        places.reverse();
        places.retain(|item| seen.insert(item.id.clone()));
        places.reverse();
        // One that somebody moves up between two pages is on neither.
        has_gaps |= places.len() < total;
        let mut order = Self {
            fields,
            today: Offset::UTC.to_datetime(now).date(),
            places,
            has_gaps,
            is_long,
            has_sprints: false,
            latest: Instant::now() + FRESH,
        };
        let is_used = order.issues().any(|(_, issue)| {
            issue.iteration.is_some() && (issue.is_recent || order.sprint_of(issue).is_some())
        });
        order.has_sprints = is_used && !order.sprints().is_empty();
        Ok(order)
    }

    /// Reads once more in which sprints these are.
    async fn look_again(&mut self, on: &Reader, stories: &[&Moving]) -> Result<(), Failed> {
        let Some(sprint) = &self.fields.sprint else {
            return Ok(());
        };
        let is_asked = |issue: &OneIssue| stories.iter().any(|story| story.id.0 == issue.id);
        let ours = self.issues().filter(|(_, issue)| is_asked(issue));
        let ours: Vec<_> = ours.map(|(at, _)| self.places[at].id.clone()).collect();
        if ours.is_empty() {
            return Ok(());
        }
        let variables = json!({"items": ours, "sprint": sprint.name});
        let (now, missing) = on.ask::<Now>(SPRINTS_NOW, variables).await?.split();
        let missing = missing.as_ref();
        if now.nodes.len() != ours.len() {
            return Err(unreadable());
        }
        for (index, (id, now)) in ours.iter().zip(now.nodes).enumerate() {
            let path = format!("nodes.{index}");
            let Some(now) = now.filter(|now| !now.is_archived) else {
                match refused(missing, &path) {
                    None => self.has_gaps |= missing.is_some_and(Missing::lacks_items),
                    Some(Failed::NotFound) => {}
                    Some(why) => return Err(why),
                }
                self.places.retain(|item| item.id != *id);
                continue;
            };
            let iteration = iteration_of(now.sprint, missing, &path)?;
            let mut items = self.places.iter_mut().filter(|item| item.id == now.id);
            if let Some(issue) = items.next().and_then(|item| item.issue.as_mut()) {
                issue.iteration = iteration;
            }
        }
        Ok(())
    }

    fn issues(&self) -> impl Iterator<Item = (usize, &OneIssue)> {
        let all = self.places.iter().enumerate();
        all.filter_map(|(at, item)| Some((at, item.issue.as_ref()?)))
    }

    /// Also those that are over.
    fn iterations(&self) -> impl Iterator<Item = &Iteration> {
        let of_issues = self.issues().filter_map(|(_, it)| it.iteration.as_ref());
        self.fields.iterations.iter().chain(of_issues)
    }

    fn sprints(&self) -> Vec<Sprint> {
        let all = self.iterations().filter_map(|it| it.sprint(self.today));
        let mut seen = HashSet::new();
        all.filter(|sprint| seen.insert(sprint.id)).collect()
    }

    fn iteration(&self, sprint: u64) -> Option<Iteration> {
        let is_it = |it: &&Iteration| it.sprint(self.today).is_some_and(|it| it.id == sprint);
        self.iterations().find(is_it).cloned()
    }

    /// Whether the user saw a sprint that doesn't count any more. Then nobody has to have
    /// moved its issues.
    fn has_lost(&self, sprint: Option<u64>) -> bool {
        sprint.is_some_and(|sprint| self.iteration(sprint).is_none())
    }

    /// As the board shows it. An issue whose sprint is over is in the backlog.
    fn sprint_of(&self, issue: &OneIssue) -> Option<u64> {
        let sprint = issue.iteration.as_ref()?.sprint(self.today)?;
        Some(sprint.id)
    }

    fn list_name(&self, sprint: Option<u64>) -> String {
        let board = if self.has_sprints {
            BoardKind::Sprints
        } else {
            BoardKind::Columns
        };
        list_name(sprint, &self.sprints(), board)
    }

    /// Where the issue of the user is now.
    fn find(&self, id: &IssueId, key: &StoryKey) -> Result<(usize, &OneIssue), Failed> {
        let found = self.issues().find(|(_, issue)| issue.id == id.0);
        let (at, issue) = found.ok_or_else(|| {
            if self.has_gaps {
                Aim::Move.not_said()
            } else {
                gone(key, Aim::Move)
            }
        })?;
        is_still(key, &issue.key, Aim::Move)?;
        Ok((at, issue))
    }

    /// Where the issue is if it's still in the sprint where the user saw it, and can go to
    /// the other one.
    fn compare(&self, story: &Moving, to: Option<u64>) -> Result<usize, String> {
        let found = self.find(&story.id, &story.key);
        let (at, issue) = found.map_err(|why| why.to_string())?;
        let now = self.sprint_of(issue);
        if self.has_lost(story.expected) {
            return Err(WAS_OVER.into());
        }
        if now == story.expected {
            // No list would show it, and undo couldn't find it.
            let vanishes = to.is_none() && now.is_some() && !issue.is_open;
            return if vanishes {
                Err(STAYS_CLOSED.into())
            } else {
                Ok(at)
            };
        }
        let (was, now) = (self.list_name(story.expected), self.list_name(now));
        Err(format!(
            "Someone else moved it from {was} to {now}. {LOOK_FIRST}"
        ))
    }

    /// What the board shows of this sprint, or of the backlog, and also the issue at `with`.
    fn list(&self, sprint: Option<u64>, with: usize) -> Vec<(usize, &OneIssue)> {
        let is_shown = |issue: &OneIssue| {
            let is_in_backlog = issue.is_recent && (issue.is_open || !self.has_sprints);
            sprint.is_some() || is_in_backlog
        };
        let here = self.issues().filter(|(at, issue)| {
            self.sprint_of(issue) == sprint && (*at == with || is_shown(issue))
        });
        here.collect()
    }

    /// The item behind which this place is, whatever it is. `None` for the top.
    fn behind(&self, place: &Place) -> Option<&str> {
        let at = |key: &StoryKey| {
            self.issues()
                .find(|(_, it)| it.key == *key)
                .map(|(at, _)| at)
        };
        let item = match place {
            Place::After(other) => self.places.get(at(other)?),
            Place::Before(other) => self.places[..at(other)?].last(),
        };
        item.map(|item| &*item.id)
    }

    /// The last item of this list. `None` if the one at `moved` is behind it already.
    fn end_of(&self, sprint: Option<u64>, moved: usize) -> Option<String> {
        let list = self.list(sprint, moved);
        let (last, _) = list.into_iter().rfind(|(at, _)| *at != moved)?;
        (last > moved).then(|| self.places[last].id.clone())
    }

    /// Takes over a change of ours.
    fn has(&mut self, made: &Made) {
        let at = |places: &[OneItem], id: &str| places.iter().position(|item| item.id == id);
        let Some(from) = at(&self.places, &made.item) else {
            return;
        };
        if let Some(issue) = &mut self.places[from].issue {
            issue.iteration.clone_from(&made.sprint);
        }
        let after = made.after.as_ref();
        if after.is_some_and(|after| at(&self.places, after).is_some()) {
            let item = self.places.remove(from);
            let to = after.and_then(|after| at(&self.places, after));
            self.places.insert(to.map_or(from, |to| to + 1), item);
        }
    }
}

impl OneItem {
    fn of(
        item: Item,
        since: Timestamp,
        missing: Option<&Missing>,
        path: &str,
    ) -> Result<Self, Failed> {
        let iteration = iteration_of(item.sprint, missing, path)?;
        let issue = match item.content {
            Some(Content::Issue(issue)) => Some(OneIssue {
                key: key(&issue.repository.name_with_owner, issue.number),
                id: issue.id,
                iteration,
                is_open: issue.state == "OPEN",
                is_recent: is_recent(issue.closed_at, since),
            }),
            _ => None,
        };
        Ok(Self {
            id: item.id,
            is_hidden: issue.is_none() && !["PULL_REQUEST", "DRAFT_ISSUE"].contains(&&*item.kind),
            issue,
        })
    }
}

/// The sprint of the item at this path, also one that is over.
fn iteration_of(
    sprint: Option<Value>,
    missing: Option<&Missing>,
    path: &str,
) -> Result<Option<Iteration>, Failed> {
    let iteration = value::<Iteration>(sprint);
    let iteration = iteration.map_err(|_| Failed::NoAnswer(LACKS_SPRINTS.into()))?;
    // It would look like an issue of the backlog.
    if let Some(why) = refused(missing, &format!("{path}.sprint")) {
        return Err(lacking(LACKS_SPRINTS, &why));
    }
    Ok(iteration)
}

/// GitHub's words can end without a stop.
fn sentence(text: &str) -> String {
    let is_whole = text.ends_with(['.', '!', '?']);
    let end = if is_whole { "" } else { "." };
    format!("{text}{end}")
}

#[cfg(test)]
mod tests;
