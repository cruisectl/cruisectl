//! The story of a pull request that went to the team.

use std::slice;

use uuid::Uuid;

use super::Order;
use super::words::unchanged;
use crate::domain::{Person, ReviewTrip, StoryKey};
use crate::engine::Engine;
use crate::engine::text::{ACCOUNT_CHANGED, Label, OFFLINE, missing, one_line, service_of};
use crate::ports::NOT_ALLOWED;
use crate::protocol::ActionOutcome;

const ONCE_MORE: &str = "To move it, send the pull request to the team once more, or move it on \
    the board.";

/// A story that moves once GitHub is done.
pub(super) struct Mover {
    trip: ReviewTrip,
    by: (Uuid, u64),
    /// Whose story it was when the order came, if it's somebody else's.
    owner: Option<Person>,
    /// Whether the user has said yes to this move.
    has_agreed: bool,
}

impl Engine {
    /// `None` if there is no story to move.
    pub(super) fn mover(&self, order: &Order, has_agreed: bool) -> Option<Mover> {
        let trip = order.errand.story.as_ref()?.trip()?.clone();
        let owner = trip.owner(&self.updates().borrow()).cloned();
        Some(Mover {
            trip,
            by: order.by,
            owner,
            has_agreed,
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
                let why = format!("{key} stays where it is. {ONCE_MORE}");
                let text = format!("{text} {}", self.note_stay(&mover.trip, why));
                return ActionOutcome::Taken { text, since };
            }
            // Nobody knows whether the team has it.
            ActionOutcome::Failed(text) if !text.starts_with(unchanged("").trim_end()) => {
                let why = self.note_stay(&mover.trip, format!("{key} wasn't moved."));
                return ActionOutcome::Failed(format!("{text} {why}"));
            }
            other => return other,
        };
        let moved = if mover.has_agreed {
            self.move_along(&mover).await
        } else {
            let why = format!("{key} wasn't moved yet. {ONCE_MORE}");
            Err(self.note_stay(&mover.trip, why))
        };
        let has_moved = moved.is_ok();
        let (Ok(story) | Err(story)) = moved;
        ActionOutcome::Made {
            text: format!("{text} {story}"),
            item,
            is_whole: is_whole && has_moved,
        }
    }

    /// The error says what became of it, or why it stays.
    async fn move_along(&self, mover: &Mover) -> Result<String, String> {
        let Mover { trip, owner, .. } = mover;
        let (client, request) = mover.by;
        let key = &trip.key;
        // The yes was for the story of that person.
        let is_same = trip.owner(&self.updates().borrow()) == owner.as_ref();
        let account = trip.account.as_ref();
        let moving = self.act_for(account, client, request, trip.action(), is_same);
        match moving.await {
            // Another change took its place, or was not sent and has told why.
            ActionOutcome::Done(text) if text.is_empty() => Err(format!(
                "{key} wasn't moved, because of another change of it."
            )),
            ActionOutcome::Done(text) => Ok(text),
            ActionOutcome::Choose { .. } | ActionOutcome::NeedsFields(_) => Err(format!(
                "But {key} stays where it is, because Jira has a question about this move. \
                 {ONCE_MORE}"
            )),
            ActionOutcome::NeedsConfirmation(_) => {
                let why = format!(
                    "{key} stays where it is, because it's the story of somebody else by now. \
                     {ONCE_MORE}"
                );
                Err(format!("But {}", self.note_stay(trip, why)))
            }
            ActionOutcome::Busy(why) => {
                self.note_stay(trip, why.clone());
                Err(problem(key, &why))
            }
            ActionOutcome::Failed(why) => Err(problem(key, &why)),
            // Jira has no such answers about a move.
            ActionOutcome::Made { text, .. }
            | ActionOutcome::Taken { text, .. }
            | ActionOutcome::NeedsTyped { question: text, .. } => Err(problem(key, &text)),
            ActionOutcome::Replaced { .. } => Err(problem(key, "")),
        }
    }

    /// Gives the text back. A move that was never tried has no line in the log, and whoever
    /// has closed the window reads only that.
    fn note_stay(&self, trip: &ReviewTrip, why: String) -> String {
        self.change(|state| {
            // The log of another account knows nothing of this story.
            if state.whose.account == trip.account {
                let place = format!("to {}", trip.to.name);
                let label = Label::new(slice::from_ref(&trip.key), &place);
                state.log_action(&label, &one_line(&why));
            }
        });
        why
    }
}

/// The pull request did go to the team, so a word that nothing was changed is only right
/// about the story.
fn problem(key: &StoryKey, why: &str) -> String {
    // What helps while offline is said below, for this move.
    let why = why.replace(OFFLINE, "You're offline. Nothing was changed.");
    let why = why.replace("Nothing was changed.", "The story stays where it is.");
    let text = format!("But there was a problem with the move of {key}: {why}");
    let other_account = service_of(slice::from_ref(key)).says(ACCOUNT_CHANGED);
    // It may be there already, belong to an account that isn't in use, or be gone from the
    // board, or the login may not move it.
    let is_open = why.contains("unclear") || why.contains(NOT_ALLOWED);
    if is_open || why == other_account || why == missing(key) {
        return text;
    }
    format!("{text} {ONCE_MORE}")
}
