//! A work folder from earlier that goes to the trash for a new one, or why it can't.

use std::path::PathBuf;

use super::failure::{failed, question};
use crate::clean::clean;
use crate::engine::works::Failure;
use crate::git::{GitError, Kept, Trashed, WorkFolder, WorkFolders};

pub(super) struct Room {
    pub trashed: Trashed,
    /// Where a setup had undone changes and the user may not have heard of it. Nobody reads
    /// that in the trash.
    pub lost: Vec<PathBuf>,
}

impl Room {
    /// The user hears of it before an agent starts in the folder that has taken its place.
    pub async fn tell_in(&self, folders: &WorkFolders, new: &WorkFolder) -> Result<(), Failure> {
        let kept = folders.keep_lost(new, &self.lost).await;
        kept.map_err(failed)
    }
}

/// Nothing in the folder was touched.
pub(super) enum NoRoom {
    /// A program of an agent or a setup.
    Runs,
    /// A terminal or another program of the user.
    IsOpen,
    Changed,
    Kept(Kept),
    /// Nobody can tell.
    Failed(Failure),
}

impl From<Failure> for NoRoom {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl NoRoom {
    /// For a work that can't go on without the user.
    pub fn into_question(self, folder: &WorkFolder) -> Failure {
        let path = folder.path().display();
        let move_it = |what| {
            question(format!(
                "There are {what} from earlier in the work folder {path}. Move it elsewhere, then \
                 go on"
            ))
        };
        match self {
            Self::Runs => Failure {
                why: format!("A program from earlier still runs in the work folder {path}"),
                again: true,
            },
            Self::IsOpen => question(format!(
                "A terminal or another program is still open in the work folder {path}. Close it, \
                 then go on"
            )),
            Self::Failed(failure) => failure,
            Self::Kept(Kept::Busy(busy)) => failed(busy.into()),
            Self::Kept(Kept::Unknown(error @ GitError::Damaged { .. })) => question(format!(
                "{}. Repair it or move the work folder {path} elsewhere, then go on",
                failed(error).why
            )),
            Self::Kept(Kept::Unknown(error)) => failed(error),
            Self::Kept(Kept::Ignored(_)) => move_it("files that Git ignores"),
            Self::Changed | Self::Kept(_) => move_it("changes"),
        }
    }

    /// For an agent that goes on there all the same, as a sentence.
    pub fn as_note(&self) -> String {
        match self {
            Self::Runs => "A program from earlier still runs in the work folder.".into(),
            Self::IsOpen => "A terminal or another program is open in the work folder.".into(),
            Self::Changed => "The work folder has changes from earlier.".into(),
            Self::Kept(kept) => clean(&kept.to_string()),
            Self::Failed(failure) => format!("{}.", failure.why),
        }
    }
}
