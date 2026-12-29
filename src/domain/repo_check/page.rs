//! What the user sees of the check of one repo, with the last run of its tests.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{MainRun, MainRunPart, NO_SANDBOX, NO_TEST, RepoNeed, RepoPoint, RepoPointState};
use crate::domain::Sha;
use crate::domain::work::{SeenTests, TestsEnd};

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

impl RepoPage {
    pub fn point(&self, what: RepoNeed) -> Option<&RepoPoint> {
        self.points.iter().find(|point| point.what == what)
    }

    /// Whether the tests of this repo run right now, and not those of another one.
    pub fn is_tested_now(&self) -> bool {
        let now = self.runs.now.as_ref();
        now.is_some_and(|now| now.repo.eq_ignore_ascii_case(&self.repo))
    }

    /// Why its tests can't run. What GitHub says doesn't matter for that.
    pub fn why_not_run(&self) -> Option<String> {
        let state = |what| self.point(what).map(|point| &point.state);
        match (state(RepoNeed::Tests), state(RepoNeed::Sandbox)) {
            (Some(RepoPointState::Fine), Some(RepoPointState::Fine)) => None,
            (Some(RepoPointState::Fine), _) => Some(NO_SANDBOX.into()),
            (Some(RepoPointState::NotRead(why)), _) => Some(why.clone()),
            _ => Some(NO_TEST.into()),
        }
    }
}

impl LastRun {
    /// The tests, or the setup if they didn't run after it.
    pub fn last_part(&self) -> Option<&RanPart> {
        self.tests.as_ref().or(self.setup.as_ref())
    }

    /// Whether the tests didn't pass. If something ended them from outside, or the memory ran
    /// out, nobody knows.
    pub fn has_failed(&self) -> bool {
        self.last_part().is_some_and(|part| match part.seen.how {
            TestsEnd::Passed => self.tests.is_none(),
            TestsEnd::Signal | TestsEnd::OutOfMemory(_) => false,
            TestsEnd::Code(_) | TestsEnd::TimeUp | TestsEnd::NotRun => true,
        })
    }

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
