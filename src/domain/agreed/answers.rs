//! Reads what the agents say about the list.
//!
//! Each answer is a list with one entry for each point that the agent was asked about, by its
//! number. Give the numbers of [`Agreed::waiting_for`] to the agent.
//!
//! Read an answer with the list that the agent got, and never with a newer one: if a criterion
//! has moved since, its number is that of another one, and nobody would notice. Then give what
//! you have read to the newest list, see [`Agreed::with`].

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Agreed, Left, NoWay, Point, State, Way};
use crate::domain::must_say::must_say;
use crate::domain::proof::CriterionId;
use crate::domain::review::{Said, object};

/// What an agent has said about the points that it was asked about. It only counts for those
/// that are still as they were then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answers(pub(super) Vec<Answer>);

impl Answers {
    /// Whether they are about at least as many points as they leave out. `list` is the one that
    /// the agent got.
    pub fn is_half(&self, list: &Agreed, left: Left) -> bool {
        self.0.len() * 2 >= list.waiting_for(left).len()
    }

    /// Leaves the rest of what the agent was asked to the user, see [`unanswered`]. `list` is
    /// the one that the agent got.
    #[must_use]
    pub fn with_rest(mut self, list: &Agreed, left: Left) -> Self {
        let mut rest = unanswered(list, left).0;
        rest.retain(|answer| self.0.iter().all(|said| said.criterion != answer.criterion));
        self.0.append(&mut rest);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    pub criterion: CriterionId,
    pub was: State,
    pub now: State,
}

/// An answer that isn't good for each point. The caller decides whether to ask once more, or to
/// take what there is and to leave the rest to the user, see [`Answers::with_rest`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{why}")]
pub struct NotWhole {
    /// The first thing that is wrong.
    pub why: NoAnswer,
    /// The part that is good. Empty if nobody can tell which points the agent means, and if it
    /// was to make checks of the words of the user: nobody reads these again, so a check at the
    /// wrong criterion would stay there.
    pub said: Answers,
}

/// What is wrong with an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoAnswer {
    #[error("the agent gave no answer in the form that it was asked for")]
    Form,
    #[error("the agent left out a criterion")]
    LeftOut,
    #[error("the agent named a criterion that it wasn't asked about")]
    NotAsked,
    #[error("the agent answered twice about the same criterion")]
    Twice,
    #[error("the agent didn't say how to check a criterion")]
    NoWords,
    #[error("the agent said in too many words how to check a criterion")]
    TooLong,
    #[error("the agent didn't say where a test will be")]
    NoPlace,
    #[error("the agent disagrees, but doesn't say why")]
    NoReason,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProposal {
    number: u64,
    check: RawCheck,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJudgment {
    number: u64,
    /// Without this, an answer that leaves it out would be a yes.
    #[serde(deserialize_with = "Option::deserialize")]
    objection: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReply {
    number: u64,
    check: Option<RawCheck>,
    reason: Option<String>,
}

/// An entry for the point with this number.
trait Numbered: DeserializeOwned {
    fn number(&self) -> u64;
}

impl Numbered for RawProposal {
    fn number(&self) -> u64 {
        self.number
    }
}

impl Numbered for RawJudgment {
    fn number(&self) -> u64 {
        self.number
    }
}

impl Numbered for RawReply {
    fn number(&self) -> u64 {
        self.number
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCheck {
    kind: RawKind,
    what: String,
    path: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawKind {
    Test,
    Run,
    Look,
}

/// The form of the answer with a check for each open point, as a JSON Schema. What the parts
/// mean, the order to the agent has to say.
///
/// - `kind`: a test, the run of a pipeline, or something to look at in the app.
/// - `what`: what the test shows, the name of the run, or what to look at.
/// - `path`: the file that the test will be in, else `null`.
pub fn checks_shape() -> Value {
    entries_shape(&json!({ "number": number(), "check": check_shape() }))
}

/// The form of the answer of the reviewer. `objection` says why the check doesn't show that
/// the criterion is met, and is `null` if it does.
pub fn objections_shape() -> Value {
    entries_shape(&json!({ "number": number(), "objection": must_say(maybe_text()) }))
}

/// The form of the answer to the objections: another `check`, or `null` if the old one is right.
/// `reason` says why, and only another check can do without it.
pub fn replies_shape() -> Value {
    let mut check = check_shape();
    check["type"] = json!(["object", "null"]);
    // `null` says that the old check is right.
    let parts = json!({ "number": number(), "check": must_say(check), "reason": maybe_text() });
    entries_shape(&parts)
}

fn number() -> Value {
    json!({ "type": "integer" })
}

fn maybe_text() -> Value {
    json!({ "type": ["string", "null"] })
}

fn check_shape() -> Value {
    object(&json!({
        "kind": { "type": "string", "enum": ["test", "run", "look"] },
        "what": { "type": "string" },
        "path": maybe_text(),
    }))
}

fn entries_shape(parts: &Value) -> Value {
    json!({ "type": "array", "items": object(parts) })
}

/// The checks that the agent that plans proposes. `list` is the one that it got.
pub fn read_checks(answer: &Value, list: &Agreed) -> Result<Answers, NotWhole> {
    read(answer, list, Left::Check, |state, raw: RawProposal| {
        let way = way(&raw.check)?;
        Ok(match state {
            State::Told { .. } => State::AsTold(way),
            _ => State::Proposed(way),
        })
    })
}

/// The same for an agent that nobody asks for checks any more, but that can repeat all that it has
/// named. A check that a point has already says nothing new. With another one for such a point,
/// the numbers can be from an earlier list, and nothing counts.
pub fn read_repeated_checks(answer: &Value, list: &Agreed) -> Result<Answers, NotWhole> {
    let Some(entries) = answer.as_array() else {
        return read_checks(answer, list);
    };
    let is_new = |entry: &&Value| {
        let Ok(raw) = entry_of::<RawProposal>(entry) else {
            return true;
        };
        let mut points = (1..).zip(list.points());
        let point = points.find(|(number, _)| *number == raw.number);
        let known = point.and_then(|(_, point)| point.way());
        let named = way(&raw.check);
        !known.is_some_and(|known| named.is_ok_and(|named| named.is_same(known)))
    };
    let new: Vec<&Value> = entries.iter().filter(is_new).collect();
    read_checks(&json!(new), list)
}

/// What the reviewer says about them. `list` is the one that it got.
pub fn read_objections(answer: &Value, list: &Agreed) -> Result<Answers, NotWhole> {
    read(answer, list, Left::Reading, |state, raw: RawJudgment| {
        let State::Proposed(way) = state else {
            return Err(NoAnswer::NotAsked);
        };
        let way = way.clone();
        Ok(match raw.objection {
            None => State::Settled(way),
            Some(objection) => {
                let objection = Said::of(&objection).ok_or(NoAnswer::NoReason)?;
                State::Objected { way, objection }
            }
        })
    })
}

/// What the agent that plans says to the objections. `list` is the one that it got.
pub fn read_replies(answer: &Value, list: &Agreed) -> Result<Answers, NotWhole> {
    read(answer, list, Left::Reply, |state, raw: RawReply| {
        let State::Objected {
            way: old,
            objection,
        } = state
        else {
            return Err(NoAnswer::NotAsked);
        };
        let objection = objection.clone();
        let new = raw.check.as_ref().map(way).transpose()?;
        let reason = raw.reason.as_deref().and_then(Said::of);
        if let Some(way) = new.filter(|new| !new.is_same(old)) {
            return Ok(State::Changed {
                way,
                objection,
                reason,
            });
        }
        Ok(State::Disputed {
            way: old.clone(),
            objection,
            reason: Some(reason.ok_or(NoAnswer::NoReason)?),
        })
    })
}

/// Leaves to the user what the agent should have done, if it gave no answer the second time
/// either. `list` is the one that it got, so what is new since still waits for an agent.
pub fn unanswered(list: &Agreed, left: Left) -> Answers {
    each(list, left, |state| match state {
        State::Open => Some(State::NotProposed),
        State::Proposed(way) => Some(State::NotRead(way)),
        State::Objected { way, objection } => Some(disputed(way, objection)),
        State::Told { way, objection } => Some(match (way, objection) {
            (Some(way), Some(objection)) => disputed(way, objection),
            (Some(way), None) => State::NotRead(way),
            (None, _) => State::NotProposed,
        }),
        // Nobody waits for an agent here.
        _ => None,
    })
}

fn disputed(way: Way, objection: Said) -> State {
    State::Disputed {
        way,
        objection,
        reason: None,
    }
}

/// The user has read this list and goes on with the checks of the agent that plans, and
/// without one where it has none.
pub fn accepted(list: &Agreed) -> Answers {
    each(list, Left::Decision, |state| match state {
        State::NotRead(way) | State::Disputed { way, .. } => Some(State::ByUser(way)),
        State::NotProposed => Some(State::Without),
        _ => None,
    })
}

/// The user has read this list and says in words what they want.
pub fn told(list: &Agreed) -> Answers {
    each(list, Left::Decision, |state| {
        let (way, objection) = match state {
            State::NotRead(way) => (Some(way), None),
            State::Disputed { way, objection, .. } => (Some(way), Some(objection)),
            _ => (None, None),
        };
        Some(State::Told { way, objection })
    })
}

/// What becomes of each point that this is left for. `None` changes nothing.
fn each(list: &Agreed, left: Left, next: impl Fn(State) -> Option<State>) -> Answers {
    let points = list.waiting_for(left).into_iter();
    let answers = points.filter_map(|(_, point)| {
        Some(Answer {
            criterion: point.id(),
            was: point.state.clone(),
            now: next(point.state.clone())?,
        })
    });
    Answers(answers.collect())
}

/// Finds the point of each entry. There has to be exactly one for each that this is left for.
fn read<T: Numbered>(
    answer: &Value,
    list: &Agreed,
    left: Left,
    next: impl Fn(&State, T) -> Result<State, NoAnswer>,
) -> Result<Answers, NotWhole> {
    let nothing = |why| {
        let said = Answers::default();
        NotWhole { why, said }
    };
    let asked: BTreeMap<u64, &Point> = list.waiting_for(left).into_iter().collect();
    let mut points = asked.values();
    let has_words = points.any(|point| matches!(point.state, State::Told { .. }));
    let entries = answer.as_array().ok_or_else(|| nothing(NoAnswer::Form))?;
    let mut named: BTreeMap<u64, usize> = BTreeMap::new();
    for number in entries.iter().filter_map(|entry| entry["number"].as_u64()) {
        *named.entry(number).or_default() += 1;
    }
    // The agent can have counted in another way, and each number can be wrong then.
    if named.keys().any(|number| !asked.contains_key(number)) {
        return Err(nothing(NoAnswer::NotAsked));
    }
    let mut wrong = None;
    let mut answers = BTreeMap::new();
    for entry in entries {
        let read = entry_of::<T>(entry).and_then(|raw| {
            let number = raw.number();
            let point = asked.get(&number).ok_or(NoAnswer::NotAsked)?;
            if named.get(&number).is_some_and(|times| *times > 1) {
                return Err(NoAnswer::Twice);
            }
            let answer = Answer {
                criterion: point.id(),
                was: point.state.clone(),
                now: next(&point.state, raw)?,
            };
            Ok((number, answer))
        });
        match read {
            Ok((number, answer)) => {
                answers.insert(number, answer);
            }
            Err(why) => wrong = wrong.or(Some(why)),
        }
    }
    if answers.len() < asked.len() {
        wrong = wrong.or(Some(NoAnswer::LeftOut));
    }
    let said = Answers(answers.into_values().collect());
    match wrong {
        None => Ok(said),
        Some(why) if has_words => Err(nothing(why)),
        Some(why) => Err(NotWhole { why, said }),
    }
}

/// An entry, if there is an object wherever one belongs. A list would be read as its parts in
/// their order.
fn entry_of<T: DeserializeOwned>(entry: &Value) -> Result<T, NoAnswer> {
    let check = entry.get("check");
    let is_object =
        entry.is_object() && check.is_none_or(|check| check.is_object() || check.is_null());
    if !is_object {
        return Err(NoAnswer::Form);
    }
    T::deserialize(entry).map_err(|_| NoAnswer::Form)
}

fn way(raw: &RawCheck) -> Result<Way, NoAnswer> {
    let way = match raw.kind {
        RawKind::Test => Way::test(&raw.what, raw.path.as_deref()),
        RawKind::Run => Way::run(&raw.what),
        RawKind::Look => Way::look(&raw.what),
    };
    match way {
        Ok(Way::Test { path: None, .. }) => Err(NoAnswer::NoPlace),
        Ok(way) => Ok(way),
        Err(NoWay::NoWords) => Err(NoAnswer::NoWords),
        Err(NoWay::TooLong) => Err(NoAnswer::TooLong),
    }
}
