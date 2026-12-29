//! What a new issue gets on a Project.

use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::{Project, to_change};
use crate::domain::IssueId;
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::issues::list::Nodes;
use crate::github::issues::moves::{Aim, unreadable_project};
use crate::github::issues::talk::{FRESH, READ};
use crate::github::issues::why;
use crate::github::reader::{Hands, Reader};
use crate::ports::PortError;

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
pub(in crate::github::issues) struct OnProject {
    id: String,
    project: Id,
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

impl OnProject {
    pub fn is_on(&self, project: &str) -> bool {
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

/// Puts the issue on the Project, if it isn't there yet.
pub(in crate::github::issues) async fn add(
    hands: &Hands<'_>,
    latest: Instant,
    project: &str,
    issue: &IssueId,
) -> Result<(), Failed> {
    let variables = json!({"project": project, "issue": issue.0});
    let (made, _) = hands.change_until(latest, ADD, variables).await?.split();
    if made["made"]["item"]["id"].is_string() {
        return Ok(());
    }
    Err(unreadable())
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
    let places = answer.node.map(|node| node.project_items.nodes);
    let places = places.into_iter().flatten().flatten();
    let place = places.into_iter().find(|it| it.is_on(&fields.project));
    let Some(place) = place else {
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
