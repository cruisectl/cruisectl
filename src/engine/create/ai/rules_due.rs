//! Looks for rules without being asked, if the settings allow that for a repo.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use tokio::time::{MissedTickBehavior, interval};
use uuid::Uuid;

use super::Engine;
use super::repo_rules::ForRepo;
use crate::domain::StoryAnswer;

const PAUSE: Duration = Duration::from_secs(10 * 60);
/// Between two looks at one repo. It also keeps cruisectl from asking GitHub about the same
/// people again and again.
const REST: SignedDuration = SignedDuration::from_hours(24);
const NEEDS_YES: &str = "There are enough new comments to look for rules, but an AI needs your \
                         yes before it gets them. Ask it once yourself.";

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
                self.look_by_itself(repo, after, now).await;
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

    async fn look_by_itself(&self, repo: String, after: usize, now: Timestamp) {
        let account = {
            let mut state = self.lock();
            state.begin_look_for_rules(&repo, now);
            state.whose.account.clone()
        };
        let before = self.answered_about_rules(&repo);
        let wish = ForRepo::by_itself(repo.clone(), after);
        let looked = Box::pin(self.ask_about_code(&account, Uuid::new_v4(), &wish, None));
        let hindered = match looked.await {
            Ok(StoryAnswer::NeedsAiConsent { .. }) => Some(NEEDS_YES.into()),
            Ok(_) => None,
            // The user can have asked meanwhile.
            Err(why) => (self.answered_about_rules(&repo) == before).then_some(why),
        };
        self.lock().hinder_rules(&repo, hindered);
    }

    fn answered_about_rules(&self, repo: &str) -> Option<Timestamp> {
        let state = self.lock();
        let answer = state.rules_of(repo)?.rules.answer.as_ref()?;
        Some(answer.at)
    }
}
