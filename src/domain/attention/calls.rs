//! What calls the user, in words for a message outside of cruisectl. Others can read it
//! there, so it has no word of a story or a pull request, no name of a person, and nothing
//! that an agent wrote.

use std::collections::HashSet;
use std::fmt;

use jiff::Timestamp;
use uuid::Uuid;

use super::agents::agent_calls;
use super::index::Index;
use super::news::{news, pipelines_under_way};
use crate::clean::clean;
use crate::domain::work::WorkId;
use crate::domain::{PrId, Sha, Snapshot};

/// Who or what calls the user.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Caller {
    Session(Uuid),
    Work(WorkId),
    Pr(PrId),
    /// The runs of a commit on the default branch of a repo.
    Commit(String, Sha),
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
    /// For a pipeline, when it started, because GitHub doesn't say when it failed.
    pub since: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
        matches!(self, Self::Session(_) | Self::Work(_))
    }
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (why, is_of_agent) = match self.why {
            Reason::Asks => ("asks you", true),
            Reason::Turn => ("is done with its turn", true),
            Reason::Limit => ("stopped at its usage limit", true),
            Reason::LimitOver => ("waits for you after its usage limit", true),
            Reason::Failed => ("failed", true),
            Reason::Stalled => ("has stalled", true),
            Reason::Finished => ("has finished", true),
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

/// What calls the user right now, also if they have heard of it.
#[derive(Debug, Default)]
pub struct CallsNow {
    pub all: Vec<Call>,
    /// Whose pipelines are still going on. When one of them fails, that is new, however
    /// long ago it started.
    pub under_way: HashSet<Caller>,
}

pub fn calls(s: &Snapshot) -> CallsNow {
    let mut all = agent_calls(s);
    let s = &Index::new(s);
    all.extend(news(s));
    CallsNow {
        all,
        under_way: pipelines_under_way(s),
    }
}
