//! Hours that the user has entered in the report. They live as long as the window. What Jira
//! has by now comes from there, and each hour counts once.
//!
//! An entry of Jira has nothing that says which of ours it is. So for each one that was sent
//! we know how many Jira had before that look the same, and one entry of Jira stands for one
//! of ours at most.

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use uuid::Uuid;

use crate::domain::report::{Day, Hours, HoursSource, Report, Span, StoryLine};
use crate::domain::{PostInput, StoryKey, work_time};
use crate::ui::text::clean;

/// So long, the search of Jira can lack what it has just got.
const SEARCH_IS_LATE: SignedDuration = SignedDuration::from_mins(2);

/// What the user has typed into the form.
#[derive(Clone, Debug)]
pub struct TypedHours {
    pub story: StoryLine,
    pub day: Date,
    pub minutes: u32,
    /// For the next time that the form opens.
    pub input: PostInput,
}

#[derive(Clone, Debug)]
pub struct EnteredHours {
    /// Stays the same whatever becomes of them.
    pub id: Uuid,
    pub typed: TypedHours,
    pub state: EnteredState,
    /// Another one for another day or time, which a file with the old ones doesn't have.
    version: Uuid,
    /// Whether a file has this version.
    is_saved: bool,
}

/// `others` is how many entries that look the same Jira had before. `None` if nobody knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnteredState {
    /// Only this window knows them.
    Here,
    /// Nobody knows what became of them.
    Sent {
        /// Their draft in the engine.
        post: Uuid,
        others: Option<usize>,
        /// Since when the engine hasn't had the draft any more. Then Jira has it, or somebody
        /// has thrown it away.
        gone: Option<Timestamp>,
        /// They never counted in the report, so it doesn't show them.
        is_new: bool,
    },
    /// Jira had them at this time.
    Logged {
        at: Timestamp,
        others: Option<usize>,
    },
}

/// Hours whose answer is still to come.
#[derive(Debug)]
pub struct HoursOnTheWay {
    /// The number of the question to the engine.
    pub ask: u64,
    pub post: Uuid,
    /// Without the user's yes, nothing is sent.
    pub is_agreed: bool,
    pub typed: TypedHours,
    /// The entry that they change.
    pub entry: Option<Uuid>,
    pub others: Option<usize>,
}

/// How an answer about hours ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoursEnd {
    Logged,
    /// Jira has an older try, and what was changed since is still a draft.
    OlderLogged,
    Unknown,
    NotSent,
}

impl TypedHours {
    /// Such as `2h on PAY-142`.
    pub fn name(&self) -> String {
        let key = clean(&self.story.key.0);
        format!("{} on {key}", work_time(self.minutes))
    }

    /// The time of the day doesn't count, since the engine can have another time zone.
    fn looks_like(&self, other: &Self) -> bool {
        (&self.story.key, self.day, self.minutes) == (&other.story.key, other.day, other.minutes)
    }

    /// How many entries that look the same Jira has in this report.
    fn count_in(&self, report: &Report, zone: &TimeZone) -> usize {
        let is_same = |hours: &&Hours| {
            hours.story == self.story.key
                && hours.minutes == self.minutes
                && hours.day.date(zone) == self.day
        };
        report.facts.hours.iter().filter(is_same).count()
    }

    /// The same, but `None` if the report doesn't know it.
    pub fn others(&self, report: Option<&Report>, zone: &TimeZone) -> Option<usize> {
        let report = report?;
        let knows_them = report.has_all_hours() && report.has_day(self.day, zone);
        knows_them.then(|| self.count_in(report, zone))
    }
}

impl EnteredHours {
    fn new(typed: TypedHours, state: EnteredState) -> Self {
        Self {
            id: Uuid::new_v4(),
            typed,
            state,
            version: Uuid::new_v4(),
            is_saved: false,
        }
    }

    fn write(&mut self, typed: TypedHours, state: EnteredState) {
        if !self.typed.looks_like(&typed) {
            self.version = Uuid::new_v4();
            self.is_saved = false;
        }
        (self.typed, self.state) = (typed, state);
    }

