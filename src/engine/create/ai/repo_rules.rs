//! Which rules for a repo would make comments of its reviews unnecessary.
//!
//! A rule steers every agent that works in the repo later. So only the words of people who may
//! change it count, and of AIs that the user trusts.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::iter;

use jiff::Timestamp;
use tokio::sync::Mutex;

use super::consent::Purpose;
use super::inquiry::{Answered, Asked, Inquiry, Logins};
use super::promise::CommentPlaces;
use super::rules::Rules;
use super::suggest::LookKind;
use super::{Account, Engine, in_background};
use crate::ai::{RulesJob, read_rules, rules_job};
use crate::domain::rule::{
    CommentHand, CommentHands, CommentSource, GuideFile, KeptComment, LEAST_COMMENTS, LEAST_PRS,
    RepoRules, RuleAnswer, RuleComment, RuleGaps, RuleQuestion, RuleSuggestion, RuleSuggestions,
};
use crate::domain::{Person, StoryAnswer, StoryKey};
use crate::engine::create::desk::Desk;
use crate::engine::rules::cannot_read;
use crate::engine::state::State;
use crate::engine::works::is_trusted;
use crate::github::every_story_in;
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
    /// The present keys of stories, for the same reason. A move to another project changes one.
    keys_now: Mutex<BTreeMap<StoryKey, StoryKey>>,
}

pub(super) struct BesideRules {
    /// When the comments were read.
    at: Timestamp,
    gaps: RuleGaps,
    places: CommentPlaces,
}

/// What cruisectl has of the repo's comments.
struct KnownComments {
    /// Those that may count, each with the time when it was kept.
    comments: Vec<(KeptComment, Timestamp)>,
    /// How many others would count, if somebody knew what their pull requests name. Those of
    /// a damaged one never will, and are under the problems.
    unnamed: usize,
    /// What each of the pull requests has named so far, by its number, if anybody knows it.
    named: BTreeMap<u32, Vec<StoryKey>>,
    problems: Vec<String>,
}

impl KnownComments {
    fn told(&self, has_say: impl Fn(&CommentHand) -> bool) -> Vec<RuleComment> {
        let all = self.comments.iter();
        all.map(|(comment, kept)| comment.as_told(*kept, &has_say))
            .collect()
    }

    /// Those that can lead to a rule.
    fn of_use(&self) -> impl Iterator<Item = &KeptComment> {
        let all = self.comments.iter().map(|(comment, _)| comment);
        all.filter(|comment| !comment.is_rejected)
    }

