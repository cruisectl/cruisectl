//! Makes a work folder that has only some files of a change, so that a change that is too big
//! can become several pull requests.
//!
//! The files come into main as a merge would bring them, so nothing that main has changed
//! since gets lost. Nothing is committed: the part first has to work without the rest.

use std::collections::{BTreeSet, HashSet};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::blobs::one_line;
use super::call::{Call, Settings};
use super::commit::changed_with_filter;
use super::compare::parted;
use super::create::Created;
use super::create_commit::NewCommit;
use super::differ::{Change, differ};
use super::doubts::Look;
use super::error::GitError;
use super::files::{on_disk, read_small, replace_bytes};
use super::markers::marked;
use super::merge::merged;
use super::program::failure;
use super::refused::Refused;
use super::repo::Commit;
use super::scratch::Temp;
use super::stand_in::StandIn;
use super::state::check_idle;
use super::tree::{Files, Purpose, Tree, sorted, tip_of, tree_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// In the Git folder of a part: what [`Made`] says. A name for a commit would keep the folder
/// from ever being removed, since it would count as work that only this folder has.
const MADE: &str = "cruisectl-part";

/// Some files of a change that becomes several pull requests.
#[derive(Clone, Copy, Debug)]
pub struct PartOfChange<'a> {
    /// The commit with the whole change. The store has to know it.
    pub whole: &'a Commit,
    /// Of a renamed file both names, or the old one stays.
    pub files: &'a [PathBuf],
}

/// A new work folder with the files of a part. Nothing of it is committed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartFolder {
    pub created: Created,
    /// Main has changed them too, in a way that somebody has to sort out. In most of them are
    /// the marks of a conflict.
    pub conflicts: Vec<PathBuf>,
    /// Files of the part that every commit of ours would leave out without a word, because Git
    /// ignores them, they are new and look like a key or a login, or they are submodules. The
    /// whole change still has them.
    pub missing: Vec<PathBuf>,
    /// Files of the part that make a commit of ours fail as they are now, apart from the marks
    /// in `conflicts`. They belong to a filter such as Git LFS, or the user has to look at them
    /// first, see [`Refused::Doubts`] and [`Refused::Markers`].
    pub held_up: Vec<PathBuf>,
}

impl WorkFolders {
    /// A new branch at `main` with the files of the part, which wait for a commit. If the
    /// branch or the folder exists, it is [`GitError::Taken`].
    pub async fn create_part(
        &self,
        branch: &str,
        main: &Commit,
        part: &PartOfChange<'_>,
    ) -> Result<PartFolder, GitError> {
        let (_lock, folder) = self.free_place(branch, main).await?;
        if !self.store.contains(part.whole).await? {
            return Err(GitError::NoCommit(part.whole.to_string()));
        }
        self.check_agent_work(&folder).await?;
        let temp = self.write_empty(&folder, main).await?;
        let own = StandIn::of_folder(&self.store, &temp.path).await?;
        let alone = part.alone(&own, main).await?;
        let (tree, conflicts) = merged(&own, main, &alone).await?;
        // Main itself never gets here before, since the part can have other attributes. Then
        // the files that stay as in main would count as changed too.
        self.write_files(&temp, &tree).await?;

        let created = self.describe(&temp.path, folder).await?;
        let here = WorkFolder {
            path: temp.path.clone(),
            ..created.folder.clone()
        };
        let files = self.files_now(&own, &here, None, &Purpose::Commit).await?;
        let made = Made {
            files: files.tree.clone(),
            main: main.clone(),
        };
        made.write(&here, part).await?;
        let missing = missing(&own, &tree, &files.tree).await?;
        let held_up = held_up(&own, main, &files, &conflicts).await?;
        self.put_in_place(&temp, &created).await?;
        Ok(PartFolder {
            created,
            conflicts,
            missing,
            held_up,
        })
    }

