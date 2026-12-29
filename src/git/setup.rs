//! What a command of the user that installs something may change in a work folder, and whether
//! it has worked there already.
//!
//! It may only leave what Git ignores. Everything else would get into the next commit of the
//! agent, as if that had written it. So the files are compared before and after, and a note in
//! the user's Git folder, which no agent sees, keeps what was found:
//! - A run that was cut off is known, and what it had changed by then.
//! - What a run has changed stops the next one as long as it is still there. The second time,
//!   nobody could tell it from the work of the agent.
//! - Changes that are gone since a run are named until somebody says that the user knows it.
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
use super::made_folders::{Marks, marks_of};
use super::refused::listed;
use super::staged::LeftBehind;
use super::stand_in::StandIn;
use super::state::{check_idle, look};
use super::status::facts_and_path;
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
    /// had written there is gone. See [`WorkFolders::lost_by_setup`] for the user.
    pub lost: Vec<PathBuf>,
}

/// What a work folder has had already of a setup and of the files for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Had {
    /// The command or one of the files is new there.
    NotAll,
    /// All of them, but the command runs again: a file has changed, or it hasn't worked the
    /// last time.
    RunsAgain,
    All,
}

/// Names the first ones that have changed, and says what helps from now on.
impl fmt::Display for SetupFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let named = |files: &[PathBuf]| listed(files.iter().map(PathBuf::as_path));
        write!(
            f,
            "The setup changed files that Git sees, so they would get into the pull request: {}. \
             Use a command that leaves them as they are, such as npm ci",
            named(&self.changed)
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
    /// The last command that ran there, whatever came of it.
    #[serde(default)]
    last: Option<String>,
    /// Only if it has worked.
    done: Option<Wanted>,
    /// The one that runs, or that was cut off, and how the files were before it.
    begun: Option<(Wanted, Open)>,
    /// What earlier ones have changed.
    changed: Open,
    /// Where changes are gone since one of them, as long as the user may not know it.
    #[serde(default)]
    lost: BTreeSet<String>,
    /// What Git ignored before the one that has begun. `None` if nobody knows.
    #[serde(default)]
    ignored: Option<BTreeSet<String>>,
    /// Folders that Git ignores and that came with one of them.
    #[serde(default)]
    made: BTreeSet<String>,
    /// How those of `made` were when the last setup ended. One that somebody had changed before
    /// it isn't here, and neither is one that nobody can tell about.
    #[serde(default)]
    as_made: Marks,
}

impl Notes {
    /// Whether an earlier run can have left something.
    fn is_open(&self) -> bool {
        self.begun.is_some() || !self.changed.is_empty()
    }

    /// Settles a run that was cut off. Afterwards, `changed` has what is left over.
    async fn settle(
        &mut self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        now: &Open,
    ) -> Result<(), GitError> {
        if let Some((_, open)) = self.begun.take() {
            self.lost.extend(lost(own, folder, &open, now).await?);
            let new = now.iter().filter(|(path, id)| open.get(*path) != Some(id));
            let new = new.map(|(path, id)| (path.clone(), id.clone()));
            self.changed.extend(new);
        }
        // What was put back, changed again or committed is the user's own by now.
        self.changed.retain(|path, id| now.get(path) == Some(id));
        Ok(())
    }
}

