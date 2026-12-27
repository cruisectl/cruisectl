//! What is saved on this computer about the past.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use jiff::Timestamp;
use tokio::time::timeout;

use crate::domain::LogEntry;
use crate::domain::work::WorkId;
use crate::engine::Engine;
use crate::engine::works::Farewell;
use crate::ports::LOOK_LIMIT;
use crate::store::{SavedWork, StepLine, Store, StoreError};

/// How long the newest entries may take to get into the log.
const SAVE_LIMIT: Duration = Duration::from_secs(3);

const UNSAVED: &str = "What was done just now isn't saved yet.";
const NO_ANSWER: &str = "The disk of this computer didn't answer in time.";
const UNREAD_WORK: &str = "Not everything that is saved about the works of agents could be read.";

#[derive(Default)]
pub struct Past {
    /// The whole log, the oldest entry first.
    pub log: Vec<LogEntry>,
    pub works: Vec<SavedWork>,
    /// Works that are forgotten, with their site in Jira.
    pub farewells: Vec<(Farewell, Option<String>)>,
    /// Works that an older version forgot. Nobody knows whose they were.
    pub lost: Vec<WorkId>,
    /// The steps of all these works.
    pub steps: HashMap<WorkId, Vec<StepLine>>,
    /// What the log lacks.
    pub log_problems: Vec<String>,
    /// What is missing about the works.
    pub work_problems: Vec<String>,
}

impl Past {
    /// All at once, or a work that is forgotten just now could be in neither place.
    fn read(store: &Store, start: Timestamp) -> Result<Self, StoreError> {
        let log = store.recent_log(usize::MAX)?;
        let works = store.works()?;
        let mut past = Self {
            log: log.items.into_iter().rev().collect(),
            log_problems: log.problems,
            // The problems themselves say what that means for the work.
            work_problems: (!works.problems.is_empty())
                .then(|| UNREAD_WORK.into())
                .into_iter()
                .collect(),
            ..Self::default()
        };
        // What ended before has done nothing since.
        let is_later = |saved: &SavedWork| {
            let work = &saved.work;
            // A time that can't be read counts as this one.
            let is_known = work.since != Timestamp::UNIX_EPOCH;
            !(work.phase.is_over() && work.step.is_none() && is_known && work.since < start)
        };
        past.works = works.items.into_iter().filter(is_later).collect();
        let mut told = HashSet::new();
        for line in &past.log {
            let Some(farewell) = Farewell::read(line) else {
                continue;
            };
            told.insert(farewell.work);
            // The line itself can be some weeks later than the end.
            if farewell.ended.unwrap_or(line.at) >= start {
                past.farewells.push((farewell, line.site.clone()));
            }
        }
        past.lost = store.works_with_only_steps()?;
        past.lost.retain(|work| !told.contains(work));
        let works = past.works.iter().map(|saved| saved.work.id);
        let forgotten = past.farewells.iter().map(|(farewell, _)| farewell.work);
        for work in works.chain(forgotten).chain(past.lost.iter().copied()) {
            let steps = store.work_steps(work)?;
            past.steps.insert(work, steps.items);
            past.work_problems.extend(steps.problems);
        }
        Ok(past)
    }
}

impl Engine {
    /// All that can matter for what was done since then. The error is for the user.
    pub(super) async fn past(&self, start: Timestamp) -> Result<Past, String> {
        let read = async {
            let _ = timeout(SAVE_LIMIT, self.saved()).await;
            let is_whole = !self.lock().store.lacks_entry();
            let book = self.book();
            let past = book.call(move |store| Past::read(store, start)).await;
            let mut past = past.map_err(|why| why.to_string())?;
            if !is_whole {
                past.log_problems.push(UNSAVED.into());
            }
            Ok(past)
        };
        let read = timeout(LOOK_LIMIT, read).await;
        read.unwrap_or_else(|_| Err(NO_ANSWER.into()))
    }
}
