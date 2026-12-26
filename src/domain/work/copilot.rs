//! The review by Copilot that the loop asks for.
//!
//! Each one can cost money. So one commit gets one request, and a second one only if the
//! first review broke off. If none comes, the work goes on with our own review and says so.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{Hold, Phase, StepRecord, Work};
use crate::domain::checks::quoted;
use crate::domain::{CopilotReview, Gap, Sha, is_copilot};

/// Requests for one commit that Copilot takes.
const REQUESTS: u8 = 2;
/// Refused requests for one commit if GitHub says that it is only for now.
const TRIES_WHILE_BUSY: u8 = 6;
/// The same if nobody knows whether it lasts.
const TRIES_IN_DOUBT: u8 = 2;
/// GitHub shows a request or a review by then, and what was refused can work again.
const TIME_BETWEEN: SignedDuration = SignedDuration::from_mins(10);

const NO_ANSWER: &str = "Copilot was asked, but GitHub shows no review.";
const NO_PROOF: &str = "Nothing in Copilot's review shows that it has read the change.";
pub const COPILOT_NOT_IN_SETTINGS: &str = "Your settings don't ask Copilot any more.";

/// How long GitHub refuses a review by Copilot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// Until somebody changes the plan, the rights or the settings on GitHub.
    Lasting,
    ForNow,
    /// GitHub doesn't say.
    Unknown,
}

/// How far the review by Copilot is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copilot {
    /// The commit that the rest is about, but not `off`.
    head: Option<Sha>,
    /// The requests that GitHub took.
    asked: u8,
    /// The requests that it refused.
    refused: u8,
    /// When the last one of them was sent.
    at: Timestamp,
    /// Why there is no review yet, or none at all.
    why: Option<String>,
    /// Nobody asks for this commit any more.
    is_left_out: bool,
    off: Option<Off>,
}

/// Why nobody asks Copilot any more in this work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Off {
    ByUser,
    Refused(String),
}

/// What the user sees of it, if their settings ask Copilot. The texts are safe to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopilotPart {
    /// It is asked for each commit that is pushed.
    Asks,
    /// GitHub refused a request, and there will be another one.
    AsksAgain(String),
    /// The newest commit gets none. The next one does.
    LeftOut(String),
    /// This work gets none any more.
    Off(String),
    /// The same, because the user wants it so.
    OffByUser,
}

/// The same, with what the user can do about it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopilotView {
    pub part: CopilotPart,
    /// Whether the work asks what to do about it.
    pub is_question: bool,
    /// They can have it asked, or asked once more.
    pub can_ask: bool,
    /// The work can go on without it.
    pub can_skip: bool,
}

/// What to do about a review that is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Missing {
    Wait,
    Ask,
    LeaveOut(String),
}

impl Copilot {
    pub fn part(&self) -> CopilotPart {
        let why = || self.why.clone().unwrap_or_default();
        match &self.off {
            Some(Off::ByUser) => CopilotPart::OffByUser,
            Some(Off::Refused(why)) => CopilotPart::Off(why.clone()),
            None if self.is_left_out => CopilotPart::LeftOut(why()),
            None if self.why.is_some() => CopilotPart::AsksAgain(why()),
            None => CopilotPart::Asks,
        }
    }

    /// Whether this commit may still get a request.
    pub(super) fn may_ask(&self, head: Option<&Sha>) -> bool {
        self.off.is_none() && !(self.is_left_out && self.is_about(head))
    }

    /// Whether the work goes on without a review of this commit.
    pub fn is_missing(&self, head: &Sha) -> bool {
        if self.is_about(Some(head)) {
            self.is_left_out
        } else {
            self.off.is_some()
        }
    }

    /// Whether the work was to get a review of this commit and nobody has given up on it.
    pub(super) fn is_expected(&self, head: Option<&Sha>) -> bool {
        let has_begun = self.asked > 0 || self.refused > 0;
        has_begun && self.is_about(head) && self.may_ask(head)
    }

    /// Whether this gap doesn't count, because the work does without Copilot. A review that is
    /// on its way still does, unless the user doesn't want to wait for it.
    pub(super) fn ignores(&self, gap: &Gap, head: Option<&Sha>) -> bool {
        match gap {
            Gap::AiReviewPending(_) => is_about_copilot(gap) && self.is_off_by_user(),
            _ => is_about_copilot(gap) && !self.may_ask(head),
        }
    }

    /// Whether another request for this commit would only cost more. `None` if nobody can
    /// tell yet.
    pub fn has_enough(&self, head: &Sha, review: &CopilotReview) -> Option<bool> {
        let asked = self.requests(head);
        match review {
            CopilotReview::NotRead => None,
            CopilotReview::Waiting | CopilotReview::Finished | CopilotReview::Refused(_) => {
                Some(true)
            }
            CopilotReview::None | CopilotReview::Old => Some(asked > 0),
            CopilotReview::Unclear(_) => Some(asked == 0 || asked >= REQUESTS),
        }
    }

