//! The acceptance criteria of the stories that have a work. The board has none, since Jira
//! tells them only for a single story. So each story is read again when the board says that
//! something in it changed, and not each time that somebody asks.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::Mutex as TurnMutex;
use tokio::time::Instant;

use crate::domain::StoryDetails;
use crate::domain::work::WorkId;

/// How long nobody asks again after Jira gave no story, or one without its time.
const PAUSE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Criteria(Mutex<HashMap<WorkId, Known>>);

#[derive(Default)]
struct Known {
    /// Only one at a time asks. The others get the same answer.
    turn: Arc<TurnMutex<()>>,
    read: Option<Read>,
    /// When it couldn't be read, and why.
    failed: Option<(Instant, String)>,
}

struct Read {
    criteria: Vec<String>,
    /// When something in the story changed for the last time, if Jira told.
    updated: Option<Timestamp>,
    at: Instant,
}

impl Read {
    /// Whether the story of the board can't have other ones.
    fn is_of(&self, board: Option<Timestamp>) -> bool {
        match (self.updated, board) {
            // The board can be behind.
            (Some(read), Some(board)) => read >= board,
            _ => self.at.elapsed() < PAUSE,
        }
    }
}

impl Criteria {
    fn lock(&self) -> MutexGuard<'_, HashMap<WorkId, Known>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets those of works that aren't there any more.
    pub fn keep(&self, works: &HashSet<WorkId>) {
        self.lock().retain(|work, _| works.contains(work));
    }

    pub fn turn(&self, work: WorkId) -> Arc<TurnMutex<()>> {
        self.lock().entry(work).or_default().turn.clone()
    }

    /// `None` if somebody has to ask Jira. `board` is when the story changed for the last time
    /// as the board knows it. An error says why nobody can tell.
    pub fn get(
        &self,
        work: WorkId,
        board: Option<Timestamp>,
    ) -> Option<Result<Vec<String>, String>> {
        let known = self.lock();
        let known = known.get(&work)?;
        if let Some(read) = known.read.as_ref().filter(|read| read.is_of(board)) {
            return Some(Ok(read.criteria.clone()));
        }
        let failed = known.failed.as_ref();
        let failed = failed.filter(|(at, _)| at.elapsed() < PAUSE);
        failed.map(|(_, why)| Err(why.clone()))
    }

    pub fn learn(&self, work: WorkId, story: &StoryDetails) {
        let mut known = self.lock();
        let known = known.entry(work).or_default();
        let is_older = |read: &Read| read.updated > story.updated && story.updated.is_some();
        if known.read.as_ref().is_some_and(is_older) {
            return;
        }
        known.failed = None;
        known.read = Some(Read {
            criteria: story.criteria.clone(),
            updated: story.updated,
            at: Instant::now(),
        });
    }

    pub fn fail(&self, work: WorkId, why: String) {
        let mut known = self.lock();
        known.entry(work).or_default().failed = Some((Instant::now(), why));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::at;
    use crate::domain::samples;
    use uuid::Uuid;

    /// Two answers of Jira can overtake each other.
    #[test]
    fn an_older_story_never_replaces_a_newer_one() {
        let work = WorkId(Uuid::nil());
        let story = |criterion: &str, time| StoryDetails {
            criteria: vec![criterion.into()],
            updated: Some(at(time)),
            ..samples::details()
        };
        let known = Criteria::default();
        known.learn(work, &story("Yen work", 2));
        known.learn(work, &story("Visa works", 1));

        assert_eq!(
            known.get(work, Some(at(2))),
            Some(Ok(vec!["Yen work".into()]))
        );
        assert_eq!(known.get(work, Some(at(3))), None);
    }

    /// Nobody can tell whether it changed since then, so it counts only for a moment.
    #[tokio::test(start_paused = true)]
    async fn a_story_without_a_time_is_read_again_after_a_pause() {
        let work = WorkId(Uuid::nil());
        for (read, board) in [(None, Some(at(1))), (Some(at(1)), None), (None, None)] {
            let known = Criteria::default();
            let story = StoryDetails {
                criteria: vec!["Visa works".into()],
                updated: read,
                ..samples::details()
            };
            known.learn(work, &story);

            tokio::time::advance(PAUSE / 2).await;
            let now = Some(Ok(vec!["Visa works".into()]));
            assert_eq!(known.get(work, board), now, "{read:?}, {board:?}");

            tokio::time::advance(PAUSE).await;
            assert_eq!(known.get(work, board), None, "{read:?}, {board:?}");
        }
    }
}