/// Those that were different before, and are as in the newest commit now although nobody has
/// committed what was there.
async fn lost(
    own: &StandIn<'_>,
    folder: &WorkFolder,
    before: &Open,
    now: &Open,
) -> Result<Vec<String>, GitError> {
    let mut gone: Open = before.clone();
    gone.retain(|path, _| !now.contains_key(path));
    if gone.is_empty() {
        return Ok(Vec::new());
    }
    let tip = tip_of(own, folder).await?.to_string();
    // Without the paths, which can be thousands.
    let call = own.words(&["ls-tree", "-r", "-z", "--full-tree", &tip]);
    let list = own.ask(&call.long()).await?;
    let mut committed = Open::new();
    for line in list.split(|byte| *byte == 0).filter(|x| !x.is_empty()) {
        let (facts, path) = facts_and_path(line)?;
        let path = path.to_string_lossy().into_owned();
        if gone.contains_key(&path) {
            let facts = String::from_utf8_lossy(facts);
            let id = facts
                .split_once(' ')
                .and_then(|(kind, rest)| Some(format!("{kind} {}", rest.split_once(' ')?.1)));
            committed.insert(path, id);
        }
    }
    gone.retain(|path, id| committed.get(path).cloned().flatten() != *id);
    Ok(gone.into_keys().collect())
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
        notes.settle(&own, folder, &now.open).await?;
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
        notes.settle(&own, folder, &now.open).await?;
        if !notes.changed.is_empty() {
            save(folder, &notes, &before).await?;
            return Ok(Setup::LeftOver(now.files(notes.changed.keys())));
        }
        let wanted = wanted(folder, command).await?;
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
        notes.last = Some(command.into());
        notes.begun = Some((wanted, now.open));
        notes.ignored = Some(ignored_in(&own, folder).await?);
        // Afterwards, nobody could tell what is there from what this one makes.
        notes.as_made = unchanged(folder, &notes.as_made).await?;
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
        let lost = lost(&own, folder, &open, &now.open).await?;
        let files = SetupFiles {
            lost: lost.iter().map(PathBuf::from).collect(),
            ..now.files(other.keys())
        };
        notes.lost.extend(lost);
        notes.changed.extend(other);
        if let Some(before) = notes.ignored.take() {
            let now = ignored_in(&own, folder).await?;
            notes.made.retain(|path| now.contains(path));
            // The setup can have made Git ignore a file of the user that was only new before.
            let before: BTreeSet<&String> = before.iter().chain(open.keys()).collect();
            let new = new_folders(folder, &before, now).await?;
            let known = notes
                .as_made
                .keys()
                .filter(|path| notes.made.contains(*path));
            let known: Vec<String> = known.chain(&new).cloned().collect();
            notes.as_made = marks_of(folder, known).await?;
            notes.made.extend(new);
        }
        let files = Some(files).filter(|files| *files != SetupFiles::default());
        notes.done = (has_worked && files.is_none()).then_some(wanted);
        save(folder, &notes, &before).await?;
        Ok(files)
    }

    /// Files whose changes are gone since a setup ran, or was cut off. Nothing else finds that
    /// any more, so they stay here until [`WorkFolders::told_of_lost`]. For one that was cut
    /// off, look with [`WorkFolders::begin_setup`] or [`WorkFolders::left_by_setup`] first.
    pub async fn lost_by_setup(&self, folder: &WorkFolder) -> Result<Vec<PathBuf>, GitError> {
        let lost = load(folder).await?.lost;
        Ok(lost.into_iter().map(PathBuf::from).collect())
    }

    /// Whether the user should still hear what a setup did here: changes are gone since, or
    /// nobody has looked yet what one that was cut off has left. It changes nothing.
    pub async fn has_news_of_setup(&self, folder: &WorkFolder) -> Result<bool, GitError> {
        let notes = load(folder).await?;
        Ok(notes.is_open() || !notes.lost.is_empty())
    }

    /// Whether a setup has undone something here that the user may not have heard of. Nobody knows
    /// that of one that was cut off. It changes nothing.
    pub async fn may_have_lost(&self, folder: &WorkFolder) -> Result<bool, GitError> {
        let notes = load(folder).await?;
        Ok(notes.begun.is_some() || !notes.lost.is_empty())
    }

    /// For a folder that isn't in its place yet: what the user should still hear about the one
    /// that was there before. So no new folder is ever without it, whatever fails or is cut
    /// off in between.
    ///
    /// The note in the trash stays. A change there would count as new work, and then nothing
    /// deletes that folder any more.
    pub(super) async fn take_over_lost(&self, new: &WorkFolder) -> Result<(), GitError> {
        let trash = self.all_in("trash").await?;
        let mut earlier = trash.entries.into_iter();
        // What the older ones had to say, this one has taken over.
        let Some(last) = earlier.find(|trashed| trashed.branch == new.branch) else {
            return Ok(());
        };
        let last = WorkFolder {
            branch: last.branch,
            path: last.path,
        };
        let before = load(new).await?;
        let notes = Notes {
            lost: load(&last).await?.lost,
            ..before.clone()
        };
        save(new, &notes, &before).await
    }

    /// Folders that came with a setup, such as those with installed packages.
    pub(super) async fn made_by_setup(folder: &WorkFolder) -> Result<Vec<PathBuf>, GitError> {
        let made = load(folder).await?.made;
        Ok(made.into_iter().map(PathBuf::from).collect())
    }

    /// Those of them in which nothing has changed since then.
    pub(super) async fn as_setup_made_them(folder: &WorkFolder) -> Result<Vec<PathBuf>, GitError> {
        let same = unchanged(folder, &load(folder).await?.as_made).await?;
        Ok(same.into_keys().map(PathBuf::from).collect())
    }

    /// The user knows it now.
    pub async fn told_of_lost(&self, folder: &WorkFolder) -> Result<(), GitError> {
        let _lock = self.enter(folder).await?;
        let before = load(folder).await?;
        let mut notes = before.clone();
        notes.lost.clear();
        save(folder, &notes, &before).await
    }

    /// Whether the command and the files with these names are new for the work folder. `from` is
    /// the user's folder of the repo. It changes nothing.
    pub async fn has_had(
        &self,
        folder: &WorkFolder,
        from: &Path,
        command: Option<&str>,
        names: &[String],
    ) -> Result<Had, GitError> {
        let _lock = self.enter(folder).await?;
        let Some(is_fresh) = self.has_given(folder, from, names).await? else {
            return Ok(Had::NotAll);
        };
        let Some(command) = command else {
            return Ok(Had::All);
        };
        let notes = load(folder).await?;
        if notes.last.as_deref() != Some(command) {
            return Ok(Had::NotAll);
        }
        // While one runs, or if it was cut off, none is done.
        let is_done = is_fresh && notes.done == Some(wanted(folder, command).await?);
        Ok(if is_done { Had::All } else { Had::RunsAgain })
    }
}

