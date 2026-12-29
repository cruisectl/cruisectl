//! The figures as the user looks at them.

use std::collections::BTreeSet;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Figures, Filter, Numbers, WorkRecord};

/// What the works that count tell, and which others there are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumbersPage {
    pub numbers: Numbers,
    /// Each repo that has any in the same period, by name. Empty if only one repo counts.
    pub by_repo: Vec<(String, Figures)>,
    /// How many records there are, also of other repos and periods.
    pub works: usize,
    /// The first time in any of them. `None` if nobody noted one.
    pub first: Option<Timestamp>,
    /// What could not be read, for the user.
    pub problems: Vec<String>,
}

impl NumbersPage {
    pub fn new(records: &[WorkRecord], filter: &Filter, problems: Vec<String>) -> Self {
        let is_for_all = filter.repo.is_none();
        let repos = records.iter().filter(|_| is_for_all);
        let repos: BTreeSet<&String> = repos.map(|record| &record.repo).collect();
        let by_repo = repos.into_iter().filter_map(|repo| {
            let only = Filter {
                repo: Some(repo.clone()),
                period: filter.period.clone(),
            };
            let figures = Numbers::of(records, &only).all;
            (figures != Figures::default()).then(|| (repo.clone(), figures))
        });
        Self {
            numbers: Numbers::of(records, filter),
            by_repo: by_repo.collect(),
            works: records.len(),
            first: records.iter().flat_map(times).min(),
            problems,
        }
    }
}

fn times(record: &WorkRecord) -> impl Iterator<Item = Timestamp> {
    let end = record.end.and_then(|end| end.at);
    let stops = record.stops.iter().map(|stop| stop.at);
    record.began.into_iter().chain(end).chain(stops)
}
