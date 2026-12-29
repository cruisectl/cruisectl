//! The check that was planned for a criterion before the build, beside its proof.

use std::fmt;

use serde::{Deserialize, Serialize};

/// All of its texts are safe to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeenCheck {
    /// The story has a list of checks, but none for this criterion.
    Missing,
    /// The agents or the user aren't done with it.
    Open,
    /// The user went on without one.
    Without,
    Planned {
        way: SeenWay,
        by: CheckBy,
        /// `None` if the reviewer names nothing that could be a proof.
        fit: Option<Fit>,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeenWay {
    Test {
        /// What it shows.
        shows: String,
        path: Option<String>,
    },
    Run {
        name: String,
    },
    /// Only the user can say whether it is as it should be.
    Look {
        at: String,
    },
}

/// Who stands behind a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckBy {
    /// The agent that plans, and the one that reviews has nothing against it.
    Agents,
    /// The user went on with it.
    User,
    /// The agent that plans named it after the answer of the user. Nobody else has read it
    /// before the build.
    AfterAnswer,
    /// The agent that plans named it after an objection. Nobody else has read it before the
    /// build.
    AfterObjection,
}

/// How the proof that the reviewer names compares with the check. Whether a test shows what it
/// should, nobody can tell here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    Fits,
    /// It is a test, but in another file.
    OtherFile,
    OtherRun,
    OtherKind,
    /// The reviewer wasn't told this check, mostly because it came later.
    NotCompared,
}

impl SeenCheck {
    /// Whether the user has to look, however good the proof is.
    pub fn needs_look(&self) -> bool {
        match self {
            Self::Missing | Self::Open | Self::Without => false,
            Self::Planned { way, fit, .. } => {
                let is_unsure = match fit {
                    Some(Fit::OtherRun | Fit::OtherKind | Fit::NotCompared) => true,
                    Some(Fit::Fits | Fit::OtherFile) | None => false,
                };
                is_unsure || matches!(way, SeenWay::Look { .. })
            }
        }
    }
}

impl CheckBy {
    /// Nobody may call the others agreed, since only the agent that plans knows them.
    pub fn is_agreed(self) -> bool {
        matches!(self, Self::Agents | Self::User)
    }
}

/// Leaves out the words, because they come from agents.
impl fmt::Debug for SeenWay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Test { .. } => "Test",
            Self::Run { .. } => "Run",
            Self::Look { .. } => "Look",
        })
    }
}
