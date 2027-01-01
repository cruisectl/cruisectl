//! Why a service did not do what it was asked for.

use std::error::Error;
use std::fmt;

use jiff::Timestamp;

use crate::domain::{Choice, FieldAsk, no_connection};
use crate::paths::with_profile;

/// What to do if a rule of Jira is in the way of a story: only Jira knows more about it.
pub const LOOK_AT_STORY: &str = "Look at the story in Jira.";
/// What to do if somebody else moved a story: the user wanted to move it from elsewhere.
pub const LOOK_FIRST: &str = "Look at it before you move it again.";
/// Nobody knows whether Jira has made the change.
pub const ANSWER_LOST: &str = "Jira's answer got lost.";
pub const COMMENT_DELETED: &str = "This comment was deleted in Jira. Write a new one instead.";
pub const NO_COMMENTS: &str = "Comments can't be written here.";
/// A story that is sent after this could be there twice, since somebody may have looked for it.
pub const STORY_TOO_LATE: &str = "This took too long, so the story was not sent. Try again.";
pub const DEFAULT_BRANCH_STAYS: &str = "This is the default branch, so it stays.";
/// For what only some services or places can do.
pub const NOT_HERE: &str = "This is not available here.";

/// In each text about a right that the login lacks at GitHub. Another try ends the same way.
pub const NOT_ALLOWED: &str = "doesn't let your login do this";

pub fn moved_meanwhile(was: &str, now: &str) -> String {
    format!("Someone else moved it from {was} to {now}. {LOOK_FIRST}")
}

/// `name` is the one of the sprint.
pub fn sprint_changed(name: &str) -> String {
    format!("Somebody changed {name} in the meantime. Look at it again.")
}

/// For a change, only [`PortError::NoAnswer`] and [`PortError::Other`] leave open
/// whether it was made. All others are certain: nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortError {
    /// The service of this name is not set up. `next` says what to do about it,
    /// if there is something.
    NotConnected {
        service: &'static str,
        next: String,
    },
    Offline,
    /// The service said no and did not make the change; the text says why.
    Refused(String),
    /// Refused like this each time, since the service has no way to do it. An undo that
    /// ends like this doesn't stand in front of the earlier ones.
    Never(String),
    /// Refused for a review by Copilot, if the service says how long that lasts.
    NoCopilot {
        text: String,
        /// Until the user or somebody else changes something on the side of the service.
        is_lasting: bool,
    },
    /// Something went wrong before the change was sent; the text says what.
    NotSent(String),
    /// Nothing was changed, because the lists of the service don't agree yet about
    /// where a story is. The same can work in a moment. The text says so.
    NotYet(String),
    /// Someone else changed it first.
    Changed {
        now: String,
    },
    /// Nothing was changed, because a person changed what this would replace. It stays as
    /// they want it, and another try changes nothing about that. The text says so.
    Theirs(String),
    /// The service wants no requests before this time.
    Busy {
        until: Timestamp,
    },
    /// The text is from the service that wrote it, since each one has its own way
    /// out. It can end with a command.
    Login {
        problem: LoginProblem,
        text: String,
    },
    /// There are several ways to make the change, and the user has to pick one.
    Choose(Vec<Choice>),
    /// The change needs these fields.
    NeedsFields(Vec<FieldAsk>),
    /// The service gave no answer of its own, for example because the time was
    /// up, the connection broke off after the request was sent, or the service
    /// has a problem. The text only says why. For a change, it is
    /// unknown whether it was made. [`PortError::Offline`] is only for requests
    /// that surely did not reach the service.
    NoAnswer(String),
    /// Anything else, such as an answer that makes no sense. It is unknown
    /// whether the change was made.
    Other(String),
}

/// Why a service does not let us in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginProblem {
    Rejected,
    MissingScope,
    Blocked,
    NoLicense,
    /// The company wants another login first.
    Sso,
}

impl LoginProblem {
    /// Whether the login itself is no good, so that one more try with it can lock
    /// the account. Otherwise it only may not do everything.
    pub fn is_refused(self) -> bool {
        matches!(self, Self::Rejected | Self::Blocked)
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected { service, next } => {
                let text = no_connection(service);
                write!(f, "{}", format!("{text} {next}").trim_end())
            }
            Self::Offline => f.write_str("You're offline."),
            Self::Refused(text)
            | Self::Never(text)
            | Self::NoCopilot { text, .. }
            | Self::NotSent(text)
            | Self::NotYet(text)
            | Self::Theirs(text)
            | Self::NoAnswer(text)
            | Self::Login { text, .. }
            | Self::Other(text) => f.write_str(text),
            Self::Changed { now } => {
                write!(f, "It changed in the meantime. It is now in {now}.")
            }
            Self::Busy { until } => {
                let until = until.strftime("%H:%M");
                write!(f, "The service is busy. Try again after {until} UTC.")
            }
            Self::Choose(options) => {
                let options: Vec<&str> = options.iter().map(|x| x.label.as_str()).collect();
                write!(f, "Jira knows several ways: {}.", options.join(", "))
            }
            Self::NeedsFields(fields) => {
                let names: Vec<&str> = fields.iter().map(|x| x.name.as_str()).collect();
                write!(f, "Jira needs more for this: {}.", names.join(", "))
            }
        }
    }
}

impl Error for PortError {}

impl PortError {
    /// Whether every other question would end like this too, and may do harm.
    pub fn closes_service(&self) -> bool {
        match self {
            Self::Login { problem, .. } => problem.is_refused(),
            Self::Busy { .. } => true,
            _ => false,
        }
    }

    /// The same for a profile, whose option belongs to the commands in messages.
    #[must_use]
    pub fn in_profile(self, flags: &str) -> Self {
        match self {
            Self::Login { problem, text } => Self::Login {
                problem,
                text: with_profile(&text, flags),
            },
            other => other,
        }
    }
}
