//! Looks for rules without being asked, if the settings allow that for a repo.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use tokio::time::{MissedTickBehavior, interval};
use uuid::Uuid;

use super::Engine;
use super::repo_rules::{ForRepo, NEEDS_YES};
use crate::domain::StoryAnswer;

const PAUSE: Duration = Duration::from_secs(10 * 60);
/// Between two looks at one repo. It also keeps cruisectl from asking GitHub about the same
/// people again and again.
const REST: SignedDuration = SignedDuration::from_hours(24);

impl Engine {
    /// Until the engine stops.
    pub(in crate::engine) async fn look_for_rules(&self) {
        let mut rounds = interval(PAUSE);
        rounds.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = self.wait_for_stop() => return,
                _ = rounds.tick() => {}
            }
            self.look_for_due_rules(Timestamp::now()).await;
        }
    }

    /// One repo after the other.
    pub(in crate::engine) async fn look_for_due_rules(&self, now: Timestamp) {
        let Some(desk) = self.desk() else {
            return;
        };
        // With a mistake in the settings, nobody knows what they allow. The user sees it
        // elsewhere.
        let repos = desk.rules_after().await.unwrap_or_default();
        for (repo, after) in repos {
            if self.is_time_for_rules(&repo, now)
                && self
                    .new_comments(&repo)
                    .await
                    .is_some_and(|new| new >= after)
            {
                self.look_by_itself(repo, now).await;
            }
        }
    }

    fn is_time_for_rules(&self, repo: &str, now: Timestamp) -> bool {
        let state = self.lock();
        let mut open = state.new_stories.open.iter();
        // A question of the user would have to wait for this one.
        let is_ai_busy = !state.new_stories.looks.is_empty() || open.any(|one| one.ai.is_some());
        let last = state.looked_for_rules(repo);
        !is_ai_busy && last.is_none_or(|last| now.duration_since(last) >= REST)
    }

    /// Whether it does so there. With a mistake in the settings, nobody knows.
    pub(in crate::engine) async fn may_look_by_itself(&self, repo: &str) -> bool {
        let Some(desk) = self.desk() else {
            return false;
        };
        !matches!(desk.rules_after_in(repo).await, Ok(None))
    }

    async fn look_by_itself(&self, repo: String, now: Timestamp) {
        let (account, logins, last) = {
            let mut state = self.lock();
            let Some(logins) = self.logins_now(&state) else {
                return;
            };
            let last = state.looked_for_rules(&repo);
            state.set_look_for_rules(&repo, Some(now));
            (state.whose.account.clone(), logins, last)
        };
        let before = self.answered_about_rules(&repo);
        let wish = ForRepo::by_itself(repo.clone());
        let looked = Box::pin(self.ask_about_code(&account, Uuid::new_v4(), &wish, None));
        let hindered = match looked.await {
            Ok(StoryAnswer::NeedsAiConsent { .. }) => Some(NEEDS_YES.into()),
            Ok(_) => None,
            // The user can have asked meanwhile.
            Err(why) => (self.answered_about_rules(&repo) == before).then_some(why),
        };
        // The reason can name a story, so nobody else hears it.
        let _ = self.keep_for(&account, &logins, |state| {
            state.hinder_rules(&repo, hindered);
            if wish.has_reached_nobody() {
                state.set_look_for_rules(&repo, last);
            }
        });
    }

    fn answered_about_rules(&self, repo: &str) -> Option<Timestamp> {
        let state = self.lock();
        let answer = state.rules_of(repo)?.rules.answer.as_ref()?;
        Some(answer.at)
    }
}
