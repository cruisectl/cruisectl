//! What an agent says that has started the app and tried it.
//!
//! Like a review, its answer comes from an AI, and here the app itself can tell it what to say
//! too. So [`read_trial`] takes nothing but what was asked for. An answer without a word about a
//! criterion or about what was tried is no trial, and a finding that nobody could repeat makes
//! the whole answer none: it is asked for once more.
//!
//! What a trial finds goes the way of a finding of a review: it has a [`FindingId`] that lasts,
//! the writer can fix it or reject it for a reason, and the next trial or the user has the last
//! word.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Sha;
use super::proof::CriterionId;
use super::review::{
    About, AiFinding, FindingState, MOST_CHECKED, MOST_FINDINGS, Now, Said, Weight, Word, hash,
    object, seen_again,
};
use super::work::FindingId;

/// Nobody repeats a longer way by hand.
const MOST_STEPS: usize = 50;
/// In characters.
const LONGEST_PICTURE: usize = 100;

/// What the agent was given. Its answer names criteria and earlier findings by their number in
/// these lists, from 1.
#[derive(Clone, Copy, Debug)]
pub struct AskedTrial<'a> {
    /// The commit whose app it has tried. Take it from the step.
    pub commit: &'a Sha,
    pub criteria: &'a [String],
    /// All that trials of this work have found so far, whatever became of it.
    pub earlier: &'a [TrialFinding],
}

/// One trial of one commit, together with all that is known from the ones before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialAnswer {
    pub commit: Sha,
    /// One for each criterion, in the order of the story.
    pub criteria: Vec<TriedCriterion>,
    /// The earlier findings in their order, then the new ones.
    pub findings: Vec<TrialFinding>,
    /// What the agent has tried. Never empty.
    pub checked: Vec<Said>,
    pub left_out: TrialLeftOut,
}

/// How much more the answer had than we keep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrialLeftOut {
    /// Findings that the writer would have to do something about.
    pub high: usize,
    pub low: usize,
    pub checked: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriedCriterion {
    pub criterion: CriterionId,
    pub outcome: TrialOutcome,
    /// What the agent says about it. Always there if it wasn't tried.
    pub words: Option<Said>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialOutcome {
    Works,
    /// A finding says how to see it.
    Fails,
    /// Nobody knows whether it works. That is no finding, and it is never shown as working.
    NotTried,
}

/// Something that didn't work, and how to see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialFinding {
    /// It has no place, since an app that runs shows no lines.
    pub finding: AiFinding,
    /// What to do to see it, one after the other. Never empty.
    pub steps: Vec<Said>,
    /// What the app answered.
    pub output: Option<Said>,
    /// The name of a picture that the agent has made. It only says so: whoever looks for the
    /// file has to check it.
    pub picture: Option<String>,
}

/// Why an answer is no trial. Ask once more, and then the step has failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoTrial {
    #[error("the agent gave no answer in the form that it was asked for")]
    Form,
    #[error("the agent didn't say what it tried")]
    NothingTried,
    #[error("the agent left out a criterion")]
    CriterionLeftOut,
    #[error("the agent named a criterion that the story doesn't have")]
    UnknownCriterion,
    #[error("the agent answered twice about the same thing")]
    AnsweredTwice,
    #[error("the agent named an earlier finding that doesn't exist")]
    UnknownFinding,
    #[error("the agent says that something doesn't work, but not what")]
    NoWords,
    #[error("the agent says that something doesn't work, but not how to see it")]
    NoSteps,
    #[error("the agent needs more than {MOST_STEPS} steps to show that something doesn't work")]
    TooManySteps,
    #[error("the agent didn't try a criterion and doesn't say why")]
    NoReason,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrial {
    criteria: Vec<RawTried>,
    findings: Vec<RawTrialFinding>,
    earlier: Vec<RawEarlier>,
    checked: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTried {
    number: u64,
    outcome: TrialOutcome,
    words: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrialFinding {
    criterion: Option<u64>,
    words: String,
    steps: Vec<String>,
    output: Option<String>,
    picture: Option<String>,
    weight: Weight,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEarlier {
    number: u64,
    now: Now,
    words: Option<String>,
}

/// The form of the answer, as a JSON Schema. What the parts mean, the order to the agent has to
/// say.
///
/// - `criteria`: one for each criterion, by its number.
/// - `findings`: only new ones. `criterion` is the number of the one that fails because of it.
/// - `earlier`: one for each finding that it was told about, by its number.
/// - `checked`: what it has tried, also if it found nothing.
pub fn shape() -> Value {
    let text = json!({ "type": "string" });
    let maybe_text = json!({ "type": ["string", "null"] });
    let number = json!({ "type": "integer" });
    let one_of = |words: &[&str]| json!({ "type": "string", "enum": words });
    let list = |item: Value| json!({ "type": "array", "items": item });

    let criterion = object(&json!({
        "number": number,
        "outcome": one_of(&["works", "fails", "not_tried"]),
        "words": maybe_text,
    }));
    let finding = object(&json!({
        "criterion": { "type": ["integer", "null"] },
        "words": text,
        "steps": list(text.clone()),
        "output": maybe_text,
        "picture": maybe_text,
        "weight": one_of(&["high", "low"]),
    }));
    let earlier = object(&json!({
        "number": number,
        "now": one_of(&["still_there", "gone", "unsure"]),
        "words": maybe_text,
    }));
    object(&json!({
        "criteria": list(criterion),
        "findings": list(finding),
        "earlier": list(earlier),
        "checked": list(text),
    }))
}

pub fn read_trial(_: &Value, _: &AskedTrial) -> Result<TrialAnswer, NoTrial> {
    Err(NoTrial::Form)
}
