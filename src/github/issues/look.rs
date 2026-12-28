//! When something is read again, and what stays of the last look.

use std::time::Duration;

use tokio::time::Instant;

use super::list::SWITCHED_OFF;
use crate::github::answer::Missing;
use crate::github::budget::Pace;
use crate::github::error::Failed;
use crate::github::prs::denied;
use crate::github::reader::Reader;
use crate::ports::{Fetched, JiraData, Part};

/// Between two looks at the same thing.
const PAUSE: Duration = Duration::from_secs(60);
/// Many pages wait longer: this for each of them.
const PAUSE_PER_PAGE: Duration = Duration::from_secs(4);
/// For all pages of one repo or Project. The engine gives up after five minutes, and then
/// it would ask for the same one first again.
const LIMIT: Duration = Duration::from_secs(120);
pub(super) const TOO_SLOW: &str = "GitHub took too long for all its issues.";
pub(super) const NEARLY_USED_UP: &str = "Most of what GitHub allows per hour is used up. \
    The issues are read again later.";

/// The last look at a repo or a Project.
#[derive(Debug)]
pub(super) struct Look<T> {
    pub ended: Instant,
    pub pages: u32,
    /// The caller needs another one, however long ago this was.
    pub is_urgent: bool,
    /// The issues may lack a change of ours.
    pub is_outdated: bool,
    pub failure: Option<Failed>,
    /// Of an earlier look if this one failed.
    pub list: Option<T>,
}

impl<T> Look<T> {
    /// Keeps what was read, or else what was there before if that still says something.
    pub fn after(before: Option<Self>, pages: u32, read: Result<T, Failed>) -> Self {
        let was_outdated = before.as_ref().is_some_and(|look| look.is_outdated);
        let old = before.and_then(|look| look.list);
        let (failure, list) = match read {
            Ok(list) => (None, Some(list)),
            Err(error) => {
                let old = old.filter(|_| !has_nothing(&error));
                (Some(error), old)
            }
        };
        Self {
            ended: Instant::now(),
            pages,
            is_urgent: false,
            is_outdated: was_outdated && failure.is_some(),
            failure,
            list,
        }
    }

    pub fn is_due(&self, pause: Option<Duration>) -> bool {
        self.is_urgent || pause.is_some_and(|pause| self.ended.elapsed() >= pause)
    }
}

/// How long to wait after looks that took so many pages together. `None` if only the user
/// may ask.
pub(super) fn pause(pace: Pace, pages: u32) -> Option<Duration> {
    let pause = PAUSE.max(PAUSE_PER_PAGE * pages);
    match pace {
        Pace::Normal => Some(pause),
        Pace::Slow => Some(pause * 2),
        Pace::OnlyUser => None,
    }
}

/// Reads with `read`, but not for longer than one repo or Project may take. It gets to know
/// when that ends.
pub(super) async fn in_time<T>(
    on: &Reader,
    read: impl AsyncFnOnce(Reader, Instant) -> Result<T, Failed>,
) -> Result<T, Failed> {
    let ends = Instant::now() + LIMIT;
    read(on.until(ends), ends)
        .await
        .map_err(|error| match error {
            // It waited behind other requests at the end. That would sound as if nothing could be
            // read, and then this one would always be the first again.
            Failed::NotSent(_) if Instant::now() >= ends => Failed::NoAnswer(TOO_SLOW.into()),
            error => error,
        })
}

/// Whether the login can't see any issues there. Every other error says nothing about
/// them.
fn has_nothing(error: &Failed) -> bool {
    match error {
        Failed::NotFound | Failed::MissingRight { .. } => true,
        Failed::Refused(why) => why == SWITCHED_OFF,
        _ => false,
    }
}

/// Whether the same question can bring an answer without anybody doing something.
pub(super) fn may_work_later(error: &Failed) -> bool {
    matches!(error, Failed::NoAnswer(_) | Failed::Unreadable(_))
}

/// What went wrong with this one, as a whole sentence. GitHub's words often have no end.
pub(super) fn about(name: &str, error: &Failed) -> String {
    let text = format!("{name}: {error}");
    let is_ended = text.ends_with(['.', '!', '?']);
    text + if is_ended { "" } else { "." }
}

/// How old the issues are that stay after a failure.
pub(super) fn as_they_were(at: jiff::Timestamp) -> String {
    let at = at.strftime("%Y-%m-%d %H:%M");
    format!("Its issues are shown as they were at {at} UTC.")
}

/// What GitHub didn't give although we asked for it.
#[derive(Debug, Default)]
pub(super) struct Gaps {
    pub are_there: bool,
    /// What GitHub says about that.
    pub why: Option<String>,
}

impl Gaps {
    /// The first reason counts, as the others are the same most of the time.
    pub fn add(&mut self, why: Option<String>) {
        self.are_there = true;
        self.why = self.why.take().or(why);
    }

    /// Adds all that is missing, except below `other`, which somebody else looks after.
    /// Without a known place, it can be anything.
    pub fn note(&mut self, missing: Option<&Missing>, other: Option<&str>) {
        match missing {
            None => {}
            Some(Missing::Items) => self.add(Some(Failed::Sso { link: None }.to_string())),
            Some(Missing::Denied(all)) => {
                let known = other.map_or_else(Vec::new, |other| denied(missing, other));
                let mut others = all.iter().filter(|denied| !known.contains(denied));
                if let Some(first) = others.next() {
                    self.add(Some(first.why.to_string()));
                }
            }
        }
    }
}

/// What the caller has.
#[derive(Debug, Default)]
pub(super) struct Given(Option<(JiraData, Vec<Part>)>);

impl Given {
    /// Leaves out the data if the caller has the same.
    pub fn answer(&mut self, fetched: Fetched, is_whole: bool) -> Fetched {
        let is_same = matches!(
            (&self.0, &fetched.data),
            (Some((old, lacked)), Some(data)) if old == data && *lacked == fetched.missing
        );
        if is_same && !is_whole {
            return Fetched {
                data: None,
                missing: Vec::new(),
                ..fetched
            };
        }
        if let Some(data) = &fetched.data {
            self.0 = Some((data.clone(), fetched.missing.clone()));
        }
        fetched
    }
}
