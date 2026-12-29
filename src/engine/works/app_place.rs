//! What a trial of the app gets from its folder: a copy in which the app has started once.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use super::outside::TestRun;
use crate::agent::AgentPlace;
use crate::config::AppSettings;
use crate::domain::Sha;
use crate::secrets::Hidden;

/// What a trial needs from its folder.
#[derive(Clone, Debug)]
pub struct TrialRequest {
    pub commit: Sha,
    /// The program that tries and the provider of its model, as the user knows them.
    pub by: String,
    /// The files that may hold secrets and that it may read, as the user has heard.
    pub known_secrets: Vec<String>,
    /// What the story has left for this step. The settings can allow less for a trial.
    pub most: Duration,
}

/// How far the app of a commit has come before an agent tries it. Nothing of it runs any more.
///
/// It has no `Debug`, because the code of the repo and the user's own files have written some
/// of it.
pub enum AppPlace {
    /// The settings name no command that starts it.
    NoCommand,
    /// The user has to hear first that these files may hold secrets. Nothing has run, and no
    /// copy of them is left.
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
    pub fault: AppFault,
    /// The end of what it wrote, without what the user's own files say.
    pub output: String,
    /// What it wanted to reach and couldn't, as short sentences without a full stop.
    pub blocked: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AppFault {
    /// By itself, with this code unless a signal ended it.
    Ended(Option<i32>),
    /// It ran on, but not as the settings say that a ready one does.
    NotReady {
        /// Where it has to answer, as in the settings.
        address: String,
        /// How long somebody waited for that.
        seconds: u64,
        /// What came back last, as a short sentence without a full stop.
        why: String,
    },
}

/// It has started once, so an agent can try it. Give the place back.
pub struct ReadyApp {
    pub place: AgentPlace,
    pub app: AppSettings,
    /// What the setup and the start have left of the time.
    pub left: Duration,
    /// What the user's own files say, which are in the place but may be told to nobody.
    pub given: Hidden,
    /// The files of the commit and those of the user, as they were when the app had started.
    pub files: FileStamps,
}

/// Files that somebody has written to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedFiles {
    /// Safe to show.
    pub names: Vec<String>,
    /// Those that have no room.
    pub more: usize,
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
