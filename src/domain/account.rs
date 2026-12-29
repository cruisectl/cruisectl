use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;

/// The account and the board in the settings. What was read from one must not
/// be shown for another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub struct JiraAccount {
    /// The host name, that of GitHub for a board of issues.
    pub site: String,
    /// The login, if it is on GitHub.
    pub email: String,
    pub board: BoardId,
}

/// Which board of the site it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(untagged)]
pub enum BoardId {
    /// Jira's number of it.
    Jira(u64),
    Issues(Box<IssueBoard>),
}

/// Issues on GitHub, on the board of a Project if there is one. Which repos they are from is
/// no part of it: their keys say it, and one repo more must not take away the user's work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub struct IssueBoard {
    pub project: Option<String>,
}

/// The service that has the stories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoryService {
    #[default]
    Jira,
    GitHub,
}

impl StoryService {
    /// Where nobody is logged in, the stories are from Jira.
    pub fn of(account: Option<&JiraAccount>) -> Self {
        account.map_or(Self::Jira, |account| account.board.service())
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Jira => "Jira",
            Self::GitHub => "GitHub",
        }
    }

    /// The most characters that it takes for a title.
    pub fn longest_title(self) -> usize {
        match self {
            Self::Jira => 255,
            Self::GitHub => 256,
        }
    }

    /// One of our own texts about Jira, with the name of this service in its place. Nothing
    /// that somebody else wrote may go through this, since it would change their words.
    pub fn says(self, text: &'static str) -> String {
        match self {
            Self::Jira => text.into(),
            Self::GitHub => text
                .replace("in Jira", "on GitHub")
                .replace("In Jira", "On GitHub")
                .replace(Self::Jira.name(), self.name()),
        }
    }
}

impl BoardId {
    /// The service that has the stories of this board.
    pub fn service(&self) -> StoryService {
        match self {
            Self::Jira(_) => StoryService::Jira,
            Self::Issues(_) => StoryService::GitHub,
        }
    }

    /// The same Project is the same board, in whatever letters the settings have it.
    pub fn of_issues(project: Option<&str>) -> Self {
        Self::Issues(Box::new(IssueBoard {
            project: project.map(str::to_lowercase),
        }))
    }
}

impl JiraAccount {
    /// Whether the stories are issues, which come with the login of GitHub.
    pub fn is_on_github(&self) -> bool {
        self.board.service() == StoryService::GitHub
    }

    /// On the same site, a key means the same story, whoever is logged in.
    pub fn has_same_site(&self, other: &Self) -> bool {
        self.site.eq_ignore_ascii_case(&other.site)
    }

    pub fn has_same_email(&self, other: &Self) -> bool {
        self.email.eq_ignore_ascii_case(&other.email)
    }
}

/// The end of every address of Jira Cloud.
const CLOUD: &str = ".atlassian.net";

/// The host of GitHub, and the end of those that it runs for companies.
const GITHUB: &str = "github.com";
const OF_COMPANIES: &str = ".ghe.com";

/// The host name of a site in Jira Cloud, in small letters. The login goes there,
/// so nothing else is one: no address, no other domain, and no letters that only
/// look like others.
pub(crate) fn cloud_site(site: &str) -> Option<String> {
    with_name(site, CLOUD)
}

/// A host of GitHub in small letters, as strict as [`cloud_site`] for the same reason.
pub(crate) fn github_host(host: &str) -> Option<String> {
    if host.eq_ignore_ascii_case(GITHUB) {
        return Some(GITHUB.into());
    }
    with_name(host, OF_COMPANIES)
}

/// `owner/name` of a repo on GitHub, which becomes a part of addresses.
pub(crate) fn is_github_repo(text: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    text.split_once('/').is_some_and(|(owner, name)| {
        let is_name = name.chars().all(|c| is_plain(c) || c == '.');
        let is_somewhere_else = ["", ".", ".."].contains(&name);
        !owner.is_empty() && owner.chars().all(is_plain) && is_name && !is_somewhere_else
    })
}

/// Owner and number of a Project on GitHub, such as `shop/7`. The number has one form only,
/// since it is a part of the name of a board.
pub(crate) fn github_project(text: &str) -> Option<(&str, i32)> {
    let (owner, digits) = text.split_once('/')?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let number = digits.parse::<i32>().ok().filter(|number| *number > 0)?;
    let is_usual = number.to_string() == digits;
    (!owner.is_empty() && owner.chars().all(is_plain) && is_usual).then_some((owner, number))
}

fn with_name(host: &str, end: &str) -> Option<String> {
    let host = host.to_ascii_lowercase();
    let name = host.strip_suffix(end)?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let is_name = !name.is_empty() && name.chars().all(is_plain);
    let is_odd = name.starts_with('-') || name.ends_with('-') || name.starts_with("xn--");
    (is_name && !is_odd).then_some(host)
}
