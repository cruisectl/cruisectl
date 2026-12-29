//! What becomes of the work folder of a branch from earlier if the main branch has moved on
//! since.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::time::{Instant, timeout_at};

use super::{GitFolders, failed, main_of, untouched};
use crate::clean::clean;
use crate::domain::work::WorkPlace;
use crate::engine::works::Failure;
use crate::git::{WorkFolder, WorkFolders};

/// How long the remote gets to say what is new. Then the last fetch counts.
pub(super) struct RemoteWaits {
    pub start: Duration,
    /// The user waits for the form.
    pub form: Duration,
    /// The user waits before they stop an agent.
    pub stop: Duration,
}

impl Default for RemoteWaits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(30),
            form: Duration::from_secs(5),
            stop: Duration::from_secs(4),
        }
    }
}

/// How a branch stands to the main branch.
pub(super) struct SinceMain {
    /// The commits of the main branch that it lacks. `None` if nobody can tell.
    pub lacks: Option<usize>,
    /// Whether the remote was just asked. If not, there can be more.
    pub is_asked: bool,
}

impl SinceMain {
    async fn look(folders: &WorkFolders, folder: &WorkFolder, until: Instant) -> Self {
        let fetched = timeout_at(until, folders.store().fetch()).await;
        match &fetched {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!("could not ask whether the main branch has moved on: {error}");
            }
            Err(_) => tracing::warn!("nobody said in time whether the main branch has moved on"),
        }
        let lacks = async {
            let main = main_of(folders).await?;
            let state = folders.state(folder, Some(&main)).await.map_err(failed)?;
            Ok(state.behind)
        };
        let lacks = lacks.await.unwrap_or_else(|failure: Failure| {
            tracing::warn!("could not compare with the main branch: {}", failure.why);
            None
        });
        Self {
            lacks,
            is_asked: matches!(fetched, Ok(Ok(()))),
        }
    }

    fn lacks_some(&self) -> bool {
        self.lacks.is_some_and(|commits| commits > 0)
    }

    /// Whether the branch can begin again. Without the remote, nothing makes room for that.
    async fn may_begin_again(&self, folders: &WorkFolders, folder: &WorkFolder) -> bool {
        self.is_asked && self.lacks_some() && is_new(folders, folder).await
    }

    /// What the user should know, and `how` to get the commits begins the next sentence.
    /// `None` if the branch has all of the main branch.
    pub fn in_words(&self, [branch, main]: [&str; 2], how: &str, folder: &Path) -> Option<String> {
        let (branch, main) = (clean(branch), clean(main));
        let count = match self.lacks {
            Some(0) if self.is_asked => return None,
            Some(0) | None => return Some(nobody_knows(&branch, &main)),
            Some(1) => "1 newer commit".into(),
            Some(commits) => format!("{commits} newer commits"),
        };
        let least = if self.is_asked { "" } else { "at least " };
        Some(format!(
            "The branch {branch} lacks {least}{count} of {main}. {how} \"git fetch\" and \
             \"git merge origin/{main}\" in {}.",
            folder.display()
        ))
    }
}

/// Both are safe for the terminal.
fn nobody_knows(branch: &str, main: &str) -> String {
    format!("Nobody could find out whether {main} has moved on since the branch {branch} began.")
}

impl GitFolders {
    /// The folder from earlier in which a new agent begins, with what the user should know
    /// about it. `None` if it had nothing of its own while the main branch has moved on: then it
    /// is in the trash, at the place in `trashed`, and a new one can begin with the newest main.
    pub(super) async fn for_new_agent(
        &self,
        folders: &WorkFolders,
        folder: WorkFolder,
        work: &WorkPlace,
        trashed: &mut Option<PathBuf>,
    ) -> Result<Option<(WorkFolder, Option<String>)>, Failure> {
        let until = Instant::now() + self.waits.start;
        let since = SinceMain::look(folders, &folder, until).await;
        let mut stays = None;
        if since.may_begin_again(folders, &folder).await {
            match self.make_room(folders, &folder, work).await {
                // The user has heard all about this one, see `is_new`.
                Ok(room) => {
                    *trashed = Some(room.trashed.path);
                    return Ok(None);
                }
                // The agent can go on in the folder as it is.
                Err(why) => stays = Some(why.as_note()),
            }
        }
        let main = &folders.store().repo().default_branch;
        let how = "To get them, stop the agent. Then run";
        let told = since.in_words([&work.branch, main], how, folder.path());
        let told = told.map(|told| match stays {
            Some(why) => format!("{told} It didn't begin again with the newest commit: {why}"),
            None => told,
        });
        Ok(Some((folder, told)))
    }

    /// See [`LiveFolders::since_main`](super::LiveFolders::since_main).
    pub(super) async fn look_since_main(
        &self,
        repo: &str,
        branch: &str,
    ) -> Result<Option<String>, Failure> {
        let until = Instant::now() + self.waits.form;
        // A repo without any work folder isn't loaded just for this.
        let Some(folders) = self.linked.existing(repo).await? else {
            return Ok(None);
        };
        if folders.find(branch).await.map_err(failed)?.is_none() {
            return Ok(None);
        }
        // Only these know the name of its main branch, and they may have to ask for it.
        let Ok(folders) = timeout_at(until, self.linked.folders(repo)).await else {
            return Ok(Some(nobody_knows(&clean(branch), "the main branch")));
        };
        let folders = folders?;
        let Some(folder) = folders.find(branch).await.map_err(failed)? else {
            return Ok(None);
        };
        let since = SinceMain::look(&folders, &folder, until).await;
        let main = &folders.store().repo().default_branch;
        if since.may_begin_again(&folders, &folder).await {
            // A small window has only room for the first sentence.
            return Ok(Some(format!(
                "This branch has nothing of its own, so it begins again with the newest {}. If \
                 something would get lost in its work folder {}, it stays as it is.",
                clean(main),
                folder.path().display()
            )));
        }
        let how = "To get them before the agent starts, run";
        Ok(since.in_words([branch, main], how, folder.path()))
    }
}

/// Whether the branch has nothing of its own, neither here nor on the remote, and the user has
/// heard all about its folder. If nobody can tell, it has.
async fn is_new(folders: &WorkFolders, folder: &WorkFolder) -> bool {
    folders.store().tip(folder.branch()).await == Ok(None)
        && folders.has_news_of_setup(folder).await == Ok(false)
        && matches!(untouched(folders, folder).await, Ok(Some(_)))
}
