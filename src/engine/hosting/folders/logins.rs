//! Keeps the logins of agents and the pictures of trials out of all that goes to GitHub.
//!
//! The two calls that commit and push ask by themselves, so no step can forget it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::failure::{OR_DROP, failed, question};
use super::{GitFolders, tree_of, without_stop};
use crate::agent::{LoginValues, OR_DROP_IT};
use crate::clean::clean;
use crate::domain::work::{Tree, WorkId, WorkPlace};
use crate::engine::create::on_disk;
use crate::engine::works::{Failure, KnownPictures};
use crate::git::{Commit, Held, IsIn, WorkFolder, WorkFolders};

/// How much of the ID of a commit is told.
const SHORT: usize = 8;

/// What nobody else may get, and which of it was found.
struct Private {
    logins: LoginValues,
    pictures: KnownPictures,
    has_picture: Arc<AtomicBool>,
}

impl GitFolders {
    /// The files as they are now, if neither they nor a commit that waits for its push have a
    /// login of the agents or a picture of a trial.
    pub(super) async fn tree_without_login(
        &self,
        work: &WorkPlace,
        (folders, folder): (&WorkFolders, &WorkFolder),
    ) -> Result<Tree, Failure> {
        let private = self.private(work).await?;
        let looked = folders.search_files(folder, private.is_in()).await;
        let (tree, held) = looked.map_err(failed)?;
        held.map_or(Ok(tree_of(&tree)), |held| Err(private.refused(&held)))
    }

    /// Fails if a push of this commit would send a login of the agents or a picture of a trial.
    pub(super) async fn check_commits(
        &self,
        work: &WorkPlace,
        (folders, folder): (&WorkFolders, &WorkFolder),
        commit: &Commit,
    ) -> Result<(), Failure> {
        let private = self.private(work).await?;
        let looked = folders.search_commits(folder, commit, private.is_in());
        let held = looked.await.map_err(failed)?;
        held.map_or(Ok(()), |held| Err(private.refused(&held)))
    }

    /// The same for a push that the user asks for. Several agents can have worked on the
    /// branch, also some that nobody remembers, so all logins count that any of them had, and
    /// all pictures that are still there. A picture goes with its work, but the branch stays:
    /// from then on, nobody finds a copy of it there.
    pub(super) async fn check_all_commits(
        &self,
        folders: &WorkFolders,
        folder: &WorkFolder,
        commit: &Commit,
    ) -> Result<(), Failure> {
        let runner = Arc::clone(&self.runner);
        let read = on_disk(move || runner.all_logins()).await;
        let read = read.map_err(|why| question(without_stop(&why)))?;
        let private = Private {
            logins: read.map_err(question)?,
            pictures: self.all_pictures().await?,
            has_picture: Arc::default(),
        };
        let looked = folders.search_commits(folder, commit, private.is_in());
        match looked.await.map_err(failed)? {
            None => Ok(()),
            Some(Held::Commit(commit)) => Err(question(format!(
                "{} is in the commit {}, so cruisectl doesn't push the branch. Take it out of all \
                 its commits first",
                private.found(),
                &commit.as_str()[..SHORT]
            ))),
            Some(held) => Err(private.refused(&held)),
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

    async fn private(&self, work: &WorkPlace) -> Result<Private, Failure> {
        let logins = self.read_logins(work).await?;
        let (pictures, id) = (self.pictures.clone(), work.id);
        let known = on_disk(move || pictures.of(id)).await;
        let known = known.and_then(|known| known.map_err(|error| error.to_string()));
        let pictures = known.map_err(|why| Failure {
            why: format!(
                "Nobody could check whether a picture of a trial would go to GitHub: {}",
                without_stop(&why)
            ),
            again: true,
        })?;
        Ok(Private {
            logins,
            pictures,
            has_picture: Arc::default(),
        })
    }

    async fn all_pictures(&self) -> Result<KnownPictures, Failure> {
        let pictures = self.pictures.clone();
        let known = on_disk(move || pictures.of_all()).await;
        let known = known.map_err(|why| question(without_stop(&why)))?;
        known.map_err(|(place, error)| {
            question(format!(
                "Nobody can tell whether a picture of a trial of the app is in the commits, since \
                 cruisectl can't read {} ({}). If you can't put that right, look through the \
                 commits yourself, and push them with Git",
                clean(&place.to_string_lossy()),
                error.kind()
            ))
        })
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

impl Private {
    fn is_in(&self) -> IsIn {
        let (logins, pictures) = (self.logins.clone(), self.pictures.clone());
        let has_picture = Arc::clone(&self.has_picture);
        Arc::new(move |text| {
            if logins.are_in(text) {
                return true;
            }
            let is_picture = pictures.have(text);
            has_picture.fetch_or(is_picture, Ordering::Relaxed);
            is_picture
        })
    }

    /// What the search has found.
    fn found(&self) -> &'static str {
        if self.has_picture.load(Ordering::Relaxed) {
            "A picture that only this computer may have, from a trial of the app,"
        } else {
            "Your login for agents"
        }
    }

    /// Nothing of the text there is told.
    fn refused(&self, held: &Held) -> Failure {
        let what = self.found();
        let named = |place: &str| format!("{what} is in {place}. Take it out{OR_DROP}");
        question(match held {
            Held::File(path) => {
                let path = clean(&path.to_string_lossy());
                format!("{}. The file is {path}", named("a file"))
            }
            Held::Name => named("the name of a file"),
            Held::Commit(commit) => format!(
                "{what} is in the commit {}, so it can't be pushed. Drop this work, and hand the \
                 story over again",
                &commit.as_str()[..SHORT]
            ),
        })
    }
}
