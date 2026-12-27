//! Commits of the user.

use jiff::Timestamp;
use serde::Deserialize;

use super::Asking;
use super::repo::Named;
use crate::clean::clean;
use crate::domain::Sha;
use crate::domain::report::{Done, Item};
use crate::github::prs::Account;

/// The time is the one at which it was written. A rebase or a merge only changes the
/// other one.
macro_rules! made {
    () => {
        "fragment Made on Commit {
  oid url messageHeadline authoredDate
  author { user { __typename login databaseId } }
}
"
    };
}
pub(super) use made;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Made {
    oid: String,
    url: String,
    message_headline: String,
    pub authored_date: Timestamp,
    author: Option<Author>,
}

#[derive(Debug, Deserialize)]
struct Author {
    /// `None` if nobody on GitHub has this email address.
    user: Option<Account>,
}

impl Made {
    pub fn user(&self) -> Option<&Account> {
        self.author.as_ref()?.user.as_ref()
    }

    pub fn sha(&self) -> Sha {
        Sha(self.oid.clone())
    }

    pub fn item(&self, asking: &Asking<'_>, repo: &str) -> Option<Item> {
        let done = Done::Committed {
            repo: repo.into(),
            sha: self.sha(),
            title: clean(&self.message_headline),
        };
        asking.item(Some(self.authored_date), done, self.url.clone())
    }
}

/// A commit on the default branch.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OnMain {
    #[serde(flatten)]
    pub made: Made,
    parents: Parents,
    associated_pull_requests: Option<Nodes>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Parents {
    total_count: usize,
}

#[derive(Debug, Deserialize)]
struct Nodes {
    nodes: Vec<Option<Associated>>,
}

#[derive(Debug, Deserialize)]
struct Associated {
    number: u32,
    repository: Named,
}

impl OnMain {
    /// Whether it only brings a branch in, as the merge of a pull request that made `merge`.
    /// After a rebase or a squash, that one is an ordinary commit.
    pub fn is_merge(&self, merge: Option<&str>) -> bool {
        self.parents.total_count > 1 && merge == Some(&self.made.oid)
    }

    /// The numbers of the pull requests of this repo that brought it there.
    pub fn came_with(&self, repo: &str) -> impl Iterator<Item = u32> {
        let prs = self.associated_pull_requests.iter();
        let prs = prs.flat_map(|prs| prs.nodes.iter().flatten());
        let prs = prs.filter(|pr| pr.repository.name_with_owner.eq_ignore_ascii_case(repo));
        prs.map(|pr| pr.number)
    }
}
