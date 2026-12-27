//! Reads what the AI suggests.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value, json};

use super::guide::{entry_at, entry_of, in_one_line, says_something, without_empty};
use super::{
    CommentSource, GuideRemoval, LONGEST_ENTRY, LONGEST_SENTENCE, LONGEST_TASK, LONGEST_WORDS,
    MOST_SUGGESTIONS, RuleQuestion, RuleSuggestion, RuleSuggestions, RuleWay, SuggestedRule,
    WhyRuleDropped, are_enough,
};
use crate::domain::review::Said;

/// The answer has another form than the one that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the AI gave no answer in the form that it was asked for")]
pub struct NoRuleSuggestions;

/// The form of an answer, as a JSON Schema. What the parts mean, the question has to say.
///
/// In a rule:
/// - `way`: who can watch over it, the first of `linter`, `test` and `sentence` that can.
/// - `words`: the rule, or what the linter or the test should do.
/// - `why`: why no linter and no test can do it. Only a `sentence` needs it.
/// - `comments`: the numbers of the comments that it comes from.
///
/// In a removal:
/// - `file`, `first` and `last`: the lines of the guide that can go.
/// - `text`: these lines word for word, so that a wrong number is noticed.
/// - `same_as`: the line of the same file that says the same, or `null` if they are outdated.
/// - `why`: why they can go.
pub fn shape() -> Value {
    let object = |parts: Value| {
        let names: Vec<&String> = parts
            .as_object()
            .into_iter()
            .flat_map(|it| it.keys())
            .collect();
        json!({
            "type": "object",
            "required": names,
            "properties": parts,
            "additionalProperties": false,
        })
    };
    let list = |of: Value| json!({ "type": "array", "items": of });
    let number = || json!({ "type": "integer" });
    let text = || json!({ "type": "string" });
    let rule = object(json!({
        "way": { "type": "string", "enum": ["linter", "test", "sentence"] },
        "words": text(),
        "why": { "type": ["string", "null"] },
        "comments": list(number()),
    }));
    let removal = object(json!({
        "file": text(),
        "first": number(),
        "last": number(),
        "text": text(),
        "same_as": { "type": ["integer", "null"] },
        "why": text(),
    }));
    object(json!({ "rules": list(rule), "removals": list(removal) }))
}

