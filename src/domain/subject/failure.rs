//! Why a run failed, and the log of a job.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domain::{Finding, Job, LogLine, RunState, Source};

/// So many lines are shown before the message, and as many after it.
const AROUND: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// The cause comes first. Of too many, the last ones have neither a finding nor
    /// a log, because nobody read them. Empty if no job failed.
    pub jobs: Vec<FailedJob>,
    /// Those that didn't fail, without their steps. Only of a run that hasn't failed
    /// itself: what matters about the others are the jobs above.
    pub rest: Vec<Job>,
    /// The tests that the logs above name, and where else they failed.
    pub tests: FailedTests,
    /// Whether the workflow file is broken, so that there are no jobs.
    pub is_workflow_broken: bool,
    /// How the attempt stood when GitHub was asked, which can be newer than the list
    /// of runs.
    pub state: RunState,
    /// Why some jobs of the run are missing. One of them may have failed first.
    pub missing: Option<NoJobs>,
}

impl Failure {
    /// Whether the run isn't over, so that more jobs can fail.
    pub fn is_running(&self) -> bool {
        self.state.is_going_on()
    }

    /// Whether the run is over and there is nothing to explain.
    pub fn has_ended_well(&self) -> bool {
        !self.is_running() && !self.state.has_failed()
    }

    /// Whether another question would bring nothing new: an attempt that is over
    /// never fails in another way. But its tests can fail in other runs.
    pub fn is_final(&self) -> bool {
        let is_final = |job: &FailedJob| !job.lacks_notes && job.log.is_final();
        !self.is_running()
            && self.tests.shown.is_empty()
            && self.missing != Some(NoJobs::Failed)
            && self.jobs.iter().all(is_final)
    }
}

/// Tests that failed in one run, compared with the other runs of its repo whose
/// failures were read before. Nobody reads old logs only for this.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedTests {
    /// Those that failed elsewhere too come first.
    pub shown: Vec<FailedTest>,
    /// So many more have failed.
    pub more: usize,
    /// With so many other runs they were compared.
    pub compared: usize,
    /// Of so many of these, not everything that failed is known. So a test that is
    /// missing there can have failed all the same.
    pub in_part: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedTest {
    /// As the log has it.
    pub name: String,
    /// The newest one of each branch, and the newest first.
    pub elsewhere: Vec<FailedIn>,
    /// On so many more branches it failed.
    pub more: usize,
}

/// A run in which a test failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedIn {
    pub run: u64,
    pub attempt: u32,
    /// With its owner, if it is one of a fork.
    pub branch: String,
    /// When it started.
    pub at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoJobs {
    /// The run has more than are read.
    TooMany,
    /// GitHub didn't send them this time.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedJob {
    pub id: u64,
    pub name: String,
    /// The first step that failed.
    pub step: Option<FailedStep>,
    /// Its place in the log is one in `log`.
    pub finding: Option<Finding>,
    /// Whether what GitHub noted about it could not be read this time. It may name
    /// another reason.
    pub lacks_notes: bool,
    pub log: Log,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedStep {
    /// Its place in the job, by which GitHub knows its log.
    pub number: u32,
    pub name: String,
}

/// Some lines of a log.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log {
    pub lines: Vec<LogLine>,
    /// How many lines come before them. `None` if nobody counted.
    pub before: Option<u64>,
    /// Why lines are missing.
    pub missing: Option<NoLog>,
}

impl Log {
    /// Whether another question would bring nothing new.
    pub fn is_final(&self) -> bool {
        matches!(self.missing, None | Some(NoLog::Gone | NoLog::TooLarge))
    }

    /// Whether these lines say nothing.
    pub fn is_blank(&self) -> bool {
        self.lines.iter().all(|line| line.text.trim().is_empty())
    }

    /// Whether the whole log says nothing. One that nobody read may say something.
    pub fn is_empty(&self) -> bool {
        self.is_blank() && self.missing.is_none() && self.before == Some(0)
    }

    /// The lines around the message, or the last ones that say something if there is
    /// none, and the finding with its place in them.
    pub fn around(&self, mut finding: Option<Finding>) -> (Option<Finding>, Self) {
        let count = self.lines.len();
        let at = finding.as_ref();
        let at = at.and_then(|finding| finding.index_in(&self.lines));
        let mut lines = self.lines.iter();
        let last = lines.rposition(|line| !line.text.trim().is_empty());
        let last = last.map_or(0, |last| last + 1);
        let start = at.map_or(last.saturating_sub(2 * AROUND), |at| {
            at.saturating_sub(AROUND)
        });
        let end = at.map_or(last, |at| count.min(at + AROUND + 1));
        if let Some(Source::Log(at)) = finding.as_mut().map(|finding| &mut finding.from) {
            *at = at.saturating_sub(start);
        }
        let shown = Self {
            lines: self.lines[start..end].to_vec(),
            before: self.before.map(|before| before + start as u64),
            missing: self.missing.clone(),
        };
        (finding, shown)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoLog {
    /// GitHub has deleted it.
    Gone,
    /// The job still runs, so only its finished steps are here.
    StillRunning,
    /// Only the end was read.
    TooLarge,
    /// It could not be read this time.
    Failed,
    /// It can't be read, and that stays so until somebody changes something. The
    /// text says why.
    Refused(String),
}
