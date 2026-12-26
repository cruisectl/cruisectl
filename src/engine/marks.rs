//! What is known about whether stories can be started, for as long as the engine runs. The
//! database has the same.

use std::collections::HashMap;

use super::Engine;
use super::create::Account;
use super::state::State;
use super::trouble::Source;
use crate::domain::{
    AskedInJira, Fingerprint, Holds, JiraAccount, ReadyBy, Story, StoryDetails, StoryKey,
};
use crate::store::SavedReady;

#[derive(Default)]
pub struct Marks(HashMap<(String, StoryKey), Mark>);

struct Mark {
    saved: SavedReady,
    /// Whether somebody has read the story since, and it was another one. The times alone
    /// would not tell that something changed while it was read for the answer.
    is_other: bool,
    /// See [`number_of_save`](super::works::number_of_save).
    number: u64,
}

/// What the database has, and what it should have.
type Renewed = (SavedReady, SavedReady);

/// What a story that was just read says about its mark.
#[derive(Debug, Default, PartialEq, Eq)]
struct Look {
    has_news: bool,
    renewed: Option<Renewed>,
}

impl Marks {
    /// Takes the place of what was known about this story, unless that was saved later.
    fn learn(&mut self, saved: SavedReady, number: u64) {
        let known = self.find(&saved.site, &saved.story);
        if known.is_some_and(|known| known.number > number) {
            return;
        }
        let place = (saved.site.to_ascii_lowercase(), saved.story.clone());
        let mark = Mark {
            saved,
            is_other: false,
            number,
        };
        self.0.insert(place, mark);
    }

    /// The user has sent this text to Jira as a comment. If it has open questions, their
    /// own comment is no change of the story.
    fn ask(&mut self, site: &str, story: &StoryKey, text: &str) -> Option<Renewed> {
        let mark = self.find(site, story)?;
        if !mark.saved.record.is_asked_by(text) {
            return None;
        }
        let old = mark.saved.clone();
        mark.saved.record.asked = Some(AskedInJira::Sent);
        Some((old, mark.saved.clone()))
    }

    fn find(&mut self, site: &str, story: &StoryKey) -> Option<&mut Mark> {
        self.0.get_mut(&(site.to_ascii_lowercase(), story.clone()))
    }

    /// The story still says the same, or it doesn't. `me` is the user in Jira.
    fn look(&mut self, site: &str, now: &StoryDetails, me: &str) -> Look {
        let Some(mark) = self.find(site, &now.key) else {
            return Look::default();
        };
        let record = &mark.saved.record;
        // Then nobody knows what the comments say.
        if now.comments_problem.is_some() && matches!(record.by, ReadyBy::Agent(_)) {
            return Look::default();
        }
        if let Some(record) = record.with_questions_in(now, me) {
            let old = mark.saved.clone();
            (mark.saved.record, mark.is_other) = (record, false);
            return Look {
                has_news: true,
                renewed: Some((old, mark.saved.clone())),
            };
        }
        let is_other = !record.is_about(&Fingerprint::of_details(now));
        let mut look = Look {
            has_news: is_other != mark.is_other,
            renewed: None,
        };
        mark.is_other = is_other;
        if !is_other && now.updated.is_some() && record.updated != now.updated {
            let old = mark.saved.clone();
            mark.saved.record.updated = now.updated;
            look.has_news = true;
            look.renewed = Some((old, mark.saved.clone()));
        }
        look
    }

    fn show(&self, site: &str, stories: &mut [Story]) {
        let site = site.to_ascii_lowercase();
        for story in stories {
            let Some(mark) = self.0.get(&(site.clone(), story.key.clone())) else {
                continue;
            };
            let record = &mark.saved.record;
            let holds = if mark.is_other {
                Holds::Changed
            } else {
                record.holds(story.updated)
            };
            story.show_mark(record, holds);
        }
    }
}

impl State {
    pub fn load_marks(&mut self) {
        for saved in self.loaded(Source::SavedMarks, self.store.ready_records()) {
            self.marks.learn(saved, 0);
        }
    }

    /// Where the stories are. `None` as long as nobody knows, since the same key means
    /// another story at another site.
    fn site_of_marks(&self) -> Option<&str> {
        let account: Option<&JiraAccount> = self.whose.account.as_ref();
        let site = account.map(|account| account.site.as_str());
        site.or(self.demo.then_some(""))
    }

    pub fn show_marks(&self, stories: &mut [Story]) {
        if let Some(site) = self.site_of_marks() {
            self.marks.show(site, stories);
        }
    }
}

impl Engine {
    /// Somebody has saved this answer.
    pub(super) fn learn_mark(&self, saved: SavedReady, number: u64) {
        self.change(|state| state.marks.learn(saved, number));
    }

    /// Jira has this comment of the user. Without a word of anybody else, the open questions
    /// in it change nothing about the answer that they came from.
    pub(super) async fn note_questions(&self, story: &StoryKey, text: &str) {
        let asked = {
            let mut state = self.lock();
            let site = state.site_of_marks().map(String::from);
            let asked = site.and_then(|site| state.marks.ask(&site, story, text));
            if asked.is_some() {
                self.publish(&mut state);
            }
            asked
        };
        let Some(renewed) = asked else {
            return;
        };
        self.save_renewed(renewed).await;
        let (engine, story) = (self.clone(), story.clone());
        // The time of the comment is only known after another look. If that fails, whoever
        // reads the story next does the same.
        tokio::spawn(async move {
            let _ = engine.details(story, None).await;
        });
    }

    /// The story was just read with this login. If it still says the same as when it was
    /// checked, the answer holds again without another check.
    pub(super) fn compare_mark(&self, login: u64, story: &StoryDetails) {
        let is_known = |_: &State| *self.logins().borrow() == login;
        if let Some(renewed) = self.look_at_mark(story, is_known) {
            let engine = self.clone();
            // Nobody has to wait for it. If it gets lost, the next reader finds the same.
            tokio::spawn(async move { engine.save_renewed(renewed).await });
        }
    }

    /// The same for somebody who then asks the database what is known.
    pub(super) async fn compare_and_save(&self, account: &Account, story: &StoryDetails) {
        let is_known = |state: &State| state.whose.account == *account;
        if let Some(renewed) = self.look_at_mark(story, is_known) {
            self.save_renewed(renewed).await;
        }
    }

    /// `is_known` tells whether the story was read for the account that counts now.
    fn look_at_mark(
        &self,
        story: &StoryDetails,
        is_known: impl Fn(&State) -> bool,
    ) -> Option<Renewed> {
        let mut state = self.lock();
        if state.stop.is_on || !is_known(&state) {
            return None;
        }
        let site = state.site_of_marks().map(String::from)?;
        let me = state.board.me.id.clone();
        let look = state.marks.look(&site, story, &me);
        if look.has_news {
            self.publish(&mut state);
        }
        look.renewed
    }

    async fn save_renewed(&self, (old, new): Renewed) {
        if self.book().renew_ready(old, new).await.is_err() {
            tracing::warn!("what is known about a mark could not be saved");
        }
    }
}

#[cfg(test)]
mod tests;
