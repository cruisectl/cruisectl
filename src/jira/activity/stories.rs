//! Finds the stories that changed since some time.

use std::collections::BTreeSet;

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::super::client::Question;
use super::super::create::is_key;
use super::super::reading::MOST_NAMED;
use super::super::stories::key;
use super::super::wire::{issue_id, list, number, text};
use super::{Asking, Got, Known, MOST_PAGES, TOO_LONG};
use crate::domain::{IssueId, StoryKey};
use crate::ports::PortError;

/// Each of them can need two more requests, and somebody waits.
const MOST_STORIES: usize = 200;
const PAGE: usize = 100;
/// So many comments come with a story at most, as well as entries of logged time.
const MOST_ENTRIES: usize = 20;

/// A story that changed, whoever did it.
pub(super) struct Touched {
    pub id: IssueId,
    pub key: StoryKey,
    pub title: Option<String>,
    /// All its comments. `None` if they have to be asked for.
    pub comments: Option<Vec<Value>>,
    /// The same for the time that was logged.
    pub work: Option<Vec<Value>>,
}

/// The ones that changed last come first. It is an error if none could be read.
///
/// A story also counts as changed if somebody comments on it or logs time. Jira can search
/// for who logged time and when, but it's known to find too little.
pub(super) async fn read(
    asking: &Asking<'_>,
    projects: &BTreeSet<String>,
    recent: &[IssueId],
) -> Result<Got<Touched>, PortError> {
    let mut body = json!({
        "jql": query(asking, projects)?,
        "fields": ["summary", "comment", "worklog"],
        "maxResults": PAGE,
    });
    let named = recent.iter().take(MOST_NAMED);
    let named: Vec<u64> = named.filter_map(|id| id.0.parse().ok()).collect();
    if !named.is_empty() {
        body["reconcileIssues"] = json!(named);
    }
    let (mut got, mut known) = (Got::new(), Known::default());
    for _ in 0..MOST_PAGES {
        let page = asking.client.read_by_post::<Value>(Question::SEARCH, &body);
        let page = asking.before_end(page).await;
        let page = page.and_then(|mut page| Ok((list(&mut page, "/issues")?, page)));
        let (issues, page) = match page {
            Ok(page) => page,
            Err(why @ PortError::Login { .. }) => return Err(why),
            Err(why) if got.found.is_empty() => return Err(why),
            Err(why) => {
                got.problem = Some(why);
                return Ok(got);
            }
        };
        for issue in &issues {
            if known.has(issue) {
                continue;
            }
            match touched(issue) {
                Some(_) if got.found.len() == MOST_STORIES => {
                    got.problem = Some(too_many());
                    return Ok(got);
                }
                Some(story) => got.found.push(story),
                None => got.has_odd_entry(),
            }
        }
        match page["nextPageToken"].as_str() {
            Some(next) => body["nextPageToken"] = json!(next),
            None => return Ok(got),
        }
    }
    got.problem = Some(PortError::Other(TOO_LONG.into()));
    Ok(got)
}

/// Jira reads a date in the time zone of the account, which we don't know. A day more is
/// enough for all of them.
fn query(asking: &Asking<'_>, projects: &BTreeSet<String>) -> Result<String, PortError> {
    let day = TimeZone::UTC.to_datetime(asking.time.start).date();
    let too_far = |_| PortError::Refused("This date is too far away.".into());
    let day = day.yesterday().map_err(too_far)?;
    let projects = projects.iter().filter(|project| is_key(project));
    let projects: Vec<String> = projects.map(|x| format!("\"{x}\"")).collect();
    // Without the board, all stories count that the user may see.
    let place = if projects.is_empty() {
        String::new()
    } else {
        format!("project in ({}) AND ", projects.join(", "))
    };
    Ok(format!("{place}updated >= \"{day}\" ORDER BY updated DESC"))
}

fn touched(issue: &Value) -> Option<Touched> {
    let fields = &issue["fields"];
    Some(Touched {
        id: issue_id(issue)?,
        key: key(issue)?,
        title: text(&fields["summary"]),
        comments: whole(&fields["comment"], "comments"),
        work: whole(&fields["worklog"], "worklogs"),
    })
}

/// The entries, if surely none is missing. Jira cuts these lists off, and it isn't said
/// anywhere whether the total still counts the others.
fn whole(field: &Value, name: &str) -> Option<Vec<Value>> {
    let entries = field[name].as_array()?;
    let total = number(&field["total"])?;
    let is_whole = entries.len() < MOST_ENTRIES && entries.len() as u64 == total;
    is_whole.then(|| entries.clone())
}

fn too_many() -> PortError {
    PortError::Other(format!(
        "More than {MOST_STORIES} stories changed since then. Only the {MOST_STORIES} \
         that changed last were read."
    ))
}
