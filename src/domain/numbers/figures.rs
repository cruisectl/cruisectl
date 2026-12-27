//! The figures of some works.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use jiff::Timestamp;

use super::{Corrected, Ending, StopKind, WorkRecord};
use crate::domain::work::{Spent, WorkId};

/// With fewer finished works, a comparison says nothing.
const ENOUGH: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Figures {
    /// Those whose pull request was merged. All figures below up to `lasted` are only
    /// about them.
    pub finished: usize,
    /// How many of them could not go on without the user.
    pub needed_me: Share,
    /// In how many of them the user has paused the agent or taken over.
    pub stepped_in: Share,
    /// How many of those that cruisectl had called clean were still changed or discussed.
    pub corrected: Share,
    pub rounds: Middle,
    /// How long agents worked, in seconds.
    pub worked: Middle,
    /// In millionths of a dollar.
    pub price: Middle,
    /// From the beginning to the merge, in seconds.
    pub lasted: Middle,
    pub dropped: usize,
    /// Those that weren't over at the end of the period.
    pub under_way: usize,
    /// Those that are over, but nobody knows when. Of a period, they
    /// are only in the reasons.
    pub undated: usize,
    /// What all of them have cost, also those that were dropped.
    pub paid: Total,
    /// Why works stopped in the period, also those that are not over. The reason that stopped
    /// the most works comes first.
    pub reasons: Vec<Reason>,
}

impl Figures {
    pub(super) fn of(records: &[&WorkRecord], period: Option<&Range<Timestamp>>) -> Self {
        let is_in = |at: Timestamp| period.is_none_or(|period| period.contains(&at));
        let ended = |record: &&WorkRecord, how: Ending| {
            let end = record.end.filter(|end| end.how == how);
            end.is_some_and(|end| end.at.map_or(period.is_none(), is_in))
        };
        let all = || records.iter().copied();
        let finished: Vec<&WorkRecord> = all()
            .filter(|record| ended(record, Ending::Merged))
            .collect();
        let dropped: Vec<&WorkRecord> = all()
            .filter(|record| ended(record, Ending::Dropped))
            .collect();
        let undated = |record: &&WorkRecord| record.end.is_some_and(|end| end.at.is_none());
        let each = || finished.iter().copied();
        let called_clean = each().filter(|record| record.corrected != Corrected::NeverClean);
        Self {
            finished: finished.len(),
            needed_me: Share::of(each().map(|record| has_stop(record, StopKind::is_trouble))),
            stepped_in: Share::of(each().map(|record| has_stop(record, StopKind::is_by_user))),
            corrected: Share::of(called_clean.map(|record| was_corrected(record.corrected))),
            rounds: Middle::of(each().map(|record| Some((u64::from(record.rounds?), true)))),
            worked: Middle::of(each().map(|record| Some((record.spent?.seconds, true)))),
            price: Middle::of(each().map(|record| price(record.spent.as_ref()))),
            lasted: Middle::of(each().map(|record| Some((lasted(record)?, true)))),
            dropped: dropped.len(),
            under_way: all().filter(|it| was_under_way(it, period)).count(),
            undated: all().filter(undated).count(),
            paid: Total::of(
                each()
                    .chain(dropped)
                    .map(|record| price(record.spent.as_ref())),
            ),
            reasons: reasons(records, is_in),
        }
    }

    /// Whether these are too few to compare them with others.
    pub fn are_few(&self) -> bool {
        self.finished < ENOUGH
    }
}

/// How many of some works something is true for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Share {
    pub yes: usize,
    pub no: usize,
    pub unknown: usize,
}

impl Share {
    fn of(all: impl Iterator<Item = Option<bool>>) -> Self {
        let mut share = Self::default();
        for one in all {
            match one {
                Some(true) => share.yes += 1,
                Some(false) => share.no += 1,
                None => share.unknown += 1,
            }
        }
        share
    }
}

/// The middle one of some values, so that a single wild one doesn't hide the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Middle {
    /// Of an even number, the two in the middle. `None` if no value is known.
    pub between: Option<(u64, u64)>,
    /// How many are known, and how many of these are only "at least".
    pub known: usize,
    pub at_least: usize,
    pub unknown: usize,
}

