//! The figures of some works.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Corrected, End, Ending, Ran, StopKind, WorkRecord};
use crate::domain::StoryKey;
use crate::domain::work::WorkId;

/// With fewer finished works, a comparison says nothing.
const ENOUGH: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Figures {
    /// Those whose pull request was merged. All figures below up to `lasted` are only
    /// about them. If the story was handed over again after it was dropped or closed, they are
    /// about all its tries, also those from before the period.
    pub finished: usize,
    /// How many of them had such a try before.
    pub tried_before: usize,
    /// How many of them could not go on without the user.
    pub needed_me: Share,
    /// In how many of them the user has paused the agent, taken over, or dropped a try. One
    /// that the user has written to its end alone may not have needed them, so show both.
    pub stepped_in: Share,
    /// How many of those that cruisectl had called clean were still changed or discussed.
    pub corrected: Share,
    pub rounds: Middle,
    /// How long the steps ran, in seconds. That is also the time of tests, commits and pushes,
    /// and not the time of waiting.
    pub worked: Middle,
    /// In millionths of a dollar.
    pub price: Middle,
    /// From the beginning of the first try to the merge, in seconds.
    pub lasted: Middle,
    /// Those that the user gave up, also if the story was merged after another try.
    pub dropped: usize,
    /// The same for those whose pull request was closed after the team had got it. No
    /// correction says more than that.
    pub closed: usize,
    /// Those that weren't over at the end of the period. If nobody knows when one began, it
    /// counts in every period before its end, so that it isn't hidden.
    pub under_way: usize,
    /// Those that are over, but nobody knows when. Of a period, they
    /// are only in the reasons.
    pub undated: usize,
    /// What those cost that were over in the period, each work by itself. What
    /// those under way have cost so far isn't in it.
    pub paid: Total,
    /// Why works stopped in the period, also those that are not over. The reason that stopped
    /// the most works comes first.
    pub reasons: Vec<Reason>,
    /// How many works of the period may have stopped for a reason that nobody wrote down.
    pub without_notes: usize,
}

impl Figures {
    /// The tries can also have those of other agents, but only its own ones count for each.
    pub(super) fn of(
        records: &[&WorkRecord],
        tries: &Tries<'_>,
        ran: Option<&Ran>,
        period: Option<&Range<Timestamp>>,
    ) -> Self {
        let is_in = |at: Timestamp| period.is_none_or(|period| period.contains(&at));
        let ended = |record: &&WorkRecord, how: Ending| {
            let end = record.end.filter(|end| end.how == how);
            end.is_some_and(|end| end.at.map_or(period.is_none(), is_in))
        };
        let all = || records.iter().copied();
        let those = |how: Ending| all().filter(move |record| ended(record, how));
        let finished: Vec<&WorkRecord> = those(Ending::Merged).collect();
        let is_its = |record: &&WorkRecord| ran.is_none_or(|ran| *ran == record.ran);
        let up_to = |record| tries.up_to(record).into_iter().filter(is_its).collect();
        let stories: Vec<Vec<&WorkRecord>> = finished.iter().copied().map(up_to).collect();
        let stories = || stories.iter().map(Vec::as_slice);
        let undated = |record: &&WorkRecord| record.end.is_some_and(|end| end.at.is_none());
        let each = || finished.iter().copied();
        let called_clean = each().filter(|record| record.corrected != Corrected::NeverClean);
        Self {
            finished: finished.len(),
            tried_before: stories().filter(|tries| tries.len() > 1).count(),
            needed_me: Share::of(stories().map(|tries| has_stop(tries, StopKind::is_trouble))),
            stepped_in: Share::of(stories().map(|tries| {
                let by_user =
                    |record: &&WorkRecord| record.end.is_some_and(|end| end.how == Ending::Dropped);
                if tries.iter().any(by_user) {
                    Some(true)
                } else {
                    has_stop(tries, StopKind::is_by_user)
                }
            })),
            corrected: Share::of(called_clean.map(|record| was_corrected(record.corrected))),
            rounds: Middle::of(
                stories()
                    .map(|tries| together(tries, |record| Some((u64::from(record.rounds?), true)))),
            ),
            worked: Middle::of(
                stories()
                    .map(|tries| together(tries, |record| Some((record.spent?.seconds, true)))),
            ),
            price: Middle::of(stories().map(|tries| together(tries, price))),
            lasted: Middle::of(stories().map(lasted)),
            dropped: those(Ending::Dropped).count(),
            closed: those(Ending::ClosedWithTeam).count(),
            under_way: all().filter(|it| was_under_way(it, period)).count(),
            undated: all().filter(undated).count(),
            paid: Total::of(
                each()
                    .chain(those(Ending::Dropped))
                    .chain(those(Ending::ClosedWithTeam))
                    .map(price),
            ),
            reasons: reasons(records, is_in),
            without_notes: all()
                .filter(|record| !record.has_all_stops && ran_in(record, period))
                .count(),
        }
    }

    /// Whether these are too few to compare them with others.
    pub fn are_few(&self) -> bool {
        self.finished < ENOUGH
    }
}