    /// What [`WorkFolders::create_part`] has made there for this part, for example before a
    /// crash. `None` if it is no such folder or one for another part, or if its files or its
    /// branch have changed since.
    pub async fn untouched_part(
        &self,
        folder: &WorkFolder,
        part: &PartOfChange<'_>,
    ) -> Result<Option<PartFolder>, GitError> {
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let Some(made) = Made::read(folder, part).await? else {
            return Ok(None);
        };
        let (own, looked) = match self.look(folder).await {
            Err(GitError::OtherHead) => return Ok(None),
            looked => looked?,
        };
        let main = made.main;
        if looked.tree != made.files || tip_of(&own, folder).await? != main {
            return Ok(None);
        }
        let alone = part.alone(&own, &main).await?;
        let (tree, conflicts) = merged(&own, &main, &alone).await?;
        let files = self.files_now(&own, folder, None, &Purpose::Commit).await?;
        let held_up = held_up(&own, &main, &files, &conflicts).await?;
        Ok(Some(PartFolder {
            created: self.describe(&folder.path, folder.clone()).await?,
            conflicts,
            missing: missing(&own, &tree, &files.tree).await?,
            held_up,
        }))
    }

    /// Nobody else knows this folder yet, and all settings are ours. Afterwards, Git takes the
    /// files as open changes that nobody has staged.
    async fn write_files(&self, temp: &Arc<Temp>, tree: &Tree) -> Result<(), GitError> {
        let write = [
            "read-tree",
            "--reset",
            "-u",
            "--no-recurse-submodules",
            tree.as_str(),
        ];
        let unstage = [
            "reset",
            "--mixed",
            "--quiet",
            "--no-recurse-submodules",
            "HEAD",
        ];
        for words in [write, unstage] {
            let call = Call::new(Settings::Ours, words)
                .with("GIT_DIR", temp.path.join(".git"))
                .with("GIT_WORK_TREE", &temp.path)
                .keep(temp);
            self.store.git.ask(&call.long()).await?;
        }
        Ok(())
    }
}