    /// The requests for this commit that we know of.
    pub(super) fn requests(&self, head: &Sha) -> u8 {
        if self.is_about(Some(head)) {
            self.asked
        } else {
            0
        }
    }

    /// What to do if GitHub shows something else than a review that is running or done.
    pub(super) fn missing(&self, review: &CopilotReview, now: Timestamp) -> Missing {
        let gap = now.duration_since(self.at);
        let is_new = gap >= SignedDuration::ZERO && gap < TIME_BETWEEN;
        match review {
            CopilotReview::Refused(says) if self.asked > 0 => Missing::LeaveOut(format!(
                "Copilot says: {}.",
                quoted(says.trim_end_matches('.'))
            )),
            CopilotReview::Unclear(_) if self.asked >= REQUESTS => {
                Missing::LeaveOut(NO_PROOF.into())
            }
            CopilotReview::Unclear(_) if self.asked > 0 => Missing::Ask,
            _ if is_new => Missing::Wait,
            _ if self.asked > 0 => Missing::LeaveOut(NO_ANSWER.into()),
            _ => Missing::Ask,
        }
    }

    pub(super) fn is_off(&self) -> bool {
        self.off.is_some()
    }

    pub(super) fn is_off_by_user(&self) -> bool {
        self.off == Some(Off::ByUser)
    }

    fn is_about(&self, head: Option<&Sha>) -> bool {
        head.is_some() && self.head.as_ref() == head
    }

    fn about(self, head: Option<&Sha>) -> Self {
        if self.is_about(head) {
            return self;
        }
        Self {
            head: head.cloned(),
            off: self.off,
            ..Self::default()
        }
    }

    /// GitHub has a request for the commit of this step, whoever has sent it.
    pub(super) fn was_asked(self, record: &StepRecord) -> Self {
        let copilot = self.about(record.before.head.as_ref());
        let asked = if record.attempt > 0 {
            copilot.asked.saturating_add(1)
        } else {
            copilot.asked.max(1)
        };
        Self {
            asked,
            at: record.began,
            why: None,
            ..copilot
        }
    }

    pub(super) fn was_refused(self, record: &StepRecord, why: &str, refusal: Refusal) -> Self {
        let copilot = self.about(record.before.head.as_ref());
        let refused = copilot.refused.saturating_add(1);
        let is_used_up = match refusal {
            Refusal::Lasting => true,
            Refusal::ForNow => refused >= TRIES_WHILE_BUSY,
            Refusal::Unknown => refused >= TRIES_IN_DOUBT,
        };
        let off = (refusal == Refusal::Lasting).then(|| Off::Refused(why.into()));
        Self {
            refused,
            at: record.began,
            why: Some(why.into()),
            is_left_out: is_used_up,
            off: copilot.off.or(off),
            ..copilot
        }
    }

    pub(super) fn left_out(self, head: Option<&Sha>, why: String) -> Self {
        Self {
            why: Some(why),
            is_left_out: true,
            ..self.about(head)
        }
    }

    pub(super) fn not_in_settings(self, head: Option<&Sha>) -> Self {
        self.left_out(head, COPILOT_NOT_IN_SETTINGS.into())
    }

    /// The user wants none any more. `is_waiting` if this commit hasn't got its review yet.
    pub(super) fn off_by_user(self, head: Option<&Sha>, is_waiting: bool) -> Self {
        let copilot = self.about(head);
        Self {
            is_left_out: copilot.is_left_out || is_waiting,
            off: Some(Off::ByUser),
            ..copilot
        }
    }
}

impl Work {
    /// `None` if Copilot has nothing to do with it. `asks` is what the settings say now.
    pub fn copilot_view(&self, asks: bool) -> Option<CopilotView> {
        let is_question = self.asks_about_copilot();
        if !asks && !is_question {
            return None;
        }
        let is_with_others = self.phase == Phase::WithTeam || self.hold == Some(Hold::TakenOver);
        let may = !self.phase.is_over() && !is_with_others;
        let part = self.copilot.part();
        let is_on = matches!(part, CopilotPart::Asks | CopilotPart::AsksAgain(_));
        Some(CopilotView {
            is_question,
            can_ask: may && asks && (is_question || !is_on),
            can_skip: may && (is_question || !self.copilot.is_off()),
            part,
        })
    }
}

/// Whether it is about a review by Copilot, and by nobody else.
pub(super) fn is_about_copilot(gap: &Gap) -> bool {
    match gap {
        Gap::AiReviewPending(who)
        | Gap::AiReviewOutdated(who)
        | Gap::AiReviewUnclear { who, .. } => is_copilot(who),
        _ => false,
    }
}
