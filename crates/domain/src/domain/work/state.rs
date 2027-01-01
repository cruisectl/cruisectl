//! What is saved about a work.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::rules::LOST_TRIES;
use super::{
    AgreedLoss, AnswerRetry, Conversation, Copilot, Files, Fingerprint, Hold, LeftOut, LimitKind,
    LoopRules, MERGES, Need, Open, OrderId, Part, PartOf, RED_TESTS, RERUNS, REVIEWS, RefusedNote,
    Rejection, Spent, Step, StepRecord, TRIALS, TRIES, Tidying, Tree, Waited, Waiting, Why, WorkId,
};
use crate::domain::proof::CriterionId;
use crate::domain::{PrId, Sha, StoryKey};

/// A work and how far it is. [`Work::read`] reads what any version has saved,
/// so a new field needs a default there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "separate facts, each saved under its own name"
)]
pub struct Work {
    pub id: WorkId,
    pub story: StoryKey,
    pub repo: String,
    pub branch: String,
    pub phase: Phase,
    /// How many fixes by an agent there were after a push.
    pub round: u8,
    pub hold: Option<Hold>,
    /// The step that has begun and hasn't ended, as far as we know.
    pub step: Option<StepRecord>,
    /// At most one for each step whose last answer was refused, or for which the user has said how
    /// the next one has to look.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answer_retries: Vec<AnswerRetry>,
    /// The step whose agent had changed nothing, so it was sent on. That happens once, until it
    /// has changed something or the user has had a say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_on: Option<Step>,
    /// The conversation of the agent that writes. A reviewer never gets it.
    pub conversation: Option<Conversation>,
    /// The commit that the branch started from. The work folder exists once
    /// this is known.
    pub base: Option<Sha>,
    /// The newest commit in the work folder.
    pub head: Option<Sha>,
    /// The newest commit on GitHub.
    pub pushed: Option<Sha>,
    /// The commit that our own reviewer has read last.
    pub reviewed: Option<Sha>,
    /// The commit whose app an agent has tried last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tried: Option<Sha>,
    pub pr: Option<PrId>,
    /// Whether the pull request was marked as ready for review when we looked
    /// last.
    pub is_ready: bool,
    /// The user knows that it is ready and still wants the rest to be finished.
    pub is_finishing: bool,
    /// The pull request goes to the team at this moment, so nothing may begin.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_sending: bool,
    /// What is left to do, as far as we know.
    pub open: Vec<Open>,
    /// Orders that an agent has carried out in the folder. GitHub doesn't have
    /// them yet.
    pub carried_out: Vec<Open>,
    /// Open orders for which an agent has changed files without coming to its
    /// end.
    pub begun: Vec<OrderId>,
    /// The files with which the tests failed last. `None` if they passed, or if an older
    /// version ran them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red_files: Option<Tree>,
    /// The number of the next order.
    pub next_order: OrderId,
    /// Comments that the agent rejected. They aren't open any more.
    pub rejected: Vec<Rejection>,
    /// What the merge in the folder may lack, because the user says so.
    #[serde(default)]
    pub agreed_losses: Vec<AgreedLoss>,
    /// What the merges that are committed lack for that reason. Colleagues read it.
    #[serde(default)]
    pub left_out: Vec<LeftOut>,
    /// The notes of the user that the agent did nothing about, until the user has decided.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refused_notes: Vec<RefusedNote>,
    /// The newest notes of the user that were carried out and pushed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub done_notes: Vec<OrderId>,
    /// The rounds before, to notice a standstill.
    pub past: Vec<RoundMark>,
    pub reruns: Vec<Reruns>,
    /// The runs that refused the title before we changed it. They say nothing about the
    /// new one.
    pub refused: Vec<Attempt>,
    /// The checks that have refused a title. Not all of them say it by their name.
    pub title_checks: Vec<KnownCheck>,
    /// The first commit that got no check at all, although there was time for it. As long as
    /// none has got one since, nobody has to wait for the checks of the next one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchecked: Option<Sha>,
    pub spent: Spent,
    /// Since when the phase or the hold is as it is.
    pub since: Timestamp,
    pub files: Files,
    /// The commit that the text of the pull request calls clean.
    pub described: Option<Sha>,
    /// The criteria that the story had then, if somebody knew them.
    pub described_criteria: Option<Vec<CriterionId>>,
    /// An agent has written other words for the description because of a review, and GitHub
    /// doesn't have them yet. Only once it has them, another review can find something else.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_new_words: bool,
    /// What it waits for, if that passes without the user.
    pub wait: Option<Waiting>,
    /// How long it has waited for this commit, once per kind of wait.
    pub waited: Vec<Waited>,
    pub counts: Counts,
    pub copilot: Copilot,
    #[serde(skip_serializing_if = "Tidying::is_default")]
    pub tidying: Tidying,
    /// A part that tells what is only here could not be read once. This stays, since
    /// nobody can tell any more what it was.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_lost: bool,
    /// The user has had the work folder, so not all of the change has to be from an agent.
    /// It is also saved if not, since an older version said nothing about it.
    pub was_taken: bool,
    /// If it is a part of a work that was split.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<PartOf>,
    /// If it was split, all parts but itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Queued,
    /// In this step, or about to begin it.
    Doing(Step),
    /// It is pushed, and GitHub has to say what it thinks of it.
    Checking,
    /// The user can send it to the team.
    Clean,
    WithTeam,
    Merged,
    Dropped,
}

