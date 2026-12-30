//! What a step has used up, from the file of its conversation.
//!
//! What Copilot tells at its end is for the whole conversation, and one that is ended by force
//! tells nothing. But it writes down each answer of the model at once, with its price. An agent
//! could change that file, so what Copilot itself tells of the price counts too. What was
//! counted is kept beside the conversation, where no agent can change it. So nothing is lost if
//! a step ends together with cruisectl, and nothing counts twice.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::lines::Lines;
use crate::agent::plain;
use crate::agent::used::UsedTokens;
use crate::files;

/// In bytes. No conversation that fits into a model is that long.
const MOST: u64 = 64 * 1024 * 1024;
const FILE: &str = "counted.json";
/// Copilot counts in billionths of a credit, and a credit is a cent.
const NANO_IN_MICRO_DOLLAR: u64 = 100_000;
const NANO_IN_CREDIT: u64 = 1_000_000_000;
/// Copilot takes no lower limit.
const FEWEST_CREDITS: u64 = 30;

/// What some answers of the model took.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Used {
    answers: u64,
    /// So many of them have a price.
    priced: u64,
    nano: u64,
    pub tokens: UsedTokens,
}

impl Used {
    pub const NOTHING: Self = Self {
        answers: 0,
        priced: 0,
        nano: 0,
        tokens: UsedTokens::NOTHING,
    };

    pub fn plus(self, other: Self) -> Self {
        Self {
            answers: self.answers.saturating_add(other.answers),
            priced: self.priced.saturating_add(other.priced),
            nano: self.nano.saturating_add(other.nano),
            tokens: self.tokens.plus(other.tokens),
        }
    }

    /// What came after `before`. `None` if there is less now, since then one of both is wrong.
    fn since(self, before: Self) -> Option<Self> {
        Some(Self {
            answers: self.answers.checked_sub(before.answers)?,
            priced: self.priced.checked_sub(before.priced)?,
            nano: self.nano.checked_sub(before.nano)?,
            tokens: self.tokens.since(before.tokens)?,
        })
    }

    fn is_something(&self) -> bool {
        self.answers > 0
    }

    /// `None` if no answer has a price.
    pub fn micro_dollars(&self) -> Option<u64> {
        (self.priced > 0).then(|| micro_dollars(self.nano))
    }

    /// Copilot writes the last answer down a moment late, so one that is ended can lack it.
    pub fn has_all(&self, answers: u64) -> bool {
        self.answers >= answers
    }

    pub fn is_price_complete(&self) -> bool {
        self.priced == self.answers
    }
}

pub(super) fn micro_dollars(nano: u64) -> u64 {
    nano.div_ceil(NANO_IN_MICRO_DOLLAR)
}

/// The file with all that happened in a conversation, and the place where that is kept.
pub(super) type Place = (PathBuf, PathBuf);

pub(super) struct Conversations {
    pub this: Place,
    /// Those of the same work: after a crash, many steps begin a new one.
    pub others: Vec<Place>,
}

/// What nobody has to count any more.
#[derive(Serialize, Deserialize)]
struct Counted {
    used: Used,
    /// What an earlier conversation in this place took, if nobody has counted that.
    owed: Option<Used>,
}

impl Counted {
    /// Without it, nobody knows what was counted, and nothing may count twice.
    fn read(own: &Path) -> Option<Self> {
        serde_json::from_slice(&plain::read(&own.join(FILE)).ok()?).ok()
    }

    fn save(&self, own: &Path) -> io::Result<()> {
        files::replace(&own.join(FILE), &serde_json::to_string(self)?)
    }
}

/// What was used up in the conversation at this place without anybody counting it.
pub(super) fn owed(own: &Path, events: &Path) -> Option<Used> {
    let counted = Counted::read(own)?;
    let new = read(events).ok().and_then(|now| now.since(counted.used));
    let all = new.into_iter().chain(counted.owed);
    all.reduce(Used::plus).filter(Used::is_something)
}

/// Notes that a new conversation begins at this place.
pub(super) fn begin(own: &Path, owed: Option<Used>) -> io::Result<()> {
    let used = Used::NOTHING;
    Counted { used, owed }.save(own)
}

pub(super) struct Meter {
    this: Place,
    before: Used,
    /// Other conversations that ended together with cruisectl, with all that they took.
    others: Vec<(PathBuf, Used)>,
    /// What earlier steps took without anybody counting it.
    pub owed: Option<Used>,
}