    fn hours(&self) -> Hours {
        Hours {
            story: self.typed.story.key.clone(),
            day: Day::On(self.typed.day),
            minutes: self.typed.minutes,
            source: match self.state {
                EnteredState::Here => HoursSource::Typed,
                EnteredState::Sent { .. } => HoursSource::Unclear,
                EnteredState::Logged { .. } => HoursSource::Jira,
            },
        }
    }

    /// Whether the report has them.
    pub fn is_shown(&self) -> bool {
        !matches!(self.state, EnteredState::Sent { is_new: true, .. })
    }

    /// Whether another report wouldn't tell either what became of them, since this one was
    /// asked for so late.
    pub fn stays_unclear(&self, asked: Timestamp) -> bool {
        let EnteredState::Sent {
            gone: Some(gone), ..
        } = self.state
        else {
            return false;
        };
        asked > gone + SEARCH_IS_LATE
    }
}

/// All of them.
#[derive(Debug, Default)]
pub struct HoursByHand {
    entries: Vec<EnteredHours>,
    on_the_way: Vec<HoursOnTheWay>,
    /// Another number after each change.
    pub(super) version: u64,
}

/// Which of ours a report has from Jira.
struct FoundHours {
    /// One for each entry.
    entries: Vec<bool>,
    /// The IDs of the entries that something on the way has changed, and that is there.
    changed: Vec<Uuid>,
}

/// Which of ours it is, for its turn to look for an entry of Jira.
enum Ours {
    Entry(usize),
    OnTheWay(usize),
}

impl HoursByHand {
    pub fn get(&self, id: Uuid) -> Option<&EnteredHours> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The ones that this draft in the engine is about.
    pub fn sent_as(&self, post: Uuid) -> Option<&EnteredHours> {
        let is_it = |entry: &&EnteredHours| matches!(entry.state, EnteredState::Sent { post: sent, .. } if sent == post);
        self.entries.iter().find(is_it)
    }

    /// Whether Jira gets this entry right now.
    pub fn is_on_the_way(&self, id: Uuid) -> bool {
        let mut on_the_way = self.on_the_way.iter();
        on_the_way.any(|sent| sent.is_agreed && sent.entry == Some(id))
    }

    /// Adds them, or changes the entry with this ID. Jira doesn't get them.
    pub fn keep_here(&mut self, typed: TypedHours, id: Option<Uuid>) {
        self.write(typed, EnteredState::Here, id);
    }

    fn write(&mut self, typed: TypedHours, state: EnteredState, id: Option<Uuid>) -> Uuid {
        self.version += 1;
        let mut entries = self.entries.iter_mut();
        if let Some(entry) = entries.find(|entry| Some(entry.id) == id) {
            entry.write(typed, state);
            return entry.id;
        }
        let entry = EnteredHours::new(typed, state);
        let id = entry.id;
        self.entries.push(entry);
        id
    }

    pub fn take_out(&mut self, id: Uuid) {
        self.version += 1;
        self.entries.retain(|entry| entry.id != id);
    }

    pub fn send(&mut self, hours: HoursOnTheWay) {
        self.version += 1;
        self.on_the_way.push(hours);
    }

    /// The answer to this question is there. Returns the ID of the entry if nobody knows what
    /// became of it.
    pub fn end(&mut self, ask: u64, end: HoursEnd, now: Timestamp) -> Option<Uuid> {
        let at = self.on_the_way.iter().position(|sent| sent.ask == ask)?;
        self.version += 1;
        let sent = self.on_the_way.remove(at);
        let entry = sent.entry.and_then(|id| self.get(id));
        let says_the_same = |entry: &EnteredHours| {
            let (before, now) = (&entry.typed.input, &sent.typed.input);
            before.says_the_same(now)
        };
        let is_same = entry.is_some_and(says_the_same);
        let is_new = entry.is_none_or(|entry| !entry.is_shown());
        let others = sent.others;
        match end {
            HoursEnd::Logged => {
                self.write(
                    sent.typed,
                    EnteredState::Logged { at: now, others },
                    sent.entry,
                );
                None
            }
            HoursEnd::OlderLogged => {
                // Jira has other words than these, so it's an even older try.
                if !is_same {
                    self.note_logged(sent.post, now);
                }
                None
            }
            HoursEnd::Unknown if sent.is_agreed => {
                let state = EnteredState::Sent {
                    post: sent.post,
                    others,
                    gone: None,
                    is_new,
                };
                Some(self.write(sent.typed, state, sent.entry))
            }
            HoursEnd::Unknown | HoursEnd::NotSent => None,
        }
    }

