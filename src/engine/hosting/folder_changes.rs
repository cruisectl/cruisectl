//! What the work folder of a story has changed, for the window.

use super::folders::FolderPlace;
use super::shown::whole;
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::domain::work::WorkId;
use crate::engine::Engine;
use crate::engine::works::WorkState;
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
        let own = match of {
            FolderOwner::Work(id) => id,
            FolderOwner::Session(id) => WorkId(id),
        };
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
        let agents = self.agents_in(host.works.states(), &repo, own);
        let changes = folders.changes_in(&repo, &place, &agents).await;
        changes.map_err(|why| whole(&why))
    }

    /// Who can have left a login in a folder of this repo. An agent can get to files that another
    /// one has made, so not only the one that is asked about counts. The logins of an agent in a
    /// terminal are noted under its conversation. `own` is always there: with nobody to ask for,
    /// not even the logins that are in use now would count.
    fn agents_in(&self, works: Vec<WorkState>, repo: &str, own: WorkId) -> Vec<WorkId> {
        let works = works.into_iter().map(|state| state.saved.work);
        let works = works.filter(|work| work.repo.eq_ignore_ascii_case(repo));
        let conversations = self.lock().own.conversations_in(repo).into_iter();
        let others = works.map(|work| work.id).chain(conversations.map(WorkId));
        [own]
            .into_iter()
            .chain(others.filter(|id| *id != own))
            .collect()
    }
}
