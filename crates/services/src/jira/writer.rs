//! What all changes of stories share.

use std::time::Duration;

use reqwest::Method;
use serde_json::Value;

use super::board::{Board, sprints};
use super::client::{Answer, Client, NotDone};
use super::error::without_reason;
use super::limit::Limit;
use super::memory::Memory;
use super::outline::Outline;
use super::own::Own;
use super::wire::{issue_id, number};
use crate::clock::{Clock, Moment};
use crate::domain::IssueId;
use crate::ports::{LOOK_AT_STORY, PortError};

/// How long a comparison with what others did counts.
const FRESH: Duration = Duration::from_secs(1);

/// How often the stories are read again if they got too old.
const MOST_ROUNDS: usize = 3;

/// The engine puts the names of the stories before a reason, and cuts a line after 300
/// characters. A step without its end helps nobody.
const LONGEST_WITH_ADVICE: usize = 250;

/// Counts how often the stories were read for the same request.
#[derive(Default)]
pub(super) struct Rounds(usize);

impl Rounds {
    /// Call this when the stories got too old before the request.
    pub fn again(&mut self) -> Result<(), PortError> {
        self.0 += 1;
        if self.0 <= MOST_ROUNDS {
            return Ok(());
        }
        let text = "Jira answers too slowly to do this safely.";
        Err(PortError::NotSent(text.into()))
    }
}

/// Makes one change.
pub struct Writer<'a> {
    pub(super) client: &'a Client,
    /// The ID of the user.
    pub(super) me: &'a str,
    pub(super) board: u64,
    pub(super) clock: &'a Clock,
    /// For all requests of the change.
    pub(super) limit: Limit,
    pub(super) memory: &'a Memory,
    pub(super) own: &'a Own,
}

impl Writer<'_> {
    pub(super) fn now(&self) -> Moment {
        Moment::now(self.clock)
    }

    /// Asks Jira only if no fetch has read the board yet.
    pub(super) async fn outline(&self) -> Result<Outline, PortError> {
        if let Some(outline) = self.memory.outline() {
            return Ok(outline);
        }
        let mut board = Board::read(self.client, self.board, None).await?;
        let sprints = if board.parts.sprints {
            match sprints(self.client, self.board).await {
                // The guess was wrong.
                Err(failure) if failure.status == Some(400) && board.is_guess => {
                    board.has_no_sprints();
                    Vec::new()
                }
                sprints => sprints?,
            }
        } else {
            Vec::new()
        };
        let outline = Outline::of_board(&board, sprints);
        self.memory.keep_outline(outline.clone());
        Ok(outline)
    }

    /// Whether what we knew about a story at that time still counts.
    pub(super) fn is_fresh(&self, seen: Option<Moment>) -> bool {
        seen.is_some_and(|seen| self.now().since(seen) <= FRESH)
    }

    /// Sends a change of these stories. `None` if Jira didn't get it, because
    /// its turn came too long after we have `seen` where they are: someone else
    /// may have moved them meanwhile, so they have to be compared again.
    pub(super) async fn send(
        &self,
        ids: &[IssueId],
        seen: Option<Moment>,
        (method, path): (Method, &str),
        body: &Value,
    ) -> Result<Option<Answer>, NotDone> {
        let turn = self.client.turn(self.limit).await?;
        if !self.is_fresh(seen) {
            return Ok(None);
        }
        self.own.note(ids, self.now());
        let sent = self
            .client
            .change(turn, (method, path, &[]), body, self.limit);
        let sent = sent.await.map(Some);
        // Without stories, this is about the sprint.
        if ids.is_empty() {
            return sent;
        }
        sent.map_err(NotDone::with_advice)
    }

    /// The stories that Jira left out of a change, and why. A 207 looks like a
    /// success, but tells about each story.
    pub(super) fn left_out(
        &self,
        answer: &Answer,
        ids: &[IssueId],
    ) -> Result<Vec<(IssueId, String)>, PortError> {
        if answer.status != 207 {
            return Ok(Vec::new());
        }
        let entries = answer.body.as_ref().and_then(|x| x["entries"].as_array());
        let entries: Vec<&Value> = entries.into_iter().flatten().collect();
        let mut left_out = Vec::new();
        for id in ids {
            let is_it = |x: &&&Value| issue_id_of(x).as_ref() == Some(id);
            let entry = entries.iter().find(is_it);
            let status = entry.and_then(|entry| number(&entry["status"]));
            let (Some(entry), Some(status)) = (entry, status) else {
                let text = "Jira's answer doesn't tell what became of every story.";
                return Err(PortError::Other(text.into()));
            };
            if !(200..300).contains(&status) {
                left_out.push((id.clone(), self.why(entry, status)));
            }
        }
        Ok(left_out)
    }

    fn why(&self, entry: &Value, status: u64) -> String {
        let errors = entry["errors"].as_array().into_iter().flatten();
        let errors: Vec<&str> = errors.filter_map(Value::as_str).collect();
        let text = self.client.presentable(&errors.join(" "));
        if text.is_empty() {
            return advised(&without_reason(status));
        }
        advised(&text)
    }
}

impl NotDone {
    /// Only Jira knows more about a rule of its own. The other refusals say
    /// what to do already.
    fn with_advice(mut self) -> Self {
        if let (Some(400 | 409 | 422), PortError::Refused(why)) = (self.status, &mut self.error) {
            *why = advised(why);
        }
        self
    }
}

/// Adds what to do to Jira's words, which can end without a full stop.
fn advised(why: &str) -> String {
    let is_whole = why.ends_with(['.', '!', '?', '…']);
    let stop = if is_whole { "" } else { "." };
    let text = format!("{why}{stop} {LOOK_AT_STORY}");
    if text.chars().count() > LONGEST_WITH_ADVICE {
        return why.into();
    }
    text
}

fn issue_id_of(entry: &Value) -> Option<IssueId> {
    issue_id(&serde_json::json!({ "id": entry["issueId"] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine cuts a long line at its end, where the step is.
    #[test]
    fn a_step_that_would_be_cut_is_left_out() {
        let short = "a".repeat(200);
        assert_eq!(
            advised(&short),
            format!("{short}. Look at the story in Jira.")
        );
        for long in ["a".repeat(285), format!("{}…", "a".repeat(299))] {
            assert_eq!(advised(&long), long);
        }
    }
}
