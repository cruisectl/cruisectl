//! Finds the stories that changed since some time.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::super::client::Question;
use super::super::create::is_key;
use super::super::reading::MOST_NAMED;
use super::super::stories::key;
use super::super::wire::{issue_id, list, number, text};
use super::{Asking, Got, MOST_PAGES, TOO_LONG, UNREADABLE, before};
use crate::domain::{IssueId, StoryKey};
use crate::ports::PortError;

/// Each of them can need two more requests, and somebody waits.
const MOST_STORIES: usize = 200;
const PAGE: usize = 100;
/// Jira is said to ignore the days here now and then, and then the stories of all times would
/// push out the others.
const MOST_TOUCHED: usize = 50;
/// How long the searches may take that can be done without. After that there has to be time
/// for the others.
const PATIENCE: Duration = Duration::from_secs(12);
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

/// The stories, and why some of the logged time may be missing in them.
pub(super) struct Stories {
    pub got: Got<Touched>,
    pub without_hours: Option<PortError>,
}

/// All stories that changed since the start, the one that changed last first. Before them
/// come those where Jira knows that the user did something: in a report about an older
/// time, the others would push them out.
///
/// It is an error if no story could be read.
pub(super) async fn read(
    asking: &Asking<'_>,
    projects: &BTreeSet<String>,
    recent: &[IssueId],
) -> Result<Stories, PortError> {
    let Some(days) = Days::of(asking) else {
        let text = "This date is too far away.";
        return Err(PortError::Refused(text.into()));
    };
    let ask = |what: String| search(asking, query(projects, &what), recent);
    let end = asking.end.min(Instant::now() + PATIENCE);
    let mine = |what: String| pages(asking, titles_of(&query(projects, &what), recent), end);
    let (moved, (worked, mut touched), all) = tokio::join!(
        mine(days.with_moves()),
        // One after the other, because the board needs a request too.
        async {
            (
                mine(days.with_work()).await,
                mine(days.touched_by(asking.me)).await,
            )
        },
        ask(days.changed()),
    );
    let taken = touched.stories.len().min(MOST_TOUCHED);
    let dropped = touched.stories.split_off(taken);
    let has_more_touched = touched.is_cut;
    // Only this search finds time that was logged ahead. A Jira that refuses it does so each
    // time, and nobody needs to hear that in every report.
    let is_refused = matches!(worked.problem, Some(PortError::Refused(_)));
    let without_hours = worked.problem.clone().filter(|_| !is_refused);
    let mut got = Got::new();
    let mut failure = None;
    for mine in [worked, moved, touched] {
        match mine.problem {
            Some(why @ PortError::Login { .. }) => return Err(why),
            // The last search finds most of it too, unless there are too many stories.
            Some(why) => {
                tracing::warn!("could not search for what the user did: {why}");
                failure.get_or_insert(why);
            }
            None => {}
        }
        got.found.extend(mine.stories);
    }
    got.found.extend(all.stories);
    got.found = once(got.found);
    let is_cut = all.is_cut || got.found.len() > MOST_STORIES;
    got.found.truncate(MOST_STORIES);
    got.problem = match all.problem {
        Some(why @ PortError::Login { .. }) => return Err(why),
        Some(why) if got.found.is_empty() => return Err(why),
        None if is_cut => {
            let has_lost = |story: &Touched| got.found.iter().all(|x| x.id != story.id);
            let lacks_touched = has_more_touched || dropped.iter().any(has_lost);
            Some(too_many(&days, failure.as_ref(), lacks_touched))
        }
        None if all.has_odd => Some(PortError::Other(UNREADABLE.into())),
        problem => problem,
    };
    Ok(Stories { got, without_hours })
}

/// The days of a search, with one more before them and two after them. Jira reads them in the
/// time zone of the account, which we don't know, and the last one can end with its first
/// moment. This is enough for all time zones.
struct Days {
    first: Date,
    last: Date,
}

impl Days {
    fn of(asking: &Asking<'_>) -> Option<Self> {
        let day = |at| TimeZone::UTC.to_datetime(at).date();
        Some(Self {
            first: day(asking.time.start).yesterday().ok()?,
            last: day(asking.time.end).tomorrow().ok()?.tomorrow().ok()?,
        })
    }

    /// A story also changes if somebody comments on it or logs time.
    fn changed(&self) -> String {
        format!("updated >= \"{}\"", self.first)
    }

    fn with_moves(&self) -> String {
        let Self { first, last } = self;
        format!("status CHANGED BY currentUser() DURING (\"{first}\", \"{last}\")")
    }

    /// It is known to find too little, but it also finds time that was logged ahead.
    fn with_work(&self) -> String {
        let Self { first, last } = self;
        format!(
            "worklogAuthor = currentUser() AND worklogDate >= \"{first}\" \
             AND worklogDate <= \"{last}\""
        )
    }