impl Meter {
    /// Has to be made before the step.
    pub fn new(conversations: Conversations) -> Self {
        let Conversations { this, others } = conversations;
        let mut owed = owed(&this.1, &this.0);
        let others = others.into_iter().filter_map(|(events, own)| {
            let its = self::owed(&own, &events)?;
            owed = Some(owed.map_or(its, |owed| owed.plus(its)));
            Some((own, read(&events).unwrap_or(Used::NOTHING)))
        });
        let others = others.collect();
        Self {
            before: read(&this.0).unwrap_or(Used::NOTHING),
            this,
            others,
            owed,
        }
    }

    /// What the conversation cost before this step, in billionths of a credit.
    pub fn nano_before(&self) -> u64 {
        self.before.nano
    }

    /// The limit for Copilot, which counts from the begin of the conversation.
    pub fn credits(&self, dollars: f64) -> u64 {
        let before = self.before.nano.div_ceil(NANO_IN_CREDIT);
        // Through a text, because a number can't be converted without a cast that hides what
        // doesn't fit.
        let more = format!("{:.0}", (dollars * 100.0).floor()).parse();
        let more = more.unwrap_or(0_u64);
        before.saturating_add(more).max(FEWEST_CREDITS)
    }

    /// What this step has used up. `None` if the file doesn't tell. From now on, all that is in
    /// the files counts as counted.
    pub fn end(self) -> Option<Used> {
        for (own, used) in self.others {
            note(&own, Some(used));
        }
        let (events, own) = self.this;
        let now = read(&events).ok();
        note(&own, now);
        now?.since(self.before).filter(Used::is_something)
    }
}

/// Keeps this as counted. Without it, nothing in this place counts any more.
fn note(own: &Path, used: Option<Used>) {
    // First the old one goes. If that is all that works, the next step counts too little rather
    // than all of this again.
    let kept = files::remove_if_there(&own.join(FILE)).and_then(|()| {
        let counted = used.map(|used| Counted { used, owed: None });
        counted.map_or(Ok(()), |counted| counted.save(own))
    });
    if let Err(error) = kept {
        tracing::warn!("could not note what was counted: {}", error.kind());
    }
}

fn read(events: &Path) -> io::Result<Used> {
    let mut text = Vec::new();
    plain::open(events)?.take(MOST).read_to_end(&mut text)?;
    let mut lines = Lines::default();
    let mut all = lines.take(&text);
    all.extend(lines.last());
    Ok(all
        .iter()
        .filter_map(|line| answer(line))
        .fold(Used::NOTHING, Used::plus))
}

