//! What becomes of the work folder of a branch from earlier if the main branch has moved on
//! since.

use std::time::Duration;

use tokio::time::timeout;

use super::{GitFolders, failed, main_of, untouched};
use crate::clean::clean;
use crate::domain::work::WorkPlace;
use crate::engine::works::Failure;
use crate::git::{WorkFolder, WorkFolders};

/// How long the remote gets to say what is new, before the last fetch counts.
const BEFORE_A_START: Duration = Duration::from_secs(30);
/// The user waits for the form.
const BEFORE_THE_FORM: Duration = Duration::from_secs(5);

/// How a branch stands to the main branch.
struct SinceMain {
    /// The commits of the main branch that it lacks. `None` if nobody can tell.
    lacks: Option<usize>,
    /// Whether the remote was just asked. If not, there can be more.
    is_asked: bool,
}

impl SinceMain {
    async fn look(folders: &WorkFolders, folder: &WorkFolder, patience: Duration) -> Self {
        let fetched = timeout(patience, folders.store().fetch()).await;
        if let Ok(Err(error)) = &fetched {
            tracing::warn!("could not ask whether the main branch has moved on: {error}");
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

    fn has_moved(&self) -> bool {
        self.lacks.is_some_and(|commits| commits > 0)
    }

    /// `None` if the branch has all of the main branch.
    fn in_words(&self, folders: &WorkFolders, branch: &str) -> Option<String> {
        let (branch, main) = (clean(branch), main_name(folders));
        let commits = match self.lacks {
            Some(0) if self.is_asked => return None,
            Some(0) | None => {
                return Some(format!(
                    "Nobody could find out whether {main} has moved on since the branch {branch} \
                     began."
                ));
            }
            Some(1) => "1 newer commit".into(),
            Some(commits) => format!("{commits} newer commits"),
        };
        Some(format!("The branch {branch} lacks {commits} of {main}."))
    }
}

impl GitFolders {
    /// The folder from earlier in which a new agent begins, with what the user should know
    /// about it. `None` if it had nothing of its own while the main branch has moved on: then it
    /// is in the trash, and a new one can begin with the newest main.
    pub(super) async fn for_new_agent(
        &self,
        folders: &WorkFolders,
        folder: WorkFolder,
        work: &WorkPlace,
    ) -> Result<Option<(WorkFolder, Option<String>)>, Failure> {
        let since = SinceMain::look(folders, &folder, BEFORE_A_START).await;
        if since.has_moved() && is_new(folders, &folder).await {
            // Whatever it says, the agent can go on in the folder as it is.
            if let Err(failure) = self.make_room(folders, &folder, work).await {
                tracing::info!("a work folder stays on an older main: {}", failure.why);
            }
            if folders.find(&work.branch).await.map_err(failed)?.is_none() {
                return Ok(None);
            }
        }
        let told = since.in_words(folders, &work.branch);
        Ok(Some((folder, told)))
    }

    /// See [`LiveFolders::since_main`](super::LiveFolders::since_main).
    pub(super) async fn look_since_main(
        &self,
        repo: &str,
        branch: &str,
    ) -> Result<Option<String>, Failure> {
        // A repo without any work folder isn't loaded just for this.
        let Some(folders) = self.linked.existing(repo).await? else {
            return Ok(None);
        };
        if folders.find(branch).await.map_err(failed)?.is_none() {
            return Ok(None);
        }
        // Only these know the name of its main branch.
        let folders = self.linked.folders(repo).await?;
        let Some(folder) = folders.find(branch).await.map_err(failed)? else {
            return Ok(None);
        };
        let since = SinceMain::look(&folders, &folder, BEFORE_THE_FORM).await;
        let main = main_name(&folders);
        if since.has_moved() && is_new(&folders, &folder).await {
            return Ok(Some(format!(
                "There is no work on this branch yet, and {main} has moved on. So it begins again \
                 with the newest {main}, unless something in its work folder would get lost."
            )));
        }
        let told = since.in_words(&folders, branch);
        Ok(told.map(|told| {
            if since.has_moved() {
                format!(
                    "{told} To get them before the agent starts, run \"git fetch\" and \"git \
                     merge origin/{main}\" in its work folder."
                )
            } else {
                told
            }
        }))
    }
}

/// Whether nobody has done anything on the branch, neither here nor on the remote. If nobody can
/// tell, somebody has.
async fn is_new(folders: &WorkFolders, folder: &WorkFolder) -> bool {
    let is_only_here = folders.store().tip(folder.branch()).await == Ok(None);
    is_only_here && matches!(untouched(folders, folder).await, Ok(Some(_)))
}

fn main_name(folders: &WorkFolders) -> String {
    clean(&folders.store().repo().default_branch)
}
