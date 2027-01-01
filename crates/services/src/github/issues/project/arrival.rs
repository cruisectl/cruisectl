//! What a new issue gets on a Project.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::time::{Instant, timeout_at};

use super::{Project, to_change};
use crate::domain::IssueId;
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::issues::list::Nodes;
use crate::github::issues::moves::{Aim, unreadable_project};
use crate::github::issues::talk::{FRESH, READ, SEND};
use crate::github::issues::why;
use crate::github::reader::{Hands, Reader};
use crate::ports::{CHANGE_LIMIT, PortError};

/// When to stop waiting for an answer. The engine does so a little later, and then it would
/// forget the issue that it already has.
const DONE: Duration = Duration::from_secs(18);
const _: () = assert!(SEND.as_secs() < DONE.as_secs() && DONE.as_secs() < CHANGE_LIMIT.as_secs());
const NO_ESTIMATES: &str = "The Project has no field for estimates any more.";
const NOT_THERE: &str = "The Project doesn't show this issue yet.";

const PLACES: &str = "query PlacesOf($issue: ID!) {
  node(id: $issue) { ...on Issue {
    projectItems(first: 100) { nodes { id project { id } } }
  } }
}";

/// GitHub takes this twice, and then nothing changes.
const ADD: &str = "mutation AddIssue($project: ID!, $issue: ID!) {
  made: addProjectV2ItemById(input: {projectId: $project, contentId: $issue}) {
    item { id }
  }
}";

const ESTIMATE: &str =
    "mutation Estimate($project: ID!, $item: ID!, $field: ID!, $points: Float!) {
  made: updateProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field, value: {number: $points}
  }) { projectV2Item { id } }
}";

/// Where a new issue goes.
pub(in crate::github::issues) struct Target {
    pub id: String,
    pub has_estimate: bool,
    /// Whether GitHub says that this login can't change the Project.
    pub is_closed: bool,
}

#[derive(Debug, Deserialize)]
struct Places {
    node: Option<OnProjects>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnProjects {
    project_items: Nodes<OnProject>,
}

#[derive(Debug, Deserialize)]
struct OnProject {
    id: String,
    project: Id,
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

impl Places {
    fn place(self, project: &str) -> Option<OnProject> {
        let places = self.node.map(|node| node.project_items.nodes);
        let mut places = places.into_iter().flatten().flatten();
        places.find(|place| place.is_on(project))
    }
}

impl OnProject {
    fn is_on(&self, project: &str) -> bool {
        self.project.id == project
    }
}

impl Project<'_> {
    pub async fn target(&self, on: &Reader) -> Result<Target, Failed> {
        let (owner, number) = self.address()?;
        let fields = self.fields(on, owner, number).await;
        let (fields, _) = fields.map_err(super::in_our_words)?;
        Ok(Target {
            id: fields.project,
            has_estimate: fields.estimate.is_some(),
            is_closed: fields.is_locked,
        })
    }
}

/// Puts a new issue on the Project. `start` is when all that belongs to it began. Says whether
/// it is surely there, since the issue itself is created and nobody may forget that.
pub(in crate::github::issues) async fn add(
    hands: &Hands<'_>,
    start: Instant,
    project: &str,
    issue: &IssueId,
) -> bool {
    let variables = json!({"project": project, "issue": issue.0});
    let sending = hands.change_until(start + SEND, ADD, variables);
    let made = match timeout_at(start + DONE, sending).await {
        Ok(Ok(made)) => made.split().0,
        Ok(Err(why)) => {
            tracing::warn!("a new issue isn't on its Project: {why}");
            return false;
        }
        Err(_) => {
            tracing::warn!("a new issue may not be on its Project: no answer in time");
            return false;
        }
    };
    made["made"]["item"]["id"].is_string()
}

/// The same for an issue from an earlier try, which can be there already.
pub(in crate::github::issues) async fn bring(
    hands: &Hands<'_>,
    on: &Reader,
    project: &Project<'_>,
    start: Instant,
    issue: &IssueId,
) -> bool {
    let target = match project.target(on).await {
        Ok(target) if !target.is_closed => target,
        _ => return false,
    };
    let places = on.ask::<Places>(PLACES, json!({"issue": issue.0})).await;
    let is_there = places.is_ok_and(|places| places.split().0.place(&target.id).is_some());
    is_there || add(hands, start, &target.id, issue).await
}

/// Gives a new issue its estimate. Boards need a moment until they know it.
pub(in crate::github::issues) async fn estimate(
    hands: &Hands<'_>,
    on: &Project<'_>,
    issue: &IssueId,
    points: f32,
) -> Result<(), PortError> {
    let not_sent = |error: Failed| of_change(error.before_change());
    let start = Instant::now();
    let reader = on.on.until(start + READ);
    let (owner, number) = on.address().map_err(not_sent)?;
    let fields = on.fields(&reader, owner, number).await;
    let fields =
        fields.map_err(|error| unreadable_project(on.name, super::in_our_words(error), Aim::Look));
    let (fields, _) = fields.map_err(not_sent)?;
    let Some(field) = &fields.estimate else {
        return Err(PortError::Refused(NO_ESTIMATES.into()));
    };
    let asked = reader
        .ask::<Places>(PLACES, json!({"issue": issue.0}))
        .await;
    let latest = Instant::now() + FRESH;
    let (answer, missing) = asked.map_err(not_sent)?.split();
    if let Some(why) = why(missing.as_ref(), "node") {
        return Err(not_sent(why));
    }
    let Some(place) = answer.place(&fields.project) else {
        return Err(PortError::NotYet(NOT_THERE.into()));
    };
    let variables = json!({
        "project": fields.project,
        "item": place.id,
        "field": field.id,
        "points": decimal(points),
    });
    let sent = hands.change_until(latest, ESTIMATE, variables).await;
    let (made, _) = sent.map_err(|error| of_change(to_change(error)))?.split();
    if made["made"]["projectV2Item"]["id"].is_string() {
        return Ok(());
    }
    Err(of_change(unreadable()))
}

/// The number that the user typed. As it is, 0.1 would become 0.10000000149011612.
fn decimal(points: f32) -> f64 {
    let exact = f64::from(points);
    points.to_string().parse().unwrap_or(exact)
}
