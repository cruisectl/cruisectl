//! Stories of the board and the comments on them.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::StoryMark;
use super::account::is_github_repo;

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

/// The Jira key, such as `PAY-129`, or an issue on GitHub, such as `shop/pay#12`.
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

    /// What names the story in a branch of this repo. An issue of the repo itself has only
    /// its number there, and one of another repo also the name of that.
    pub fn in_branch(&self, repo: &str) -> String {
        let Some((home, number)) = self.issue() else {
            return self.0.clone();
        };
        if home.eq_ignore_ascii_case(repo) {
            return number.to_string();
        }
        let name = home.rsplit('/').next().unwrap_or_default();
        let name = name.replace(|c: char| !c.is_ascii_alphanumeric() && c != '_', "-");
        let name = name.trim_start_matches(['-', '_']);
        format!("{name}-{number}")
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
