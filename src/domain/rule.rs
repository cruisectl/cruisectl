//! Which comments keep coming back, and which rule for the repo they make.
//!
//! An AI looks for the pattern, and nobody takes its word for it. It names comments and lines
//! by their numbers, and what it names has to be there. How often something has to come back
//! is counted here. What is left is a suggestion: only the user makes a rule of it.
//!
//! A rule steers every agent that works in the repo later. So only comments count that come
//! from somebody who may change the repo, or from an AI that reviews for the user. In a public
//! repo, everybody else could plant one.

mod answer;
mod guide;
mod kept;
mod known;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::pr_text::without_secrets;
use super::review::Said;
use super::work::FindingId;
use super::{FilePlace, Likeness, PrId, RemarkId};
use crate::clean::clean_draft;
pub use answer::{NoRuleSuggestions, read_suggestions};
pub use kept::{
    CommentHand, CommentHands, CommentedPr, KeptComment, comments_to_keep, finding_to_keep,
};
pub use known::{RepoRules, RuleAnswer, RuleGaps, RulesPage};

/// A pattern has to come from at least so many comments.
pub const LEAST_COMMENTS: usize = 3;
/// The same reviewer often says the same thing several times in one pull request.
pub const LEAST_PRS: usize = 2;
/// An AI gets no more comments at once. The newest ones say best what matters today.
pub const MOST_COMMENTS: usize = 200;
/// Of one answer, rules and removals each. The others are only counted.
pub const MOST_SUGGESTIONS: usize = 5;
/// In characters. A guide with long rules is one that nobody reads.
pub const LONGEST_SENTENCE: usize = 200;
/// In characters, of what a linter or a test should do. [`Likeness`] compares no more.
pub const LONGEST_TASK: usize = 250;
/// In characters, of each reason.
pub const LONGEST_WORDS: usize = 500;
/// In characters. The user has to read what goes.
pub const LONGEST_ENTRY: usize = 2_000;

/// A comment about code of the repo.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleComment {
    pub from: CommentSource,
    pub speaker: CommentSpeaker,
    pub words: Said,
    pub place: Option<FilePlace>,
    /// When it was written.
    pub at: Timestamp,
    /// When cruisectl kept it. An old one can be read late, and is still a new one here.
    pub kept: Timestamp,
    /// Whether the user or an agent has said that it isn't right.
    pub is_rejected: bool,
}

/// Which comment it is. A finding belongs to the pull request of its work.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CommentSource {
    pub pr: PrId,
    pub id: CommentSourceId,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CommentSourceId {
    Remark(RemarkId),
    /// Our own reviewer's.
    Finding(FindingId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentSpeaker {
    /// Somebody who may change the repo.
    Colleague,
    /// Our own reviewer, or a bot that the user trusts.
    Reviewer,
    /// Anybody else, also if nobody could find out who it is.
    Stranger,
}

/// One file of what the repo tells everybody who works in it, such as `AGENTS.md`.
#[derive(Clone, PartialEq, Eq)]
pub struct GuideFile {
    pub name: String,
    pub text: String,
}

/// What an AI is asked about. Its answer only makes sense together with this.
pub struct RuleQuestion<'a> {
    comments: Vec<&'a RuleComment>,
    /// Those that would have counted too.
    left_out: usize,
    guide: &'a [GuideFile],
    /// Files of the guide that couldn't be read.
    missing: usize,
    declined: &'a [RuleSuggestion],
}

/// Something for the user to decide about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleSuggestion {
    Rule(SuggestedRule),
    Removal(GuideRemoval),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedRule {
    pub way: RuleWay,
    /// The rule itself, or what the linter or the test should do.
    pub words: Said,
    /// The comments that it comes from, in the order of the question.
    pub comments: Vec<CommentSource>,
}

/// Who watches over a rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleWay {
    Linter,
    Test,
    /// A sentence in the guide, for people and agents to read.
    Sentence {
        /// Why no linter and no test can do it, as the AI says.
        why: Said,
    },
}

/// An entry of the guide that can go.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideRemoval {
    pub file: String,
    /// The guide can have changed since, so look for it before you take it out.
    pub entry: GuideEntry,
    /// The entry of the same file that says the same, as the AI claims. Nothing checks that, so
    /// show both.
    pub same_as: Option<GuideEntry>,
    pub why: Said,
}

