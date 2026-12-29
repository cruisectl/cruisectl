//! Keeps the logins of agents out of all that goes to GitHub.
//!
//! The two calls that commit and push ask by themselves, so no step can forget it.

use std::sync::Arc;

use super::failure::{OR_DROP, failed, question};
use super::{GitFolders, tree_of, without_stop};
use crate::agent::{LoginValues, OR_DROP_IT};
use crate::clean::clean;
use crate::domain::work::{Tree, WorkId, WorkPlace};
use crate::engine::create::on_disk;
use crate::engine::works::Failure;
use crate::git::{Commit, Held, IsIn, WorkFolder, WorkFolders};

/// How much of the ID of a commit is told.
const SHORT: usize = 8;

impl GitFolders {
    /// The files as they are now, if neither they nor a commit that waits for its push have a
    /// login of the agents.
    pub(super) async fn tree_without_login(
        &self,
        work: &WorkPlace,
        (folders, folder): (&WorkFolders, &WorkFolder),
    ) -> Result<Tree, Failure> {
        let logins = self.read_logins(work).await?;
        let looked = folders.search_files(folder, is_in(&logins)).await;
        let (tree, held) = looked.map_err(failed)?;
        held.map_or(Ok(tree_of(&tree)), |held| Err(refused(&held)))
    }

    /// Fails if a push of this commit would send a login of the agents.
    pub(super) async fn check_commits(
        &self,
        work: &WorkPlace,
        (folders, folder): (&WorkFolders, &WorkFolder),
        commit: &Commit,
    ) -> Result<(), Failure> {
        let logins = self.read_logins(work).await?;
        let looked = folders.search_commits(folder, commit, is_in(&logins)).await;
        let held = looked.map_err(failed)?;
        held.map_or(Ok(()), |held| Err(refused(&held)))
    }

    /// The same for a push that the user asks for. Several agents can have worked on the
    /// branch, also some that nobody remembers, so all logins count that any of them had.
    pub(super) async fn check_all_logins(
        &self,
        folders: &WorkFolders,
        folder: &WorkFolder,
        commit: &Commit,
    ) -> Result<(), Failure> {
        let runner = Arc::clone(&self.runner);
        let read = on_disk(move || runner.all_logins()).await;
        let read = read.map_err(|why| question(without_stop(&why)))?;
        let logins = read.map_err(question)?;
        let looked = folders.search_commits(folder, commit, is_in(&logins)).await;
        match looked.map_err(failed)? {
            None => Ok(()),
            Some(Held::Commit(commit)) => Err(question(format!(
                "Your login for agents is in the commit {}, so cruisectl doesn't push the branch. \
                 Take it out of all its commits first",
                &commit.as_str()[..SHORT]
            ))),
            Some(held) => Err(refused(&held)),
        }
    }

    /// Fails if this message has a login of the agents.
    pub(super) async fn check_message(
        &self,
        work: &WorkPlace,
        message: &str,
    ) -> Result<(), Failure> {
        if self.read_logins(work).await?.are_in_words(message) {
            return Err(question(format!(
                "Your login for agents is in the message of the commit{OR_DROP}"
            )));
        }
        Ok(())
    }

    /// All that these agents had, for somebody who only looks. An error has nothing that the user
    /// could do about a work, since there may be none.
    pub(super) async fn logins_of_agents(&self, agents: &[WorkId]) -> Result<LoginValues, Failure> {
        let (runner, agents) = (Arc::clone(&self.runner), agents.to_vec());
        let read = on_disk(move || runner.logins_of_all(&agents)).await;
        let read = read.map_err(|why| Failure { why, again: true })?;
        read.map_err(|why| question(why.strip_suffix(OR_DROP_IT).unwrap_or(&why)))
    }

    pub(super) async fn read_logins(&self, work: &WorkPlace) -> Result<LoginValues, Failure> {
        let (runner, id) = (Arc::clone(&self.runner), work.id);
        let read = on_disk(move || runner.logins_of(&id)).await;
        let read = read.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        read.map_err(question)
    }
}

pub(super) fn is_in(logins: &LoginValues) -> IsIn {
    let logins = logins.clone();
    Arc::new(move |text| logins.are_in(text))
}

/// Nothing of the text there is told.
fn refused(held: &Held) -> Failure {
    let named = |place: &str| format!("Your login for agents is in {place}. Take it out{OR_DROP}");
    question(match held {
        Held::File(path) => {
            let path = clean(&path.to_string_lossy());
            format!("{}. The file is {path}", named("a file"))
        }
        Held::Name => named("the name of a file"),
        Held::Commit(commit) => format!(
            "Your login for agents is in the commit {}, so it can't be pushed. Drop this work, and \
             hand the story over again",
            &commit.as_str()[..SHORT]
        ),
    })
}
