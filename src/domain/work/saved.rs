//! Reads works that any version has saved.
//!
//! A part that this version can't read becomes a question to the user. A work is
//! never lost, and the parts that can be read stay.
//!
//! A new field may be missing in what an older version has saved. Give it a
//! default that is safe if nobody knows better: here with [`Reader::or`], in
//! any other type with `#[serde(default)]`.

use std::cell::RefCell;

use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::files::with_all_open;
use super::{
    Copilot, Counts, Files, Folder, Hold, Need, Open, OrderId, Phase, ROUNDS, Spent, Step, Tidying,
    Work, WorkId, WorkPlace,
};
use crate::domain::StoryKey;

/// Takes the fields out one by one and notes those that it can't read.
struct Reader {
    saved: Value,
    unreadable: RefCell<Vec<String>>,
}

/// If the count of the orders is lost, the next one is so much higher than all
/// that are known.
const LOST_ORDERS: u64 = 1_000;

/// The parts that tell what is only here, or whether a step may still make more.
const TELL_WHAT_IS_LEFT: [&str; 8] = [
    "step",
    "head",
    "pushed",
    "open",
    "carried_out",
    "refused_notes",
    "files",
    "has_lost",
];

impl Reader {
    /// A field that nothing can stand for.
    fn field<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let value = self.saved.get(name).cloned();
        let read = value.and_then(|value| T::deserialize(value).ok());
        if read.is_none() {
            self.note(name);
        }
        read
    }

    /// A field that may be missing. This is safe instead of it.
    fn or<T: DeserializeOwned>(&self, name: &str, safe: T) -> T {
        if self.saved.get(name).is_none() {
            return safe;
        }
        self.field(name).unwrap_or(safe)
    }

    /// A work from before there was any has asked nobody yet.
    fn copilot(&self) -> Copilot {
        match self.saved.get("copilot") {
            Some(_) => self.or("copilot", Copilot::not_readable()),
            None => Copilot::default(),
        }
    }

    /// Any other work has none.
    fn tidying(&self) -> Tidying {
        match self.saved.get("tidying") {
            Some(_) => self.or("tidying", Tidying::unknown()),
            None => Tidying::default(),
        }
    }

    fn list_or_none<T: DeserializeOwned>(&self, name: &str) -> Vec<T> {
        match self.saved.get(name) {
            Some(_) => self.list(name),
            None => Vec::new(),
        }
    }

    /// The entries that can be read.
    fn list<T: DeserializeOwned>(&self, name: &str) -> Vec<T> {
        let saved: Vec<Value> = self.field(name).unwrap_or_default();
        let count = saved.len();
        let read = saved.into_iter().map(T::deserialize);
        let read: Vec<T> = read.filter_map(Result::ok).collect();
        if read.len() < count {
            self.note(name);
        }
        read
    }

    fn note(&self, name: &str) {
        self.unreadable.borrow_mut().push(name.into());
    }

    fn work(self) -> Work {
        let nobody = WorkId(Uuid::nil());
        let work = Work {
            id: self.field("id").unwrap_or(nobody),
            story: self.field("story").unwrap_or(StoryKey(String::new())),
            repo: self.field("repo").unwrap_or_default(),
            branch: self.field("branch").unwrap_or_default(),
            phase: self.field("phase").unwrap_or(Phase::Doing(Step::Test)),
            round: self.or("round", ROUNDS).min(ROUNDS),
            hold: self.field("hold").flatten(),
            step: self.field("step").flatten(),
            conversation: self.or("conversation", None),
            base: self.field("base").flatten(),
            head: self.field("head").flatten(),
            pushed: self.field("pushed").flatten(),
            reviewed: self.or("reviewed", None),
            tried: self.or("tried", None),
            pr: self.field("pr").flatten(),
            // Until the next facts, no push happens without a word.
            is_ready: self.or("is_ready", true),
            is_finishing: self.or("is_finishing", false),
            is_sending: self.or("is_sending", false),
            open: self.list("open"),
            carried_out: self.list("carried_out"),
            begun: self.list_or_none("begun"),
            red_files: self.or("red_files", None),
            next_order: self.or("next_order", OrderId(0)),
            answer_retries: self.list_or_none("answer_retries"),
            sent_on: self.or("sent_on", None),
            rejected: self.list_or_none("rejected"),
            agreed_losses: self.list_or_none("agreed_losses"),
            left_out: self.list_or_none("left_out"),
            refused_notes: self.list_or_none("refused_notes"),
            done_notes: self.list_or_none("done_notes"),
            past: self.list_or_none("past"),
            reruns: self.list_or_none("reruns"),
            refused: self.list_or_none("refused"),
            title_checks: self.list_or_none("title_checks"),
            unchecked: self.or("unchecked", None),
            spent: self.or("spent", unknown_costs()),
            since: self.or("since", Timestamp::UNIX_EPOCH),
            files: self.or("files", Files::unknown()),
            described: self.or("described", None),
            described_criteria: self.or("described_criteria", None),
            has_new_words: self.or("has_new_words", false),
            wait: self.or("wait", None),
            waited: self.list_or_none("waited"),
            counts: self.or("counts", Counts::used_up()),
            copilot: self.copilot(),
            tidying: self.tidying(),
            has_lost: self.or("has_lost", false),
            // An older version didn't save it, and what the user built must not pass for an agent's.
            was_taken: self.or("was_taken", true),
            part: self.or("part", None),
            parts: self.list_or_none("parts"),
        };
        let work = with_order_count(with_files(work));
        let unreadable = self.unreadable.into_inner();
        let tells = |name: &String| TELL_WHAT_IS_LEFT.contains(&name.as_str());
        let work = Work {
            has_lost: work.has_lost || unreadable.iter().any(tells),
            ..work
        };
        let is_named = |name: &String| ["story", "repo", "branch"].contains(&name.as_str());
        let is_missing = !work.has_place() && !unreadable.iter().any(is_named);
        let place = is_missing.then(|| "story, repo or branch".into());
        held(work, unreadable.into_iter().chain(place).collect())
    }
}

