//! The stories of a sprint, for whoever shows what came out of it.

use std::collections::HashMap;

use jiff::Timestamp;
use serde_json::{Value, json};

use super::activity::moment;
use super::client::{Client, Question};
use super::details::blocks;
use super::outline::Outline;
use super::reading::{BATCH, names, read_batch};
use super::sprint_contents::{InSprint, unreadable};
use super::stories::{epic_title, key, story};
use super::wire::{issue_id, list, number, text, time, unexpected};
use super::writer::Writer;
use crate::adf;
use crate::domain::{IssueId, SprintFinish, SprintStory, StatusId, StoryKey};
use crate::ports::PortError;

const FIELDS: &str = "summary,issuetype,status,statuscategorychangedate,parent,description";
const STATUS: &str = "status";
/// Of changes. Smaller pages are known to repeat entries.
const PAGE: usize = 1000;
/// More than any sprint has.
const MOST_PAGES: usize = 20;

/// How a story is now.
struct Now {
    id: IssueId,
    status: StatusId,
    /// Whether Jira counts its status as done, whatever the board says.
    is_category_done: bool,
    /// When its status got into the category of now.
    in_category_since: Option<Timestamp>,
    is_on_board: bool,
}

impl Writer<'_> {
    /// `closed` is when the sprint was closed, if it was.
    pub async fn sprint_stories(
        &self,
        sprint: u64,
        closed: Option<Timestamp>,
    ) -> Result<Vec<SprintStory>, PortError> {
        let InSprint {
            outline,
            on_board,
            ids,
        } = self.what_is_in(sprint).await?;
        let estimate = outline.estimate.as_deref();
        let fields = estimate.map_or(FIELDS.into(), |field| format!("{FIELDS},{field}"));
        let mut stories = Vec::new();
        for some in ids.chunks(BATCH) {
            let batch = read_batch(self.client, names(some), &fields).await?;
            for id in some {
                let mut issues = batch.items.iter();
                let issue = issues.find(|x| issue_id(x).as_ref() == Some(id));
                let issue = issue.ok_or_else(unreadable)?;
                let story = story(issue, estimate).ok_or_else(unexpected)?;
                if story.sub_task_of.is_some() {
                    continue;
                }
                let fields = &issue["fields"];
                let category = text(&fields["status"]["statusCategory"]["key"]);
                let now = Now {
                    is_on_board: on_board.contains(&story.id),
                    id: story.id,
                    status: story.status.id,
                    is_category_done: category.as_deref() == Some("done"),
                    in_category_since: time(&fields["statuscategorychangedate"]),
                };
                let story = SprintStory {
                    key: story.key,
                    title: story.title,
                    kind: story.kind,
                    points: story.points,
                    epic: epic_title(issue),
                    criteria: criteria_of(issue),
                    finish: finish_now(&outline, &now),
                };
                stories.push((story, now));
            }
        }
        if let Some(closed) = closed {
            self.look_back(&outline, &mut stories, closed).await?;
        }
        Ok(stories.into_iter().map(|(story, _)| story).collect())
    }

    /// Finds out which of the finished stories were finished when the sprint was closed.
    async fn look_back(
        &self,
        outline: &Outline,
        stories: &mut [(SprintStory, Now)],
        closed: Timestamp,
    ) -> Result<(), PortError> {
        let finished = stories.iter_mut();
        let finished = finished.filter(|(story, _)| {
            // Many teams release what they have finished only after the sprint.
            matches!(story.finish, SprintFinish::Done | SprintFinish::NoColumn)
        });
        let (by_column, by_category): (Vec<_>, Vec<_>) = finished.partition(|(story, now)| {
            story.finish == SprintFinish::NoColumn || outline.is_done(&now.status).is_some()
        });
        for (story, now) in by_category {
            story.finish = match now.in_category_since {
                Some(since) if since <= closed => SprintFinish::Done,
                Some(_) => SprintFinish::Later,
                None => SprintFinish::Unclear,
            };
        }
        // When the category changed says nothing about the last column: another one can count
        // as done in Jira too.
        let ids: Vec<&IssueId> = by_column.iter().map(|(_, now)| &now.id).collect();
        let left = statuses_left(self.client, &ids, closed).await?;
        for (story, now) in by_column {
            let then = left.get(&now.id).unwrap_or(&now.status);
            story.finish = match outline.is_done(then) {
                Some(true) => SprintFinish::Done,
                Some(false) => SprintFinish::Later,
                None if story.finish == SprintFinish::NoColumn => SprintFinish::NoColumn,
                None => SprintFinish::Unclear,
            };
        }
        Ok(())
    }
}