impl PartOfChange<'_> {
    /// A commit with nothing but the changes of the part, on the one where the whole change
    /// and main have parted. So Git can merge it like a branch. It is the same one each time,
    /// since its ID stands beside the marks of a conflict.
    async fn alone(&self, own: &StandIn<'_>, main: &Commit) -> Result<Commit, GitError> {
        let start = parted(own, main, self.whole).await?;
        let nothing = || GitError::Failed("the change has nothing in common with main".into());
        let start = start.ok_or_else(nothing)?;
        let all = differ(own, start.as_str(), self.whole.as_str(), &[]).await?;
        let changes = self.changes(all)?;

        let index = own.name(&uuid::Uuid::new_v4().to_string());
        let read = own.call(["read-tree", start.as_str()]);
        own.ask(&read.with("GIT_INDEX_FILE", &index).long()).await?;
        let lines: Vec<u8> = changes.iter().flat_map(Change::for_index).collect();
        let update = own.call(["update-index", "-z", "--index-info"]);
        let update = update.with("GIT_INDEX_FILE", &index);
        own.ask(&update.input(own.list(&lines)?).long()).await?;
        let write = own.call(["write-tree"]).with("GIT_INDEX_FILE", &index);
        let answer = own.answer(&write.long()).await?;
        let tree = Tree::parse(&one_line(&answer.text));
        let new = NewCommit {
            tree: &tree.ok_or_else(|| failure(&answer))?,
            parents: &[&start],
            message: "The changes of a part\n",
        };
        new.write_undated(own).await
    }

    fn changes(&self, all: Vec<Change>) -> Result<Vec<Change>, GitError> {
        let wanted: HashSet<&PathBuf> = self.files.iter().collect();
        let known: HashSet<&PathBuf> = all.iter().map(|change| &change.path).collect();
        let unknown: BTreeSet<&PathBuf> = wanted.difference(&known).copied().collect();
        if wanted.is_empty() || !unknown.is_empty() {
            let unknown = unknown.into_iter().cloned().collect();
            return Err(Refused::NotInChange(unknown).into());
        }
        let is_wanted = |change: &Change| wanted.contains(&change.path);
        let also_gone = also_gone(&all, is_wanted);
        if !also_gone.is_empty() {
            return Err(Refused::AlsoGone(also_gone).into());
        }
        Ok(all.into_iter().filter(is_wanted).collect())
    }

    /// The same part has the same one, in whatever order its files are named. A list of all
    /// files can be long.
    fn hash(&self) -> String {
        let files: BTreeSet<&[u8]> = self.files.iter().map(|file| bytes_of(file)).collect();
        let whole = self.whole.as_str().as_bytes();
        let mut hash = Sha256::new();
        for part in [whole].into_iter().chain(files) {
            hash.update(part);
            // No name has this in it, so "ab" and "c" aren't "a" and "bc".
            hash.update(b"\0");
        }
        let bytes = hash.finalize();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

fn bytes_of(file: &Path) -> &[u8] {
    file.as_os_str().as_bytes()
}

/// The files that nobody has chosen, but that have to go since a chosen one takes their place:
/// a folder can become a file, and a file a folder.
fn also_gone(all: &[Change], is_wanted: impl Fn(&Change) -> bool) -> Vec<PathBuf> {
    let (wanted, others): (Vec<&Change>, Vec<&Change>) =
        all.iter().partition(|change| is_wanted(change));
    let come = wanted.into_iter().filter(|change| change.is_there());
    let come: HashSet<&Path> = come.map(|change| change.path.as_path()).collect();
    let folders: HashSet<&Path> = come.iter().flat_map(|path| above(path)).collect();
    let gone = others.into_iter().filter(|change| !change.is_there());
    let gone = gone
        .map(|change| change.path.as_path())
        .filter(|path| folders.contains(path) || above(path).any(|folder| come.contains(folder)));
    sorted(gone.map(Path::to_path_buf).collect())
}

fn above(path: &Path) -> impl Iterator<Item = &Path> {
    path.ancestors().skip(1)
}

async fn missing(own: &StandIn<'_>, all: &Tree, here: &Tree) -> Result<Vec<PathBuf>, GitError> {
    let missing = differ(own, all.as_str(), here.as_str(), &[]).await?;
    Ok(sorted(missing.into_iter().map(|one| one.path).collect()))
}

/// Asks the same as a commit would.
async fn held_up(
    own: &StandIn<'_>,
    main: &Commit,
    files: &Files,
    conflicts: &[PathBuf],
) -> Result<Vec<PathBuf>, GitError> {
    let look = Look {
        files,
        commits: [main, main],
        rules: &[main],
    };
    let doubts = look.doubts(own, |_, _| false).await?;
    let mut held_up: Vec<PathBuf> = doubts.into_iter().map(|doubt| doubt.path).collect();
    let before = tree_of(own, main).await?;
    held_up.extend(changed_with_filter(own, files, &before).await?);
    // Such as a text about conflicts.
    let marked = marked(own, &[before.as_str()], &files.tree, &[], &[]).await?;
    let marked = marked.into_iter().map(|file| file.path);
    held_up.extend(marked.filter(|path| !conflicts.contains(path)));
    held_up.sort();
    held_up.dedup();
    Ok(held_up)
}

/// The folder of a part as it was made.
struct Made {
    files: Tree,
    main: Commit,
}

impl Made {
    async fn write(&self, folder: &WorkFolder, part: &PartOfChange<'_>) -> Result<(), GitError> {
        let text = format!("{} {} {}\n", self.files, self.main, part.hash());
        let file = folder.data().join(MADE);
        let write = move || {
            let written = replace_bytes(&file, text.as_bytes());
            written.map_err(|error| GitError::file(&file, &error))
        };
        on_disk(write).await
    }

    /// `None` if no part was made here, or another one.
    async fn read(folder: &WorkFolder, part: &PartOfChange<'_>) -> Result<Option<Self>, GitError> {
        let file = folder.data().join(MADE);
        let text = on_disk(move || read_small(&file)).await?;
        let text = one_line(&text.unwrap_or_default());
        let facts: Vec<&str> = text.split(' ').collect();
        let [files, main, of] = facts[..] else {
            return Ok(None);
        };
        let both = Tree::parse(files).zip(Commit::parse(main));
        let made = both.map(|(files, main)| Self { files, main });
        Ok(made.filter(|_| of == part.hash()))
    }
}
