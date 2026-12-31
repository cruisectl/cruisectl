//! What an agent says that has started the app and tried it.
//!
//! Like a review, its answer comes from an AI, and here the app itself can tell it what to say
//! too. So [`read_trial`] takes nothing but what was asked for. An answer without a word about a
//! criterion or about what the agent did is no trial, and a finding that nobody could repeat
//! makes the whole answer none: it is asked for once more. That it couldn't try something is an
//! answer: see [`TrialAnswer::is_all_untried`].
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

impl TrialAnswer {
    /// Whether the agent couldn't try any of the criteria. It is a trial all the same, since a
    /// story can have none that an app shows. So whoever tells the user what was tried has to
    /// say this, or it looks like a good one.
    pub fn is_all_untried(&self) -> bool {
        none_was_tried(self.criteria.iter().map(|one| one.outcome))
    }

    /// Whether it has seen each criterion work, and nothing speaks against the change.
    pub fn is_all_well(&self) -> bool {
        let works = |one: &TriedCriterion| one.outcome == TrialOutcome::Works;
        let stands = |one: &TrialFinding| one.finding.stands();
        self.criteria.iter().all(works) && !self.findings.iter().any(stands)
    }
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
    #[error("the agent says that an earlier finding is gone, but it didn't try its criterion")]
    GoneUntried,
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

/// What the answer says, together with what was known before.
///
/// A finding counts more than a criterion that is said to work, and than an earlier finding that
/// is said to be gone. None is gone if nobody tried its criterion: whoever says both is asked
/// again, since the finding would be settled by a guess.
pub fn read_trial(answer: &Value, asked: &AskedTrial) -> Result<TrialAnswer, NoTrial> {
    if !has_objects(answer) {
        return Err(NoTrial::Form);
    }
    let raw = RawTrial::deserialize(answer).map_err(|_| NoTrial::Form)?;
    let checked: Vec<Said> = raw.checked.iter().filter_map(|it| Said::of(it)).collect();
    if checked.is_empty() {
        return Err(NoTrial::NothingTried);
    }
    let ids = CriterionId::of_all(asked.criteria);
    let mut criteria = criteria(&raw.criteria, &ids)?;
    let words = words(&raw.earlier, asked.earlier.len())?;
    let earlier = asked.earlier.iter().map(|old| old.finding.clone());
    let earlier: Vec<AiFinding> = earlier.collect();
    let now: Vec<Now> = words.iter().map(|word| word.now).collect();

    // By their ID, so that one that is there twice counts once.
    let mut shown: BTreeMap<FindingId, TrialFinding> = BTreeMap::new();
    let mut new: Vec<AiFinding> = Vec::new();
    for raw in &raw.findings {
        let one = finding(raw, &ids, asked.commit)?;
        let id = &one.finding.id;
        if let Some(before) = new.iter_mut().find(|before| before.id == *id) {
            before.weight = before.weight.max(one.finding.weight);
            // The writer has to see why it matters.
            if let Some(kept) = shown.get_mut(id)
                && shows(&one) > shows(kept)
            {
                *kept = one;
            }
            continue;
        }
        new.push(one.finding.clone());
        shown.insert(id.clone(), one);
    }

    // The others don't matter: what is shown again is there, whatever the agent says beside it.
    let unseen = |old: &AiFinding| !shown.contains_key(&old.id);
    let mut said = earlier.iter().zip(&now);
    if said.any(|(old, now)| {
        *now == Now::Gone && old.stands() && unseen(old) && is_untried(old, &criteria)
    }) {
        return Err(NoTrial::GoneUntried);
    }
    // What the user has said is about that finding alone, so the agent has to see it again.
    let left = earlier.iter().zip(&now);
    let left = left.filter(|(old, now)| **now == Now::StillThere || !unseen(old));
    let left: Vec<CriterionId> = left.filter_map(|(old, _)| old.criterion.clone()).collect();

    let (known, mut new) = seen_again(&earlier, words, new, asked.commit);
    for one in &mut criteria {
        let is_against =
            |it: &&AiFinding| it.stands() && it.criterion.as_ref() == Some(&one.criterion);
        if known.iter().chain(&new).any(|it| is_against(&it)) {
            one.outcome = TrialOutcome::Fails;
        } else if one.outcome == TrialOutcome::Fails && !left.contains(&one.criterion) {
            return Err(NoTrial::NoSteps);
        }
    }

    new.sort_by_key(|one| std::cmp::Reverse((one.weight, one.criterion.is_some())));
    let cut = new.split_off(new.len().min(MOST_FINDINGS));
    let count = |weight| cut.iter().filter(|it| it.weight == weight).count();
    let left_out = TrialLeftOut {
        high: count(Weight::High),
        low: count(Weight::Low),
        checked: checked.len().saturating_sub(MOST_CHECKED),
    };
    let known = known.into_iter().zip(asked.earlier).map(|(finding, old)| {
        // How it was seen last is the better way to see it.
        let how = shown.get(&finding.id).unwrap_or(old).clone();
        TrialFinding { finding, ..how }
    });
    let new = new.into_iter().filter_map(|finding| {
        let how = shown.get(&finding.id)?.clone();
        Some(TrialFinding { finding, ..how })
    });
    Ok(TrialAnswer {
        commit: asked.commit.clone(),
        findings: known.chain(new).collect(),
        criteria,
        checked: checked.into_iter().take(MOST_CHECKED).collect(),
        left_out,
    })
}

/// Whether nobody has looked at the criterion that isn't met because of it.
fn is_untried(finding: &AiFinding, criteria: &[TriedCriterion]) -> bool {
    let its = criteria.iter();
    let its = its.filter(|one| finding.criterion.as_ref() == Some(&one.criterion));
    // The story can have lost it since.
    none_was_tried(its.map(|one| one.outcome))
}

/// Whether there are some, and nobody could try any of them.
pub(super) fn none_was_tried(outcomes: impl Iterator<Item = TrialOutcome>) -> bool {
    let mut outcomes = outcomes.peekable();
    outcomes.peek().is_some() && outcomes.all(|one| one == TrialOutcome::NotTried)
}

/// Which of two that say the same is the better one to keep.
fn shows(one: &TrialFinding) -> impl Ord + use<> {
    let evidence = (one.output.is_some(), one.picture.is_some());
    (one.finding.weight, evidence)
}

/// Whether there is an object wherever one belongs. A list would be read as its parts in their
/// order.
fn has_objects(answer: &Value) -> bool {
    let is_list_of_objects = |name: &str| {
        let mut entries = answer[name].as_array().into_iter().flatten();
        entries.all(Value::is_object)
    };
    answer.is_object()
        && ["criteria", "findings", "earlier"]
            .into_iter()
            .all(is_list_of_objects)
}

/// The place in a list for this number, which counts from 1.
fn place<T>(all: &mut [Option<T>], number: u64) -> Option<&mut Option<T>> {
    all.get_mut(usize::try_from(number).ok()?.checked_sub(1)?)
}

/// Which one of two answers about the same thing is meant, nobody knows.
fn fill<T>(place: &mut Option<T>, answer: T) -> Result<(), NoTrial> {
    match place.replace(answer) {
        Some(_) => Err(NoTrial::AnsweredTwice),
        None => Ok(()),
    }
}

fn criteria(raw: &[RawTried], ids: &[CriterionId]) -> Result<Vec<TriedCriterion>, NoTrial> {
    let mut all: Vec<Option<(TrialOutcome, Option<Said>)>> = vec![None; ids.len()];
    for raw in raw {
        let words = raw.words.as_deref().and_then(Said::of);
        if raw.outcome == TrialOutcome::NotTried && words.is_none() {
            return Err(NoTrial::NoReason);
        }
        let place = place(&mut all, raw.number).ok_or(NoTrial::UnknownCriterion)?;
        fill(place, (raw.outcome, words))?;
    }
    let with_id = |(answer, id): (Option<_>, &CriterionId)| {
        let (outcome, words) = answer?;
        let criterion = id.clone();
        Some(TriedCriterion {
            criterion,
            outcome,
            words,
        })
    };
    let all: Option<Vec<_>> = all.into_iter().zip(ids).map(with_id).collect();
    all.ok_or(NoTrial::CriterionLeftOut)
}

/// One word for each earlier finding. No word leaves it as it is.
fn words(raw: &[RawEarlier], count: usize) -> Result<Vec<Word>, NoTrial> {
    let mut words: Vec<Option<Word>> = vec![None; count];
    for raw in raw {
        let more = raw.words.as_deref().and_then(Said::of);
        let place = place(&mut words, raw.number).ok_or(NoTrial::UnknownFinding)?;
        fill(place, Word::without_line(raw.now, more))?;
    }
    Ok(words.into_iter().map(Option::unwrap_or_default).collect())
}

fn finding(
    raw: &RawTrialFinding,
    ids: &[CriterionId],
    commit: &Sha,
) -> Result<TrialFinding, NoTrial> {
    let words = Said::of(&raw.words).ok_or(NoTrial::NoWords)?;
    let steps: Vec<Said> = raw.steps.iter().filter_map(|step| Said::of(step)).collect();
    if steps.is_empty() {
        return Err(NoTrial::NoSteps);
    }
    if steps.len() > MOST_STEPS {
        return Err(NoTrial::TooManySteps);
    }
    let criterion = match raw.criterion {
        Some(number) => {
            let index = usize::try_from(number)
                .ok()
                .and_then(|it| it.checked_sub(1));
            let id = index.and_then(|index| ids.get(index));
            Some(id.ok_or(NoTrial::UnknownCriterion)?.clone())
        }
        None => None,
    };
    let weight = if criterion.is_some() {
        Weight::High
    } else {
        raw.weight
    };
    let finding = AiFinding {
        id: id_of(criterion.as_ref(), &raw.words),
        about: About::Code,
        criterion,
        place: None,
        words,
        weight,
        state: FindingState::Open,
        decision: None,
        seen: commit.clone(),
        more: None,
    };
    Ok(TrialFinding {
        finding,
        steps,
        output: raw.output.as_deref().and_then(Said::of),
        picture: raw.picture.as_deref().and_then(picture),
    })
}

/// Of all that the agent wrote, also what is cut later. The steps don't belong to it, since
/// there can be more than one way to see the same thing.
fn id_of(criterion: Option<&CriterionId>, words: &str) -> FindingId {
    let words = Said::whole(words);
    let criterion = criterion.map_or("", |id| id.0.as_str());
    FindingId::of_trial(&hash(&["trial", criterion, &words]))
}

/// Only a plain name, so that it can't lead out of the folder for the pictures.
fn picture(name: &str) -> Option<String> {
    let is_plain = |sign: char| sign.is_ascii_alphanumeric() || "-_.".contains(sign);
    let is_name = !name.is_empty() && !name.starts_with(['.', '-']) && name.chars().all(is_plain);
    (is_name && name.len() <= LONGEST_PICTURE).then(|| name.to_owned())
}