fn finish_now(outline: &Outline, now: &Now) -> SprintFinish {
    match outline.is_done(&now.status) {
        Some(true) => SprintFinish::Done,
        // A status such as "Won't do" is of the same category as "Released".
        None if now.is_category_done && now.is_on_board => SprintFinish::NoColumn,
        // Only another board shows it.
        None if now.is_category_done => SprintFinish::Done,
        Some(false) | None => SprintFinish::Open,
    }
}

/// The status that each of these had at that time, if it has got another one since.
async fn statuses_left(
    client: &Client,
    ids: &[&IssueId],
    then: Timestamp,
) -> Result<HashMap<IssueId, StatusId>, PortError> {
    let mut first: HashMap<IssueId, (Timestamp, StatusId)> = HashMap::new();
    for some in ids.chunks(PAGE) {
        let ids: Vec<&str> = some.iter().map(|id| id.0.as_str()).collect();
        let mut body = json!({"issueIdsOrKeys": ids, "fieldIds": [STATUS], "maxResults": PAGE});
        let mut pages = 0;
        loop {
            let mut page: Value = client.read_by_post(Question::CHANGES, &body).await?;
            for log in list(&mut page, "/issueChangeLogs")? {
                let id = number(&log["issueId"]).ok_or_else(unexpected)?;
                let entries = log["changeHistories"].as_array().ok_or_else(unexpected)?;
                for entry in entries {
                    let at = moment(&entry["created"]).ok_or_else(unexpected)?;
                    let items = entry["items"].as_array().ok_or_else(unexpected)?;
                    let is_status =
                        |item: &&Value| item["fieldId"] == STATUS || item["field"] == STATUS;
                    let Some(item) = items.iter().find(is_status).filter(|_| at > then) else {
                        continue;
                    };
                    let from = StatusId(text(&item["from"]).ok_or_else(unexpected)?);
                    let id = IssueId(id.to_string());
                    let known = first.entry(id).or_insert_with(|| (at, from.clone()));
                    if at < known.0 {
                        *known = (at, from);
                    }
                }
            }
            pages += 1;
            match page["nextPageToken"].as_str() {
                Some(_) if pages == MOST_PAGES => return Err(unexpected()),
                Some(next) => body["nextPageToken"] = json!(next),
                None => break,
            }
        }
    }
    let left = first.into_iter().map(|(id, (_, status))| (id, status));
    Ok(left.collect())
}

/// What these stories promise. One that Jira doesn't show isn't there.
pub(super) async fn criteria(
    client: &Client,
    stories: &[StoryKey],
) -> Result<HashMap<StoryKey, Vec<String>>, PortError> {
    let mut all = HashMap::new();
    for some in stories.chunks(BATCH) {
        let keys = some.iter().map(|key| key.0.as_str());
        let batch = read_batch(client, keys, "description").await?;
        let found = batch.items.iter();
        all.extend(found.filter_map(|issue| Some((key(issue)?, criteria_of(issue)))));
    }
    Ok(all)
}

fn criteria_of(issue: &Value) -> Vec<String> {
    adf::criteria(&blocks(&issue["fields"]["description"]))
}
