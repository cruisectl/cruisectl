//! What a trial of the app gets from its folder: a copy in which the app has started once.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use super::outside::TestRun;
use crate::agent::AgentPlace;
use crate::config::AppSettings;
use crate::secrets::Hidden;

/// How far the app of a commit has come before an agent tries it. Nothing of it runs any more.
///
/// It has no `Debug`, because the code of the repo and the user's own files have written some
/// of it.
pub enum AppPlace {
    /// The settings name no command that starts it.
    NoCommand,
    /// The user has to hear first that these files may hold secrets. Nothing was copied.
    AsksFirst {
        why: String,
        new_secrets: Vec<String>,
    },
    /// The setup failed, so nobody knows how the app is.
    NotSetUp(TestRun),
    DoesNotStart(BrokenApp),
    Ready(Box<ReadyApp>),
}

/// It ended, or gave no good answer in time.
pub struct BrokenApp {
    /// As the command stands in the settings.
    pub command: String,
    /// As a short sentence without a full stop.
    pub why: String,
    /// The end of what it wrote, without what the user's own files say.
    pub output: String,
    /// What it wanted to reach and couldn't, as short sentences without a full stop.
    pub blocked: Vec<String>,
}

/// It has started once, so an agent can try it. Give the place back.
pub struct ReadyApp {
    pub place: AgentPlace,
    pub app: AppSettings,
    /// What the setup and the start have left of the time.
    pub left: Duration,
    /// What the user's own files say, which are in the place but may be told to nobody.
    pub given: Hidden,
    /// The files of the commit as they were when the app had started.
    pub files: FileStamps,
}

/// Tells whether somebody has written to a file since, also if its text is the same again.
pub type FileStamps = BTreeMap<PathBuf, Option<FileStamp>>;

/// No program in the sandbox can set the time in it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub size: u64,
    pub changed: (i64, i64),
    pub inode: u64,
}
