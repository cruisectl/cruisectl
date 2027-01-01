//! Reading the board against a small Jira that holds data.

mod boards;
mod changes;
mod gaps;
mod kanban;
mod large;
mod moves;
mod odd;
mod pages;
mod rhythm;
mod rights;
mod trouble;
mod ways;
mod whole;

use std::time::Duration;

use serde_json::Value;
use tokio::time::advance;

use super::*;
use crate::domain::{IssueId, Story};
use crate::jira::fake::Seen;
use crate::jira::fake::data::Data;
pub(super) use crate::jira::fake::reader::*;
use crate::ports::{Ask, Jira, JiraData};

/// The numbers of the stories in a sprint or in the backlog, in rank order.
fn order(data: &JiraData, sprint: Option<u64>) -> Vec<String> {
    let keys = crate::domain::ranked(&data.stories, sprint);
    keys.into_iter().map(|key| key.0).collect()
}

fn find<'a>(data: &'a JiraData, id: &str) -> &'a Story {
    let mut stories = data.stories.iter();
    stories.find(|story| story.id.0 == id).expect("a story")
}

fn param(seen: &Seen, name: &str) -> Vec<String> {
    let pairs = seen.url.query_pairs();
    pairs
        .filter(|(other, _)| other == name)
        .map(|(_, value)| value.into_owned())
        .collect()
}

/// Whether this request asks for the IDs of all stories.
fn is_for_ids(seen: &Seen) -> bool {
    param(seen, "fields") == ["id"]
}

fn page(numbers: &[u64], next: Option<&str>) -> Reply {
    let issue = |n: &u64| json!({"id": (10_000 + n).to_string(), "key": format!("PAY-{n}")});
    let issues: Vec<Value> = numbers.iter().map(issue).collect();
    let mut page = json!({ "issues": issues });
    if let Some(next) = next {
        page["nextPageToken"] = json!(next);
    }
    Reply::json(200, &page)
}

fn status(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name})
}
