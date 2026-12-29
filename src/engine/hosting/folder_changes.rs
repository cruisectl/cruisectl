//! What the work folder of a story has changed, for the window.

use super::folders::FolderPlace;
use super::shown::whole;
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::engine::Engine;
use crate::store::Program;

const NO_FOLDERS: &str = "The demo has no work folders.";
const NO_SESSION: &str = "cruisectl doesn't know this session any more.";
const NOT_AN_AGENT: &str = "No agent works in this session.";

impl Engine {
    /// Only looks, also beside an agent. `None` if there is no work folder, such as before the
    /// work begins. An error is for the user.
    pub(in crate::engine) async fn folder_changes(
        &self,
        of: FolderOwner,
    ) -> Result<Option<FolderChanges>, String> {
        let host = self.host().ok_or(NO_FOLDERS)?;
        let folders = host.changed.clone().ok_or(NO_FOLDERS)?;
        let (repo, place) = match of {
            FolderOwner::Work(id) => {
                let work = host.works.place_of(id)?;
                (work.repo, FolderPlace::Branch(work.branch))
            }
            FolderOwner::Session(id) => {
                let session = self.lock().own.saved(id).ok_or(NO_SESSION)?;
                let Program::Agent { repo, .. } = session.program else {
                    return Err(NOT_AN_AGENT.into());
                };
                (repo, FolderPlace::Path(session.folder))
            }
        };
        let changes = folders.changes_in(&repo, &place).await;
        changes.map_err(|why| whole(&why))
    }
}
