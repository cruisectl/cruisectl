//! Finds out what became of a story whose answer got lost.

use std::time::Duration;

use jiff::Timestamp;
use tokio::time::{Instant, sleep, sleep_until};
use uuid::Uuid;

use super::super::text::one_line;
use super::super::trouble::Source;
use super::desk::{Entry, Search, at_stage};
use super::send::gone;
use super::{Account, Engine, GONE, says};
use crate::domain::StoryAnswer;
use crate::ports::{LostStory, LostStoryFate, LostTry, PortError};
use crate::story_draft::{Draft, DraftStage, SEARCH_DELAY};

/// When to look after the answer got lost. Most stories show up soon, but only
/// the last look, after [`SEARCH_DELAY`], can prove that there is none.
const LOOKS: [Duration; 5] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(SEARCH_DELAY.as_secs().unsigned_abs() + 5),
];

/// After Jira was away for longer than all [`LOOKS`].
const NOW: [Duration; 1] = [Duration::ZERO];

/// The user may only come back the next morning.
const TOLD_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// What a look says.
pub(super) enum Look {
    Settled(StoryAnswer),
    /// Jira has the story. The answer says what it lacks.
    Found(StoryAnswer),
    /// Not found, which proves nothing yet.
    TooEarly,
}

impl Engine {
    /// Looks for the story several times, unless someone does that already.
    pub(super) fn seek(&self, id: Uuid, account: Account) {
        self.seek_at(id, account, &LOOKS);
    }

    /// Jira answers. Looks once for each story that the last looks didn't settle.
    pub(in crate::engine) fn seek_again(&self) {
        let open: Vec<(Uuid, Account)> = {
            let state = self.lock();
            let account = &state.whose.account;
            let is_open = |entry: &&Entry| {
                let draft = &entry.draft;
                draft.stage == DraftStage::Sent && !entry.is_sending && draft.account == *account
            };
            let open = state.new_stories.open.iter().filter(is_open);
            open.map(|entry| (entry.draft.id, account.clone()))
                .collect()
        };
        for (id, account) in open {
            self.seek_at(id, account, &NOW);
        }
    }