/// What of an answer holds. `asked` has to be what the AI got, since another list has other
/// numbers.
pub fn read_suggestions(
    answer: &Value,
    asked: &RuleQuestion<'_>,
) -> Result<RuleSuggestions, NoRuleSuggestions> {
    let parts = answer.as_object().filter(|parts| parts.len() == 2);
    let list = |name: &str| {
        parts
            .and_then(|parts| parts.get(name))
            .ok_or(NoRuleSuggestions)
    };
    let rules: Vec<RawRule> = entries(list("rules")?)?;
    let removals: Vec<RawRemoval> = entries(list("removals")?)?;

    let mut good: Vec<SuggestedRule> = Vec::new();
    let mut dropped = BTreeMap::new();
    let mut drop = |why| *dropped.entry(why).or_default() += 1;
    for raw in &rules {
        match raw.read(asked, &good) {
            Ok(_) if good.len() == MOST_SUGGESTIONS => drop(WhyRuleDropped::TooMany),
            Ok(rule) => good.push(rule),
            Err(why) => drop(why),
        }
    }
    let mut going: Vec<GuideRemoval> = Vec::new();
    for raw in &removals {
        match raw.read(asked, &going) {
            Ok(_) if going.len() == MOST_SUGGESTIONS => drop(WhyRuleDropped::TooMany),
            Ok(removal) => going.push(removal),
            Err(why) => drop(why),
        }
    }
    let good = good.into_iter().map(RuleSuggestion::Rule);
    let good = good.chain(going.into_iter().map(RuleSuggestion::Removal));
    Ok(RuleSuggestions {
        good: good.collect(),
        dropped,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    way: RawWay,
    words: String,
    why: Option<String>,
    comments: Vec<RawNumber>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawWay {
    Linter,
    Test,
    Sentence,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRemoval {
    file: String,
    first: RawNumber,
    last: RawNumber,
    text: String,
    same_as: Option<RawNumber>,
    why: String,
}

/// `None` if nothing can have this number, such as -1. That only speaks against the suggestion
/// that names it.
#[derive(Clone, Copy)]
struct RawNumber(Option<usize>);

impl<'de> Deserialize<'de> for RawNumber {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = Number::deserialize(deserializer)?.to_string();
        // For JSON, this is the same number.
        let whole = number.strip_suffix(".0").unwrap_or(&number);
        Ok(Self(whole.parse().ok().filter(|number| *number > 0)))
    }
}

impl RawNumber {
    /// Its place, from 0.
    fn index(self) -> Result<usize, WhyRuleDropped> {
        let index = self.0.map(|number| number - 1);
        index.ok_or(WhyRuleDropped::MadeUp)
    }
}

/// The entries, if each of them is an object. A list would be read as its parts in their order.
fn entries<T: DeserializeOwned>(list: &Value) -> Result<Vec<T>, NoRuleSuggestions> {
    let is_list = list
        .as_array()
        .is_some_and(|all| all.iter().all(Value::is_object));
    let read = is_list.then(|| Vec::deserialize(list).ok());
    read.flatten().ok_or(NoRuleSuggestions)
}

impl RawRule {
    /// `others` are those of the same answer that hold.
    fn read(
        &self,
        asked: &RuleQuestion<'_>,
        others: &[SuggestedRule],
    ) -> Result<SuggestedRule, WhyRuleDropped> {
        let comments = self.sources(asked)?;
        if !are_enough(comments.iter()) {
            return Err(WhyRuleDropped::TooFew);
        }
        let longest = match self.way {
            RawWay::Sentence => LONGEST_SENTENCE,
            RawWay::Linter | RawWay::Test => LONGEST_TASK,
        };
        let words = said(&self.words, longest)?;
        let way = match self.way {
            RawWay::Linter => RuleWay::Linter,
            RawWay::Test => RuleWay::Test,
            RawWay::Sentence => RuleWay::Sentence {
                why: said(self.why.as_deref().unwrap_or_default(), LONGEST_WORDS)?,
            },
        };
        let rule = SuggestedRule {
            way,
            words,
            comments,
        };
        let mut declined = asked.declined.iter().filter_map(RuleSuggestion::rule);
        if rule.is_in(asked.guide) {
            Err(WhyRuleDropped::InGuide)
        } else if declined.any(|old| rule.is_again(old)) {
            Err(WhyRuleDropped::Declined)
        } else if others
            .iter()
            .any(|other| rule.is_same(other.words.as_str()))
        {
            Err(WhyRuleDropped::Twice)
        } else {
            Ok(rule)
        }
    }

    /// Each comment once.
    fn sources(&self, asked: &RuleQuestion<'_>) -> Result<Vec<CommentSource>, WhyRuleDropped> {
        let places = self.comments.iter().map(|number| number.index());
        let places: BTreeSet<usize> = places.collect::<Result<_, _>>()?;
        let source = |place: usize| Some(asked.comments.get(place)?.from.clone());
        let sources: Option<Vec<CommentSource>> = places.into_iter().map(source).collect();
        sources.ok_or(WhyRuleDropped::MadeUp)
    }
}

/// Whole or not at all: what is cut can say something else.
fn said(text: &str, longest: usize) -> Result<Said, WhyRuleDropped> {
    let is_whole = |said: &Said| said.as_str().chars().count() <= longest;
    let said = Said::of(text).filter(is_whole);
    said.ok_or(WhyRuleDropped::Unclear)
}

impl RawRemoval {
    /// `others` are those of the same answer that hold.
    fn read(
        &self,
        asked: &RuleQuestion<'_>,
        others: &[GuideRemoval],
    ) -> Result<GuideRemoval, WhyRuleDropped> {
        let mut files = asked.guide.iter();
        let file = files.find(|file| file.name == self.file);
        let guide = file.ok_or(WhyRuleDropped::MadeUp)?.text.as_str();
        let all: Vec<&str> = guide.lines().collect();
        let lines = self.first.index()?..self.last.index()? + 1;
        let named = all.get(lines.clone()).ok_or(WhyRuleDropped::MadeUp)?;
        let text = in_one_line(named.iter().copied());
        if !says_something(&text) || text != in_one_line([self.text.as_str()]) {
            return Err(WhyRuleDropped::MadeUp);
        }
        let entry = entry_of(guide, without_empty(guide, lines));
        let entry = entry.ok_or(WhyRuleDropped::NoWholeEntry)?;
        if text.chars().count() > LONGEST_ENTRY {
            return Err(WhyRuleDropped::Unclear);
        }
        let same_as = match self.same_as {
            Some(number) => {
                let same = entry_at(guide, number.index()?);
                Some(same.ok_or(WhyRuleDropped::MadeUp)?)
            }
            None => None,
        };
        let removal = GuideRemoval {
            file: self.file.clone(),
            entry,
            same_as,
            why: said(&self.why, LONGEST_WORDS)?,
        };
        let declined = asked.declined.iter();
        let is_against =
            |other: &GuideRemoval| removal.is_against(other) || other.is_against(&removal);
        if declined
            .filter_map(RuleSuggestion::removal)
            .any(|old| removal.is_again(old))
        {
            Err(WhyRuleDropped::Declined)
        } else if removal.is_against(&removal) || others.iter().any(is_against) {
            Err(WhyRuleDropped::Twice)
        } else {
            Ok(removal)
        }
    }
}
