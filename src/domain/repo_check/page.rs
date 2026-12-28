//! What the user sees of the check of one repo, with the last run of its tests.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{MainRun, MainRunPart, RepoPoint};
use crate::domain::Sha;
use crate::domain::work::SeenTests;

/// All texts are safe to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPage {
    /// Its name as the settings have it.
    pub repo: String,
    /// Its page on GitHub. `None` if the settings can't be read, which say on which one it is.
    pub address: Option<String>,
    /// Always all of them, see [`check`](super::check).
    pub points: Vec<RepoPoint>,
    pub runs: RepoRuns,
}

/// The runs of the tests on the main branch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRuns {
    /// There is only one at a time, so it can be that of another repo.
    pub now: Option<RunsNow>,
    /// The last one of this repo that came to its end.
    pub last: Option<Box<LastRun>>,
    /// Why there is nothing newer in `last`, in whole sentences.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunsNow {
    pub repo: String,
    pub since: Timestamp,
}

/// A run of the setup and the tests in a clean copy of the main branch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastRun {
    /// The newest commit at that time.
    pub commit: Sha,
    /// When it ended.
    pub at: Timestamp,
    /// `None` if the settings named none.
    pub setup: Option<RanPart>,
    /// `None` if the setup failed, so that the tests didn't run.
    pub tests: Option<RanPart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RanPart {
    pub seconds: u64,
    pub seen: SeenTests,
}

/// What the user wants for one repo of the settings, by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoRequest {
    /// Runs the setup and the tests once, in a clean copy of the main branch. It goes on
    /// without the window.
    RunTests(String),
    StopTests(String),
    /// Forgets what GitHub said some minutes ago, for whoever has just changed something there.
    LookAgain(String),
}

impl LastRun {
    /// For the points. `is_old` as in [`MainRun`].
    pub fn in_short(&self, is_old: bool) -> MainRun {
        let part = |part: &RanPart| MainRunPart {
            how: part.seen.how,
            seconds: part.seconds,
        };
        MainRun {
            commit: self.commit.clone(),
            at: self.at,
            setup: self.setup.as_ref().map(part),
            tests: self.tests.as_ref().map(part),
            is_old,
        }
    }
}
