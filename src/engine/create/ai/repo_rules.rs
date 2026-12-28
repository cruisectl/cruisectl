//! Which rules for a repo would make comments of its reviews unnecessary.
//!
//! A rule steers every agent that works in the repo later. So only the words of people who may
//! change it count, and of AIs that the user trusts.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use jiff::Timestamp;
use tokio::sync::Mutex;

use super::consent::Purpose;
use super::inquiry::{Answered, Asked, Inquiry, Logins};
use super::rules::Rules;
use super::suggest::LookKind;
use super::{Account, Engine, in_background};
use crate::ai::{RulesJob, read_rules, rules_job};
use crate::domain::rule::{
    CommentHand, CommentHands, GuideFile, KeptComment, LEAST_COMMENTS, LEAST_PRS, RepoRules,
    RuleAnswer, RuleComment, RuleGaps, RuleQuestion, RuleSuggestion, RuleSuggestions,
};
use crate::domain::{Person, StoryAnswer, StoryKey};
use crate::engine::create::desk::Desk;
use crate::engine::state::State;
use crate::engine::works::is_trusted;
use crate::ports::PortError;
use crate::store::SavedRules;

const NO_AI: &str = "No AI can look for rules here.";
const NO_FORM: &str = "The AI didn't answer as asked. Try again.";
/// Each one takes a request. Hardly any repo has so many reviewers in a year.
const MOST_PEOPLE: usize = 50;

pub(super) struct ForRepo {
    repo: String,
    /// Whether these people may change the repo, by their IDs. The question is read twice, and
    /// GitHub has to say this only once.
    people: Mutex<HashMap<String, Option<bool>>>,
}

pub(super) struct BesideRules {
    /// When the comments were read.
    at: Timestamp,
    gaps: RuleGaps,
    /// What the pull requests of the comments name.
    keys: Vec<StoryKey>,
}

/// What a question is made of. The AI's answer only makes sense together with it.
struct Material {
    comments: Vec<RuleComment>,
    guide: Vec<GuideFile>,
    /// How many files of the guide couldn't be read.
    missing: usize,
    declined: Vec<RuleSuggestion>,
}

impl Material {
    fn question(&self) -> RuleQuestion<'_> {
        RuleQuestion::new(&self.comments, &self.guide, &self.declined).without_files(self.missing)
    }
}

impl ForRepo {
    pub fn new(repo: String) -> Self {
        Self {
            repo,
            people: Mutex::default(),
        }
    }

    /// Asks GitHub about everybody whose words are in these comments. `None` is somebody that
    /// nobody knows about.
    async fn people(
        &self,
        engine: &Engine,
        logins: &Logins,
        comments: &[&KeptComment],
    ) -> Result<HashMap<String, Option<bool>>, String> {
        let mut known = self.people.lock().await;
        for (number, person) in by_comments(comments, &logins.person).enumerate() {
            if number >= MOST_PEOPLE || known.contains_key(&person.id) {
                continue;
            }
            let (github, repo) = (engine.ports().github.clone(), self.repo.clone());
            let who = person.clone();
            let ask = async move {
                match github.may_write(&repo, &who).await {
                    Ok(may_write) => Ok(Some(may_write)),
                    Err(PortError::Refused(_)) => Ok(None),
                    Err(error) => Err(error),
                }
            };
            let may_write = engine.ask_github_for_user(logins.github, ask).await?;
            known.insert(person.id.clone(), may_write);
        }
        Ok(known.clone())
    }

    fn too_little(&self, unknown: usize) -> String {
        let mut text = format!(
            "The review comments that cruisectl knows can't make a rule for {} yet, so nothing \
             was sent. That takes at least {LEAST_COMMENTS} from {LEAST_PRS} pull requests. \
             cruisectl keeps those of the pull requests that you or your agents look at.",
            self.repo
        );
        if unknown > 0 {
            let some = if unknown == 1 {
                "1 comment doesn't count".into()
            } else {
                format!("{unknown} comments don't count")
            };
            text = format!(
                "{text} {some}, because GitHub doesn't say whether its people may change the repo."
            );
        }
        text
    }
}

/// Everybody but the user and bots, whoever is in the most comments first.
fn by_comments<'a>(comments: &[&'a KeptComment], me: &str) -> impl Iterator<Item = &'a Person> {
    let mut all: BTreeMap<&str, (usize, &Person)> = BTreeMap::new();
    for hand in comments.iter().flat_map(|comment| hands_in(comment)) {
        if !hand.is_bot && hand.who.id != me {
            all.entry(&hand.who.id).or_insert((0, &hand.who)).0 += 1;
        }
    }
    let mut all: Vec<_> = all.into_values().collect();
    all.sort_by_key(|(comments, _)| Reverse(*comments));
    all.into_iter().map(|(_, person)| person)
}

fn hands_in(comment: &KeptComment) -> Vec<&CommentHand> {
    match &comment.hands {
        CommentHands::Known { author, others } => [author].into_iter().chain(others).collect(),
        CommentHands::OwnReviewer | CommentHands::Unknown => Vec::new(),
    }
}

impl Inquiry for ForRepo {
    type Said = RuleSuggestions;
    type Beside = BesideRules;
    const PURPOSE: Purpose = Purpose::Rules;
    const KIND: LookKind = LookKind::Rules;
    const DOES: &str = "look for rules in review comments";

    fn repo(&self) -> &str {
        &self.repo
    }

    fn target(&self) -> String {
        self.repo.clone()
    }

    fn unreadable() -> String {
        NO_FORM.into()
    }

    fn done(&self, program: &str) -> String {
        format!(
            "{program} has looked at the review comments of {}.",
            self.repo
        )
    }

