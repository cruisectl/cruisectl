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
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::review::Said;
use super::work::FindingId;
use super::{FilePlace, Likeness, PrId, RemarkId};
pub use answer::{NoRuleSuggestions, read_suggestions, shape};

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
/// In characters, of what a linter or a test should do, and of each reason.
pub const LONGEST_WORDS: usize = 500;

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

/// Lines of the guide that can go.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideRemoval {
    pub file: String,
    /// The number of the first line, from 1. The guide can have changed since, so look for the
    /// lines before you take any out.
    pub first: usize,
    /// As they stand in the file, so clean them before you show them.
    pub lines: Vec<String>,
    /// The line of the same file that says the same.
    pub same_as: Option<(usize, String)>,
    pub why: Said,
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

impl RuleComment {
    fn counts(&self) -> bool {
        self.speaker != CommentSpeaker::Stranger && !self.is_rejected
    }
}

/// How many comments that count are new since somebody asked last.
pub fn how_many_new(comments: &[RuleComment], asked: Option<Timestamp>) -> usize {
    let is_new = |it: &&RuleComment| asked.is_none_or(|asked| it.kept > asked);
    let new = that_count(comments).into_iter().filter(is_new);
    new.count()
}

/// Each of them once, the oldest first.
fn that_count(comments: &[RuleComment]) -> Vec<&RuleComment> {
    let mut known = BTreeSet::new();
    let counting = comments.iter().filter(|it| it.counts());
    let mut counting: Vec<&RuleComment> = counting.filter(|it| known.insert(&it.from)).collect();
    counting.sort_by_key(|it| (it.at, &it.from));
    counting
}

impl<'a> RuleQuestion<'a> {
    /// `declined` is all that the user didn't want so far.
    pub fn new(
        comments: &'a [RuleComment],
        guide: &'a [GuideFile],
        declined: &'a [RuleSuggestion],
    ) -> Self {
        let mut comments = that_count(comments);
        let left_out = comments.len().saturating_sub(MOST_COMMENTS);
        comments.drain(..left_out);
        Self {
            comments,
            left_out,
            guide,
            declined,
        }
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

    /// Whether the comments could make a rule at all. Otherwise nobody has to pay for a
    /// question about them.
    pub fn has_enough(&self) -> bool {
        are_enough(self.comments.iter().map(|it| &it.from))
    }
}

/// `comments` has each of them once.
fn are_enough<'a>(comments: impl Iterator<Item = &'a CommentSource>) -> bool {
    let prs: Vec<&PrId> = comments.map(|it| &it.pr).collect();
    let different: BTreeSet<&PrId> = prs.iter().copied().collect();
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
}

impl SuggestedRule {
    /// Whether these are the same words, but for small ones, their order and their endings.
    /// Two rules that are only similar can ask for different things.
    fn is_same(&self, words: &str) -> bool {
        Likeness::of(self.words.as_str(), words).is_same()
    }

    /// Whether it is a sentence that the guide has. A linter for one is welcome.
    fn is_in(&self, guide: &[GuideFile]) -> bool {
        let is_sentence = matches!(self.way, RuleWay::Sentence { .. });
        let mut passages = guide.iter().flat_map(|file| passages(&file.text));
        is_sentence && passages.any(|passage| self.is_same(&passage))
    }

    /// Whether the user has decided about this already: nearly the same words, or mostly the
    /// same comments. Better hide one too many than ask again and again, since the user sees
    /// how many were hidden.
    fn is_again(&self, declined: &Self) -> bool {
        let words = Likeness::of(self.words.as_str(), declined.words.as_str());
        let known = self
            .comments
            .iter()
            .filter(|it| declined.comments.contains(it));
        words.is_similar() || known.count() * 2 > self.comments.len()
    }
}

impl GuideRemoval {
    /// The numbers of its lines.
    fn numbers(&self) -> Range<usize> {
        self.first..self.first + self.lines.len()
    }

    /// Whether it takes out a line of the other one, or the one because of which the other
    /// one can go.
    fn is_against(&self, other: &Self) -> bool {
        let (own, others) = (self.numbers(), other.numbers());
        let has_same_line = own.start < others.end && others.start < own.end;
        let is_other_file = self.file != other.file;
        let stays = other.same_as.as_ref().map(|(number, _)| number);
        let takes_reason = stays.is_some_and(|number| own.contains(number));
        !is_other_file && (takes_reason || has_same_line && !std::ptr::eq(self, other))
    }

    /// The lines can have moved since.
    fn is_again(&self, declined: &Self) -> bool {
        let lines = |it: &Self| -> Vec<String> {
            let lines = it.lines.iter();
            lines.map(|line| line.trim().to_owned()).collect()
        };
        self.file == declined.file && lines(self) == lines(declined)
    }
}

/// What belongs together in a text in Markdown, each in one line: an entry of a list, or lines
/// without an empty one between them.
fn passages(text: &str) -> Vec<String> {
    let mut passages: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        let begins = ["- ", "* ", "+ ", "#"]
            .iter()
            .any(|mark| line.starts_with(mark));
        // An empty line begins one too, and the next line goes on with that.
        match passages.last_mut().filter(|_| !begins) {
            Some(passage) if !line.is_empty() => passage.extend([" ", line]),
            _ => passages.push(line.into()),
        }
    }
    passages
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

/// Leaves out the lines, which come from the repo.
impl fmt::Debug for GuideRemoval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuideRemoval")
            .field("file", &self.file)
            .field("first", &self.first)
            .finish_non_exhaustive()
    }
}
