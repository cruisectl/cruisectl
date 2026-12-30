//! Which rules for a repo would make comments of its reviews unnecessary.
//!
//! A rule steers every agent that works in the repo later. So only the words of people who may
//! change it count, and of AIs that the user trusts.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::iter;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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
    how_many_new,
};
use crate::domain::{Actor, Person, StoryAnswer, StoryKey};
use crate::engine::create::desk::Desk;
use crate::engine::hosting::whole;
use crate::engine::rules::KnownComments;
use crate::engine::state::State;
use crate::engine::works::is_trusted;
use crate::github::every_story_in;
use crate::ports::PortError;
use crate::store::SavedRules;

const NO_AI: &str = "No AI can look for rules here.";
const NO_FORM: &str = "The AI didn't answer as asked. Try again.";
pub(super) const NEEDS_YES: &str = "There are enough new comments to look for rules, but an AI \
                                    needs your yes before it gets them. Ask it once yourself.";
const NOT_ALLOWED: &str = "Your settings don't let an AI look for rules by itself here any more, \
                           so nothing was sent.";
/// Each one takes a request. Hardly any repo has so many reviewers in a year.
const MOST_PEOPLE: usize = 50;

pub(super) struct ForRepo {
    repo: String,
    /// Whether these people may change the repo, by their IDs. The question is read twice, and
    /// GitHub has to say this only once.
    people: Mutex<HashMap<String, Option<bool>>>,
    /// The present keys of stories, for the same reason. A move to another project changes one.
    keys_now: Mutex<BTreeMap<StoryKey, StoryKey>>,
    /// Nobody asked for it. Then the settings say how many new comments it takes.
    is_by_itself: bool,
    /// Whether the network failed before GitHub has said anything about anybody.
    has_reached_nobody: Arc<AtomicBool>,
}

pub(super) struct BesideRules {
    /// When the comments were read.
    at: Timestamp,
    new: NewComments,
    gaps: RuleGaps,
    places: CommentPlaces,
}

/// Since an AI looked last.
#[derive(Default)]
struct NewComments {
    /// Those that count.
    count: usize,
    /// With those of everybody who can't change the repo.
    all: usize,
}

impl NewComments {
    fn are_enough(&self, after: usize, repo: &str) -> Result<(), String> {
        let Self { count, all } = *self;
        if count >= after {
            return Ok(());
        }
        let verb = if count == 1 { "counts" } else { "count" };
        Err(format!(
            "Only {count} of the {all} new comments {verb}. An AI looks for rules in {repo} once \
             there are {after}."
        ))
    }
}

