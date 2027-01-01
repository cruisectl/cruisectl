//! Which tests failed in the runs whose logs were read, to tell whether one has failed
//! before. Only in memory, and only for one login: another one may not see these runs.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, PoisonError};

use crate::domain::{FailedIn, FailedTest, FailedTests};

#[cfg(test)]
mod tests;

/// So many runs are kept, and so many names in all of them.
const MOST_RUNS: usize = 500;
const MOST_NAMES: usize = 20_000;
/// So many tests of a run are told, and so many branches of each.
const MOST_SHOWN: usize = 50;
const MOST_BRANCHES: usize = 5;

/// The one that was read last stands at the end.
#[derive(Debug, Default)]
pub struct TestHistory(Mutex<VecDeque<FailedRun>>);

/// The tests that failed in one attempt of a run.
#[derive(Debug)]
pub struct FailedRun {
    /// With its owner. GitHub doesn't tell big letters from small ones.
    pub repo: String,
    pub at: FailedIn,
    pub names: Vec<String>,
    /// Whether these are all, as far as the logs name them.
    pub knows_all: bool,
}

impl TestHistory {
    /// Where else these tests failed. From now on, others are compared with them too.
    pub fn compare(&self, this: FailedRun) -> FailedTests {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tests = found_in(&known, &this);
        let old = known.iter().position(|run| run.is_same(&this));
        let this = match old.and_then(|at| known.remove(at)) {
            Some(old) => old.and(this),
            None => this,
        };
        if !this.names.is_empty() {
            known.push_back(this);
        }
        let mut count: usize = known.iter().map(|run| run.names.len()).sum();
        while known.len() > MOST_RUNS || count > MOST_NAMES {
            let oldest = known.pop_front();
            count -= oldest.map_or(count, |run| run.names.len());
        }
        tests
    }
}

impl FailedRun {
    /// What two looks at the same attempt have found. The second one can lack a log that
    /// GitHub has deleted since, and what failed once in an attempt stays failed.
    fn and(mut self, newer: Self) -> Self {
        let known: HashSet<&String> = self.names.iter().collect();
        let new = newer.names.into_iter().filter(|name| !known.contains(name));
        let new: Vec<String> = new.collect();
        self.names.extend(new);
        self.knows_all |= newer.knows_all;
        self
    }

    fn is_of_repo(&self, repo: &str) -> bool {
        self.repo.eq_ignore_ascii_case(repo)
    }

    fn is_same(&self, other: &Self) -> bool {
        let id = |run: &Self| (run.at.run, run.at.attempt);
        self.is_of_repo(&other.repo) && id(self) == id(other)
    }
}

fn found_in(known: &VecDeque<FailedRun>, this: &FailedRun) -> FailedTests {
    let others = known.iter();
    let others = others.filter(|run| run.is_of_repo(&this.repo) && !run.is_same(this));
    let (mut compared, mut in_part) = (0, 0);
    let mut failed_in: HashMap<&str, Vec<&FailedIn>> = HashMap::new();
    for run in others {
        compared += 1;
        in_part += usize::from(!run.knows_all);
        for name in &run.names {
            failed_in.entry(name).or_default().push(&run.at);
        }
    }
    let test = |name: &String| {
        let mut runs = failed_in.remove(name.as_str()).unwrap_or_default();
        runs.sort_by_key(|at| Reverse(at.at));
        let mut branches = HashSet::new();
        // Another attempt of this run says something else than another run.
        runs.retain(|at| branches.insert((at.run == this.at.run, &at.branch)));
        FailedTest {
            name: name.clone(),
            more: runs.len().saturating_sub(MOST_BRANCHES),
            elsewhere: runs.into_iter().take(MOST_BRANCHES).cloned().collect(),
        }
    };
    let mut shown: Vec<FailedTest> = this.names.iter().map(test).collect();
    shown.sort_by_key(|test| test.elsewhere.is_empty());
    let more = shown.len().saturating_sub(MOST_SHOWN);
    shown.truncate(MOST_SHOWN);
    FailedTests {
        shown,
        more,
        compared,
        in_part,
    }
}