    /// Jira has what this draft was about.
    pub fn note_logged(&mut self, post: Uuid, now: Timestamp) {
        self.version += 1;
        for entry in &mut self.entries {
            if let EnteredState::Sent {
                post: sent, others, ..
            } = entry.state
                && sent == post
            {
                entry.state = EnteredState::Logged { at: now, others };
            }
        }
    }

    /// `is_left` tells whether the engine still has this draft.
    pub fn follow_drafts(&mut self, now: Timestamp, is_left: impl Fn(Uuid) -> bool) {
        for entry in &mut self.entries {
            if let EnteredState::Sent { post, gone, .. } = &mut entry.state {
                *gone = if is_left(*post) {
                    None
                } else {
                    gone.or(Some(now))
                };
            }
        }
    }

    /// Learns from a report what Jira has. It was asked for at this time.
    pub fn follow_report(&mut self, report: &Report, asked: Timestamp, zone: &TimeZone) {
        let found = self.found_in(report, asked, zone);
        let knows_all = report.has_all_hours();
        let mut found = found.entries.into_iter();
        let before = self.entries.len();
        let mut has_changed = false;
        self.entries.retain_mut(|entry| {
            let is_found = found.next().unwrap_or(false);
            let knows_it = knows_all && report.has_day(entry.typed.day, zone);
            match entry.state {
                EnteredState::Sent { others, .. } if is_found => {
                    entry.state = EnteredState::Logged { at: asked, others };
                    has_changed = true;
                }
                // Somebody has thrown it away, and Jira never had it.
                EnteredState::Sent {
                    gone: Some(gone),
                    is_new,
                    ..
                } if knows_it && asked > gone + SEARCH_IS_LATE => {
                    entry.state = EnteredState::Here;
                    has_changed = true;
                    return !is_new;
                }
                // Somebody has deleted it there.
                EnteredState::Logged { at, .. } => {
                    return is_found || !knows_it || asked <= at + SEARCH_IS_LATE;
                }
                EnteredState::Sent { .. } | EnteredState::Here => {}
            }
            true
        });
        if has_changed || self.entries.len() != before {
            self.version += 1;
        }
    }

    /// Lets each entry of Jira stand for one of ours at most. Where it isn't clear which one it
    /// is, those whose answer got lost come last, so that they stay unclear.
    fn found_in(&self, report: &Report, asked: Timestamp, zone: &TimeZone) -> FoundHours {
        let mut turns: Vec<((u8, usize), Ours)> = Vec::new();
        for (index, sent) in self.on_the_way.iter().enumerate() {
            if sent.is_agreed {
                turns.push((rank(0, sent.others), Ours::OnTheWay(index)));
            }
        }
        for (index, entry) in self.entries.iter().enumerate() {
            let rank = match entry.state {
                EnteredState::Here => continue,
                EnteredState::Logged { others, .. } => rank(0, others),
                EnteredState::Sent {
                    others: None, gone, ..
                } if gone.is_none_or(|gone| asked <= gone + SEARCH_IS_LATE) => continue,
                EnteredState::Sent { others, is_new, .. } => {
                    rank(if is_new { 2 } else { 4 }, others)
                }
            };
            turns.push((rank, Ours::Entry(index)));
        }
        turns.sort_by_key(|(rank, _)| *rank);

        let mut found = FoundHours {
            entries: vec![false; self.entries.len()],
            changed: Vec::new(),
        };
        let mut taken: Vec<(&TypedHours, usize)> = Vec::new();
        for ((_, others), ours) in turns {
            let typed = match ours {
                Ours::Entry(index) => &self.entries[index].typed,
                Ours::OnTheWay(index) => &self.on_the_way[index].typed,
            };
            let is_free = |place: &usize| {
                let mut taken = taken.iter();
                !taken.any(|(other, at)| at == place && other.looks_like(typed))
            };
            let count = typed.count_in(report, zone);
            let place = if others == usize::MAX {
                // The newest one is the likeliest.
                (0..count).rev().find(is_free)
            } else {
                (others..count).find(is_free)
            };
            let Some(place) = place else {
                continue;
            };
            taken.push((typed, place));
            match ours {
                Ours::Entry(index) => found.entries[index] = true,
                Ours::OnTheWay(index) => found.changed.extend(self.on_the_way[index].entry),
            }
        }
        found
    }

