//! What an AI suggested as rules for a repo, with every variant.

use super::{alex, at, pr_id};
use crate::domain::review::Said;
use crate::domain::rule::{
    CommentHand, CommentHands, CommentSource, CommentSourceId, GuideEntry, GuideRemoval,
    KeptComment, RepoRules, RuleAnswer, RuleGaps, RuleSuggestion, RuleSuggestions, RuleWay,
    RulesPage, SuggestedRule, WhyRuleDropped,
};
use crate::domain::work::FindingId;
use crate::domain::{FilePlace, RemarkId};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(&RuleSuggestion, &RuleWay, WhyRuleDropped, &CommentSourceId) =
    |suggestion, way, why, id| {
        match suggestion {
            RuleSuggestion::Rule(_) | RuleSuggestion::Removal(_) => {}
        }
        match way {
            RuleWay::Linter | RuleWay::Test | RuleWay::Sentence { .. } => {}
        }
        match why {
            WhyRuleDropped::MadeUp
            | WhyRuleDropped::NoWholeEntry
            | WhyRuleDropped::TooFew
            | WhyRuleDropped::InGuide
            | WhyRuleDropped::Declined
            | WhyRuleDropped::Twice
            | WhyRuleDropped::Unclear
            | WhyRuleDropped::TooMany => {}
        }
        match id {
            CommentSourceId::Remark(_) | CommentSourceId::Finding(_) => {}
        }
    };

fn words(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn sources() -> Vec<CommentSource> {
    let ids = [
        CommentSourceId::Remark(RemarkId("a".into())),
        CommentSourceId::Finding(FindingId("5ca1ab1e".into())),
    ];
    let source = |id| CommentSource { pr: pr_id(), id };
    ids.map(source).into()
}

fn suggestions() -> Vec<RuleSuggestion> {
    let sentence = RuleWay::Sentence {
        why: words("No tool knows what a clock is."),
    };
    let ways = [
        (RuleWay::Linter, "Find calls of Instant::now."),
        (RuleWay::Test, "Fail if the domain reads a clock."),
        (sentence, "Pass the time in."),
    ];
    let rules = ways.map(|(way, text)| {
        RuleSuggestion::Rule(SuggestedRule {
            way,
            words: words(text),
            comments: sources(),
        })
    });
    let entry = |first: usize, line: &str| GuideEntry {
        first,
        lines: vec![line.into()],
    };
    let removal = |same_as| {
        RuleSuggestion::Removal(GuideRemoval {
            file: "AGENTS.md".into(),
            entry: entry(3, "- Read no clock"),
            same_as,
            why: words("Another line says the same."),
        })
    };
    let removals = [Some(entry(7, "- Pass the time in")), None].map(removal);
    rules.into_iter().chain(removals).collect()
}

pub fn repo_rules() -> RepoRules {
    let dropped = [
        WhyRuleDropped::MadeUp,
        WhyRuleDropped::NoWholeEntry,
        WhyRuleDropped::TooFew,
        WhyRuleDropped::InGuide,
        WhyRuleDropped::Declined,
        WhyRuleDropped::Twice,
        WhyRuleDropped::Unclear,
        WhyRuleDropped::TooMany,
    ];
    let good = suggestions();
    RepoRules {
        declined: vec![good[0].clone(), good[3].clone()],
        tried: Some(at(4)),
        looked: Some(at(3)),
        answer: Some(RuleAnswer {
            by: "Claude Code".into(),
            at: at(5),
            said: RuleSuggestions {
                good,
                dropped: dropped.map(|why| (why, 1)).into(),
            },
            gaps: RuleGaps {
                files: vec!["CLAUDE.md".into()],
                older: 2,
                unknown: 1,
                unnamed: 1,
                unread: vec!["1 comment of a review couldn't be read.".into()],
            },
        }),
    }
}

pub fn rules_page() -> RulesPage {
    let person = |is_bot| CommentHand {
        who: alex(),
        is_bot,
    };
    let known = CommentHands::Known {
        author: person(true),
        others: vec![person(false)],
    };
    let comments = sources()
        .into_iter()
        .zip([known, CommentHands::OwnReviewer]);
    let comments = comments.map(|(from, hands)| KeptComment {
        from,
        words: words("Don't read the clock here."),
        place: Some(FilePlace {
            path: "src/engine.rs".into(),
            line: Some(7),
        }),
        at: at(4),
        is_rejected: false,
        hands,
    });
    RulesPage {
        rules: repo_rules(),
        comments: comments.collect(),
        unread: Some("What an AI suggested for shop/pay can't be read any more.".into()),
        new_comments: 7,
        unnamed: 2,
        hindered: Some("Claude Code isn't logged in.".into()),
        problems: vec!["1 comment of a review couldn't be read.".into()],
        site: Some("https://github.com".into()),
    }
}