    /// The only one that finds comments. Jira takes no `currentUser()` here.
    fn touched_by(&self, me: &str) -> String {
        let Self { first, last } = self;
        let is_plain = |c: &char| c.is_ascii_alphanumeric() || "-_:".contains(*c);
        let me: String = me.chars().filter(is_plain).collect();
        format!("issuekey IN updatedBy(\"{me}\", \"{first}\", \"{last}\")")
    }
}

fn query(projects: &BTreeSet<String>, what: &str) -> String {
    let projects = projects.iter().filter(|project| is_key(project));
    let projects: Vec<String> = projects.map(|x| format!("\"{x}\"")).collect();
    // Without the board, all stories count that the user may see.
    let place = if projects.is_empty() {
        String::new()
    } else {
        format!("project in ({}) AND ", projects.join(", "))
    };
    format!("{place}{what} ORDER BY updated DESC")
}

/// What a search found before it ended or failed.
#[derive(Default)]
struct Found {
    stories: Vec<Touched>,
    problem: Option<PortError>,
    /// Whether there are more than we read.
    is_cut: bool,
    has_odd: bool,
}

/// Each story once, where it came first. If one of its places has the entries, they stay.
fn once(stories: Vec<Touched>) -> Vec<Touched> {
    let mut places: HashMap<IssueId, usize> = HashMap::new();
    let mut once: Vec<Touched> = Vec::new();
    for story in stories {
        let place = *places.entry(story.id.clone()).or_insert(once.len());
        match once.get_mut(place) {
            Some(known) => {
                known.comments = known.comments.take().or(story.comments);
                known.work = known.work.take().or(story.work);
            }
            None => once.push(story),
        }
    }
    once
}

/// A search that only wants the titles, so its answer is small.
fn titles_of(query: &str, recent: &[IssueId]) -> Value {
    let recent = recent.iter().take(MOST_NAMED);
    let recent: Vec<u64> = recent.filter_map(|id| id.0.parse().ok()).collect();
    let mut body = json!({"jql": query, "fields": ["summary"], "maxResults": PAGE});
    if !recent.is_empty() {
        body["reconcileIssues"] = json!(recent);
    }
    body
}

/// Also brings the entries of each story, if Jira can do that at once.
async fn search(asking: &Asking<'_>, query: String, recent: &[IssueId]) -> Found {
    let titles = titles_of(&query, recent);
    let mut body = titles.clone();
    body["fields"] = json!(["summary", "comment", "worklog"]);
    let end = asking.end.min(Instant::now() + PATIENCE);
    let mut found = pages(asking, body, end).await;
    // The texts of all comments come along, which can be too much for one answer.
    if let Some(PortError::NoAnswer(_) | PortError::Other(_)) = found.problem {
        let again = pages(asking, titles, asking.end).await;
        found.stories.extend(again.stories);
        found = Found {
            stories: found.stories,
            ..again
        };
    }
    found
}

async fn pages(asking: &Asking<'_>, mut body: Value, end: Instant) -> Found {
    let mut found = Found::default();
    for _ in 0..MOST_PAGES {
        let page = asking.client.read_by_post::<Value>(Question::SEARCH, &body);
        let page = before(end, page).await;
        let page = page.and_then(|mut page| Ok((list(&mut page, "/issues")?, page)));
        let (issues, page) = match page {
            Ok(page) => page,
            Err(why) => {
                found.problem = Some(why);
                return found;
            }
        };
        for issue in &issues {
            match touched(issue) {
                Some(story) => found.stories.push(story),
                None => found.has_odd = true,
            }
        }
        let next = page["nextPageToken"].as_str();
        found.is_cut = next.is_some() && found.stories.len() >= MOST_STORIES;
        match next {
            Some(next) if !found.is_cut => body["nextPageToken"] = json!(next),
            _ => return found,
        }
    }
    found.problem = Some(PortError::Other(TOO_LONG.into()));
    found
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

/// `failure` is why a search for the user's own changes has not told everything, and
/// `lacks_touched` whether it told more than we took.
fn too_many(days: &Days, failure: Option<&PortError>, lacks_touched: bool) -> PortError {
    let first = days.first;
    let end = match failure {
        Some(why) => format!(
            ". Some that you changed may be missing, because the search for them failed: {why}"
        ),
        None if lacks_touched => ". Some that you commented on may be missing, because there are \
                                  too many of them."
            .into(),
        None => ", first those that you changed.".into(),
    };
    PortError::Other(format!(
        "More than {MOST_STORIES} stories changed since {first}. Only {MOST_STORIES} of them were \
         read{end}"
    ))
}