/// A whole entry of a list or a paragraph, with all that belongs to it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideEntry {
    /// The number of its first line, from 1.
    pub first: usize,
    /// As they stand in the file, so clean them before you show them.
    pub lines: Vec<String>,
}

/// What an answer is good for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSuggestions {
    /// In the order of the answer.
    pub good: Vec<RuleSuggestion>,
    /// How many others there were. Show them, or the user wonders what they have paid for.
    pub dropped: BTreeMap<WhyRuleDropped, usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WhyRuleDropped {
    /// It names a comment or a line that isn't there.
    MadeUp,
    /// It takes out a heading, a part of an entry, or more than one entry.
    NoWholeEntry,
    /// It comes from too few comments or pull requests.
    TooFew,
    /// The guide has this sentence already.
    InGuide,
    /// The user didn't want it.
    Declined,
    /// The same answer has it twice, or the two contradict each other.
    Twice,
    /// It says too little or too much, or no reason.
    Unclear,
    TooMany,
}

/// A part of the guide as the AI gets it. What it copies is compared with this.
pub(crate) fn as_sent(text: &str) -> String {
    // What nobody sees could stand in a secret, so it goes first.
    without_secrets(&clean_draft(text))
}

impl RuleComment {
    fn counts(&self) -> bool {
        self.speaker != CommentSpeaker::Stranger && !self.is_rejected
    }
}

/// How many comments are new since somebody asked last, of those that a question now would be
/// about.
pub fn how_many_new(comments: &[RuleComment], asked: Option<Timestamp>) -> usize {
    let is_new = |it: &&RuleComment| asked.is_none_or(|asked| it.kept > asked);
    let new = newest(comments).0.into_iter().filter(is_new);
    new.count()
}

/// Those that count, each of them once and the oldest first, and how many more there are.
fn newest(comments: &[RuleComment]) -> (Vec<&RuleComment>, usize) {
    // One can be there twice. The stricter copy decides, since a rule steers agents.
    let others = comments.iter().filter(|it| !it.counts());
    let mut known: BTreeSet<_> = others.map(|it| it.from.key()).collect();
    let all = comments.iter();
    let mut newest: Vec<&RuleComment> = all.filter(|it| known.insert(it.from.key())).collect();
    newest.sort_by_key(|it| (it.at, &it.from));
    let left_out = newest.len().saturating_sub(MOST_COMMENTS);
    newest.drain(..left_out);
    (newest, left_out)
}

impl CommentSource {
    /// GitHub doesn't tell `shop/pay` from `Shop/Pay`.
    fn key(&self) -> (String, u32, &CommentSourceId) {
        (self.pr.repo.to_lowercase(), self.pr.number, &self.id)
    }
}

impl<'a> RuleQuestion<'a> {
    /// `declined` is all that the user didn't want so far, the newest last.
    pub fn new(
        comments: &'a [RuleComment],
        guide: &'a [GuideFile],
        declined: &'a [RuleSuggestion],
    ) -> Self {
        let (comments, left_out) = newest(comments);
        Self {
            comments,
            left_out,
            guide,
            missing: 0,
            declined,
        }
    }

    /// The guide has so many more files, which nobody could read.
    #[must_use]
    pub fn without_files(self, missing: usize) -> Self {
        Self { missing, ..self }
    }

    pub fn missing_files(&self) -> usize {
        self.missing
    }

    /// With their numbers.
    pub fn comments(&self) -> impl Iterator<Item = (usize, &'a RuleComment)> {
        (1..).zip(self.comments.iter().copied())
    }

    /// How many more there are that the AI doesn't get.
    pub fn left_out(&self) -> usize {
        self.left_out
    }

    pub fn guide(&self) -> &'a [GuideFile] {
        self.guide
    }

    pub fn declined(&self) -> &'a [RuleSuggestion] {
        self.declined
    }

    /// Whether the comments could make a rule at all. Otherwise nobody has to pay for a
    /// question about them.
    pub fn has_enough(&self) -> bool {
        are_enough(self.comments.iter().map(|it| &it.from))
    }
}

/// `comments` has each of them once.
fn are_enough<'a>(comments: impl Iterator<Item = &'a CommentSource>) -> bool {
    let prs = comments.map(|it| (it.pr.repo.to_lowercase(), it.pr.number));
    let prs: Vec<_> = prs.collect();
    let different: BTreeSet<_> = prs.iter().collect();
    prs.len() >= LEAST_COMMENTS && different.len() >= LEAST_PRS
}