/// How many of some works something is true for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub yes: usize,
    pub no: usize,
    pub unknown: usize,
}

impl Share {
    /// Whether too few are known to compare them with others.
    pub fn are_few(self) -> bool {
        self.yes + self.no < ENOUGH
    }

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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Middle {
    /// Of an even number, the two in the middle. `None` if no value is known.
    pub between: Option<(u64, u64)>,
    /// How many are known, and how many of these are only "at least".
    pub known: usize,
    pub at_least: usize,
    pub unknown: usize,
}

impl Middle {
    /// Whether too few are known to compare them with others.
    pub fn are_few(self) -> bool {
        self.known < ENOUGH
    }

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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        // "At least nothing" would be shown as a price of zero.
        let is_known = |value: &u64| *value > 0 || !total.is_at_least;
        Self {
            known: total.known.filter(is_known),
            ..total
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub kind: StopKind,
    /// How often. One work can stop twice for the same reason.
    pub times: usize,
    pub works: usize,
}

/// All that was done for each story in one repo.
pub(super) struct Tries<'a>(HashMap<StoryIn<'a>, Vec<&'a WorkRecord>>);

type StoryIn<'a> = (Option<&'a str>, &'a StoryKey, &'a str);

impl<'a> Tries<'a> {
    pub(super) fn of(records: &[&'a WorkRecord]) -> Self {
        let mut tries: HashMap<_, Vec<_>> = HashMap::new();
        for record in records {
            tries.entry(story_in(record)).or_default().push(*record);
        }
        Self(tries)
    }

    /// This one, which was merged, and those that ended in another way before it and after the
    /// last merge.
    fn up_to(&self, merged: &'a WorkRecord) -> Vec<&'a WorkRecord> {
        let same = self.0.get(&story_in(merged)).into_iter().flatten().copied();
        let over = |is_merged: bool| {
            let is_it = move |end: End| (end.how == Ending::Merged) == is_merged;
            let same = same.clone();
            same.filter(move |record| record.end.is_some_and(is_it))
        };
        let of_this = order(merged);
        let merges = over(true).map(order);
        let last_merge = merges.filter(|other| *other < of_this).max();
        let is_between = |record: &&WorkRecord| {
            let at = order(record);
            at <= of_this && last_merge.is_none_or(|last| last < at)
        };
        over(false).filter(is_between).chain([merged]).collect()
    }
}

fn story_in(record: &WorkRecord) -> StoryIn<'_> {
    (record.site.as_deref(), &record.story, &record.repo)
}

/// A story has only one work at a time in a repo, so any of its times tells the order.
fn order(record: &WorkRecord) -> Option<Timestamp> {
    record.began.or(record.end.and_then(|end| end.at))
}

/// The sum over all tries, with whether it is all of it.
fn together(
    tries: &[&WorkRecord],
    value: impl Fn(&WorkRecord) -> Option<(u64, bool)>,
) -> Option<(u64, bool)> {
    let total = Total::of(tries.iter().map(|record| value(record)));
    Some((total.known?, !total.is_at_least))
}

/// `None` if nobody knows.
fn has_stop(tries: &[&WorkRecord], is_it: fn(StopKind) -> bool) -> Option<bool> {
    let mut kinds = tries.iter().flat_map(|record| &record.stops);
    if kinds.clone().any(|stop| is_it(stop.kind)) {
        return Some(true);
    }
    let has_all = tries.iter().all(|record| record.has_all_stops);
    let is_known = has_all && !kinds.any(|stop| stop.kind == StopKind::Other);
    is_known.then_some(false)
}

/// `None` if nobody knows.
fn was_corrected(corrected: Corrected) -> Option<bool> {
    match corrected {
        Corrected::Unknown | Corrected::NeverClean => None,
        Corrected::Known {
            commits,
            conversations,
            sent_back,
            is_all,
        } => {
            let is_any = commits > 0 || conversations > 0 || sent_back > 0;
            (is_any || is_all).then_some(is_any)
        }
    }
}

/// With whether it is all of it.
fn price(record: &WorkRecord) -> Option<(u64, bool)> {
    let spent = record.spent?;
    match spent.micro_dollars {
        Some(price) => Some((price, spent.is_price_complete)),
        // No agent has begun.
        None => spent.is_price_complete.then_some((0, true)),
    }
}

/// With whether nothing came before that. `None` also if a clock was set back meanwhile.
fn lasted(tries: &[&WorkRecord]) -> Option<(u64, bool)> {
    let end = tries.last()?.end?.at?;
    let began = || tries.iter().map(|record| record.began);
    let lasted = end.duration_since(began().flatten().min()?);
    let seconds = u64::try_from(lasted.as_secs()).ok()?;
    Some((seconds, began().all(|began| began.is_some())))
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

/// Whether it may have done anything in the period.
fn ran_in(record: &WorkRecord, period: Option<&Range<Timestamp>>) -> bool {
    let Some(period) = period else {
        return true;
    };
    let had_begun = record.began.is_none_or(|began| began < period.end);
    let end = record.end.and_then(|end| end.at);
    had_begun && end.is_none_or(|end| end >= period.start)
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