    /// A file has these versions.
    pub fn note_saved(&mut self, versions: &[Uuid]) {
        for entry in &mut self.entries {
            entry.is_saved |= versions.contains(&entry.version);
        }
    }

    /// Whether there was something that is nowhere else.
    pub fn forget(&mut self) -> bool {
        let is_lost = !self.unsaved().is_empty();
        self.version += 1;
        self.entries.clear();
        self.on_the_way.clear();
        is_lost
    }

    /// The stories with hours that only this window has, each once.
    pub fn unsaved(&self) -> Vec<&StoryKey> {
        let mut keys = Vec::new();
        for entry in self.entries.iter().filter(|entry| entry.is_shown()) {
            let is_in_jira = matches!(entry.state, EnteredState::Logged { .. });
            let key = &entry.typed.story.key;
            if !is_in_jira && !entry.is_saved && !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    /// The versions that a page with these days has.
    pub fn on(&self, span: Span) -> Vec<Uuid> {
        let is_on = |entry: &&EnteredHours| match span {
            Span::Whole { first, last } => (first..=last).contains(&entry.typed.day),
            Span::Day(day) => entry.typed.day == day,
        };
        let entries = self.entries.iter().filter(|entry| entry.is_shown());
        entries.filter(is_on).map(|entry| entry.version).collect()
    }

    /// The ones in this row, which is number `nth` of those with the same hours.
    pub fn find(&self, row: &Hours, nth: usize) -> Option<&EnteredHours> {
        let is_ours = row.source != HoursSource::Jira;
        let shown = self.entries.iter().filter(|entry| entry.is_shown());
        let mut same = shown.filter(|entry| is_ours && entry.hours() == *row);
        same.nth(nth)
    }

    /// The report with what it lacks. It was asked for at this time.
    pub(super) fn add_to(&self, report: &Report, asked: Timestamp, zone: &TimeZone) -> Report {
        let found = self.found_in(report, asked, zone);
        let knows_all = report.has_all_hours();
        let mut whole = report.clone();
        let facts = &mut whole.facts;
        for (entry, is_found) in self.entries.iter().zip(found.entries) {
            let is_missing = match entry.state {
                EnteredState::Here => true,
                EnteredState::Sent { .. } => !is_found,
                EnteredState::Logged { at, .. } => {
                    !is_found && (!knows_all || asked <= at + SEARCH_IS_LATE)
                }
            };
            if !is_missing || !entry.is_shown() || found.changed.contains(&entry.id) {
                continue;
            }
            facts.hours.push(entry.hours());
            let story = &entry.typed.story;
            if facts.stories.iter().all(|known| known.key != story.key) {
                facts.stories.push(story.clone());
            }
        }
        whole
    }
}

/// Those of whom nobody knows how many there were before come after the others.
fn rank(rank: u8, others: Option<usize>) -> (u8, usize) {
    others.map_or((rank + 1, usize::MAX), |others| (rank, others))
}
