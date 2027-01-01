//! What calls the user, in words for a message outside of cruisectl. Others can read it
//! there, so it has no word of a story or a pull request, no name of a person, and nothing
//! that an agent wrote.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::agents::agent_calls;
use super::index::Index;
use super::news::{commented, news, pipelines};
use crate::clean::clean;
use crate::domain::stuck::text::{
    ASKS_YOU, FAILED, FINISHED, LIMIT_OVER, STALLED, TURN_DONE, USED_UP,
};
use crate::domain::work::WorkId;
use crate::domain::{PrId, Sha, Snapshot};

/// Who or what calls the user.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Caller {
    Session(Uuid),
    Work(WorkId),
    Pr(PrId),
    /// The default branch of this repo.
    DefaultBranch(String),
}

/// Which call it is, whatever it says about it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cause {
    pub from: Caller,
    pub why: Reason,
}

/// The same one again is no news.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub from: Caller,
    /// The key of a story, or a short name for something without a story.
    pub about: String,
    /// `None` also if nobody knows which agent it is.
    pub agent: Option<String>,
    pub why: Reason,
    pub since: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Reason {
    Asks,
    Turn,
    Limit,
    LimitOver,
    Failed,
    Stalled,
    Finished,
    YourReview,
    Changes,
    Approved,
    Comment,
    Pipeline,
}

/// What the user can say yes or no to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An agent doesn't get on without the user.
    NeedsMe,
    /// An agent is done.
    Finished,
    /// An agent failed.
    Failed,
    Review,
    Comment,
    Pipeline,
}

impl Reason {
    pub fn kind(self) -> Kind {
        match self {
            Self::Asks | Self::Turn | Self::Limit | Self::LimitOver | Self::Stalled => {
                Kind::NeedsMe
            }
            Self::Finished => Kind::Finished,
            Self::Failed => Kind::Failed,
            Self::YourReview | Self::Changes | Self::Approved => Kind::Review,
            Self::Comment => Kind::Comment,
            Self::Pipeline => Kind::Pipeline,
        }
    }
}

impl Caller {
    pub fn is_agent(&self) -> bool {
        self.repo().is_none()
    }

    /// Where it is on GitHub. `None` for an agent.
    pub fn repo(&self) -> Option<&str> {
        match self {
            Self::Session(_) | Self::Work(_) => None,
            Self::Pr(id) => Some(&id.repo),
            Self::DefaultBranch(repo) => Some(repo),
        }
    }
}

impl Call {
    pub fn cause(&self) -> Cause {
        Cause {
            from: self.from.clone(),
            why: self.why,
        }
    }
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (why, is_of_agent) = match self.why {
            Reason::Asks => (ASKS_YOU, true),
            Reason::Turn => (TURN_DONE, true),
            Reason::Limit => (USED_UP, true),
            Reason::LimitOver => (LIMIT_OVER, true),
            Reason::Failed => (FAILED, true),
            Reason::Stalled => (STALLED, true),
            Reason::Finished => (FINISHED, true),
            Reason::YourReview => ("your review is wanted", false),
            Reason::Changes => ("a colleague wants changes", false),
            Reason::Approved => ("your pull request was approved", false),
            Reason::Comment => ("a colleague commented", false),
            Reason::Pipeline => ("a pipeline failed", false),
        };
        write!(f, "{}: ", clean(&self.about))?;
        if is_of_agent {
            let agent = self.agent.as_deref().unwrap_or("an agent");
            write!(f, "{} ", clean(agent))?;
        }
        f.write_str(why)
    }
}

/// How something stands that can fail and be fine again. That it fails is only news if it was
/// fine before, and a snapshot doesn't tell that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipeline {
    pub from: Caller,
    /// As in [`Call`].
    pub about: String,
    /// What fails or is fine: a workflow of the default branch, or everything that runs for
    /// one commit of a pull request.
    pub what: String,
    pub commit: Sha,
    /// `None` if it is fine.
    pub failed: Option<Failures>,
}

/// What failed there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failures {
    pub count: usize,
    /// When the last one of them has started, because GitHub doesn't say when it failed.
    /// `None` if nobody knows.
    pub since: Option<Timestamp>,
}

impl Failures {
    /// Whether something must have failed that wasn't there before.
    pub fn has_more_than(&self, before: &Self) -> bool {
        self.count > before.count || self.since > before.since
    }
}

/// What calls the user right now, also if they have heard of it.
#[derive(Debug, Default)]
pub struct CallsNow {
    pub all: Vec<Call>,
    pub pipelines: Vec<Pipeline>,
}

pub fn calls(s: &Snapshot) -> CallsNow {
    let mut all = agent_calls(s);
    let s = &Index::new(s);
    all.extend(news(s));
    CallsNow {
        all,
        pipelines: pipelines(s),
    }
}

/// What still calls the user, for a window that has heard of it. `None` asks whether anything
/// does.
pub fn still_calls(s: &Snapshot) -> impl Fn(Option<&Cause>) -> bool {
    let CallsNow { all, pipelines } = calls(s);
    let commented = commented(&Index::new(s));
    let red = pipelines.into_iter().filter(|x| x.failed.is_some());
    let red: Vec<Caller> = red.map(|x| x.from).collect();
    move |cause| match cause {
        None => !(all.is_empty() && red.is_empty()),
        Some(Cause { from, why }) => match why {
            Reason::Pipeline => red.contains(from),
            // A window doesn't know when a comment was sent, so it can't tell those that belong
            // to a review.
            Reason::Comment => commented.iter().any(|id| *from == Caller::Pr(id.clone())),
            _ => all
                .iter()
                .any(|call| (&call.from, call.why) == (from, *why)),
        },
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
