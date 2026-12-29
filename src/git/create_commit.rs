//! Writes a commit without touching a branch, the index or a file.

use std::path::Path;

use super::blobs::one_line;
use super::call::Call;
use super::error::GitError;
use super::fresh::SAVED;
use super::program::Git;
use super::refused::Refused;
use super::repo::{Commit, RepoSettings};
use super::stand_in::StandIn;
use super::store::Store;
use super::tree::Tree;
use super::user::InRepo;
use super::work_folder::{WorkFolder, WorkFolders};

/// Who makes a commit, as Git's settings say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Author {
    pub author: (String, String),
    pub committer: (String, String),
}

impl Author {
    /// The settings of the work folder count more than what Git would use in the user's repo.
    pub async fn read(store: &Store, folder: &WorkFolder) -> Result<Self, GitError> {
        let here = RepoSettings::read(&store.git, &folder.data()).await?;
        let there = store.settings_in_repo().await?;
        Self::with(|name| here.get(name).or_else(|| there.who(name)))
    }

    fn with<'a>(value_of: impl Fn(&str) -> Option<&'a str>) -> Result<Self, GitError> {
        let get = |name: &str| {
            let value = value_of(name).map(|value| value.trim().to_string());
            value.filter(|value| !value.is_empty())
        };
        let who = |role: &str| {
            let of = |what: &str| {
                let value = get(&format!("{role}.{what}"));
                value.or_else(|| get(&format!("user.{what}")))
            };
            Some((of("name")?, of("email")?))
        };
        let (author, committer) = (who("author"), who("committer"));
        let both = author.zip(committer);
        let (author, committer) = both.ok_or(Refused::NoName)?;
        Ok(Self { author, committer })
    }

    /// For the user, who may not want everybody to see this address.
    fn text(&self) -> String {
        let named = |(name, email): &(String, String)| format!("{name} <{email}>");
        let author = named(&self.author);
        if self.author == self.committer {
            author
        } else {
            format!("{author}, committed by {}", named(&self.committer))
        }
    }

    /// For commits that only keep something.
    pub fn program() -> Self {
        let us = ("cruisectl".to_string(), "cruisectl@localhost".to_string());
        Self {
            author: us.clone(),
            committer: us,
        }
    }
}

impl Git {
    /// Whom the commits for a repo of the user will name, if the work folder says nothing else.
    pub async fn who_commits(&self, repo: &Path) -> Result<String, GitError> {
        let there = InRepo::read(self, repo).await?;
        Ok(Author::with(|name| there.who(name))?.text())
    }
}

impl WorkFolders {
    /// Whom the commits in this work folder will name.
    pub async fn who_commits(&self, folder: &WorkFolder) -> Result<String, GitError> {
        Ok(Author::read(&self.store, folder).await?.text())
    }
}

pub(super) struct NewCommit<'a> {
    pub tree: &'a Tree,
    pub parents: &'a [&'a Commit],
    pub message: &'a str,
}

impl NewCommit<'_> {
    pub async fn write(&self, own: &StandIn<'_>, who: &Author) -> Result<Commit, GitError> {
        commit_in(&own.ask(&self.call(own, who)?).await?)
    }

    /// A commit of the program that has the same ID whenever it is written.
    pub async fn write_undated(&self, own: &StandIn<'_>) -> Result<Commit, GitError> {
        const BEGIN: &str = "1970-01-01T00:00:00Z";
        let call = self.call(own, &Author::program())?;
        let call = call.with("GIT_AUTHOR_DATE", BEGIN);
        commit_in(&own.ask(&call.with("GIT_COMMITTER_DATE", BEGIN)).await?)
    }

    fn call(&self, own: &StandIn<'_>, who: &Author) -> Result<Call, GitError> {
        let mut words = [&SAVED[..], &["commit-tree", self.tree.as_str()]].concat();
        for parent in self.parents {
            words.extend(["-p", parent.as_str()]);
        }
        let call = own
            .words(&words)
            .with("GIT_AUTHOR_NAME", &who.author.0)
            .with("GIT_AUTHOR_EMAIL", &who.author.1)
            .with("GIT_COMMITTER_NAME", &who.committer.0)
            .with("GIT_COMMITTER_EMAIL", &who.committer.1)
            .input(own.list(self.message.as_bytes())?);
        Ok(call)
    }
}

pub(super) fn commit_in(answer: &[u8]) -> Result<Commit, GitError> {
    let commit = Commit::parse(&one_line(answer));
    commit.ok_or_else(|| GitError::Failed("it gave no commit".to_string()))
}