    fn seek_at(&self, id: Uuid, account: Account, looks: &'static [Duration]) {
        let search = match looks {
            [_] => Search::Once,
            _ => self.end_of(looks).map_or(Search::Once, Search::Until),
        };
        {
            let mut state = self.lock();
            let Some(entry) = state.new_stories.find(id, account.as_ref()) else {
                return;
            };
            if entry.search != Search::Off {
                return;
            }
            entry.search = search;
            self.publish_news(&mut state);
        }
        let engine = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = engine.look_often(id, &account, looks) => {}
                () = engine.wait_for_stop() => {}
            }
            engine.change(|state| {
                if let Some(entry) = state.new_stories.find(id, account.as_ref()) {
                    entry.search = Search::Off;
                }
            });
        });
    }

    /// When the last of these looks is.
    fn end_of(&self, looks: &[Duration]) -> Option<Timestamp> {
        let last = looks.last()?;
        self.desk()?.store.now().checked_add(*last).ok()
    }

    async fn look_often(&self, id: Uuid, account: &Account, looks: &[Duration]) {
        let start = Instant::now();
        for after in looks {
            sleep_until(start + *after).await;
            match self.look(account, id).await {
                Ok(Look::Settled(_)) => return,
                Ok(Look::Found(answer)) => return self.tell_later(account, id, answer),
                Ok(Look::TooEarly) => {}
                Err(why) => tracing::warn!("could not look for a new story: {why}"),
            }
        }
    }

    /// Tells everybody what a found story lacks. No window waits for this answer.
    fn tell_later(&self, account: &Account, id: Uuid, answer: StoryAnswer) {
        let StoryAnswer::Failed(why) = answer else {
            return;
        };
        let line = one_line(&why);
        let mut is_told = false;
        self.change(|state| {
            // With a draft, the rest is still to come.
            let is_over = state.new_stories.find(id, account.as_ref()).is_none();
            is_told = is_over && state.whose.account == *account;
            if is_told {
                state.trouble.add(Source::NewStories, [line.clone()]);
            }
        });
        if !is_told {
            return;
        }
        let engine = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = sleep(TOLD_FOR) => {
                    engine.change(|state| state.trouble.end(Source::NewStories, &line));
                }
                () = engine.wait_for_stop() => {}
            }
        });
    }

    /// Looks for the story now. An error says why that wasn't possible.
    async fn look(&self, account: &Account, id: Uuid) -> Result<Look, String> {
        let turn = {
            let mut state = self.lock();
            let entry = state
                .new_stories
                .find(id, account.as_ref())
                .ok_or_else(|| says(account, GONE))?;
            entry.turn.clone()
        };
        let _turn = turn.lock().await;
        let draft = {
            let mut state = self.lock();
            match state.new_stories.find(id, account.as_ref()) {
                Some(entry) => entry.draft.clone(),
                None => return Ok(Look::Settled(gone(account))),
            }
        };
        if !matches!(draft.stage, DraftStage::Sent | DraftStage::Missing) {
            let text = "This story wasn't sent, so Jira doesn't have it.";
            return Ok(Look::Settled(StoryAnswer::Done(says(account, text))));
        }
        let desk = self.desk().ok_or_else(|| says(account, GONE))?;
        // Before the search: only what it finds from then on counts.
        let is_proof = draft.may_be_missing(desk.store.now());
        let found = self.find_story(account, &draft).await;
        let text = match found.map_err(|error| error.to_string())? {
            LostStoryFate::There(mark, created) => {
                let answer = self
                    .finish_story(account, &draft, mark, created, true)
                    .await;
                return Ok(Look::Found(answer));
            }
            LostStoryFate::Unsure(why) => {
                format!("{why} If your story isn't there, you can create it again.")
            }
            LostStoryFate::NotThere => {
                let text = "Jira doesn't show this story, so it probably wasn't created. \
                            You can create it again.";
                says(account, text)
            }
        };
        if !is_proof {
            return Ok(Look::TooEarly);
        }
        let missing = Look::Settled(StoryAnswer::Done(text));
        if draft.stage == DraftStage::Missing {
            return Ok(missing);
        }
        let at_missing = |draft: &Draft| at_stage(draft, DraftStage::Missing);
        let saved = self.save_draft(account, id, at_missing).await;
        let (draft, _) = saved.map_err(|(_, why)| why)?;
        if draft.stage != DraftStage::Missing {
            return Ok(Look::TooEarly);
        }
        Ok(missing)
    }

    /// What became of the earlier tries. Asks nothing about a draft that was never sent.
    pub(super) async fn find_story(
        &self,
        account: &Account,
        draft: &Draft,
    ) -> Result<LostStoryFate, PortError> {
        let tries = draft.times_sent();
        let tries: Vec<_> = tries.map(|(mark, at)| LostTry { mark, at }).collect();
        if tries.is_empty() {
            return Ok(LostStoryFate::NotThere);
        }
        let lost = LostStory {
            project: draft.project.clone(),
            tries,
            kind: draft.kind.clone(),
            title: draft.title.trim().into(),
            text: draft.sent_text(),
            fields: draft.fields.clone(),
        };
        self.ask_jira(account, async move |jira| jira.find_created(&lost).await)
            .await
    }

    pub(super) async fn look_again(
        &self,
        account: &Account,
        id: Uuid,
    ) -> Result<StoryAnswer, String> {
        match self.look(account, id).await? {
            Look::Settled(answer) | Look::Found(answer) => Ok(answer),
            Look::TooEarly => {
                self.seek(id, account.clone());
                let text = "It can't be known yet whether there is a story: Jira can take two \
                            minutes to show it. cruisectl goes on looking.";
                Ok(StoryAnswer::Done(says(account, text)))
            }
        }
    }

    /// The user wants to send a story again that no search found.
    pub(super) async fn create_anyway(
        &self,
        account: &Account,
        id: Uuid,
        confirmed: bool,
    ) -> StoryAnswer {
        let turn = {
            let mut state = self.lock();
            match state.new_stories.find(id, account.as_ref()) {
                Some(entry) => entry.turn.clone(),
                None => return gone(account),
            }
        };
        let _turn = turn.lock().await;
        let draft = {
            let mut state = self.lock();
            state
                .new_stories
                .find(id, account.as_ref())
                .map(|entry| entry.draft.clone())
        };
        let Some(draft) = draft else {
            return gone(account);
        };
        if draft.stage != DraftStage::Missing {
            let text = "It's too early to create this story again, because Jira may still show \
                        it. Look again first.";
            return StoryAnswer::Failed(says(account, text));
        }
        // The sprint may have started since.
        if !confirmed {
            self.lock().forget_told(id, account);
            let public = self.lock().public_question(&draft);
            let made = self.same_note(&draft);
            let made = made.map(|made| format!("{made}\nCreate this one too?"));
            let questions: Vec<String> = made.into_iter().chain(public).collect();
            if !questions.is_empty() {
                return StoryAnswer::NeedsConfirmation(questions.join("\n"));
            }
        }
        // The user agreed to the text when it was sent first.
        self.create_story(account, draft.confirmed()).await
    }
}
