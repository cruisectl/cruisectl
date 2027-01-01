//! Keeps on disk what the user changed in a story, until Jira has it.
//!
//! The file also has the story as it was when the user began. Without that,
//! nobody could tell what somebody else changed since.

use std::collections::HashSet;
use std::io;
#[cfg(any(test, feature = "testing"))]
use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::json_folder::{FileRecord, JsonFolder};
use super::record::version_for;
use crate::domain::{JiraAccount, Notice, OpenStory, StoryChange, StoryInput};
use crate::paths::Paths;

/// Raise it whenever [`StoryEdit`] or a type in it changes. A file for Jira has the other
/// number as long as it has nothing that an older cruisectl can't read or would lose. The
/// form of an issue does: its labels are names with commas between them.
const VERSION: u64 = 4;
/// Never raise this one. Once something new is in the files for Jira too, all files get the
/// next `VERSION`, and this constant goes away: the numbers in between stand for files for
/// GitHub, so a cruisectl that knows them would open one for Jira without knowing what is new.
const VERSION_FOR_JIRA: u64 = 2;
/// How long a story that was only opened is remembered. A window can still have
/// it open, also over weeks: a closed one forgets it by itself.
const UNTOUCHED: SignedDuration = SignedDuration::from_hours(24 * 60);

/// A story that is open for editing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryEdit {
    pub id: Uuid,
    /// The edits that this one goes on with. A text of the user's editor can still
    /// name one of them.
    pub was: Vec<Uuid>,
    /// Who edits it. Nobody else may see it or send it.
    pub account: Option<JiraAccount>,
    /// As it was in Jira when the user began.
    pub story: OpenStory,
    /// As it should be.
    pub input: StoryInput,
    /// Names what was typed, so that a window with an older text is noticed.
    pub version: Uuid,
    pub state: EditState,
    /// What the change replaced of others, until the user has seen it.
    pub to_show: Option<Notice>,
    /// Whether a change of it whose answer got lost can still arrive, although Jira
    /// didn't have it. Nothing that is typed since changes that.
    pub may_arrive: bool,
    /// The AI program that wrote it, or some of it. Then nothing of it goes to Jira
    /// before a window has shown the user what changes.
    #[serde(default)]
    pub ai: Option<String>,
    pub since: Timestamp,
}

/// How far an edit is on its way to Jira.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EditState {
    Writing,
    /// Sent, and nobody knows yet whether Jira has it. This is saved before the
    /// request: only then does it survive a crash during it.
    Sent(Box<StoryChange>),
    /// Why it isn't in Jira, or not all of it.
    NotSaved(String),
    /// Jira has all of it. It only stays for what the user has to see.
    Saved,
}

impl StoryEdit {
    /// Whether there is something that Jira doesn't have, as far as is known, or
    /// that the user hasn't seen, or a warning to give. A field that is locked by
    /// now counts too: nobody may forget what the user typed there.
    pub fn is_changed(&self) -> bool {
        let is_sent = matches!(self.state, EditState::Sent(_));
        is_sent || self.to_show.is_some() || self.may_arrive || self.has_text()
    }

    /// Whether the user wants something else than the story had.
    pub fn has_text(&self) -> bool {
        self.state != EditState::Saved && !self.story.differs(&self.input).is_empty()
    }

    /// Whether this is the edit with that ID, or goes on with it.
    pub fn is_from(&self, id: Uuid) -> bool {
        self.id == id || self.was.contains(&id)
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u64,
    edit: StoryEdit,
}

impl FileRecord for Record {
    const NEWEST: u64 = VERSION;
    const THIS: &str = "the change";
    const ONE: &str = "a change of a story";
    const ALL: &str = "your unsaved changes of stories";
    /// An older one replaces nothing by itself: it is compared with the story before it
    /// is sent.
    const MUST_LAST: bool = false;

    fn id(&self) -> Uuid {
        self.edit.id
    }
}

/// The edits of one profile. All functions block.
#[derive(Clone, Debug)]
pub struct EditStore {
    files: JsonFolder,
}

impl EditStore {
    pub fn new(paths: &Paths) -> Self {
        Self {
            files: JsonFolder::new(paths.data_dir.join("edits")),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn folder(&self) -> &Path {
        &self.files.path
    }

    /// The disk hangs until this is dropped.
    #[cfg(any(test, feature = "testing"))]
    pub fn hang(&self) -> std::sync::mpsc::Sender<()> {
        self.files.order.hang()
    }

    /// Ends once one more than now waits for the disk, for longer than anyone waits
    /// for it.
    #[cfg(any(test, feature = "testing"))]
    pub fn until_too_late(&self) -> impl Future<Output = ()> + use<> {
        self.files.until_too_late()
    }

    /// Removes everything, for the demo.
    pub fn clear(&self) -> io::Result<()> {
        self.files.clear()
    }

    pub fn save(&self, edit: &StoryEdit) -> Result<(), String> {
        self.files.save(&Record {
            version: version_for(edit.account.as_ref(), VERSION, VERSION_FOR_JIRA),
            edit: edit.clone(),
        })
    }

    pub fn remove(&self, id: Uuid) -> Result<(), String> {
        self.files.remove::<Record>(id)
    }

    /// Also those that it goes on with. They go first: they are still there if it was
    /// never saved, and without it, they would come back at the next start.
    pub fn remove_with_older(&self, edit: &StoryEdit) -> Result<(), String> {
        let place = self.files.order.place();
        let mut all = edit.was.iter().chain([&edit.id]);
        all.try_for_each(|id| self.files.remove_at::<Record>(place, *id))
    }

    /// All edits, the oldest first, and why others can't be read. Forgets stories
    /// that were opened long ago and never changed, and edits that another one goes
    /// on with: a crash came before those were removed.
    pub fn all(&self) -> (Vec<StoryEdit>, Vec<String>) {
        let (records, problems) = self.files.all::<Record>();
        let edits: Vec<_> = records.into_iter().map(|record| record.edit).collect();
        let went_on: HashSet<Uuid> = edits.iter().flat_map(|edit| edit.was.clone()).collect();
        let is_old = |edit: &StoryEdit| {
            let age = Timestamp::now().duration_since(edit.since);
            went_on.contains(&edit.id) || !edit.is_changed() && age > UNTOUCHED
        };
        let (old, mut edits): (Vec<_>, Vec<_>) = edits.into_iter().partition(is_old);
        for edit in old {
            if let Err(why) = self.remove(edit.id) {
                tracing::warn!("{why}");
            }
        }
        edits.sort_by_key(|edit| edit.since);
        (edits, problems)
    }
}

#[cfg(test)]
#[path = "edits_tests.rs"]
mod tests;
