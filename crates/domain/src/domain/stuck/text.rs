//! The words for a reason: a short text for a row, and a sentence that says what to do next.

use std::fmt;

use super::{StuckAgent, StuckBy, StuckReason, StuckTurn, StuckUnread};
use crate::clean::{clean, cut_to};
use crate::domain::checks::quoted;
use crate::domain::numbers::StopKind;
use crate::domain::{How, MergeBlock, Need, RunState, Wants};

/// So many characters of a name of a person, a program or a project.
const LONGEST_NAME: usize = 40;

// A call says the same about an agent, since both follow its name.
pub(in crate::domain) const ASKS_YOU: &str = "asks you";
pub(in crate::domain) const TURN_DONE: &str = "is done with its turn";
pub(in crate::domain) const USED_UP: &str = "stopped at its usage limit";
pub(in crate::domain) const LIMIT_OVER: &str = "waits for you after its usage limit";
pub(in crate::domain) const FAILED: &str = "failed";
pub(in crate::domain) const STALLED: &str = "has stalled";
pub(in crate::domain) const FINISHED: &str = "has finished";
const OWN_REVIEW: &str = "Your review is missing";

impl StuckBy {
    /// Without the time, which only the UI can tell in the time zone of the user.
    pub fn short(&self) -> String {
        match self {
            Self::Agent { name, stands } => stands.short(&agent(name.as_deref())),
            Self::Check {
                name,
                workflow,
                state,
                need,
                waits_for,
            } => {
                let of = workflow.as_ref().filter(|workflow| *workflow != name);
                let of = of.filter(|workflow| !clean(workflow).trim().is_empty());
                let of = of.map(|workflow| format!(" of {}", quoted(workflow)));
                let need = match need {
                    Need::Optional => ", not required",
                    Need::Required | Need::Unknown => "",
                };
                let (of, stands) = (of.unwrap_or_default(), check(*state, waits_for));
                format!("{}{of} {stands}{need}", named("a check", name))
            }
            Self::ChangesWanted(who) => format!("{} wants changes", person(who)),
            Self::ReviewOf(who) | Self::AiReviewOf(who) => {
                format!("the review by {} is missing", person(who))
            }
            Self::Comments { by, count: 1 } => format!("a comment by {} is open", person(by)),
            Self::Comments { by, count } => format!("{count} comments by {} are open", person(by)),
            Self::AiComments(1) => "a comment of an AI is open".into(),
            Self::AiComments(count) => format!("{count} comments of an AI are open"),
            Self::UnreadThreads(1) => "1 open thread".into(),
            Self::UnreadThreads(count) => format!("{count} open threads"),
            Self::Weakened(1) => "a change may weaken the checks".into(),
            Self::Weakened(count) => format!("{count} changes may weaken the checks"),
            Self::Merge(block) => block.short(),
            Self::ClosedUnmerged => "closed without a merge".into(),
            Self::NoMoveRight(project) => {
                format!("you may not move stories of {}", person(project))
            }
        }
    }

    /// The same with a capital. The names of agents and people stay as they are.
    fn headline(&self) -> String {
        let short = self.short();
        if matches!(
            self,
            Self::Agent { name: Some(_), .. } | Self::ChangesWanted(_)
        ) {
            return short;
        }
        let mut rest = short.chars();
        let first = rest.next().into_iter().flat_map(char::to_uppercase);
        first.chain(rest.clone()).collect()
    }

    /// What it is, as a sentence without its end.
    fn sentence(&self) -> String {
        if let Self::Merge(block) = self {
            // Its next step comes after the first full stop, and no name is in there.
            let text = block.to_string();
            let end = text.find(". ").unwrap_or(text.len());
            return text[..end].into();
        }
        self.headline()
    }

    /// What the user can do about it if it is their turn.
    fn next(&self) -> &'static str {
        match self {
            Self::Agent { stands, .. } => stands.next(),
            Self::Check { state, .. } => match state {
                None => "Find out what it waits for.",
                Some(RunState::Queued | RunState::Running) => "Wait for it.",
                Some(RunState::WaitingForApproval) => "Approve it, or ask somebody who may.",
                Some(RunState::ActionRequired) => "Look at it on GitHub.",
                Some(RunState::Cancelled | RunState::Stale) => "Start it again.",
                Some(_) => "Open it to see why.",
            },
            Self::ChangesWanted(_) => "Make them and ask again.",
            Self::ReviewOf(_) => "Give it.",
            Self::AiReviewOf(_) => "Wait for it.",
            Self::Comments { .. } | Self::UnreadThreads(_) => "Read and answer.",
            Self::AiComments(_) => "Fix what they name, or reject it with a reason.",
            Self::ClosedUnmerged => "Open it again, or begin a new one.",
            Self::Weakened(_) => "Say why that is fine, or have it undone.",
            Self::NoMoveRight(_) => "Ask somebody who may.",
            // It has a sentence of its own.
            Self::Merge(_) => "",
        }
    }
}

