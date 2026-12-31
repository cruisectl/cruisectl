//! Keeps comments and logged time on disk until Jira has them.

use std::io;
#[cfg(any(test, feature = "testing"))]
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::editing::EditorFiles;
use super::json_folder::{FileRecord, JsonFolder};
use super::record::version_for;
use crate::domain::{Audience, JiraAccount, PostInput, PostKind, PostNotice, StoryKey};
use crate::paths::Paths;
use crate::ports::OpenedComment;

/// Raise it whenever [`PostDraft`] or a type in it changes.
const VERSION: u64 = 2;
/// Never raise this one. The next `VERSION` is 3, for every file, and this constant goes
/// away: 2 already stands for a file for GitHub, so a file for Jira with that number would
/// be opened by a cruisectl that doesn't know what is new in it.
const VERSION_FOR_JIRA: u64 = 1;

/// A comment or logged time that Jira doesn't have, as far as is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PostDraft {
    pub id: Uuid,
    /// Who writes it. Nobody else may see it or send it.
    pub account: Option<JiraAccount>,
    pub key: StoryKey,
    pub kind: PostKind,
    /// Who will see it, as the user was told.
    pub audience: Option<Audience>,
    /// Whether `audience` came from Jira, so that a `None` means everybody.
    pub knows_readers: bool,
    /// The comment as it was in Jira when the user began to edit it.
    pub opened: Option<OpenedComment>,
    pub input: PostInput,
    /// Names what was typed, so that a window with an older text is noticed.
    pub version: Uuid,
    /// Goes with it to Jira, to find it there after a lost answer. Other words
    /// get another one, so that a mark always stands for the same words.
    pub mark: Uuid,
    pub state: PostState,
    /// Those whose answers got lost, the oldest first. Each stays until Jira
    /// surely has it.
    pub tries: Vec<PostTry>,
    /// Whether it may have been sent although no try is known: the engine that
    /// would know it ended.
    pub is_from_before: bool,
    pub since: Timestamp,
}

/// How far it is on its way to Jira.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PostState {
    Writing,
    /// Sent, and nobody knows yet whether Jira has it. This is saved before the
    /// request: only then does it survive a crash during it.
    Sent,
    /// Jira doesn't show it, although it should by now.
    Missing,
    /// Why Jira didn't take it.
    Refused(String),
    /// Jira has it, and this is all that is left: the user has to read it.
    Arrived(PostNotice),
}

impl PostDraft {
    /// Whether nobody can say yet that a try didn't arrive. Until then, nothing
    /// else is sent.
    pub fn is_unclear(&self) -> bool {
        self.tries.iter().any(|one| !one.is_missing)
    }

    pub fn notice(&self) -> Option<&PostNotice> {
        match &self.state {
            PostState::Arrived(notice) => Some(notice),
            _ => None,
        }
    }

    pub fn may_be_there(&self) -> bool {
        self.is_from_before || !self.tries.is_empty()
    }
}

/// The same words, sent once or several times.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostTry {
    pub mark: Uuid,
    pub input: PostInput,
    /// When it was sent first, for the search.
    pub first: Timestamp,
    pub last: Timestamp,
    /// When the logged work began.
    pub started: Option<Timestamp>,
    /// Who was to see it, as the user was told.
    pub audience: Option<Audience>,
    /// Whether Jira didn't show it although it should have been there.
    pub is_missing: bool,
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u64,
    post: PostDraft,
}

impl FileRecord for Record {
    const NEWEST: u64 = VERSION;
    const THIS: &str = "this";
    const ONE: &str = "an unsent comment";
    const ALL: &str = "your unsent comments";
    /// If the one from before it was sent came back, the user could send it twice.
    const MUST_LAST: bool = true;

    fn id(&self) -> Uuid {
        self.post.id
    }
}

/// The posts of one profile. All functions block.
#[derive(Clone, Debug)]
pub struct PostStore {
    files: JsonFolder,
    editing: EditorFiles,
}

impl PostStore {
    pub fn new(paths: &Paths) -> Self {
        Self {
            files: JsonFolder::new(paths.data_dir.join("comments")),
            editing: EditorFiles::of_posts(paths),
        }
    }

    pub fn editing(&self) -> &EditorFiles {
        &self.editing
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
        self.editing.clear()?;
        self.files.clear()
    }

    pub fn save(&self, post: &PostDraft) -> Result<(), String> {
        self.files.save(&Record {
            version: version_for(post.account.as_ref(), VERSION, VERSION_FOR_JIRA),
            post: post.clone(),
        })
    }

    pub fn remove(&self, id: Uuid) -> Result<(), String> {
        self.files.remove::<Record>(id)
    }

    /// All of them, the oldest first, and why others can't be read.
    pub fn all(&self) -> (Vec<PostDraft>, Vec<String>) {
        let (records, problems) = self.files.all::<Record>();
        let mut posts: Vec<_> = records.into_iter().map(|record| record.post).collect();
        posts.sort_by_key(|post| post.since);
        (posts, problems)
    }
}

#[cfg(test)]
#[path = "posts_tests.rs"]
mod tests;