/// Where the comments with these sources come from.
fn places<'a>(
    known: &KnownComments,
    (whose, repo): (&str, &str),
    sources: impl Iterator<Item = &'a CommentSource>,
) -> CommentPlaces {
    let prs: BTreeSet<u32> = sources.map(|from| from.pr.number).collect();
    CommentPlaces {
        whose: whose.into(),
        repo: repo.into(),
        keys: known.named_by(&prs),
        in_texts: Vec::new(),
        prs,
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
            is_by_itself: false,
            has_reached_nobody: Arc::default(),
        }
    }

    /// Those of these stories that have another key by now.
    async fn new_keys(&self, engine: &Engine, named: &[StoryKey]) -> Result<Vec<StoryKey>, String> {
        let mut known = self.keys_now.lock().await;
        engine.learn_keys(named, &mut known).await.map_err(|key| {
            format!(
                "{key} can be the story behind some of these comments and couldn't be read, so \
                 nothing was sent to an AI. Try again."
            )
        })?;
        let all = named.iter().filter_map(|key| known.get(key));
        Ok(all.filter(|now| !named.contains(now)).cloned().collect())
    }

    /// Nobody asks for it, but the settings allow it.
    pub fn by_itself(repo: String) -> Self {
        Self {
            is_by_itself: true,
            ..Self::new(repo)
        }
    }

    /// Then it can be tried again soon, since GitHub wasn't asked about the same people.
    pub fn has_reached_nobody(&self) -> bool {
        self.has_reached_nobody.load(Ordering::Relaxed)
    }

    /// Fails unless the settings allow it now with so many new comments.
    async fn is_due(&self, desk: &Desk, new: &NewComments) -> Result<(), String> {
        if !self.is_by_itself {
            return Ok(());
        }
        let after = desk.rules_after_in(&self.repo).await?.ok_or(NOT_ALLOWED)?;
        new.are_enough(after, &self.repo)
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
            let has_reached_nobody = self.has_reached_nobody.clone();
            let is_first = known.is_empty();
            let ask = async move {
                match github.may_write(&repo, &who).await {
                    Ok(may_write) => Ok(Some(may_write)),
                    Err(PortError::Refused(_)) => Ok(None),
                    Err(PortError::Offline) => {
                        has_reached_nobody.store(is_first, Ordering::Relaxed);
                        Err(PortError::Offline)
                    }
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
                "because cruisectl couldn't find out whether everybody whose words are in such a \
                 comment may change the repo",
            ),
            (
                known.unnamed(),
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
        if self.is_by_itself {
            let account = engine.lock().whose.account.clone();
            let ai = desk.ai.as_ref().ok_or(NO_AI)?;
            // No yes, no request to anybody.
            if !ai.has_any(&account, Purpose::Rules).await {
                return Err(NEEDS_YES.into());
            }
        }
        let all: Vec<_> = known.of_use().map(|comment| &comment.from).collect();
        let about = |sources: &[&CommentSource]| BesideRules {
            at: Timestamp::now(),
            new: NewComments::default(),
            gaps: RuleGaps::default(),
            places: places(
                &known,
                (&logins.person, &self.repo),
                sources.iter().copied(),
            ),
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
        let asked = engine.asked_for_rules(&self.repo);
        let new = NewComments {
            count: how_many_new(&comments, asked),
            all: how_many_new(&known.told(|_| true), asked),
        };
        self.is_due(&desk, &new).await?;
        // GitHub says about nobody in it that they may not.
        let nobody_knows = |comment: &&KeptComment| {
            let hands = hands_in(comment);
            let mut say = hands.iter().map(|hand| may_write(hand));
            comment.hands == CommentHands::Unknown
                || say.clone().any(|say| say.is_none()) && say.all(|say| say != Some(false))
        };
        let unknown = of_use.into_iter().filter(nobody_knows).count();

        let guide = engine.guide_of(&self.repo).await.map_err(|failure| {
            let is_first = people.is_empty() && failure.again;
            self.has_reached_nobody.store(is_first, Ordering::Relaxed);
            whole(&failure)
        })?;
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
        let mut places = places(&known, (&logins.person, &self.repo), sources.iter());
        let new_keys = self.new_keys(engine, &places.keys).await?;
        places.keys.extend(new_keys);
        places.in_texts = asked.stories_in_texts(&self.repo, places.projects());
        let gaps = RuleGaps {
            files: guide.left_out.into_iter().chain(cut).collect(),
            older,
            unknown,
            unnamed: known.unnamed(),
            unread: known.problems,
        };
        let beside = BesideRules {
            at,
            new,
            gaps,
            places,
        };
        Ok((beside, asked))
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
            let mut keys_now = self.keys_now.lock().await;
            let promise = engine.promise_of_forgotten(account, &places.keys, &mut keys_now);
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

    async fn may_begin(&self, engine: &Engine, beside: &BesideRules) -> Result<(), String> {
        let desk = engine.desk().ok_or(NO_AI)?;
        self.is_due(&desk, &beside.new).await
    }

    fn begin(&self, state: &mut State, beside: &BesideRules) {
        if self.is_by_itself {
            // The AI doesn't get what was kept since then.
            state.try_for_rules(&self.repo, beside.at);
        }
    }

    fn actor(&self) -> Actor {
        if self.is_by_itself {
            Actor::Engine
        } else {
            Actor::Me
        }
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
                tried: None,
                looked: None,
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
}