impl Middle {
    /// Each value comes with whether it is complete.
    fn of(all: impl Iterator<Item = Option<(u64, bool)>>) -> Self {
        let mut middle = Self::default();
        let mut values = Vec::new();
        for one in all {
            let Some((value, is_complete)) = one else {
                middle.unknown += 1;
                continue;
            };
            values.push(value);
            middle.at_least += usize::from(!is_complete);
        }
        values.sort_unstable();
        middle.known = values.len();
        let last = values.len().checked_sub(1);
        middle.between = last.map(|last| (values[last / 2], values[last.div_ceil(2)]));
        middle
    }
}

/// A sum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    /// `None` if nothing of it is known.
    pub known: Option<u64>,
    /// Whether it was more, since a part of it is unknown.
    pub is_at_least: bool,
}

impl Total {
    fn of(all: impl Iterator<Item = Option<(u64, bool)>>) -> Self {
        let mut total = Self::default();
        for one in all {
            total.is_at_least |= !one.is_some_and(|(_, is_complete)| is_complete);
            if let Some((value, _)) = one {
                total.known = Some(total.known.unwrap_or(0).saturating_add(value));
            }
        }
        total
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reason {
    pub kind: StopKind,
    /// How often. One work can stop twice for the same reason.
    pub times: usize,
    pub works: usize,
}

/// `None` if nobody knows.
fn has_stop(record: &WorkRecord, is_it: fn(StopKind) -> bool) -> Option<bool> {
    let mut kinds = record.stops.iter().map(|stop| stop.kind);
    if kinds.clone().any(is_it) {
        return Some(true);
    }
    let is_known = record.has_all_stops && !kinds.any(|kind| kind == StopKind::Other);
    is_known.then_some(false)
}

/// `None` if nobody knows.
fn was_corrected(corrected: Corrected) -> Option<bool> {
    match corrected {
        Corrected::Unknown | Corrected::NeverClean => None,
        Corrected::Known {
            commits,
            conversations,
        } => Some(commits > 0 || conversations > 0),
    }
}

/// With whether it is all of it.
fn price(spent: Option<&Spent>) -> Option<(u64, bool)> {
    let spent = spent?;
    match spent.micro_dollars {
        Some(price) => Some((price, spent.is_price_complete)),
        // No agent has begun.
        None => spent.is_price_complete.then_some((0, true)),
    }
}

/// `None` also if a clock was set back meanwhile.
fn lasted(record: &WorkRecord) -> Option<u64> {
    let lasted = record.end?.at?.duration_since(record.began?);
    u64::try_from(lasted.as_secs()).ok()
}

/// Whether it had begun and wasn't over when the period ended.
fn was_under_way(record: &WorkRecord, period: Option<&Range<Timestamp>>) -> bool {
    let until = period.map(|period| period.end);
    let had_begun = until.is_none_or(|until| record.began.is_none_or(|began| began < until));
    let was_over = record.end.is_some_and(|end| {
        let is_later = end.at.zip(until).is_some_and(|(at, until)| at >= until);
        !is_later
    });
    had_begun && !was_over
}

fn reasons(records: &[&WorkRecord], is_in: impl Fn(Timestamp) -> bool) -> Vec<Reason> {
    let mut found: BTreeMap<StopKind, (usize, HashSet<WorkId>)> = BTreeMap::new();
    for record in records {
        for stop in record.stops.iter().filter(|stop| is_in(stop.at)) {
            if stop.kind.is_trouble() || stop.kind == StopKind::Other {
                let (times, works) = found.entry(stop.kind).or_default();
                *times += 1;
                works.insert(record.work);
            }
        }
    }
    let reasons = found.into_iter().map(|(kind, (times, works))| Reason {
        kind,
        times,
        works: works.len(),
    });
    let mut reasons: Vec<Reason> = reasons.collect();
    reasons.sort_by_key(|reason| std::cmp::Reverse((reason.works, reason.times)));
    reasons
}
