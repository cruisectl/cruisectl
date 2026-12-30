//! The review by Copilot that the loop asks for.
//!
//! Each one can cost money. So one commit gets one request, and a second one only if Copilot
//! met an error or the user wants it. If none comes, the work goes on with our own review and
//! says so.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{Hold, Phase, StepRecord, Work, Yield};
use crate::domain::checks::quoted;
use crate::domain::{CopilotReview, Gap, Sha, is_copilot};

/// Requests for one commit, if Copilot meets an error at the first one.
const REQUESTS: u8 = 2;
/// Refused requests for one commit if GitHub says that it is only for now.
const TRIES_WHILE_BUSY: u8 = 6;
/// The same if nobody knows whether it lasts.
const TRIES_IN_DOUBT: u8 = 2;
/// GitHub shows a request or a review by then, and what was refused can work again.
const TIME_BETWEEN: SignedDuration = SignedDuration::from_mins(10);

const NO_ANSWER: &str = "Copilot was asked, but GitHub shows no review.";
const NOT_READABLE: &str = "What was saved about Copilot here can't be read.";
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
    /// The user wants a request for this commit, whatever Copilot said about it before.
    is_wanted: bool,
    /// Copilot was at it already when that request was to go out. So whatever it says now is
    /// news to the user.
    has_found_one: bool,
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
    /// Only the user can tell whether what Copilot says is a review. It begins like this.
    Judge(String),
}

impl Copilot {
    /// If nobody knows what was here, nobody pays for it either.
    pub(super) fn not_readable() -> Self {
        Self {
            off: Some(Off::Refused(NOT_READABLE.into())),
            ..Self::default()
        }
    }

    /// Begins anew for this commit, because the user says so.
    pub(super) fn wanted(head: Option<&Sha>) -> Self {
        Self {
            head: head.cloned(),
            is_wanted: true,
            ..Self::default()
        }
    }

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
        self.is_about(head) && self.may_ask(head)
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
            CopilotReview::Waiting | CopilotReview::Finished => Some(true),
            CopilotReview::Refused(_) | CopilotReview::Unclear(_) => {
                Some(!self.is_still_wanted(Some(head)))
            }
            CopilotReview::BrokeOff(_) => Some(self.has_used_up(asked)),
            CopilotReview::None | CopilotReview::Old => Some(asked > 0),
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
        // GitHub can still show what Copilot said before the user wanted another request.
        let is_repeated = self.is_wanted && self.asked > 0;
        let quote = |says: &str| {
            let says = quoted(says.trim_end_matches('.'));
            format!("Copilot says: {says}.")
        };
        match review {
            CopilotReview::BrokeOff(_) if is_new => Missing::Wait,
            CopilotReview::Refused(_) | CopilotReview::Unclear(_) if is_repeated && is_new => {
                Missing::Wait
            }
            CopilotReview::Refused(_) | CopilotReview::Unclear(_)
                if self.is_still_wanted(self.head.as_ref()) =>
            {
                if is_new {
                    Missing::Wait
                } else {
                    Missing::Ask
                }
            }
            CopilotReview::Refused(says) => Missing::LeaveOut(quote(says)),
            CopilotReview::Unclear(says) => Missing::Judge(says.clone()),
            CopilotReview::BrokeOff(says) if self.has_used_up(self.asked) => {
                Missing::LeaveOut(quote(says))
            }
            CopilotReview::BrokeOff(_) => Missing::Ask,
            _ if is_new => Missing::Wait,
            _ if self.asked > 0 => Missing::LeaveOut(NO_ANSWER.into()),
            _ => Missing::Ask,
        }
    }

    /// Whether there is no request left after an error. A yes of the user is good for one.
    fn has_used_up(&self, asked: u8) -> bool {
        asked >= if self.is_wanted { 1 } else { REQUESTS }
    }

    /// Whether the user wants a request for this commit all the same, and GitHub hasn't taken
    /// it yet.
    fn is_still_wanted(&self, head: Option<&Sha>) -> bool {
        self.is_wanted && self.asked == 0 && !self.has_found_one && self.is_about(head)
    }

    /// The user knows only what Copilot had said before this review began.
    pub(super) fn with_running(self) -> Self {
        Self {
            has_found_one: true,
            ..self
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

    /// What the step that asks for a review gave. `None` if that doesn't belong to it.
    pub(super) fn learn(self, record: &StepRecord, result: &Yield) -> Option<Self> {
        match result {
            Yield::Nothing => Some(self.was_there(record)),
            Yield::CopilotAsked => Some(self.was_asked(record)),
            Yield::CopilotRefused { why, refusal } => Some(self.was_refused(record, why, *refusal)),
            _ => None,
        }
    }

    /// GitHub has taken our request for the commit of this step, or may have.
    pub(super) fn was_asked(self, record: &StepRecord) -> Self {
        let copilot = self.about(record.before.head.as_ref());
        Self {
            asked: copilot.asked.saturating_add(1),
            at: record.began,
            why: None,
            ..copilot
        }
    }

    /// Somebody else has asked. That can have been for the commit before, and then this one
    /// still needs a request.
    pub(super) fn was_there(self, record: &StepRecord) -> Self {
        Self {
            at: record.began,
            why: None,
            has_found_one: true,
            ..self.about(record.before.head.as_ref())
        }
    }

    /// `None` if it is known already that there is a review of this commit. Later requests
    /// for it would only cost more.
    pub(super) fn has_come(&self, head: &Sha) -> Option<Self> {
        let copilot = self.clone().about(Some(head));
        self.is_missing(head).then(|| Self {
            asked: copilot.asked.max(1),
            why: None,
            is_left_out: false,
            ..copilot
        })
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
        let may = !self.phase.is_over() && !is_with_others && !self.is_split();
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
pub(in crate::domain) fn is_about_copilot(gap: &Gap) -> bool {
    match gap {
        Gap::AiReviewPending(who)
        | Gap::AiReviewOutdated(who)
        | Gap::AiReviewUnclear { who, .. } => is_copilot(who),
        _ => false,
    }
}

/// What Copilot says in a review that proves nothing, if nothing else is in doubt.
pub(super) fn unclear_review(gaps: &[Gap]) -> Option<&str> {
    match gaps {
        [Gap::AiReviewUnclear { who, says }] if is_copilot(who) => Some(says),
        _ => None,
    }
}
