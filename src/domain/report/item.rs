//! The single things that a report is made of.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::domain::{PrId, Sha, StoryKey, Verdict};

/// Something that was done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// `None` if nobody knows when.
    pub at: Option<Timestamp>,
    pub who: Who,
    pub story: Option<StoryKey>,
    pub done: Done,
    pub link: Option<String>,
    pub source: Source,
}

/// Agents act with the user's login, so no service can tell this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Who {
    Me,
    /// An agent did it by itself.
    Agent(String),
    /// The user, while this agent worked on the story too. Nobody can tell the two apart.
    With(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Done {
    /// The story has another status.
    Moved(To),
    Committed {
        repo: String,
        sha: Sha,
        title: String,
    },
    Opened {
        pr: PrId,
        title: String,
    },
    Merged {
        pr: PrId,
        title: String,
    },
    Reviewed {
        pr: PrId,
        title: String,
        verdict: Verdict,
    },
    /// A comment that answers somebody.
    Answered(Place),
    /// A deployment that waited was approved.
    Deployed {
        repo: String,
        run: u64,
        environments: Vec<String>,
    },
}

/// Where a story was moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum To {
    /// The name of the status, as Jira has it.
    Status(String),
    /// A column of the board, which is all that our log has.
    Column {
        name: String,
        /// The names of the statuses in this column. Empty if nobody knows them any more, for
        /// example because the board has no such column now.
        statuses: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Story,
    Pr(PrId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Our own log. The service can have the same thing too.
    Log,
    Service,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryLine {
    pub key: StoryKey,
    /// `None` if it could not be read.
    pub title: Option<String>,
    pub link: Option<String>,
}

/// Time of work on a story.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hours {
    pub story: StoryKey,
    pub day: Day,
    pub minutes: u32,
    pub source: HoursSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Day {
    /// The day depends on the time zone.
    At(Timestamp),
    On(Date),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HoursSource {
    /// Logged there.
    Jira,
    /// Entered by the user, and not logged.
    Typed,
    /// Entered by the user and sent to Jira, whose answer got lost.
    Unclear,
}

/// How long an agent ran. This is no time of work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTime {
    pub story: StoryKey,
    pub agent: String,
    /// When it started. All of its time counts for that day.
    pub at: Timestamp,
    pub seconds: u64,
}

/// The stories that a pull request names, also in its text and in the name of its branch,
/// which stand nowhere in a report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrNames {
    pub pr: PrId,
    /// Those of its commits that are in the report.
    pub commits: Vec<Sha>,
    /// All that looks like the key of a story, also `UTF-8`.
    pub keys: Vec<StoryKey>,
    /// Those of them that are its story for sure, or that it closes. The others can be
    /// anything.
    pub sure: Vec<StoryKey>,
    /// `false` if it can close an issue of which GitHub didn't tell.
    pub is_whole: bool,
}

/// Something that is missing in a report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    pub what: Missing,
    /// Where, such as a repo, if it isn't missing everywhere.
    pub place: Option<String>,
    /// A sentence. A client gets to see neither this nor the place.
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Missing {
    Stories,
    Moves,
    Commits,
    PullRequests,
    Reviews,
    Answers,
    Deployments,
    Hours,
    /// What finished stories promise.
    Criteria,
    /// Whether stories are finished, which only slides need.
    Finished,
    /// Something in our log, or in a whole repo. Nobody knows what it was.
    Something,
    /// Whether it was the user or an agent. What was done is there.
    WhoDidIt,
    /// How long agents ran.
    RunningTime,
}
