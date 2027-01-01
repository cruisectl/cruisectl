//! What trying the app has shown, for somebody who opens the work.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domain::trial::{TrialOutcome, none_was_tried};

/// The newest trial of a work. All of its texts are safe to show.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenTrial {
    /// The name of the program that tried. `None` if nobody knows.
    pub by: Option<String>,
    /// The short name of the commit whose app it was.
    pub commit: String,
    /// The work has pushed another commit since.
    pub is_old: bool,
    /// `None` if nobody can read when it was.
    pub at: Option<Timestamp>,
    /// `None` if nobody can read it.
    pub about: Option<AboutTrial>,
    /// In the order that the story had then.
    pub criteria: Vec<SeenCriterion>,
    /// What didn't work. Those that are gone are only counted.
    pub findings: Vec<SeenTrialFinding>,
    /// Earlier findings that the agent doesn't see any more.
    pub gone: usize,
    /// How many findings the agent had beside those that are kept.
    pub left_out: usize,
    /// What the agent says that it has tried.
    pub checked: Vec<String>,
}

/// What we know of a trial by ourselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutTrial {
    /// If it is false, no agent has tried anything.
    pub has_started: bool,
    pub has_browser: bool,
    /// The files of the commit that the app or the agent has written to meanwhile. `None` if
    /// nobody could look.
    pub changed: Option<Vec<String>>,
    /// How many more there are than `changed` names.
    pub more_changed: usize,
    /// Pictures that the agent has named, but that weren't kept.
    pub lost_pictures: usize,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenCriterion {
    /// `None` if they can't be read any more.
    pub words: Option<String>,
    pub outcome: TrialOutcome,
    /// What the agent says about it.
    pub says: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenTrialFinding {
    pub words: String,
    pub state: FindingNow,
    /// What to do to see it, one after the other.
    pub steps: Vec<String>,
    /// What the app showed.
    pub output: Option<String>,
    /// The name of a picture that shows it. Only the engine knows where that is.
    pub picture: Option<String>,
}

/// What became of a finding that is still there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindingNow {
    Open,
    /// The user wants it to be fixed.
    Wanted,
    /// Only a claim of the agent that wrote the code.
    SaidFixed,
    /// The agent that wrote the code says that it is wrong.
    Rejected {
        /// The one that has tried the app says so too.
        is_agreed: bool,
    },
    /// The user leaves it as it is.
    Left,
}

impl SeenTrial {
    /// Whether nobody could try any of the criteria. It is a trial all the same, since a story can
    /// have none that an app shows. So whoever tells the user what was tried has to say this, or
    /// it looks like a good one.
    pub fn is_all_untried(&self) -> bool {
        none_was_tried(self.criteria.iter().map(|one| one.outcome))
    }
}

/// Its texts must not get into a log.
impl fmt::Debug for SeenTrial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenTrial")
            .field("criteria", &self.criteria.len())
            .field("findings", &self.findings.len())
            .finish_non_exhaustive()
    }
}
