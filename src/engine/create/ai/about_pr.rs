//! What an AI says about a pull request: to its reviewer or to its author.

use std::collections::BTreeMap;

use super::consent::Purpose;
use super::inquiry::{Answered, Asked, Inquiry, Logins};
use super::rules::{NamedProjects, Rules};
use super::suggest::LookKind;
use super::{Account, Engine};
use crate::domain::{AboutPr, PrId, Sha, StoryAnswer, StoryKey};
use crate::engine::create::desk::Desk;
use crate::engine::linking::{NamedByPr, StoryOfPr};
use crate::engine::report::MOST_KEYS;
use crate::engine::said::KeptSaid;
use crate::engine::state::State;
use crate::store::SavedSaid;

/// The list also keeps those that were closed in the last days.
pub(super) fn not_open(pr: &PrId) -> String {
    format!("{pr} isn't among the open pull requests. Look at it on GitHub.")
}

/// Something to ask about a pull request.
pub(super) trait Wish: Sync {
    type Said: KeptSaid;
    const PURPOSE: Purpose;
    const KIND: LookKind;
    /// What the program does, for the log.
    const DOES: &str;

    fn pr(&self) -> &PrId;
    /// For an answer that isn't one.
    fn unreadable() -> String;
    /// What this program has done.
    fn done(&self, program: &str) -> String;

    /// Whether a new answer may take the place of this one. The user can have changed it.
    fn may_replace(&self, _known: &Self::Said) -> Result<(), String> {
        Ok(())
    }

    /// See [`Inquiry::read`].
    fn question(
        &self,
        engine: &Engine,
        account: &Account,
        logins: &Logins,
    ) -> impl Future<Output = Result<Question<Self::Said>, String>> + Send;
}

pub(super) struct Question<T> {
    pub named: NamedByPr,
    /// The present key of its story, or of each that can be it. A move to another project
    /// changes it.
    pub keys_now: BTreeMap<StoryKey, StoryKey>,
    /// The commit that the pull request has.
    pub head: Sha,
    pub asked: Asked<T>,
}

/// What of a [`Question`] the AI doesn't get.
pub(super) struct BesidePr {
    /// Of what the pull request names, and what the texts name that the AI would get.
    projects: NamedProjects,
    /// The keys of all that.
    keys: Vec<StoryKey>,
    head: Sha,
}

impl<W: Wish> Inquiry for W {
    type Said = <W as Wish>::Said;
    type Beside = BesidePr;
    const PURPOSE: Purpose = <W as Wish>::PURPOSE;
    const KIND: LookKind = <W as Wish>::KIND;
    const DOES: &str = <W as Wish>::DOES;

    fn repo(&self) -> &str {
        &self.pr().repo
    }

    fn target(&self) -> String {
        self.pr().to_string()
    }

    fn unreadable() -> String {
        <W as Wish>::unreadable()
    }

    fn done(&self, program: &str) -> String {
        Wish::done(self, program)
    }

    async fn read(
        &self,
        engine: &Engine,
        account: &Account,
        logins: &Logins,
    ) -> Result<(BesidePr, Asked<Self::Said>), String> {
        let Question {
            named,
            keys_now,
            head,
            asked,
        } = self.question(engine, account, logins).await?;
        let mut projects = NamedProjects::of(&named, &keys_now);
        // The text of its story can mean an issue beside that one.
        let in_texts = asked.stories_in_texts(self.repo(), projects.of_story().cloned());
        projects.also_in_pr(&in_texts);
        let now = keys_now.into_values();
        let keys = named.keys.into_iter().chain(in_texts).chain(now);
        let keys = keys.collect();
        let beside = BesidePr {
            projects,
            keys,
            head,
        };
        Ok((beside, asked))
    }

    async fn rules(
        &self,
        engine: &Engine,
        account: &Account,
        desk: &Desk,
        beside: &BesidePr,
    ) -> Result<Rules, String> {
        let (pr, keys) = (self.pr(), &beside.keys);
        let projects = beside.projects.clone();
        let mut rules = desk.rules_for_code(&pr.repo, projects).await?;
        if rules.stays_here.is_none() {
            rules.stays_here = engine.promise_about_prs(account, &[pr], keys).await?;
        }
        if rules.stays_here.is_none() && !keys.is_empty() {
            rules.stays_here = engine.promise_by_old_key(account, keys).await?;
        }
        Ok(rules)
    }