fn unknown_costs() -> Spent {
    Spent {
        is_price_complete: false,
        ..Spent::default()
    }
}

/// If nobody knows the files, nobody knows either what is carried out. And if
/// the user has the folder, that stays so.
fn with_files(work: Work) -> Work {
    let is_lost = work.files == Files::unknown();
    let work = if is_lost { with_all_open(work) } else { work };
    if work.hold == Some(Hold::TakenOver) && is_lost {
        let files = work.files.taken();
        Work { files, ..work }
    } else {
        work
    }
}

fn with_order_count(work: Work) -> Work {
    if work.next_order > OrderId(0) {
        return work;
    }
    let known = work.open.iter().chain(&work.carried_out);
    let refused = work.refused_notes.iter().map(|refused| refused.id);
    let known = known.filter_map(Open::order).chain(refused);
    let highest = known.max().unwrap_or(OrderId(0));
    let next_order = OrderId(highest.0.saturating_add(LOST_ORDERS));
    Work { next_order, ..work }
}

/// Asks about the unreadable parts, if there are any and it still matters.
fn held(work: Work, unreadable: Vec<String>) -> Work {
    if unreadable.is_empty() || work.phase.is_over() {
        return work;
    }
    let is_theirs = matches!(work.files.folder, Folder::Theirs { .. });
    let hold = match work.hold {
        // The user is in the folder, so nothing may start there.
        Some(Hold::TakenOver) => Hold::TakenOver,
        _ if is_theirs => Hold::TakenOver,
        _ => Hold::Needs(Need::NotReadable(unreadable)),
    };
    Work {
        phase: safe_phase(&work),
        hold: Some(hold),
        step: None,
        wait: None,
        ..work
    }
}

/// Where it can go on without knowing all. From the tests on, everything is
/// looked at again before a push.
fn safe_phase(work: &Work) -> Phase {
    let is_open = work.pushed.is_some() && work.pr.is_some();
    match work.phase {
        Phase::Doing(_) if work.base.is_none() => Phase::Doing(Step::Folder),
        Phase::Doing(
            Step::Folder | Step::Prepare | Step::Readiness | Step::Plan | Step::Agree | Step::Reply,
        ) => Phase::Doing(Step::Folder),
        Phase::Doing(_) => Phase::Doing(Step::Test),
        Phase::Checking | Phase::Clean if !is_open => Phase::Doing(Step::Test),
        Phase::Clean => Phase::Checking,
        phase => phase,
    }
}

impl<'de> Deserialize<'de> for Work {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        Value::deserialize(source).map(read)
    }
}

fn read(saved: Value) -> Work {
    let reader = Reader {
        saved,
        unreadable: RefCell::default(),
    };
    reader.work()
}

impl Work {
    /// Reads the saved text of the work at this place, whatever is in it. The
    /// place is known without the text.
    pub fn read(place: &WorkPlace, text: &str) -> Self {
        let known = match serde_json::to_value(place) {
            Ok(Value::Object(known)) => known,
            _ => Map::new(),
        };
        let fields = match serde_json::from_str(text) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        read(Value::Object(fields.into_iter().chain(known).collect()))
    }

    /// What the database keeps beside the work.
    pub fn place(&self) -> WorkPlace {
        WorkPlace {
            id: self.id,
            story: self.story.clone(),
            repo: self.repo.clone(),
            branch: self.branch.clone(),
        }
    }
}