impl RuleSuggestion {
    fn rule(&self) -> Option<&SuggestedRule> {
        match self {
            Self::Rule(rule) => Some(rule),
            Self::Removal(_) => None,
        }
    }

    fn removal(&self) -> Option<&GuideRemoval> {
        match self {
            Self::Removal(removal) => Some(removal),
            Self::Rule(_) => None,
        }
    }

    /// Whether the user has decided about this already.
    fn is_again(&self, declined: &Self) -> bool {
        match (self, declined) {
            (Self::Rule(it), Self::Rule(old)) => it.is_again(old),
            (Self::Removal(it), Self::Removal(old)) => it.is_again(old),
            (Self::Rule(_), Self::Removal(_)) | (Self::Removal(_), Self::Rule(_)) => false,
        }
    }
}

impl RuleSuggestions {
    /// Takes out what the user has decided about since the AI was asked.
    pub fn drop_declined(&mut self, declined: &[RuleSuggestion]) {
        let before = self.good.len();
        self.good
            .retain(|it| !declined.iter().any(|old| it.is_again(old)));
        let gone = before - self.good.len();
        if gone > 0 {
            *self.dropped.entry(WhyRuleDropped::Declined).or_default() += gone;
        }
    }
}

impl SuggestedRule {
    /// Whether these are the same words, but for small ones, their order and their endings.
    /// Two rules that are only similar can ask for different things.
    fn is_same(&self, words: &str) -> bool {
        Likeness::of(self.words.as_str(), words).is_same()
    }

    /// Whether it is a sentence that the guide has. A linter for one is welcome. In another
    /// order, the same words can ask for the opposite, and that has to be seen.
    fn is_in(&self, guide: &[GuideFile]) -> bool {
        let is_sentence = matches!(self.way, RuleWay::Sentence { .. });
        let mut passages = guide.iter().flat_map(|file| guide::passages(&file.text));
        let is_known = |words: &str| Likeness::of(self.words.as_str(), words).is_same_in_order();
        is_sentence && passages.any(|passage| is_known(&passage.words))
    }

    /// Whether the user has decided about this already: the same words, similar ones that a
    /// comment has led to before, or mostly the same comments. Similar words alone say little,
    /// since rules begin alike.
    fn is_again(&self, declined: &Self) -> bool {
        let words = Likeness::of(self.words.as_str(), declined.words.as_str());
        let old: Vec<_> = declined.comments.iter().map(CommentSource::key).collect();
        let known = self.comments.iter().filter(|it| old.contains(&it.key()));
        let known = known.count();
        words.is_same() || words.is_similar() && known > 0 || known * 2 > self.comments.len()
    }
}

impl GuideRemoval {
    /// Whether the other one can't go if this one does: it has a line of it, takes away the
    /// reason for it, or says the same.
    fn is_against(&self, other: &Self) -> bool {
        let own = self.entry.numbers();
        let has_line_of = |entry: &GuideEntry| {
            let others = entry.numbers();
            own.start < others.end && others.start < own.end
        };
        let is_same = || has_line_of(&other.entry) || self.entry.words() == other.entry.words();
        let takes_reason = other.same_as.as_ref().is_some_and(has_line_of);
        self.file == other.file && (takes_reason || !std::ptr::eq(self, other) && is_same())
    }

    /// Whether it has all lines of the declined one. They can have moved since.
    fn is_again(&self, declined: &Self) -> bool {
        let lines = |it: &Self| -> Vec<String> {
            let lines = it.entry.lines.iter().map(|line| line.trim());
            let lines = lines.filter(|line| !line.is_empty());
            lines.map(String::from).collect()
        };
        let (own, old) = (lines(self), lines(declined));
        let mut parts = own.windows(old.len().max(1));
        self.file == declined.file && parts.any(|part| part == old)
    }
}

/// Leaves out the path, because it can come from an agent.
impl fmt::Debug for RuleComment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuleComment")
            .field("from", &self.from)
            .field("speaker", &self.speaker)
            .field("is_rejected", &self.is_rejected)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for GuideFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuideFile")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for GuideRemoval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuideRemoval")
            .field("file", &self.file)
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

/// Leaves out the lines, which come from the repo.
impl fmt::Debug for GuideEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuideEntry")
            .field("first", &self.first)
            .finish_non_exhaustive()
    }
}