    /// A new commit can leave all as it was, for example after a rebase.
    fn known(
        &self,
        engine: &Engine,
        (account, logins): (&Account, &Logins),
        beside: &BesidePr,
        asked: &Asked<Self::Said>,
    ) -> Option<StoryAnswer> {
        let pr = self.pr();
        // The user can't change it until it is kept.
        let renewed = engine.keep_for(account, logins, |state| {
            let known: Option<SavedSaid<Self::Said>> = state.said_about(pr).cloned();
            let mut known = known.filter(|known| known.asked == asked.print())?;
            let text = format!(
                "Nothing has changed since {} looked at {pr}.",
                known.told.by
            );
            let before = known.told.clone();
            known.told.head = beside.head.clone();
            asked.renew(&mut known.told.said);
            if known.told != before {
                state.keep_said(known);
            }
            Some(StoryAnswer::Done(text))
        });
        renewed.ok().flatten()
    }

    fn may_replace(&self, state: &State) -> Result<(), String> {
        let known = state.said_about::<Self::Said>(self.pr());
        known.map_or(Ok(()), |known| Wish::may_replace(self, &known.told.said))
    }

    fn keep(&self, state: &mut State, beside: BesidePr, answered: Answered<Self::Said>) {
        let Answered {
            by,
            at,
            whose,
            print,
            said,
        } = answered;
        state.keep_said(SavedSaid {
            asked: print,
            whose: Some(whose),
            told: AboutPr {
                pr: self.pr().clone(),
                head: beside.head,
                by,
                at,
                said,
            },
        });
    }
}

impl Engine {
    /// The key that the story of a pull request has now, for a question without its texts. As
    /// long as nobody can tell which one it is, that of each story that it names.
    pub(super) async fn story_keys_now(
        &self,
        pr: &PrId,
        named: &NamedByPr,
    ) -> Result<BTreeMap<StoryKey, StoryKey>, String> {
        let asked = match &named.story {
            StoryOfPr::Known(key) | StoryOfPr::Elsewhere(key) => std::slice::from_ref(key),
            StoryOfPr::Unsure | StoryOfPr::Unread => &named.keys,
            StoryOfPr::None => &[],
        };
        let read = self.keys_that_count(asked).await;
        read.map_err(|key| {
            format!(
                "{key} can be the story of {pr} and couldn't be read, so nothing was sent to an \
                 AI. Try again."
            )
        })
    }

    /// The keys that these stories have now. Each of them counts, so none is left out, however
    /// many there are, and the first that can't be read stops it.
    pub(super) async fn keys_that_count(
        &self,
        asked: &[StoryKey],
    ) -> Result<BTreeMap<StoryKey, StoryKey>, StoryKey> {
        let mut all = BTreeMap::new();
        for some in asked.chunks(MOST_KEYS) {
            let (jira, login, _) = self.jira_of_now();
            let some = some.iter().cloned().collect();
            let (now, mut unknown) = self.keys_of_now(&jira, login, some).await;
            if let Some(key) = unknown.pop_first() {
                return Err(key);
            }
            all.extend(now);
        }
        Ok(all)
    }

    /// Asks Jira only about those of these stories whose present key isn't in `known` yet.
    pub(super) async fn learn_keys(
        &self,
        stories: impl IntoIterator<Item = &StoryKey>,
        known: &mut BTreeMap<StoryKey, StoryKey>,
    ) -> Result<(), StoryKey> {
        let unread = stories.into_iter().filter(|key| !known.contains_key(key));
        let unread: Vec<StoryKey> = unread.cloned().collect();
        let mut now = self.keys_that_count(&unread).await?;
        for key in unread {
            // One that is gone keeps its name.
            let new = now.remove(&key).unwrap_or_else(|| key.clone());
            known.insert(key, new);
        }
        Ok(())
    }
}
