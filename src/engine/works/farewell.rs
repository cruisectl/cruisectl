//! What the action log keeps of a work that is forgotten: whose work it was. Without it, what
//! an agent did would look as if the user had done it.

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::domain::work::WorkId;
use crate::domain::{Actor, LogEntry, PrId, Stage, StoryKey};
use crate::store::SavedWork;

/// How the line begins. It is found again by this, also in old entries, so it can't change.
const WHAT: &str = "forget the work of ";
const ENDED: &str = ", ended ";
const MINUTE: &str = "%Y-%m-%d %H:%M UTC";
/// If nobody knows which one it was.
const NOBODY: &str = "an agent";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Farewell {
    pub work: WorkId,
    pub agent: String,
    pub story: StoryKey,
    pub repo: String,
    pub branch: String,
    pub pr: Option<PrId>,
    /// The minute in which the work ended. `None` if nobody knows.
    pub ended: Option<Timestamp>,
}

impl Farewell {
    fn of(saved: &SavedWork) -> Self {
        let work = &saved.work;
        Self {
            work: work.id,
            agent: saved.beside.agent.clone().unwrap_or_else(|| NOBODY.into()),
            story: work.story.clone(),
            repo: work.repo.clone(),
            branch: work.branch.clone(),
            pr: work.pr.clone(),
            // A time that can't be read counts as this one.
            ended: Some(work.since).filter(|at| *at != Timestamp::UNIX_EPOCH),
        }
    }

    /// `None` if the line is about something else.
    pub fn read(line: &LogEntry) -> Option<Self> {
        let agent = line.what.strip_prefix(WHAT)?;
        let (story, rest) = line.target.as_deref()?.split_once(": ")?;
        // Neither a branch nor a repo can have a space.
        let (branch, rest) = rest.split_once(" in ")?;
        let (rest, ended) = match rest.split_once(ENDED) {
            Some((rest, at)) => (rest, Some(read_minute(at)?)),
            None => (rest, None),
        };
        let (repo, pr) = match rest.split_once(", ") {
            Some((repo, pr)) => (repo, Some(read_pr(pr)?)),
            None => (rest, None),
        };
        Some(Self {
            work: WorkId(line.id?),
            agent: agent.into(),
            story: StoryKey(story.into()),
            repo: repo.into(),
            branch: branch.into(),
            pr,
            ended,
        })
    }

    fn target(&self) -> String {
        let Self {
            story,
            repo,
            branch,
            ..
        } = self;
        let pr = self
            .pr
            .as_ref()
            .map_or(String::new(), |pr| format!(", {pr}"));
        let ended = self.ended.map_or(String::new(), |at| {
            format!("{ENDED}{}", at.strftime(MINUTE))
        });
        format!("{story}: {branch} in {repo}{pr}{ended}")
    }
}

fn read_minute(text: &str) -> Option<Timestamp> {
    let minute = DateTime::strptime(MINUTE, text).ok()?;
    Some(minute.to_zoned_datetime(TimeZone::UTC).ok()?.timestamp())
}

fn read_pr(text: &str) -> Option<PrId> {
    let (repo, number) = text.rsplit_once('#')?;
    Some(PrId {
        repo: repo.into(),
        number: number.parse().ok()?,
    })
}

/// The entries of one action, which has the ID of the work.
pub fn farewell(saved: &SavedWork, actor: Actor, at: Timestamp) -> Vec<LogEntry> {
    let farewell = Farewell::of(saved);
    let done = LogEntry {
        at,
        actor,
        what: format!("{WHAT}{}", farewell.agent),
        target: Some(farewell.target()),
        result: "ok".into(),
        id: Some(farewell.work.0),
        stage: Stage::Finished,
        site: saved
            .beside
            .account
            .as_ref()
            .map(|account| account.site.clone()),
        undoes: None,
    };
    let sent = LogEntry {
        result: String::new(),
        stage: Stage::Sent,
        ..done.clone()
    };
    vec![sent, done]
}