    async fn read(
        &self,
        engine: &Engine,
        _: &Account,
        logins: &Logins,
    ) -> Result<(BesideRules, Asked<RuleSuggestions>), String> {
        let at = Timestamp::now();
        let desk = engine.desk().ok_or(NO_AI)?;
        // Otherwise the whole repo could be loaded first for nothing.
        if let Some(why) = desk.rules_for_repo(&self.repo).await?.refusal {
            return Err(why);
        }
        let kept = engine.review_comments(&logins.person, &self.repo).await?;
        let told = |has_say: &dyn Fn(&CommentHand) -> bool| -> Vec<RuleComment> {
            let all = kept.items.iter();
            all.map(|(comment, kept)| comment.as_told(*kept, has_say))
                .collect()
        };
        if !RuleQuestion::new(&told(&|_| true), &[], &[]).has_enough() {
            return Err(self.too_little(0));
        }
        let named = desk.ai_reviewers().await?;
        let of_use = kept.items.iter().map(|(comment, _)| comment);
        let of_use: Vec<_> = of_use.filter(|comment| !comment.is_rejected).collect();
        let people = self.people(engine, logins, &of_use).await?;
        let may_write = |hand: &CommentHand| {
            if hand.is_bot {
                Some(is_trusted(&hand.who, &named))
            } else if hand.who.id == logins.person {
                Some(true)
            } else {
                people.get(&hand.who.id).copied().flatten()
            }
        };
        let comments = told(&|hand| may_write(hand) == Some(true));
        // GitHub says about nobody in it that they may not.
        let nobody_knows = |comment: &&KeptComment| {
            let hands = hands_in(comment);
            let mut say = hands.iter().map(|hand| may_write(hand));
            comment.hands == CommentHands::Unknown
                || say.clone().any(|say| say.is_none()) && say.all(|say| say != Some(false))
        };
        let unknown = of_use.into_iter().filter(nobody_knows).count();

        let guide = engine.guide_of(&self.repo).await?;
        let files = guide.files.into_iter();
        let material = Material {
            guide: files.map(|(name, text)| GuideFile { name, text }).collect(),
            missing: guide.left_out.len(),
            declined: engine.declined_rules(&self.repo),
            comments,
        };
        let keys = engine.named_by_comments(&material.comments);
        let asked = in_background(move || {
            let question = material.question();
            let RulesJob { job, cut } = rules_job(&question)?;
            let older = question.left_out();
            // Somebody can write the same comment anew. Then the old answer names one that is
            // gone.
            let sources = question.comments().map(|(_, comment)| &comment.from);
            let sources = serde_json::to_string(&sources.collect::<Vec<_>>()).ok()?;
            let read = move |value: &_| {
                read_rules(value, &material.question()).map_err(|_| NO_FORM.into())
            };
            Some((Asked::new(job, read).also_about(&sources), cut, older))
        });
        let asked = asked.await?.ok_or_else(|| self.too_little(unknown))?;
        let (asked, cut, older) = asked;
        let gaps = RuleGaps {
            files: guide.left_out.into_iter().chain(cut).collect(),
            older,
            unknown,
            unread: kept.problems,
        };
        Ok((BesideRules { at, gaps, keys }, asked))
    }

    async fn rules(
        &self,
        engine: &Engine,
        account: &Account,
        desk: &Desk,
        beside: &BesideRules,
    ) -> Result<Rules, String> {
        let mut rules = desk.rules_for_repo(&self.repo).await?;
        if rules.stays_here.is_none() {
            let promise = engine.promise_about_repo(account, &self.repo, &beside.keys);
            rules.stays_here = promise.await?;
        }
        Ok(rules)
    }

    fn known(
        &self,
        engine: &Engine,
        (account, logins): (&Account, &Logins),
        beside: &BesideRules,
        asked: &Asked<RuleSuggestions>,
    ) -> Option<StoryAnswer> {
        let known = engine.lock().rules_of(&self.repo).cloned();
        let mut known = known.filter(|known| known.asked.as_deref() == Some(asked.print()))?;
        let answer = known.rules.answer.as_mut()?;
        let text = format!(
            "Nothing has changed since {} looked at the review comments of {}.",
            answer.by, self.repo
        );
        answer.at = beside.at;
        answer.gaps = beside.gaps.clone();
        let keep = |state: &mut State| state.keep_answer_about_rules(known);
        engine.keep_for(account, logins, keep).ok()?;
        Some(StoryAnswer::Done(text))
    }

    fn keep(&self, state: &mut State, beside: BesideRules, answered: Answered<RuleSuggestions>) {
        state.keep_answer_about_rules(SavedRules {
            whose: answered.whose,
            repo: self.repo.clone(),
            asked: Some(answered.print),
            rules: RepoRules {
                answer: Some(RuleAnswer {
                    by: answered.by,
                    // What was kept while the AI was at work is new.
                    at: beside.at,
                    said: answered.said,
                    gaps: beside.gaps,
                }),
                declined: Vec::new(),
            },
        });
    }
}

impl Engine {
    fn declined_rules(&self, repo: &str) -> Vec<RuleSuggestion> {
        let state = self.lock();
        let known = state.rules_of(repo).map(|known| &known.rules.declined);
        known.cloned().unwrap_or_default()
    }

    /// The keys that the open ones of their pull requests name.
    fn named_by_comments(&self, comments: &[RuleComment]) -> Vec<StoryKey> {
        let state = self.lock();
        let of_comments: BTreeSet<_> = comments.iter().map(|comment| &comment.from.pr).collect();
        let named = of_comments
            .into_iter()
            .filter_map(|pr| state.named_by_pr(pr));
        named.flat_map(|named| named.keys).collect()
    }
}
