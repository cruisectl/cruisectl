//! How a report reads, whatever it is written into.
//!
//! Names and titles come from outside. Here they lose all that isn't text, but not what
//! means something to Markdown or to a spreadsheet.

use super::{AgentTime, Detail, Done, Item, Missing, Page, Place, StoryPart, To, Unread, Who};
use crate::clean::clean;
use crate::domain::pr_text::is_harmless;
use crate::domain::{PrId, Sha, Verdict, work_time};

/// As many as GitHub shows.
const SHORT_SHA: usize = 7;

pub fn one_line(text: &str) -> String {
    let text = clean(text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What was done, and the title of what it was done to.
pub fn deed(done: &Done, detail: Detail) -> (String, Option<String>) {
    let (what, title) = match done {
        Done::Moved(To::Status(to) | To::Column { name: to, .. }) => {
            (format!("Moved to {to}"), None)
        }
        Done::Committed { repo, sha, title } => (committed(repo, sha, detail), Some(title)),
        Done::Opened { pr, title } => (format!("Opened {}", named(pr, detail)), Some(title)),
        Done::Merged { pr, title } => (format!("Merged {}", named(pr, detail)), Some(title)),
        Done::Reviewed { pr, title, verdict } => {
            let did = match verdict {
                Verdict::Approved => "Approved",
                Verdict::ChangesRequested => "Asked for changes in",
                Verdict::Commented | Verdict::Dismissed | Verdict::Waiting => "Reviewed",
            };
            (format!("{did} {}", named(pr, detail)), Some(title))
        }
        Done::Answered(Place::Story) => ("Answered a comment".into(), None),
        Done::Answered(Place::Pr(pr)) => {
            (format!("Answered a comment on {}", named(pr, detail)), None)
        }
        Done::Deployed {
            repo, environments, ..
        } => (deployed(repo, environments, detail), None),
    };
    let title = title.map(|title| one_line(title));
    (one_line(&what), title.filter(|title| !title.is_empty()))
}

fn named(pr: &PrId, detail: Detail) -> String {
    match detail {
        Detail::All => pr.to_string(),
        Detail::ForClient => "a pull request".into(),
    }
}

fn committed(repo: &str, sha: &Sha, detail: Detail) -> String {
    match detail {
        Detail::All => {
            format!("Committed {} in {repo}", short(sha))
        }
        Detail::ForClient => "Committed a change".into(),
    }
}

fn deployed(repo: &str, environments: &[String], detail: Detail) -> String {
    let to = environments.join(", ");
    match detail {
        Detail::All => format!("Approved the deployment of {repo} to {to}"),
        Detail::ForClient => format!("Approved a deployment to {to}"),
    }
}

/// What a reader finds it by, beside its story. `None` if it is nothing but a part of that.
pub fn name(done: &Done) -> Option<String> {
    let name = match done {
        Done::Moved(_) | Done::Answered(Place::Story) => return None,
        Done::Committed { sha, .. } => short(sha),
        Done::Opened { pr, .. }
        | Done::Merged { pr, .. }
        | Done::Reviewed { pr, .. }
        | Done::Answered(Place::Pr(pr)) => pr.to_string(),
        Done::Deployed { repo, run, .. } => format!("run {run} of {repo}"),
    };
    Some(one_line(&name))
}

fn short(sha: &Sha) -> String {
    sha.0.chars().take(SHORT_SHA).collect()
}

/// Such as `1h 5m, which is no time of work`.
pub fn running_time(time: &AgentTime) -> String {
    let minutes = u32::try_from(time.seconds / 60).unwrap_or(u32::MAX);
    let length = match minutes {
        0 => "less than a minute".into(),
        minutes => work_time(minutes),
    };
    format!("{length}, which is no time of work")
}

/// What could not be read, one line each. A client gets only the kind of it: the rest can
/// name repos and agents.
pub fn gaps(page: &Page, detail: Detail) -> Vec<String> {
    let mut gaps: Vec<String> = Vec::new();
    for unread in &page.unread {
        // Several repos can lack the same.
        gaps.extend(unread.text(detail).filter(|gap| !gaps.contains(gap)));
    }
    gaps
}

fn gap(unread: &Unread) -> String {
    let what = match unread.what {
        Missing::WhoDidIt => "What was done by agents and what by you",
        Missing::RunningTime => "How long agents ran",
        Missing::Finished => "Whether stories are finished",
        what => for_client(what).unwrap_or_default(),
    };
    let place = unread.place.as_deref().map(one_line);
    let place = place.map_or(String::new(), |place| format!(" in {place}"));
    format!("{what}{place}: {}", one_line(&unread.why))
}

impl Unread {
    /// What is missing, in one line, and only for the user also where and why. `None` if it
    /// is nothing for a client.
    pub fn text(&self, detail: Detail) -> Option<String> {
        match detail {
            Detail::All => Some(gap(self)),
            Detail::ForClient => for_client(self.what).map(Into::into),
        }
    }
}

/// `None` if nothing is missing for a client.
fn for_client(what: Missing) -> Option<&'static str> {
    Some(match what {
        Missing::Stories => "Stories",
        Missing::Moves => "Moves of stories",
        Missing::Commits => "Commits",
        Missing::PullRequests => "Pull requests",
        Missing::Reviews => "Reviews",
        Missing::Answers => "Answered comments",
        Missing::Deployments => "Approved deployments",
        Missing::Hours => "Logged time",
        Missing::Criteria => "Acceptance criteria",
        Missing::Something => "Some of the work",
        Missing::WhoDidIt | Missing::RunningTime | Missing::Finished => return None,
    })
}

/// The address, if it can stand in a text that others open. A client gets none of an
/// item, since these lead into repos.
pub fn address(link: Option<&str>) -> Option<&str> {
    link.filter(|link| is_harmless(link))
}

impl Page {
    /// What could not be read, one line each.
    pub fn gaps(&self, detail: Detail) -> Vec<String> {
        gaps(self, detail)
    }
}

impl AgentTime {
    /// Such as `ran for 1h 5m, which is no time of work`.
    pub fn text(&self) -> String {
        format!("ran for {}", running_time(self))
    }
}

impl Item {
    /// What was done, and the title of what it was done to. Both are clean.
    pub fn deed(&self, detail: Detail) -> (String, Option<String>) {
        deed(&self.done, detail)
    }

    pub fn address(&self, detail: Detail) -> Option<&str> {
        match detail {
            Detail::All => address(self.link.as_deref()),
            Detail::ForClient => None,
        }
    }
}

impl StoryPart {
    /// The items to show, those of the user before those of agents. A client doesn't get
    /// to know that there is a difference.
    pub fn lists(&self, detail: Detail) -> (Vec<&Item>, Vec<&Item>) {
        let mut mine: Vec<&Item> = self.mine.iter().collect();
        let mut agents: Vec<&Item> = self.agents.iter().collect();
        if detail == Detail::ForClient {
            mine.append(&mut agents);
            mine.sort_by_key(|item| (item.at.is_none(), item.at));
        }
        (mine, agents)
    }

    /// The time to show of agents.
    pub fn running(&self, detail: Detail) -> &[AgentTime] {
        match detail {
            Detail::All => &self.agent_time,
            Detail::ForClient => &[],
        }
    }

    pub fn is_empty(&self, detail: Detail) -> bool {
        let has_items = !self.mine.is_empty() || !self.agents.is_empty();
        !has_items && self.hours.is_empty() && self.running(detail).is_empty()
    }
}

impl Who {
    pub(super) fn name(&self) -> String {
        match self {
            Self::Me => "me".into(),
            Self::Agent(agent) => one_line(agent),
            Self::With(agent) => format!("me, with {}", one_line(agent)),
        }
    }
}