    /// Where the comments with these sources come from.
    fn places<'a>(
        &self,
        (whose, repo): (&str, &str),
        sources: impl Iterator<Item = &'a CommentSource>,
    ) -> CommentPlaces {
        let prs: BTreeSet<u32> = sources.map(|from| from.pr.number).collect();
        let named = prs.iter().filter_map(|pr| self.named.get(pr));
        let keys: BTreeSet<&StoryKey> = named.flatten().collect();
        CommentPlaces {
            whose: whose.into(),
            repo: repo.into(),
            keys: keys.into_iter().cloned().collect(),
            in_texts: Vec::new(),
            prs,
        }
    }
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
            keys_now: Mutex::default(),
        }
    }

    /// Those of these stories that have another key by now.
    async fn new_keys(&self, engine: &Engine, named: &[StoryKey]) -> Result<Vec<StoryKey>, String> {
        let mut known = self.keys_now.lock().await;
        let unread = named.iter().filter(|key| !known.contains_key(key));
        let unread: Vec<StoryKey> = unread.cloned().collect();
        let mut now = engine.keys_that_count(&unread).await.map_err(|key| {
            format!(
                "{key} can be the story behind some of these comments and couldn't be read, so \
                 nothing was sent to an AI. Try again."
            )
        })?;
        for key in unread {
            // One that is gone keeps its name.
            let new = now.remove(&key).unwrap_or_else(|| key.clone());
            known.insert(key, new);
        }
        let all = named.iter().filter_map(|key| known.get(key));
        Ok(all.filter(|now| !named.contains(now)).cloned().collect())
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

    /// Fails if that is surely too little.
    async fn known(
        &self,
        engine: &Engine,
        logins: &Logins,
        desk: &Desk,
    ) -> Result<KnownComments, String> {
        // Otherwise the whole repo could be loaded first for nothing.
        engine.has_readable_rules(&self.repo)?;
        if let Some(why) = desk.rules_for_repo(&self.repo, &[], &[]).await?.refusal {
            return Err(why);
        }
        let known = engine.known_comments(&logins.person, &self.repo).await?;
        if !RuleQuestion::new(&known.told(|_| true), &[], &[]).has_enough() {
            return Err(self.too_little(0, &known));
        }
        Ok(known)
    }

    fn too_little(&self, unknown: usize, known: &KnownComments) -> String {
        let mut text = format!(
            "The review comments that cruisectl knows can't make a rule for {} yet, so nothing \
             was sent. That takes at least {LEAST_COMMENTS} from {LEAST_PRS} pull requests. \
             cruisectl keeps those of the pull requests that you or your agents look at.",
            self.repo
        );
        let without = [
            (
                unknown,
                "because GitHub doesn't say whether its people may change the repo",
            ),
            (
                known.unnamed,
                "because cruisectl doesn't know which issues its pull request names. Look at the \
                 pull request again while it's on your list",
            ),
        ];
        for (count, why) in without {
            if count > 0 {
                let _ = write!(text, " {}, {why}.", do_not_count(count));
            }
        }
        for problem in &known.problems {
            let _ = write!(text, " {problem}");
        }
        text
    }
}

