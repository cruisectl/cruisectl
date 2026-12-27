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
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{fmt, fs};

use serde::{Deserialize, Serialize};

use super::agent::{AgentGit, covers};
use super::differ::read;
use super::error::GitError;
use super::files::on_disk;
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

/// Files that a setup has changed although Git sees them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupFiles {
    /// These are different from the newest commit now. A deleted one can be among them.
    pub changed: Vec<PathBuf>,
    /// Those of them that Git doesn't know yet, so only for these a rule can help.
    pub new: Vec<PathBuf>,
    /// These were different before, and are as in the newest commit now. Whatever somebody
    /// had written there is gone.
    pub lost: Vec<PathBuf>,
}

/// Names the first ones, and says what helps from now on.
impl fmt::Display for SetupFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const OTHER: &str = "Use a command that leaves them as they are, such as npm ci";
        let named = |files: &[PathBuf]| listed(files.iter().map(PathBuf::as_path));
        if !self.lost.is_empty() {
            let lost = named(&self.lost);
            write!(
                f,
                "The setup undid all changes in {lost}, so they are gone. "
            )?;
        }
        if self.changed.is_empty() {
            return write!(f, "{OTHER}");
        }
        let changed = named(&self.changed);
        write!(
            f,
            "The setup changed files that Git sees, so they would get into the pull request: \
             {changed}. {OTHER}"
        )?;
        if !self.new.is_empty() {
            write!(f, ", or add new ones to .gitignore: {}", named(&self.new))?;
        }
        Ok(())
    }
}

/// What is different from the newest commit: by the path, the kind and the ID that Git has for
/// the content. `None` if the file is gone.
type Open = BTreeMap<String, Option<String>>;

/// The same now, with the files that Git doesn't know yet.
struct Now {
    open: Open,
    new: BTreeSet<String>,
}

impl Now {
    fn files<'a>(&self, changed: impl Iterator<Item = &'a String>) -> SetupFiles {
        let changed: Vec<&String> = changed.collect();
        let new = changed.iter().filter(|path| self.new.contains(**path));
        SetupFiles {
            new: new.map(PathBuf::from).collect(),
            changed: changed.into_iter().map(PathBuf::from).collect(),
            lost: Vec::new(),
        }
    }
}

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

impl Notes {
    /// Whether an earlier run can have left something.
    fn is_open(&self) -> bool {
        self.begun.is_some() || !self.changed.is_empty()
    }

    /// Settles a run that was cut off. Afterwards, `changed` has what is left over.
    fn settle(&mut self, now: &Open) {
        if let Some((_, open)) = self.begun.take() {
            let new = now.iter().filter(|(path, id)| open.get(*path) != Some(id));
            let new = new.map(|(path, id)| (path.clone(), id.clone()));
            self.changed.extend(new);
        }
        // What was put back, changed again or committed is the user's own by now.
        self.changed.retain(|path, id| now.get(path) == Some(id));
    }
}

impl WorkFolders {
    /// What earlier runs have left in the work folder, for a repo that has no command any
    /// more. It would get into the next commit all the same.
    ///
    /// No agent may be running.
    pub async fn left_by_setup(&self, folder: &WorkFolder) -> Result<Option<SetupFiles>, GitError> {
        // Most folders never had one.
        if !load(folder).await?.is_open() {
            return Ok(None);
        }
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let before = load(folder).await?;
        let (own, files) = self.look(folder).await?;
        let now = now_in(&own, folder, &files.index).await?;
        let mut notes = before.clone();
        notes.settle(&now.open);
        save(folder, &notes, &before).await?;
        let left = notes.is_open().then(|| now.files(notes.changed.keys()));
        Ok(left)
    }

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
        let now = now_in(&own, folder, &files.index).await?;
        let mut notes = before.clone();
        notes.settle(&now.open);
        if !notes.changed.is_empty() {
            save(folder, &notes, &before).await?;
            return Ok(Setup::LeftOver(now.files(notes.changed.keys())));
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
        notes.begun = Some((wanted, now.open));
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
        let now = now_in(&own, folder, &files.index).await?;
        let other = now.open.iter();
        let other = other.filter(|(path, id)| open.get(*path) != Some(id));
        let other: Open = other.map(|(path, id)| (path.clone(), id.clone())).collect();
        let lost = open.keys().filter(|path| !now.open.contains_key(*path));
        let files = SetupFiles {
            lost: lost.map(PathBuf::from).collect(),
            ..now.files(other.keys())
        };
        notes.changed.extend(other);
        let files = Some(files).filter(|files| *files != SetupFiles::default());
        notes.done = (has_worked && files.is_none()).then_some(wanted);
        save(folder, &notes, &before).await?;
        Ok(files)
    }
}

/// `files` is an index with all that a commit would take now.
async fn now_in(own: &StandIn<'_>, folder: &WorkFolder, files: &Path) -> Result<Now, GitError> {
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
    let mut now = Now {
        open: Open::new(),
        new: BTreeSet::new(),
    };
    for change in read(&text)? {
        let path = change.path.to_string_lossy().into_owned();
        if !change.was_there() {
            now.new.insert(path.clone());
        }
        let is_there = change.is_there();
        let id = is_there.then(|| format!("{} {}", change.kind, change.id));
        now.open.insert(path, id);
    }
    Ok(now)
}

/// However long it is: it names each file that is different, and a setup can make thousands.
async fn load(folder: &WorkFolder) -> Result<Notes, GitError> {
    let file = folder.data().join(FILE);
    on_disk(move || {
        let text = match fs::read(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Notes {
                    version: VERSION,
                    ..Notes::default()
                });
            }
            text => text,
        };
        let notes = text.map_err(|error| error.kind()).and_then(|text| {
            let notes = serde_json::from_slice::<Notes>(&text).ok();
            let notes = notes.filter(|notes| notes.version == VERSION);
            notes.ok_or(ErrorKind::InvalidData)
        });
        notes.map_err(|why| GitError::SetupNote {
            why: why.to_string(),
            path: file,
        })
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