fn answer(line: &[u8]) -> Option<Used> {
    let line: Value = serde_json::from_slice(line).ok()?;
    let usage = &line["data"]["usage"];
    let tokens = |name: &str| usage[name].as_u64();
    let input = tokens("inputTokens").filter(|_| line["type"] == "session.usage_record")?;
    let price = usage["copilotUsage"]["totalNanoAiu"].as_u64();
    // Otherwise the plan of the user has another way to count.
    let price = price.filter(|_| usage["aiCreditsStatus"] == "complete");
    Some(Used {
        answers: 1,
        priced: price.is_some().into(),
        nano: price.unwrap_or(0),
        tokens: UsedTokens {
            all: input.saturating_add(tokens("outputTokens").unwrap_or(0)),
            cached: tokens("cacheReadTokens"),
        },
    })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write as _;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    /// From the real one, as in [`super::super::tests`].
    const EVENTS: &str = include_str!("tests/lines/events.jsonl");

    /// An answer of the model for so many credits.
    fn answer(credits: Option<u64>) -> String {
        let status = if credits.is_some() {
            "complete"
        } else {
            "missing"
        };
        let usage = json!({
            "inputTokens": 1000, "outputTokens": 50, "cacheReadTokens": 400,
            "aiCreditsStatus": status,
            "copilotUsage": {"totalNanoAiu": credits.map(|credits| credits * NANO_IN_CREDIT)},
        });
        json!({"type": "session.usage_record", "data": {"usage": usage}}).to_string()
    }

    /// A conversation with these lines.
    struct Kept(TempDir);

    impl Kept {
        fn new(lines: &[String]) -> Self {
            let kept = Self(TempDir::new().expect("temp dir"));
            kept.write(lines);
            kept
        }

        fn write(&self, lines: &[String]) {
            fs::write(self.events(), lines.join("\n")).expect("write");
        }

        fn events(&self) -> PathBuf {
            self.0.path().join("events.jsonl")
        }

        fn place(&self) -> Place {
            (self.events(), self.0.path().into())
        }

        fn owed(&self) -> Option<u64> {
            owed(self.0.path(), &self.events())?.micro_dollars()
        }

        fn meter(&self, others: &[&Self]) -> Meter {
            Meter::new(Conversations {
                this: self.place(),
                others: others.iter().map(|other| other.place()).collect(),
            })
        }
    }

    fn cents(used: Option<Used>) -> Option<u64> {
        used?.micro_dollars().map(|price| price / 10_000)
    }

    #[test]
    fn a_step_takes_what_its_answers_took() {
        let kept = Kept::new(&[]);
        begin(kept.0.path(), None).expect("write");
        let meter = kept.meter(&[]);
        kept.write(&[EVENTS.into()]);

        let used = meter.end().expect("it has answers");

        assert_eq!(used.micro_dollars(), Some(80_000));
        assert!(used.is_price_complete());
        let tokens = UsedTokens {
            all: 4 * 1050,
            cached: Some(4 * 400),
        };
        assert_eq!(used.tokens, tokens);
    }

    #[test]
    fn a_step_that_goes_on_does_not_count_the_one_before() {
        let kept = Kept::new(&[answer(Some(2))]);
        let meter = kept.meter(&[]);
        kept.write(&[answer(Some(2)), "oops".into(), answer(Some(3))]);

        assert_eq!(cents(meter.end()), Some(3));
        assert_eq!(kept.owed(), None);
    }

    #[test]
    fn an_answer_without_a_price_leaves_it_open() {
        let kept = Kept::new(&[]);
        let meter = kept.meter(&[]);
        kept.write(&[answer(Some(2)), answer(None)]);

        let used = meter.end().expect("it has answers");

        assert_eq!(cents(Some(used)), Some(2));
        assert!(!used.is_price_complete());
    }

    #[test]
    fn without_any_price_it_is_unknown_and_not_zero() {
        let kept = Kept::new(&[]);
        let meter = kept.meter(&[]);
        kept.write(&[answer(None)]);

        assert_eq!(meter.end().expect("an answer").micro_dollars(), None);
    }

    /// As after a crash of the engine during a step.
    #[test]
    fn what_nobody_has_counted_is_owed_once() {
        let kept = Kept::new(&[answer(Some(2))]);
        assert_eq!(kept.owed(), None, "nobody knows what was counted");
        begin(kept.0.path(), None).expect("write");
        assert_eq!(kept.owed(), Some(20_000));
        let before = owed(kept.0.path(), &kept.events());
        begin(kept.0.path(), before).expect("write");

        let meter = kept.meter(&[]);
        assert_eq!(cents(meter.owed), Some(4));
        kept.write(&[answer(Some(2)), answer(Some(3))]);
        assert_eq!(cents(meter.end()), Some(3));
        assert_eq!(kept.owed(), None);
    }

    /// Whoever judges begins a new conversation each time, also after a crash.
    #[test]
    fn what_another_conversation_took_is_owed_once() {
        let kept = Kept::new(&[]);
        begin(kept.0.path(), None).expect("write");
        let crashed = Kept::new(&[answer(Some(5))]);
        begin(crashed.0.path(), None).expect("write");
        let unknown = Kept::new(&[answer(Some(7))]);
        let meter = || kept.meter(&[&crashed, &unknown]);

        // One that is refused before it begins tells nothing, so all of it stays.
        assert_eq!(cents(meter().owed), Some(5));
        assert_eq!(cents(meter().owed), Some(5));
        meter().end();

        assert_eq!(meter().owed, None);
    }

    /// Rather too little than twice, and never a panic: the agent can change the file.
    #[test]
    fn a_file_with_less_than_before_tells_nothing() {
        let kept = Kept::new(&[answer(Some(2)), answer(Some(2))]);
        let meter = kept.meter(&[]);
        kept.write(&[answer(Some(1))]);
        assert_eq!(meter.end(), None);

        let meter = kept.meter(&[]);
        fs::remove_file(kept.events()).expect("remove");
        assert_eq!(meter.end(), None);
        assert_eq!(kept.owed(), None);
    }

    /// Else an agent could take all the memory with it. Holes in a file cost it nothing.
    #[test]
    fn only_the_begin_of_a_huge_file_is_read() {
        let kept = Kept::new(&[answer(Some(2)), String::new()]);
        let file = OpenOptions::new().append(true).open(kept.events());
        let mut file = file.expect("open");
        file.set_len(MOST).expect("grow");
        let more = format!("\n{}", answer(Some(3)));
        file.write_all(more.as_bytes()).expect("write");

        assert_eq!(cents(read(&kept.events()).ok()), Some(2));
    }

    #[test]
    fn the_limit_counts_from_the_begin_of_the_conversation() {
        let new = Kept::new(&[]).meter(&[]);
        assert_eq!(new.credits(5.0), 500);
        assert_eq!(new.credits(0.1), 30, "the lowest that it takes");
        assert_eq!(new.credits(f64::NAN), 30);

        let going_on = Kept::new(&[answer(Some(120))]).meter(&[]);
        assert_eq!(going_on.credits(5.0), 620);
        assert_eq!(going_on.credits(0.1), 130);
    }
}