impl StuckReason {
    fn is_own_review(&self) -> bool {
        matches!(
            (&self.why, &self.turn),
            (StuckBy::ReviewOf(_), StuckTurn::You)
        )
    }

    /// What it is, for a row.
    pub fn headline(&self) -> String {
        if self.is_own_review() {
            OWN_REVIEW.into()
        } else {
            self.why.headline()
        }
    }
}

impl fmt::Display for StuckReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = if self.is_own_review() {
            OWN_REVIEW.into()
        } else {
            self.why.sentence()
        };
        let is_review = matches!(self.why, StuckBy::ReviewOf(_));
        let next = match &self.turn {
            StuckTurn::You => match &self.why {
                StuckBy::Merge(block) => return block.fmt(f),
                why => why.next().into(),
            },
            StuckTurn::Person(_) if is_review => "Remind them.".into(),
            StuckTurn::Person(name) => format!("It's up to {}.", person(name)),
            StuckTurn::Somebody => match &self.why {
                StuckBy::ReviewOf(_) => "Give it if you are in that team, or remind them.".into(),
                StuckBy::NoMoveRight(_) | StuckBy::Merge(MergeBlock::NoRight) => {
                    "Ask somebody who may.".into()
                }
                _ => "Remind whoever was asked.".into(),
            },
            StuckTurn::Agent(None) => "An agent is at it.".into(),
            StuckTurn::Agent(name) => format!("{} is at it.", agent(name.as_deref())),
            StuckTurn::Nobody => "Wait for it.".into(),
        };
        write!(f, "{what}. {next}")
    }
}

impl StuckAgent {
    fn short(&self, agent: &str) -> String {
        let does = match self {
            Self::Asks(Wants::Unknown | Wants::Answer) => ASKS_YOU,
            Self::Asks(Wants::Permission) => "asks for a permission",
            Self::Asks(Wants::Login) => "needs a login",
            Self::Asks(Wants::Turn) => TURN_DONE,
            Self::Asks(Wants::GoOn) => LIMIT_OVER,
            Self::UsageLimit { goes_on: true } => "waits for the end of its usage limit",
            Self::UsageLimit { goes_on: false } => USED_UP,
            Self::Failed => FAILED,
            Self::Stalled => STALLED,
            Self::Finished => FINISHED,
            Self::Ended(How::Stopped) => "was stopped by you",
            Self::Ended(How::EngineStopped | How::EngineLost) => "ended with cruisectl",
            Self::Stopped(kind) => stopped(*kind),
            Self::Trouble(why) => {
                // The sentence around it has its own end.
                let why = quoted(why.trim_end().trim_end_matches('.'));
                return format!("{agent} can't go on: {why}");
            }
            Self::IsClean => "is done, and its work can go to the team",
            Self::WaitsToBegin(None | Some(0)) => "waits to begin",
            Self::WaitsToBegin(Some(1)) => "waits to begin after 1 other story",
            Self::WaitsToBegin(Some(others)) => {
                return format!("{agent} waits to begin after {others} other stories");
            }
            Self::WaitsForGitHub => "waits for GitHub",
            Self::Waits(wait) => return format!("{agent} waits: {}", wait.why),
        };
        format!("{agent} {does}")
    }

    fn next(&self) -> &'static str {
        match self {
            Self::Asks(Wants::Login) => "Log it in.",
            Self::Asks(Wants::Turn) | Self::Finished => "Look at what it did.",
            Self::Asks(Wants::GoOn) => "Let it go on.",
            Self::Asks(_) => "Answer it.",
            Self::UsageLimit { goes_on: false } => "Go on when you can use it again.",
            Self::Failed | Self::Stalled | Self::Trouble(_) => "Open it to see why.",
            Self::Ended(_) => "Go on with it, or start an agent again.",
            Self::Stopped(StopKind::Paused) => "Let it go on when you like.",
            Self::Stopped(StopKind::TakenOver) => "Hand it back when you are done.",
            Self::Stopped(_) => "Open it to see what it needs.",
            Self::IsClean => "Send it to the team.",
            Self::UsageLimit { goes_on: true }
            | Self::WaitsToBegin(_)
            | Self::WaitsForGitHub
            | Self::Waits(_) => "Wait for it.",
        }
    }
}

