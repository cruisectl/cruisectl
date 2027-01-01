//! `:answers`: an AI prepares answers to the comments in the user's own pull request. Only they
//! see them, and nothing gets to GitHub before they have read it in a form.

use uuid::Uuid;

use super::{App, Effect};
use crate::domain::replies::PutReplyAway;
use crate::domain::{AiRequest, Pr, PrId, Subject, Thread};
use crate::ui::command::Cmd;
use crate::ui::hits::Target;
use crate::ui::notices::{PR_IS_OVER, WHY_NO_PR, WHY_PR_IS_OVER};
use crate::ui::screens::detail::Detail;

/// For the menu that a right click opens.
const GET: &str = "Prepare answers with an AI (:answers)";
const STOP: &str = "Stop preparing answers (:answers)";

/// Why there is nothing that an AI could answer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoAnswers {
    NoPr,
    OtherTab,
    NotYours,
    Closed,
    NotRead,
    NobodyWaits,
}

impl NoAnswers {
    fn message(self) -> &'static str {
        match self {
            Self::NoPr | Self::OtherTab => "Open the Review tab of your pull request first.",
            Self::NotYours => "This isn't your pull request, so its comments don't wait for you.",
            Self::Closed => PR_IS_OVER,
            Self::NotRead => "The comments aren't here yet. Try again in a moment.",
            Self::NobodyWaits => "No comment of a colleague waits for you here.",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Self::NoPr => WHY_NO_PR,
            Self::OtherTab => "only in the Review tab",
            Self::NotYours => "it isn't your pull request",
            Self::Closed => WHY_PR_IS_OVER,
            Self::NotRead => "the comments aren't here yet",
            Self::NobodyWaits => "no comment waits for you",
        }
    }
}

impl App {
    /// The same command again stops it.
    pub(super) fn run_answers(&mut self) -> Vec<Effect> {
        // Also once the pull request is closed: it goes on, and costs usage.
        if let Some(id) = self.answers_under_way() {
            return self.story_part().stop_ai(id);
        }
        let pr = match self.pr_for_answers() {
            Ok(pr) => pr,
            Err(why) => {
                self.front.messages.inform(why.message());
                return Vec::new();
            }
        };
        let request = AiRequest::Replies {
            id: Uuid::new_v4(),
            pr,
            agreed: None,
        };
        let account = self.account();
        self.send_to_ai(account, request)
    }

    /// Puts the answer under the cursor away, or brings it back. `None` if there is none.
    pub(super) fn turn_answer(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let wish = self.answer_to_turn(cmd)?;
        let at = Subject::Replies(wish.pr.clone());
        let request = AiRequest::PutReplyAway(Box::new(wish));
        Some(self.story_part().ask_about_said(at, request, "The answer"))
    }

    fn answer_to_turn(&self, cmd: Cmd) -> Option<PutReplyAway> {
        if cmd != Cmd::Stop {
            return None;
        }
        let (detail, snapshot) = (self.detail.as_ref()?, self.snapshot.as_ref()?);
        detail.answer_to_turn(snapshot)
    }

    /// Why there is nothing to answer, for the menu with all actions.
    pub(super) fn no_answers(&self) -> Option<&'static str> {
        self.pr_for_answers().err().map(NoAnswers::short)
    }

    fn pr_for_answers(&self) -> Result<PrId, NoAnswers> {
        let (detail, pr) = self.pr_in_review()?;
        if !self.is_own_pr(&pr.id) {
            return Err(NoAnswers::NotYours);
        }
        if !pr.is_open() {
            return Err(NoAnswers::Closed);
        }
        let talk = detail.looks().talk(&pr.id).ok_or(NoAnswers::NotRead)?;
        // The engine says what to do if nobody knows whether somebody waits.
        let is_unclear = talk.is_cut || talk.threads.iter().any(|thread| thread.unread > 0);
        if !is_unclear && !talk.threads.iter().any(Thread::waits_for_author) {
            return Err(NoAnswers::NobodyWaits);
        }
        Ok(pr.id.clone())
    }

    fn pr_in_review(&self) -> Result<(&Detail, &Pr), NoAnswers> {
        let both = self.detail.as_ref().zip(self.snapshot.as_ref());
        let (detail, snapshot) = both.ok_or(NoAnswers::NoPr)?;
        let pr = detail.pr_in_review(snapshot).ok_or(NoAnswers::OtherTab)?;
        Ok((detail, pr))
    }

    /// For the pull request in front.
    fn answers_under_way(&self) -> Option<Uuid> {
        let (_, of) = self.pr_in_review().ok()?;
        let ai = &self.new_stories.ai;
        ai.under_way(self.snapshot.as_ref(), |wanted| match wanted {
            AiRequest::Replies { id, pr, .. } if *pr == of.id => Some(*id),
            _ => None,
        })
    }

    /// The hints have no room for it.
    pub(super) fn answers_entry(&self) -> Option<(String, Target)> {
        if self.shows_no_item() {
            return None;
        }
        let text = if self.answers_under_way().is_some() {
            STOP
        } else {
            self.pr_for_answers().ok()?;
            GET
        };
        Some((text.into(), Target::Cmd(Cmd::PrepareAnswers)))
    }
}