impl Phase {
    /// Whether nothing comes after it.
    pub fn is_over(self) -> bool {
        matches!(self, Self::Merged | Self::Dropped)
    }

    /// Whether no agent has changed files in its way to here, so there are no lines to note.
    pub fn is_before_build(self) -> bool {
        match self {
            Self::Queued => true,
            Self::Doing(step) => matches!(
                step,
                Step::Folder
                    | Step::Prepare
                    | Step::Readiness
                    | Step::Plan
                    | Step::Agree
                    | Step::Reply
            ),
            _ => false,
        }
    }
}

/// What a round started with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundMark {
    pub tree: Tree,
    #[serde(default)]
    pub failures: Vec<Fingerprint>,
    /// Whether an agent tried to fix them since.
    #[serde(default = "yes")]
    pub has_fix: bool,
}

/// How often we started a workflow run again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reruns {
    pub run: u64,
    #[serde(default = "all_reruns")]
    pub times: u8,
    /// The attempt that we replaced last. As long as GitHub still shows it, the
    /// new one is on its way.
    #[serde(default)]
    pub attempt: u32,
}

/// One attempt of a workflow run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub run: u64,
    pub attempt: u32,
}

/// A check that is about the title of the pull request. Two workflows can have checks with
/// the same name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownCheck {
    pub workflow: Option<u64>,
    pub name: String,
}

fn yes() -> bool {
    true
}

fn all_reruns() -> u8 {
    RERUNS
}

