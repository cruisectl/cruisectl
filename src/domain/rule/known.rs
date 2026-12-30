//! What is known about the rules of a repo: what an AI has suggested, and what the user didn't
//! want.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{CommentSource, KeptComment, RuleSuggestion, RuleSuggestions};

/// The oldest ones go first. An AI hears of fewer, but none of these comes back.
const MOST_DECLINED: usize = 500;

/// About one repo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRules {
    /// `None` if nobody has asked an AI yet.
    pub answer: Option<RuleAnswer>,
    /// What the user doesn't want, the newest last. Those of the answer stay in it too.
    pub declined: Vec<RuleSuggestion>,
    /// When the comments were read that an AI got last without being asked. That can cost usage,
    /// also if it fails, so the same comments aren't enough for another time.
    #[serde(default)]
    pub tried: Option<Timestamp>,
    /// When cruisectl last began to look without being asked, also if no AI got anything.
    #[serde(default)]
    pub looked: Option<Timestamp>,
}

/// The newest answer of an AI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleAnswer {
    /// The name of the program.
    pub by: String,
    /// When the comments were read. All that cruisectl keeps later is new.
    pub at: Timestamp,
    pub said: RuleSuggestions,
    pub gaps: RuleGaps,
}

/// What the AI didn't get. Show it: it can suggest what a file says that it hasn't read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleGaps {
    /// The files of the guide that it didn't get as a whole.
    pub files: Vec<String>,
    /// How many older comments there are.
    pub older: usize,
    /// How many comments are left out because nobody could find out whether these people may
    /// change the repo.
    pub unknown: usize,
    /// How many are left out because nobody knows which stories their pull requests name. The
    /// settings for one of them can forbid it.
    pub unnamed: usize,
    /// What cruisectl knew and can't read any more, for the user.
    pub unread: Vec<String>,
}

/// All of it as the user sees it. The lines of a [`GuideRemoval`](super::GuideRemoval) stand
/// there as in the file, so clean them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesPage {
    pub rules: RepoRules,
    /// Why nobody can read the rules, for the user. Then `rules` is empty and says nothing.
    pub unread: Option<String>,
    /// Those that the suggestions come from, as far as cruisectl still has them.
    pub comments: Vec<KeptComment>,
    /// How many comments cruisectl has kept since somebody looked last. Some may not count,
    /// since only GitHub knows who may change the repo.
    pub new_comments: usize,
    /// How many comments don't count as long as nobody knows what their pull requests name.
    pub unnamed: usize,
    /// Why the last look that nobody asked for came to nothing. An AI can have got the
    /// comments, or there were too few.
    pub hindered: Option<String>,
    /// Which of the comments can't be read any more, for the user.
    pub problems: Vec<String>,
    /// Where the pull requests are, such as `https://github.com`. `None` if that isn't known.
    pub site: Option<String>,
}

impl RepoRules {
    /// What was kept until then is no reason to ask again.
    pub fn asked_last(&self) -> Option<Timestamp> {
        let answer = self.answer.as_ref().map(|answer| answer.at);
        answer.max(self.tried)
    }

    /// What the user can still decide about, in the order of the answer.
    pub fn open(&self) -> impl Iterator<Item = &RuleSuggestion> {
        let all = self.answer.iter().flat_map(|answer| &answer.said.good);
        all.filter(|it| !self.declined.contains(it))
    }

    /// Returns `false` if the newest answer doesn't have it. Then the user has seen an older
    /// one.
    #[must_use]
    pub fn decline(&mut self, unwanted: &RuleSuggestion) -> bool {
        let answer = self.answer.as_ref();
        if !answer.is_some_and(|answer| answer.said.good.contains(unwanted)) {
            return false;
        }
        self.declined.retain(|it| it != unwanted);
        self.declined.push(unwanted.clone());
        let old = self.declined.len().saturating_sub(MOST_DECLINED);
        self.declined.drain(..old);
        true
    }

    /// It can be suggested again.
    pub fn take_back(&mut self, declined: &RuleSuggestion) {
        self.declined.retain(|it| it != declined);
    }

    /// The comments that something here comes from.
    pub fn sources(&self) -> impl Iterator<Item = &CommentSource> {
        let good = self.answer.iter().flat_map(|answer| &answer.said.good);
        let rules = good.chain(&self.declined).filter_map(RuleSuggestion::rule);
        rules.flat_map(|rule| &rule.comments)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{RuleWay, SuggestedRule};
    use super::*;
    use crate::domain::review::Said;
    use crate::domain::samples::at;

    fn rule(words: &str) -> RuleSuggestion {
        RuleSuggestion::Rule(SuggestedRule {
            way: RuleWay::Linter,
            words: Said::of(words).expect("words"),
            comments: Vec::new(),
        })
    }

    fn rules(good: &[&str]) -> RepoRules {
        RepoRules {
            answer: Some(RuleAnswer {
                by: "Claude Code".into(),
                at: at(5),
                said: RuleSuggestions {
                    good: good.iter().map(|words| rule(words)).collect(),
                    ..RuleSuggestions::default()
                },
                gaps: RuleGaps::default(),
            }),
            declined: Vec::new(),
            tried: None,
            looked: None,
        }
    }

    fn open(rules: &RepoRules) -> Vec<&RuleSuggestion> {
        rules.open().collect()
    }

    #[test]
    fn a_declined_one_comes_back_in_its_place() {
        let mut rules = rules(&["Read no clock.", "Use no loops.", "Name the unit."]);
        let unwanted = rule("Use no loops.");

        assert!(rules.decline(&unwanted));
        assert!(rules.decline(&unwanted), "twice is no mistake");
        assert_eq!(rules.declined, std::slice::from_ref(&unwanted));
        assert_eq!(
            open(&rules),
            [&rule("Read no clock."), &rule("Name the unit.")]
        );

        rules.take_back(&unwanted);
        assert_eq!(rules.declined, []);
        assert_eq!(open(&rules)[1], &unwanted);
    }

    #[test]
    fn what_the_newest_answer_does_not_have_is_not_declined() {
        let mut rules = rules(&["Read no clock."]);
        assert!(!rules.decline(&rule("Use no loops.")));
        assert_eq!(rules.declined, []);
        assert!(!RepoRules::default().decline(&rule("Read no clock.")));
    }

    #[test]
    fn the_oldest_ones_that_nobody_wanted_go_first() {
        let words: Vec<String> = (0..=MOST_DECLINED).map(|it| format!("Rule {it}")).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let mut rules = rules(&words);
        for words in &words {
            assert!(rules.decline(&rule(words)));
        }
        assert_eq!(rules.declined.len(), MOST_DECLINED);
        assert_eq!(rules.declined[0], rule("Rule 1"));
    }
}
