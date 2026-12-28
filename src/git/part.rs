//! Makes a work folder that has only some files of a change, so that a change that is too big
//! can become several pull requests.
//!
//! The files come into main as a merge would bring them, so nothing that main has changed
//! since gets lost. Nothing is committed: the part first has to work without the rest.

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use super::blobs::one_line;
use super::call::{Call, Settings};
use super::compare::parted;
use super::create::Created;
use super::create_commit::{Author, NewCommit};
use super::differ::{Change, differ};
use super::error::GitError;
use super::import::set_ref;
use super::merge::merged;
use super::program::failure;
use super::refused::Refused;
use super::repo::Commit;
use super::scratch::Temp;
use super::stand_in::StandIn;
use super::state::check_idle;
use super::tree::{Purpose, Tree, sorted, tip_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// Names a commit with the files as they were made. Its parents are main and a commit with
/// nothing but the changes of the part.
const MADE: &str = "refs/cruisectl/part";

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
    /// Files of the part that no commit of ours would take, because Git ignores them, they look
    /// like a key or a login, or they are submodules. The whole change still has them.
    pub missing: Vec<PathBuf>,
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
        let (temp, created) = self.write_folder(folder, main).await?;
        let own = StandIn::of_folder(&self.store, &temp.path).await?;
        let alone = part.alone(&own, main).await?;
        let (tree, conflicts) = merged(&own, main, &alone).await?;
        self.write_files(&temp, &tree).await?;

        // A submodule that the change removes is back in the index, but without its mark.
        let created = self.describe(&temp.path, created.folder).await?;
        let here = WorkFolder {
            path: temp.path.clone(),
            ..created.folder.clone()
        };
        let files = self.files_now(&own, &here, None, &Purpose::Commit).await?;
        let made = NewCommit {
            tree: &files.tree,
            parents: &[main, &alone],
            message: "A part as it was made\n",
        };
        let made = made.write(&own, &Author::program()).await?;
        set_ref(&own, MADE, &made).await?;
        let missing = missing(&own, &tree, &files.tree).await?;
        self.put_in_place(&temp, &created).await?;
        Ok(PartFolder {
            created,
            conflicts,
            missing,
        })
    }

    /// What [`WorkFolders::create_part`] has made there, for example before a crash. `None` if
    /// it is no such folder, or if its files or its branch have changed since.
    pub async fn untouched_part(
        &self,
        folder: &WorkFolder,
    ) -> Result<Option<PartFolder>, GitError> {
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let (own, files) = match self.look(folder).await {
            Err(GitError::OtherHead) => return Ok(None),
            looked => looked?,
        };
        let Some(Made {
            files: before,
            main,
            alone,
        }) = made(&own).await?
        else {
            return Ok(None);
        };
        if files.tree != before || tip_of(&own, folder).await? != main {
            return Ok(None);
        }
        let (tree, conflicts) = merged(&own, &main, &alone).await?;
        Ok(Some(PartFolder {
            created: self.describe(&folder.path, folder.clone()).await?,
            conflicts,
            missing: missing(&own, &tree, &files.tree).await?,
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
    /// and main have parted. So Git can merge it like a branch.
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
        new.write(own, &Author::program()).await
    }

    fn changes(&self, all: Vec<Change>) -> Result<Vec<Change>, GitError> {
        let wanted: HashSet<&PathBuf> = self.files.iter().collect();
        let known: HashSet<&PathBuf> = all.iter().map(|change| &change.path).collect();
        let unknown: BTreeSet<&PathBuf> = wanted.difference(&known).copied().collect();
        if wanted.is_empty() || !unknown.is_empty() {
            let unknown = unknown.into_iter().cloned().collect();
            return Err(Refused::NotInChange(unknown).into());
        }
        let changes = all.into_iter();
        Ok(changes
            .filter(|change| wanted.contains(&change.path))
            .collect())
    }
}

async fn missing(own: &StandIn<'_>, all: &Tree, here: &Tree) -> Result<Vec<PathBuf>, GitError> {
    let missing = differ(own, all.as_str(), here.as_str(), &[]).await?;
    Ok(sorted(missing.into_iter().map(|one| one.path).collect()))
}

/// What the commit with the name [`MADE`] says.
struct Made {
    files: Tree,
    main: Commit,
    alone: Commit,
}

/// `None` if no part was made here.
async fn made(own: &StandIn<'_>) -> Result<Option<Made>, GitError> {
    let words = ["for-each-ref", "--format=%(tree) %(parent)", MADE];
    let answer = own.ask(&own.call(words)).await?;
    let line = one_line(&answer);
    let ids: Vec<&str> = line.split(' ').collect();
    let [files, main, alone] = ids[..] else {
        return Ok(None);
    };
    let both = Commit::parse(main).zip(Commit::parse(alone));
    let made = Tree::parse(files).zip(both);
    Ok(made.map(|(files, (main, alone))| Made { files, main, alone }))
}
