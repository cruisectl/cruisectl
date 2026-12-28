//! The runs behind the checks of the pull request on the screen. The list of runs may not reach
//! down to them, and without its run a check has no other jobs and no log.

use std::cmp::Reverse;
use std::collections::HashSet;

use jiff::Timestamp;

use super::is_kept_for_now;
use crate::domain::PrId;
use crate::ports::{GitHubData, GitHubItem, RunId};

/// Each of them costs a request of its own.
const MOST: usize = 10;

#[derive(Default)]
pub struct RunsOfChecks {
    /// Those that GitHub doesn't have any more, while the checks still name them.
    gone: HashSet<RunId>,
}

impl RunsOfChecks {
    pub fn note_gone(&mut self, gone: &[GitHubItem]) {
        self.gone.extend(gone.iter().filter_map(|item| match item {
            GitHubItem::Run(id) => Some(id.clone()),
            GitHubItem::Pr(_) => None,
        }));
    }

    /// The newest of those that aren't in the data. One that is too old to stay there is asked
    /// for each time, or it would come and go.
    pub fn lacking(&self, data: &GitHubData, id: &PrId, now: Timestamp) -> Vec<RunId> {
        let pr = data.prs.iter().find(|pr| pr.id == *id);
        let checks = pr.into_iter().flat_map(|pr| &pr.checks);
        let ids: HashSet<u64> = checks.filter_map(|check| check.run).collect();
        let is_there = |run_id: &u64| {
            let mut runs = data.runs.iter().filter(|run| run.repo == id.repo);
            runs.any(|run| run.id == *run_id && is_kept_for_now(run, now))
        };
        let lacking = ids.into_iter().filter(|id| !is_there(id));
        let named = lacking.map(|run| RunId {
            repo: id.repo.clone(),
            id: run,
        });
        let mut named: Vec<RunId> = named.filter(|run| !self.gone.contains(run)).collect();
        named.sort_by_key(|run| Reverse(run.id));
        named.truncate(MOST);
        named
    }
}
