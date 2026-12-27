//! What the action log keeps of a work that is forgotten: whose work it was. Without it, what
//! an agent did would look as if the user had done it.

use jiff::Timestamp;

use crate::domain::work::WorkId;
use crate::domain::{Actor, LogEntry, PrId, Stage, StoryKey};
use crate::store::SavedWork;

/// How the line begins. It is found again by this, also in old entries, so it can't change.
const WHAT: &str = "forget the work of ";
/// If nobody knows which one it was.
const NOBODY: &str = "an agent";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Farewell {
    pub work: WorkId,
    pub agent: Option<String>,
    pub story: StoryKey,
    pub repo: String,
    pub branch: String,
    pub pr: Option<PrId>,
}

impl Farewell {
    fn of(saved: &SavedWork) -> Self {
        let work = &saved.work;
        Self {
            work: work.id,
            agent: saved.beside.agent.clone(),
            story: work.story.clone(),
            repo: work.repo.clone(),
            branch: work.branch.clone(),
            pr: work.pr.clone(),
        }
    }

    /// `None` if the line is about something else.
    pub fn read(line: &LogEntry) -> Option<Self> {
        let agent = line.what.strip_prefix(WHAT)?;
        let (story, rest) = line.target.as_deref()?.split_once(": ")?;
        // Neither a branch nor a repo can have a space.
        let (branch, rest) = rest.split_once(" in ")?;
        let (repo, pr) = match rest.split_once(", ") {
            Some((repo, pr)) => (repo, Some(read_pr(pr)?)),
            None => (rest, None),
        };
        Some(Self {
            work: WorkId(line.id?),
            agent: (agent != NOBODY).then(|| agent.into()),
            story: StoryKey(story.into()),
            repo: repo.into(),
            branch: branch.into(),
            pr,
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
        format!("{story}: {branch} in {repo}{pr}")
    }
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
    let agent = farewell.agent.as_deref().unwrap_or(NOBODY);
    let done = LogEntry {
        at,
        actor,
        what: format!("{WHAT}{agent}"),
        target: Some(farewell.target()),
        result: "ok".into(),
        id: Some(farewell.work.0),
        stage: Stage::Finished,
        site: saved
            .beside
            .account
            .as_ref()
            .map(|account| account.site.clone()),
    };
    let sent = LogEntry {
        result: String::new(),
        stage: Stage::Sent,
        ..done.clone()
    };
    vec![sent, done]
}
