//! Stories of the board and the comments on them.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::StoryMark;
use super::account::{StoryService, github_host, is_github_repo};

#[cfg(test)]
#[path = "story_tests.rs"]
mod tests;

/// Jira's own ID of a story. It stays when the story gets another key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct IssueId(pub String);

impl fmt::Display for IssueId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The Jira key, such as `PAY-129`, or an issue on GitHub, such as `shop/pay#12`. A work without a
/// story has one that looks like neither, see [`StoryKey::own_task`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StoryKey(pub String);

impl StoryKey {
    /// For an issue on GitHub, that is its repo.
    pub fn project(&self) -> Option<&str> {
        let issue = self.issue().map(|(repo, _)| repo);
        issue.or_else(|| self.0.rsplit_once('-').map(|(project, _)| project))
    }

    /// The repo and the number, if it is an issue on GitHub.
    pub fn issue(&self) -> Option<(&str, u32)> {
        let (repo, number) = self.0.split_once('#')?;
        let is_number = number.chars().all(|c| c.is_ascii_digit());
        let is_issue = is_number && is_github_repo(repo);
        Some((repo, number.parse().ok().filter(|_| is_issue)?))
    }

    pub fn service(&self) -> StoryService {
        match self.issue() {
            Some(_) => StoryService::GitHub,
            None => StoryService::Jira,
        }
    }

    /// The address of its page, for as long as its site has not said so itself. `None` if a
    /// story of this key can't be there. The key comes from outside, so it has to be plain.
    pub fn page_on(&self, site: &str) -> Option<String> {
        let host = github_host(site);
        if let Some((repo, number)) = self.issue() {
            return host.map(|host| format!("https://{host}/{repo}/issues/{number}"));
        }
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
        let is_key = !self.0.is_empty() && self.0.chars().all(is_plain);
        (is_key && host.is_none()).then(|| format!("https://{site}/browse/{self}"))
    }

    /// How a text in this repo names the story. For an issue of the repo itself, the number is
    /// enough.
    pub fn named_in(&self, repo: &str) -> String {
        match self.issue() {
            Some((home, number)) if home.eq_ignore_ascii_case(repo) => format!("#{number}"),
            _ => self.0.clone(),
        }
    }

    /// What names the story in a branch of this repo: the key of Jira, only the number for
    /// an issue of the repo itself, and `owner.repo_12` for one of another repo. No two
    /// stories have the same, and that of an issue doesn't look like a key of Jira.
    pub fn in_branch(&self, repo: &str) -> String {
        let Some((home, number)) = self.issue() else {
            // Git allows no colon, and with a hyphen some programs would read `TIDY-3`.
            return match self.own_task() {
                Some(_) => self.0.replace(':', "."),
                None => self.0.clone(),
            };
        };
        if home.eq_ignore_ascii_case(repo) {
            return number.to_string();
        }
        // No owner has a dot, so the first one ends it.
        let home = home.replace('/', ".");
        let parts: Vec<&str> = home.split('.').collect();
        let last = parts.len() - 1;
        // Git takes no two dots in a row, so there is a `_` between them. Where there are
        // only some of these already, it gets one more, or two repos could share a name.
        let apart = parts.iter().enumerate().map(|(at, part)| {
            let is_gap = (1..last).contains(&at) && part.chars().all(|c| c == '_');
            format!("{part}{}", if is_gap { "_" } else { "" })
        });
        format!("{}_{number}", apart.collect::<Vec<_>>().join("."))
    }
}

impl fmt::Display for StoryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Jira's ID of a status. Two statuses can have the same name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StatusId(pub String);

/// What is on the board of a Project of GitHub has IDs of its own. So a move that was meant
/// for the Project never changes the issue itself, also if the Project can't be read any more.
const ON_PROJECT: &str = "project:";

impl StatusId {
    /// The ID of the same on the board of a Project.
    #[must_use]
    pub fn on_project(&self) -> Self {
        Self(format!("{ON_PROJECT}{}", self.0))
    }

    /// Whether the column is one of a Project, and no status of the issue itself.
    pub fn is_on_project(&self) -> bool {
        self.0.starts_with(ON_PROJECT)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub id: StatusId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Story {
    pub id: IssueId,
    pub key: StoryKey,
    pub title: String,
    pub kind: String,
    pub status: Status,
    pub epic: Option<StoryKey>,
    /// The story that this is a sub-task of. Jira keeps both in one list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_task_of: Option<StoryKey>,
    pub assignee: Option<Person>,
    pub points: Option<f32>,
    pub sprint: Option<u64>,
    pub rank: u32,
    pub description: String,
    pub criteria: Vec<String>,
    pub comments: Vec<Comment>,
    pub readiness: Readiness,
    /// When something in it changed for the last time, if its source tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<Timestamp>,
    /// What somebody has found out about whether it can be started. Only a snapshot has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Box<StoryMark>>,
    /// `None` if it isn't from GitHub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_github: Option<Box<IssueParts>>,
}

/// What only an issue on GitHub has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueParts {
    pub labels: Vec<String>,
    pub milestone: Option<String>,
    /// Everybody else that it is assigned to.
    pub also_assigned: Vec<Person>,
    /// Whether GitHub has it closed. The column doesn't have to say so: a Project has
    /// columns of its own.
    #[serde(default)]
    pub is_closed: bool,
}

/// Whether a story can be started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Readiness {
    Unknown,
    Ready,
    Unclear(String),
    TooBig(String),
}

/// A comment on a story or a pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub author: Person,
    pub from_ai: bool,
    pub at: Timestamp,
    pub text: String,
    pub place: Option<String>,
    pub resolved: bool,
}