/// A count that a saved work lacks counts as used up, so the user is asked the
/// next time that it matters.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a fact of its own, and any of them go together"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default = "Counts::used_up")]
pub struct Counts {
    /// Steps begun so far, for their IDs.
    pub steps: u32,
    /// Tries of the present step that failed.
    pub failed: u8,
    /// Failed runs of our own tests in a row.
    pub red: u8,
    /// Whether the last run of our own tests failed, whatever the user has said since.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_red: bool,
    /// Merges of the main branch since the user had a say.
    pub merges: u8,
    /// How often an agent was told what the present merge lacks of the main branch.
    /// Versions that didn't save this have never told it.
    #[serde(default)]
    pub lost: u8,
    /// Reviews since the user had a say.
    pub reviews: u8,
    /// Trials of the app since the user had a say. Versions that didn't save this have never
    /// tried one.
    #[serde(default, skip_serializing_if = "is_none_yet")]
    pub trials: u8,
    /// Whether the main branch was merged and the tests weren't green since.
    pub is_merged: bool,
    /// Whether we have tried to repair the title of the pull request. There is one try for
    /// each work. Versions that didn't save this have never tried.
    #[serde(default)]
    pub is_retitled: bool,
    /// How often the user allowed the time and the price of a work once more.
    pub more: u32,
    /// How many tokens without a price there were when the user allowed more of them. The next
    /// limit counts from there, since one step can go far beyond one.
    #[serde(default, skip_serializing_if = "is_at_start")]
    pub tokens_before: u64,
    /// All rounds so far whose fix has begun. Nothing sets it back, unlike [`Work::round`].
    /// The loop decides nothing with it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rounds: u32,
    /// Whether a round is planned that isn't in `rounds` yet. Before an agent is free, the
    /// user can plan it anew as often as they like.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_round_due: bool,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
fn is_at_start(tokens: &u64) -> bool {
    *tokens == 0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
fn is_zero(number: &u32) -> bool {
    *number == 0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
fn is_none_yet(number: &u8) -> bool {
    *number == 0
}

impl Counts {
    /// What is safe if nobody knows better.
    pub(super) fn used_up() -> Self {
        Self {
            steps: 0,
            failed: TRIES,
            red: RED_TESTS,
            // Tests that pass would push what an agent may have built only by half.
            is_red: false,
            merges: MERGES,
            lost: LOST_TRIES,
            reviews: REVIEWS,
            trials: TRIALS,
            tokens_before: 0,
            is_merged: true,
            is_retitled: true,
            more: 0,
            rounds: 0,
            is_round_due: false,
        }
    }
}

impl Work {
    /// A work that waits in the queue.
    pub fn new(id: WorkId, story: StoryKey, repo: String, branch: String, now: Timestamp) -> Self {
        Self {
            id,
            story,
            repo,
            branch,
            phase: Phase::Queued,
            round: 0,
            hold: None,
            step: None,
            conversation: None,
            base: None,
            head: None,
            pushed: None,
            reviewed: None,
            tried: None,
            pr: None,
            is_ready: false,
            is_finishing: false,
            is_sending: false,
            open: Vec::new(),
            carried_out: Vec::new(),
            begun: Vec::new(),
            red_files: None,
            next_order: OrderId(1),
            answer_retries: Vec::new(),
            sent_on: None,
            rejected: Vec::new(),
            agreed_losses: Vec::new(),
            left_out: Vec::new(),
            refused_notes: Vec::new(),
            done_notes: Vec::new(),
            past: Vec::new(),
            reruns: Vec::new(),
            refused: Vec::new(),
            title_checks: Vec::new(),
            unchecked: None,
            spent: Spent::default(),
            since: now,
            files: Files::default(),
            described: None,
            described_criteria: None,
            has_new_words: false,
            wait: None,
            waited: Vec::new(),
            counts: Counts::default(),
            copilot: Copilot::default(),
            tidying: Tidying::default(),
            has_lost: false,
            was_taken: false,
            part: None,
            parts: Vec::new(),
        }
    }

    /// Whether the user has ordered or changed nothing since they handed the story over.
    pub fn is_as_ordered(&self) -> bool {
        self.next_order == OrderId(1) && !self.was_taken
    }

    /// Whether a step has begun for it, or may have. Every step is counted, and counts that
    /// got lost aren't these either.
    pub fn has_begun(&self) -> bool {
        self.counts != Counts::default()
    }

    /// The commit that is only here, if there is one.
    pub fn unpushed(&self) -> Option<&Sha> {
        self.head.as_ref().filter(|_| self.head != self.pushed)
    }

    /// Whether the user is asked about a step that only goes on with the right login at GitHub,
    /// so that another one can help, and whether it is still the question that they saw at `seen`.
    pub fn may_change_login(&self, seen: Timestamp) -> bool {
        let asks = self.hold.as_ref().is_some_and(Hold::takes_other_login);
        asks && self.since == seen
    }

    /// Whether it is known which story and which branch it is about.
    pub(super) fn has_place(&self) -> bool {
        ![&self.story.0, &self.repo, &self.branch].contains(&&String::new())
    }

    /// Whether a push has begun that nobody has seen the end of.
    pub fn is_pushing(&self) -> bool {
        let is_push = |record: &StepRecord| record.step == Step::Push && record.attempt > 0;
        self.step.as_ref().is_some_and(is_push)
    }

    /// Whether an agent runs for it or may still run, also while the user is
    /// asked or while it is being stopped.
    pub fn runs_agent(&self) -> bool {
        let may_run = |record: &StepRecord| record.step.needs_agent() && !record.is_gone;
        self.step.as_ref().is_some_and(may_run)
    }

    /// Whether the user has the work folder while a program of the last step may still be
    /// in it.
    pub fn may_be_in_folder(&self) -> bool {
        let may_be = |record: &StepRecord| {
            let is_there = !record.step.needs_login() && record.step != Step::Push;
            is_there && !record.is_gone
        };
        self.hold == Some(Hold::TakenOver) && self.step.as_ref().is_some_and(may_be)
    }

    /// Whether the user has stopped the step that is still open while its program ran.
    pub fn was_stopped(&self) -> bool {
        self.is_held_by_user() && self.step.as_ref().is_some_and(|record| !record.is_lost)
    }

    /// Whether the user has stopped all that ran for it.
    pub(super) fn is_held_by_user(&self) -> bool {
        matches!(self.hold, Some(Hold::Paused | Hold::TakenOver))
    }

    /// Nobody hears any more how the step that is still open went. Only a look can tell.
    pub(super) fn with_lost_end(self) -> Self {
        let step = self.step.map(|record| StepRecord {
            is_lost: true,
            ..record
        });
        Self { step, ..self }
    }

    /// The files with the marks of a conflict that the user has to solve while they have the
    /// folder.
    pub fn conflict_for_user(&self) -> Vec<String> {
        let files = |open: &Open| match open {
            Open::Conflict(files) => files.clone(),
            _ => Vec::new(),
        };
        let open = self.open.iter();
        let open = open.filter(|_| self.hold == Some(Hold::TakenOver));
        open.flat_map(files).collect()
    }

    /// Whether it could go on at once if it had an agent.
    pub fn waits_for_agent(&self) -> bool {
        self.is_under_way() && self.wait.is_some_and(|wait| wait.why == Why::Slot)
    }

    /// Whether it is in a step or between two, without waiting for the user.
    pub(super) fn is_under_way(&self) -> bool {
        // One that was split does nothing before its parts are over, whatever its phase is.
        matches!(self.phase, Phase::Doing(_)) && self.hold.is_none() && !self.is_split()
    }

    /// The limit that all steps together have reached, as a question.
    pub(super) fn limit_reached(&self, rules: &LoopRules) -> Option<Need> {
        let times = u64::from(self.counts.more).saturating_add(1);
        let is_used = |used: u64, limit: u64| used >= limit.saturating_mul(times);
        let price = self.spent.micro_dollars.unwrap_or(0);
        let used = self.spent.unpriced();
        if is_used(self.spent.seconds, rules.seconds) {
            Some(Need::WorkLimit(LimitKind::Time))
        } else if is_used(price, rules.micro_dollars) {
            Some(Need::WorkLimit(LimitKind::Price))
        } else if used.saturating_sub(self.counts.tokens_before) >= rules.tokens {
            Some(Need::TokensUsed {
                used,
                limit: rules.tokens,
            })
        } else {
            None
        }
    }

    /// What all steps together may still cost.
    pub fn micro_dollars_left(&self, rules: &LoopRules) -> u64 {
        self.left(rules.micro_dollars, self.spent.micro_dollars.unwrap_or(0))
    }

    /// How long all steps together may still take.
    pub fn seconds_left(&self, rules: &LoopRules) -> u64 {
        self.left(rules.seconds, self.spent.seconds)
    }

    fn left(&self, limit: u64, used: u64) -> u64 {
        let times = u64::from(self.counts.more).saturating_add(1);
        limit.saturating_mul(times).saturating_sub(used)
    }

    /// An ID that this work has never had. The time keeps it apart even if the
    /// count was lost, the count if the clock was set back.
    pub(super) fn next_id(&self, now: Timestamp) -> Uuid {
        // 62 bits of a random UUID are free here; the others name its version.
        const TIME: u64 = (1 << 45) - 1;
        let time = now.as_millisecond().cast_unsigned() & TIME;
        let count = u64::from(self.counts.steps) & 0xffff;
        Uuid::from_u128(self.id.0.as_u128() ^ u128::from(time << 16 | count))
    }
}