fn do_not_count(comments: usize) -> String {
    if comments == 1 {
        "1 comment doesn't count".into()
    } else {
        format!("{comments} comments don't count")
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

    /// Some of these comments may not count in the end, such as those of strangers. So one is
    /// about none of them, and one about all.
    async fn glance(&self, engine: &Engine, logins: &Logins) -> Result<Vec<BesideRules>, String> {
        let desk = engine.desk().ok_or(NO_AI)?;
        let known = self.known(engine, logins, &desk).await?;
        let all: Vec<_> = known.of_use().map(|comment| &comment.from).collect();
        let about = |sources: &[&CommentSource]| BesideRules {
            at: Timestamp::now(),
            gaps: RuleGaps::default(),
            places: known.places((&logins.person, &self.repo), sources.iter().copied()),
        };
        let mut most = about(&all);
        let own: Vec<String> = iter::once(self.repo.clone())
            .chain(most.places.projects())
            .collect();
        let words = known.of_use().map(|comment| comment.words.as_str());
        let named = words.flat_map(|words| every_story_in(words, &own));
        most.places.in_texts = named.collect();
        Ok(vec![about(&[]), most])
    }

    async fn read(
        &self,
        engine: &Engine,
        _: &Account,
        logins: &Logins,
    ) -> Result<(BesideRules, Asked<RuleSuggestions>), String> {
        let at = Timestamp::now();
        let desk = engine.desk().ok_or(NO_AI)?;
        let known = self.known(engine, logins, &desk).await?;
        let named = desk.ai_reviewers().await?;
        let of_use: Vec<_> = known.of_use().collect();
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
        let comments = known.told(|hand| may_write(hand) == Some(true));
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
        let asked = in_background(move || {
            let question = material.question();
            let RulesJob { job, cut } = rules_job(&question)?;
            let older = question.left_out();
            // Somebody can write the same comment anew. Then the old answer names one that is
            // gone.
            let sources = question.comments().map(|(_, comment)| comment.from.clone());
            let sources: Vec<_> = sources.collect();
            let about = serde_json::to_string(&sources).ok()?;
            let read = move |value: &_| {
                read_rules(value, &material.question()).map_err(|_| NO_FORM.into())
            };
            let asked = Asked::new(job, read).also_about(&about);
            Some((asked, sources, cut, older))
        });
        let asked = asked.await?;
        let asked = asked.ok_or_else(|| self.too_little(unknown, &known))?;
        let (asked, sources, cut, older) = asked;
        let mut places = known.places((&logins.person, &self.repo), sources.iter());
        let new = self.new_keys(engine, &places.keys).await?;
        places.keys.extend(new);
        places.in_texts = asked.stories_in_texts(&self.repo, places.projects());
        let gaps = RuleGaps {
            files: guide.left_out.into_iter().chain(cut).collect(),
            older,
            unknown,
            unnamed: known.unnamed,
            unread: known.problems,
        };
        Ok((BesideRules { at, gaps, places }, asked))
    }

    async fn rules(
        &self,
        engine: &Engine,
        account: &Account,
        desk: &Desk,
        beside: &BesideRules,
    ) -> Result<Rules, String> {
        let places = &beside.places;
        let rules = desk.rules_for_repo(&self.repo, &places.keys, &places.in_texts);
        let mut rules = rules.await?;
        if rules.stays_here.is_none() {
            let promise = engine.promise_about_repo(account, places);
            rules.stays_here = promise.await?;
        }
        let keys = places.all_keys();
        if rules.stays_here.is_none() && !keys.is_empty() {
            rules.stays_here = engine.promise_by_old_key(account, &keys).await?;
        }
        if rules.stays_here.is_none() && !places.keys.is_empty() {
            let promise = engine.promise_of_forgotten(account, &places.keys);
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
        // The user can't decline one of them until it is kept.
        let renewed = engine.keep_for(account, logins, |state| {
            let known = state.rules_of(&self.repo).cloned();
            let mut known = known.filter(|known| known.asked.as_deref() == Some(asked.print()))?;
            let answer = known.rules.answer.as_mut()?;
            let text = format!(
                "Nothing has changed since {} looked at the review comments of {}.",
                answer.by, self.repo
            );
            answer.at = beside.at;
            answer.gaps = beside.gaps.clone();
            state.keep_answer_about_rules(known);
            Some(StoryAnswer::Done(text))
        });
        renewed.ok().flatten()
    }

    fn keep(&self, state: &mut State, beside: BesideRules, answered: Answered<RuleSuggestions>) {
        let mut said = answered.said;
        // The user goes on while the AI is at work.
        if let Some(known) = state.rules_of(&self.repo) {
            said.drop_declined(&known.rules.declined);
        }
        state.keep_answer_about_rules(SavedRules {
            whose: answered.whose,
            repo: self.repo.clone(),
            asked: Some(answered.print),
            rules: RepoRules {
                answer: Some(RuleAnswer {
                    by: answered.by,
                    // What was kept while the AI was at work is new.
                    at: beside.at,
                    said,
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

    /// Without those of which nobody knows what their pull requests name.
    async fn known_comments(&self, whose: &str, repo: &str) -> Result<KnownComments, String> {
        let kept = self.review_comments(whose, repo).await?;
        let prs = self.book().commented_prs(whose, repo).await;
        let prs = prs.map_err(|error| cannot_read(repo, &error))?;
        let mut named: BTreeMap<u32, Vec<StoryKey>> = BTreeMap::new();
        for known in prs.items {
            if let Some(keys) = known.named {
                named.entry(known.pr.number).or_default().extend(keys);
            }
        }
        // It can name more since somebody has read its comments.
        let of_comments: BTreeSet<_> = kept.items.iter().map(|(it, _)| &it.from.pr).collect();
        let state = self.lock();
        for pr in of_comments {
            if let Some(keys) = state.keys_in_pr(pr) {
                named.entry(pr.number).or_default().extend(keys);
            }
        }
        drop(state);
        named.retain(|number, _| !prs.damaged.contains(number));
        let (comments, others): (Vec<_>, Vec<_>) = kept
            .items
            .into_iter()
            .partition(|(comment, _)| named.contains_key(&comment.from.pr.number));
        let of_use = others.iter().filter(|(comment, _)| {
            !comment.is_rejected && !prs.damaged.contains(&comment.from.pr.number)
        });
        Ok(KnownComments {
            comments,
            unnamed: of_use.count(),
            named,
            problems: kept.problems.into_iter().chain(prs.problems).collect(),
        })
    }
}