/// Only the kind, never the words of an agent.
fn stopped(kind: StopKind) -> &'static str {
    match kind {
        StopKind::StoryNotReady => "asks about the story first",
        StopKind::StoryNotChecked => "couldn't check whether the story is ready",
        StopKind::ChecksNotAgreed => "asks how to check the story",
        StopKind::ChecksNotSettled => "couldn't settle how to check the story",
        StopKind::GaveUp => "gave up",
        StopKind::NothingBuilt => "changed nothing",
        StopKind::NoProgress => "makes no progress",
        StopKind::RoundsUsed => "has used up its rounds",
        StopKind::TestsRed => "can't get the tests to pass",
        StopKind::ChecksNotGreen => "needs you for a check",
        StopKind::NotProven => "can't prove that its work is clean",
        StopKind::WaitedTooLong => "has waited for too long",
        StopKind::Unclear => "stopped, because something is unclear",
        StopKind::WeakenedChecks => "asks about weakened checks",
        StopKind::Disputed => "has a point that only you can settle",
        StopKind::NotesRefused => "asks what to do about your notes",
        StopKind::Limit => "has reached its limit",
        StopKind::UsageLimit => USED_UP,
        StopKind::PriceUnknown => "stopped, because nobody knows what it cost",
        StopKind::LoginMissing => "needs a login",
        StopKind::StepFailed => "couldn't do a step",
        StopKind::Stalled => "keeps stalling",
        StopKind::ChangedOutside => "stopped, because somebody else changed its work",
        StopKind::OpenWithTeam => "has something left to do for the team",
        StopKind::NotReadable => "can't read a part of its saved work",
        StopKind::AsksToPush => "asks whether it may push",
        StopKind::Paused => "is paused",
        StopKind::TakenOver => "waits while you have taken over",
        StopKind::Other => "stopped",
    }
}

fn check(state: Option<RunState>, waits_for: &[String]) -> String {
    let text = match state {
        None => "hasn't started",
        Some(RunState::Queued) => "waits to start",
        Some(RunState::Running) => "isn't finished",
        Some(RunState::TimedOut) => "took too long",
        Some(RunState::StartupFailure) => "couldn't start",
        Some(RunState::Cancelled) => "was cancelled",
        Some(RunState::Stale) => "never ended",
        Some(RunState::ActionRequired) => "needs somebody on GitHub",
        Some(RunState::WaitingForApproval) => match waits_for {
            [] => "waits for an approval",
            [one] => return format!("waits for an approval for {}", named("an environment", one)),
            [first, others @ ..] => {
                let first = named("an environment", first);
                return format!(
                    "waits for an approval for {first} and {} more",
                    others.len()
                );
            }
        },
        Some(RunState::Other) => "is unclear",
        Some(RunState::Failed) => "failed",
        Some(RunState::Passed | RunState::Skipped | RunState::Neutral) => "is done",
    };
    text.into()
}

impl fmt::Display for StuckUnread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Story => f.write_str("The story isn't on this board. Look at it in Jira."),
            Self::Pr(id) => {
                let id = quoted(&id.to_string());
                write!(f, "{id} isn't read from GitHub. Sync again.")
            }
            Self::PrsOfStory => f.write_str(
                "Not all pull requests were read from GitHub, so one can be missing. Sync again.",
            ),
            Self::OfPr(id, gap) => write!(f, "#{}: {gap}", id.number),
            Self::Works => f.write_str("What agents do by themselves isn't read yet. Wait for it."),
            Self::Paused(pause) if pause.until.is_none() => {
                let service = person(&pause.service);
                write!(
                    f,
                    "{service} rejects the login, so this can be old. Log in again."
                )
            }
            Self::Paused(pause) => {
                let service = person(&pause.service);
                write!(
                    f,
                    "{service} wants a pause, so this can be old. Wait for the next sync."
                )
            }
            Self::Trouble => f.write_str(
                "Something doesn't work right now, so this can be old or incomplete. \
                 Read the message about it.",
            ),
            Self::Cut => f.write_str(
                "Some data is too large to show, so a reason can be missing. Look on GitHub.",
            ),
            Self::NoGitHub(advice) => {
                let advice = clean(advice);
                let next = match advice.trim() {
                    "" => "Connect it first.",
                    advice => advice,
                };
                let missing = "GitHub isn't connected, so pull requests can be missing.";
                write!(f, "{missing} {next}")
            }
            Self::Engine => f.write_str(
                "The engine isn't connected, so this can be old. Wait for it, or restart it.",
            ),
        }
    }
}

/// The name of a check or an environment, which GitHub can leave empty.
fn named(what: &str, name: &str) -> String {
    let name = quoted(name);
    if name.starts_with('"') {
        name
    } else {
        format!("{what} {name}")
    }
}

fn agent(name: Option<&str>) -> String {
    let name = name.map(short_name).filter(|name| !name.is_empty());
    name.unwrap_or_else(|| "an agent".into())
}

fn person(name: &str) -> String {
    let name = short_name(name);
    if name.is_empty() {
        "somebody".into()
    } else {
        name
    }
}

fn short_name(name: &str) -> String {
    cut_to(clean(name).trim(), LONGEST_NAME)
}