async fn unchanged(folder: &WorkFolder, before: &Marks) -> Result<Marks, GitError> {
    let mut now = marks_of(folder, before.keys().cloned()).await?;
    now.retain(|path, mark| before.get(path) == Some(mark));
    Ok(now)
}

async fn wanted(folder: &WorkFolder, command: &str) -> Result<Wanted, GitError> {
    Ok(Wanted {
        command: command.into(),
        given: Area::new(folder).list().await?.placed_ids(),
    })
}

/// All that Git ignores there. A folder stands for all that is in it.
async fn ignored_in(own: &StandIn<'_>, folder: &WorkFolder) -> Result<BTreeSet<String>, GitError> {
    let ignored = look(&folder.path, own).await?.ignored;
    // Without a slash at the end. One whose name is no text is never known later, and asks.
    let names = ignored.iter().filter_map(|path| {
        let path: PathBuf = path.components().collect();
        path.to_str().map(str::to_string)
    });
    Ok(names.collect())
}

/// Those of `now` that are folders, and in which nothing was before.
async fn new_folders(
    folder: &WorkFolder,
    before: &BTreeSet<&String>,
    now: BTreeSet<String>,
) -> Result<Vec<String>, GitError> {
    let is_near = |path: &Path| {
        before
            .iter()
            .any(|old| Path::new(old).starts_with(path) || path.starts_with(old))
    };
    let new: Vec<String> = now
        .into_iter()
        .filter(|path| !is_near(Path::new(path)))
        .collect();
    let root = folder.path.clone();
    on_disk(move || {
        let is_folder =
            |path: &String| fs::symlink_metadata(root.join(path)).is_ok_and(|x| x.is_dir());
        Ok(new.into_iter().filter(is_folder).collect())
    })
    .await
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
