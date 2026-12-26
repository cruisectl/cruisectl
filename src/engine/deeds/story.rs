//! The story of a pull request that went to the team.

use uuid::Uuid;

use super::Order;
use super::words::unchanged;
use crate::domain::{Person, ReviewTrip, StoryKey};
use crate::engine::Engine;
use crate::protocol::ActionOutcome;

const ONCE_MORE: &str = "To move it, send the pull request to the team once more, or move it on \
    the board.";

/// A story that moves once GitHub is done.
pub(super) struct Mover {
    trip: ReviewTrip,
    by: (Uuid, u64),
    /// Whose story it was when the user agreed to this move, if it's somebody else's.
    /// `None` if they were not asked yet.
    agreed: Option<Option<Person>>,
}

impl Engine {
    /// `None` if there is no story to move.
    pub(super) fn mover(&self, order: &Order, has_agreed: bool) -> Option<Mover> {
        let trip = order.errand.story.as_ref()?.trip()?.clone();
        let owner = trip.owner(&self.updates().borrow()).cloned();
        Some(Mover {
            trip,
            by: order.by,
            agreed: has_agreed.then_some(owner),
        })
    }

    /// Moves the story if the team has the pull request now, and adds to the outcome what
    /// became of that. The pull request stays with the team in any case.
    pub(super) async fn move_story_after(
        &self,
        mover: Mover,
        outcome: ActionOutcome,
    ) -> ActionOutcome {
        let key = &mover.trip.key;
        let (text, item, is_whole) = match outcome {
            ActionOutcome::Made {
                text,
                item,
                is_whole,
            } => (text, item, is_whole),
            ActionOutcome::Taken { text, since } => {
                let text = format!("{text} {key} stays where it is. {ONCE_MORE}");
                return ActionOutcome::Taken { text, since };
            }
            // Nobody knows whether the team has it.
            ActionOutcome::Failed(text) if !text.starts_with(unchanged("").trim_end()) => {
                return ActionOutcome::Failed(format!("{text} {key} wasn't moved."));
            }
            other => return other,
        };
        let moved = match mover.agreed {
            Some(owner) => self.move_along(&mover.trip, mover.by, owner).await,
            None => Err(format!("{key} wasn't moved yet. {ONCE_MORE}")),
        };
        let has_moved = moved.is_ok();
        let (Ok(story) | Err(story)) = moved;
        ActionOutcome::Made {
            text: format!("{text} {story}").trim_end().into(),
            item,
            is_whole: is_whole && has_moved,
        }
    }

    /// The error says what became of it, or why it stays.
    async fn move_along(
        &self,
        trip: &ReviewTrip,
        (client, request): (Uuid, u64),
        agreed: Option<Person>,
    ) -> Result<String, String> {
        let key = &trip.key;
        // The yes was for the story of that person.
        let owner = trip.owner(&self.updates().borrow()).cloned();
        let is_same = owner == agreed;
        let account = trip.account.as_ref();
        let moving = self.act_for(account, client, request, trip.action(), is_same);
        match moving.await {
            ActionOutcome::Done(text) => Ok(text),
            ActionOutcome::Choose { .. } | ActionOutcome::NeedsFields(_) => Err(format!(
                "But {key} stays where it is, because Jira has a question about this move. \
                 {ONCE_MORE}"
            )),
            ActionOutcome::NeedsConfirmation(_) => Err(format!(
                "But {key} stays where it is, because it's the story of somebody else by now. \
                 {ONCE_MORE}"
            )),
            ActionOutcome::Failed(why) | ActionOutcome::Busy(why) => Err(problem(key, &why)),
            // Jira has no such answers about a move.
            ActionOutcome::Made { text, .. }
            | ActionOutcome::Taken { text, .. }
            | ActionOutcome::NeedsTyped { question: text, .. } => Err(problem(key, &text)),
            ActionOutcome::Replaced { .. } => Err(problem(key, "")),
        }
    }
}

/// The pull request did go to the team, so a word that nothing was changed is only right
/// about the story.
fn problem(key: &StoryKey, why: &str) -> String {
    let why = why.replace("Nothing was changed.", "The story stays where it is.");
    format!("But there was a problem with the move of {key}: {why}")
}
