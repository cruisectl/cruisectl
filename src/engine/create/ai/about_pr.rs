//! What an AI says about a pull request: to its reviewer or to its author.

use super::consent::Purpose;
use super::inquiry::{Answered, Asked, Inquiry, Logins};
use super::rules::Rules;
use super::suggest::LookKind;
use super::{Account, Engine};
use crate::domain::{AboutPr, PrId, Sha, StoryAnswer, StoryKey};
use crate::engine::create::desk::Desk;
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

    /// See [`Inquiry::read`].
    fn question(
        &self,
        engine: &Engine,
        account: &Account,
        logins: &Logins,
    ) -> impl Future<Output = Result<Question<Self::Said>, String>> + Send;
}

pub(super) struct Question<T> {
    /// All keys that the pull request names, whether they are stories or not.
    pub keys: Vec<StoryKey>,
    /// The commit that the pull request has.
    pub head: Sha,
    pub asked: Asked<T>,
}

/// What of a [`Question`] the AI doesn't get.
pub(super) struct BesidePr {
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
        let Question { keys, head, asked } = self.question(engine, account, logins).await?;
        Ok((BesidePr { keys, head }, asked))
    }

    async fn rules(
        &self,
        engine: &Engine,
        account: &Account,
        desk: &Desk,
        beside: &BesidePr,
    ) -> Result<Rules, String> {
        let projects = beside.keys.iter().filter_map(StoryKey::project);
        let projects = projects.map(String::from).collect();
        let mut rules = desk.rules_for_code(&self.pr().repo, projects).await?;
        if rules.stays_here.is_none() {
            let promise = engine.promise_about_pr(account, self.pr(), &beside.keys);
            rules.stays_here = promise.await?;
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
        let known: Option<SavedSaid<Self::Said>> = engine.lock().said_about(pr).cloned();
        let mut known = known.filter(|known| known.asked == asked.print())?;
        let text = format!(
            "Nothing has changed since {} looked at {pr}.",
            known.told.by
        );
        let before = known.told.clone();
        known.told.head = beside.head.clone();
        asked.renew(&mut known.told.said);
        if known.told != before {
            let keep = |state: &mut State| state.keep_said(known);
            engine.keep_for(account, logins, keep).ok()?;
        }
        Some(StoryAnswer::Done(text))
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
