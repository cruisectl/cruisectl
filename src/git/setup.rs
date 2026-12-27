//! What a command of the user that installs something may change in a work folder, and whether
//! it has worked there already.
//!
//! It may only leave what Git ignores. Everything else would get into the next commit of the
//! agent, as if that had written it. So the files are compared before and after, and a note in
//! the user's Git folder, which no agent sees, keeps what was found:
//! - A run that was cut off is known, and what it had changed by then.
//! - What a run has changed stops the next one as long as it is still there. The second time,
//!   nobody could tell it from the work of the agent.
//!
//! The command gets a Git folder of its own that is thrown away, so nothing that it does with
//! Git stays, such as a commit.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::agent::{AgentGit, covers};
use super::differ::read;
use super::error::GitError;
use super::files::{on_disk, read_small};
use super::given_area::Area;
use super::refused::listed;
use super::staged::LeftBehind;
use super::stand_in::StandIn;
use super::state::check_idle;
use super::submodules::index;
use super::tree::tip_of;
use super::work_folder::{WorkFolder, WorkFolders};
use crate::files::replace;

const FILE: &str = "cruisectl-setup.json";
const VERSION: u32 = 1;

/// Whether a setup can run in a work folder now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setup {
    /// It has worked there, with the same command and the same copied files.
    Already,
    /// This is for its sandbox. [`WorkFolders::end_setup`] has to follow.
    Ready(AgentGit),
    /// An earlier run has changed these files, and they are still like that.
    LeftOver(SetupFiles),
}

/// Files that a setup has changed although Git sees them. A deleted one can be among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupFiles(pub Vec<PathBuf>);

/// Names the first ones.
impl fmt::Display for SetupFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&listed(self.0.iter().map(PathBuf::as_path)))
    }
}

/// What is different from the newest commit: by the path, the kind and the ID that Git has for
/// the content. `None` if the file is gone.
type Open = BTreeMap<String, Option<String>>;

/// What the result depends on.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Wanted {
    command: String,
    /// The IDs of the copied files.
    given: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Notes {
    version: u32,
    done: Option<Wanted>,
    /// The one that runs, or that was cut off, and how the files were before it.
    begun: Option<(Wanted, Open)>,
    /// What earlier ones have changed.
    changed: Open,
}

impl WorkFolders {
    /// Before the user's command runs in the work folder. Copy the files for it first, see
    /// [`WorkFolders::give`]. The empty folder `git` becomes its Git folder.
    ///
    /// No agent may be running.
    pub async fn begin_setup(
        &self,
        folder: &WorkFolder,
        command: &str,
        git: &Path,
    ) -> Result<Setup, GitError> {
        if !self.store.git.has_sandbox() {
            return Err(GitError::NoSandbox);
        }
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let before = load(folder).await?;
        let (own, files) = self.look(folder).await?;
        let now = open_in(&own, folder, &files.index).await?;
        let mut notes = before.clone();
        if let Some((_, open)) = notes.begun.take() {
            let new = now.iter().filter(|(path, id)| open.get(*path) != Some(id));
            let new = new.map(|(path, id)| (path.clone(), id.clone()));
            notes.changed.extend(new);
        }
        // What was put back, changed again or committed is the user's own by now.
        notes.changed.retain(|path, id| now.get(path) == Some(id));
        if !notes.changed.is_empty() {
            save(folder, &notes, &before).await?;
            let files = notes.changed.keys().map(PathBuf::from).collect();
            return Ok(Setup::LeftOver(SetupFiles(files)));
        }
        let wanted = Wanted {
            command: command.into(),
            given: Area::new(folder).list().await?.placed_ids(),
        };
        if notes.done.as_ref() == Some(&wanted) {
            save(folder, &notes, &before).await?;
            return Ok(Setup::Already);
        }
        let tip = tip_of(&own, folder).await?;
        let objects = files.objects.as_deref();
        self.fill_with(&own, folder, &tip, &files.tree, objects, git)
            .await?;
        let submodules = covers(folder, index(&own).await?.submodules).await?;
        notes.done = None;
        notes.begun = Some((wanted, now));
        // Last, so that it is only there if the command can have run.
        save(folder, &notes, &before).await?;
        Ok(Setup::Ready(AgentGit {
            folder: folder.path.clone(),
            git: git.into(),
            reads: vec![self.objects()],
            submodules,
            left_behind: LeftBehind::default(),
        }))
    }

    /// After it, once nothing of it runs any more, however it has ended. The files that it has
    /// changed are named, and then it doesn't count as one that `has_worked`.
    pub async fn end_setup(
        &self,
        folder: &WorkFolder,
        has_worked: bool,
    ) -> Result<Option<SetupFiles>, GitError> {
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let before = load(folder).await?;
        let mut notes = before.clone();
        let Some((wanted, open)) = notes.begun.take() else {
            return Err(GitError::Failed("no setup has begun here".into()));
        };
        let (own, files) = self.look(folder).await?;
        let now = open_in(&own, folder, &files.index).await?;
        let paths: BTreeSet<&String> = open.keys().chain(now.keys()).collect();
        let other = paths
            .into_iter()
            .filter(|path| open.get(*path) != now.get(*path));
        let other: Vec<&String> = other.collect();
        let left = other.iter().filter_map(|path| {
            let id = now.get(*path)?;
            Some(((*path).clone(), id.clone()))
        });
        notes.changed.extend(left);
        notes.done = (has_worked && other.is_empty()).then_some(wanted);
        save(folder, &notes, &before).await?;
        let files: Vec<PathBuf> = other.into_iter().map(PathBuf::from).collect();
        Ok(Some(SetupFiles(files)).filter(|files| !files.0.is_empty()))
    }
}

/// `files` is an index with all that a commit would take now.
async fn open_in(own: &StandIn<'_>, folder: &WorkFolder, files: &Path) -> Result<Open, GitError> {
    let tip = tip_of(own, folder).await?.to_string();
    let call = own.words(&[
        "diff-index",
        "--cached",
        "-z",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        &tip,
        "--",
    ]);
    let text = own.ask(&call.long().with("GIT_INDEX_FILE", files)).await?;
    let open = read(&text)?.into_iter().map(|change| {
        let id = change
            .is_there()
            .then(|| format!("{} {}", change.kind, change.id));
        (change.path.to_string_lossy().into_owned(), id)
    });
    Ok(open.collect())
}

async fn load(folder: &WorkFolder) -> Result<Notes, GitError> {
    let file = folder.data().join(FILE);
    on_disk(move || {
        let Some(text) = read_small(&file)? else {
            return Ok(Notes {
                version: VERSION,
                ..Notes::default()
            });
        };
        let notes = serde_json::from_slice::<Notes>(&text).ok();
        let notes = notes.filter(|notes| notes.version == VERSION);
        notes.ok_or_else(|| GitError::file(&file, &ErrorKind::InvalidData.into()))
    })
    .await
}

async fn save(folder: &WorkFolder, notes: &Notes, before: &Notes) -> Result<(), GitError> {
    if notes == before {
        return Ok(());
    }
    let file = folder.data().join(FILE);
    let text = serde_json::to_vec(notes).map_err(|error| GitError::Failed(error.to_string()))?;
    on_disk(move || replace(&file, text).map_err(|error| GitError::file(&file, &error))).await
}
