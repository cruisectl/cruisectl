//! The files of a commit in a folder of their own, so that nothing else can make tests
//! pass: no file that Git ignores, and none that an earlier run has left. It has a Git
//! folder of its own too, since tests can commit, and nobody may take that for the work
//! of the agent.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::agent::AgentGit;
use super::call::Call;
use super::error::GitError;
use super::files::on_disk;
use super::repo::Commit;
use super::staged::LeftBehind;
use super::stand_in::StandIn;
use super::state::check_idle;
use super::transfer::pack_with;
use super::tree::{Purpose, Tree, tip_of, tree_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// What [`WorkFolders::copy`] has made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// The files in the copy.
    pub tree: Tree,
    /// For the sandbox of the tests.
    pub git: AgentGit,
}

impl WorkFolders {
    /// Writes the files that [`WorkFolders::commit_all`] would commit now into the empty
    /// folder `to`, as a checkout would. Submodules are empty there. The work folder stays
    /// as it is.
    ///
    /// The empty folder `git` becomes the Git folder for it: the branch is at the newest
    /// commit, and all files are staged. So Git knows also the new ones, and finds that no
    /// file has changed since. Nothing in it ever comes back.
    pub async fn copy(
        &self,
        folder: &WorkFolder,
        to: &Path,
        git: &Path,
    ) -> Result<Copied, GitError> {
        make_ready(to, git).await?;
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let (own, files) = self.look(folder).await?;
        let tip = tip_of(&own, folder).await?;
        let objects = files.objects.as_deref();
        let place = CopyPlace { folder, to, git };
        self.write_copy(&own, &tip, files.tree, objects, place)
            .await
    }

    /// The same for somebody who may not read the files that Git ignores and that were given to
    /// this folder. Fails if a copy of one is in the files or the commits.
    pub async fn copy_without_given(
        &self,
        folder: &WorkFolder,
        to: &Path,
        git: &Path,
    ) -> Result<Copied, GitError> {
        make_ready(to, git).await?;
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        // Git can only compare the new files with ours if it keeps them, as for a commit.
        let (own, files) = self.look_for(&Purpose::Commit, folder).await?;
        let tip = tip_of(&own, folder).await?;
        self.refuse_copies_in(&own, folder, &tip, None, &files.tree)
            .await?;
        self.refuse_copies_up_to(&own, folder, &tip).await?;
        let place = CopyPlace { folder, to, git };
        self.write_copy(&own, &tip, files.tree, None, place).await
    }

    /// Writes exactly the files of this commit, whatever is in the work folder now. All
    /// else is as with [`WorkFolders::copy`].
    ///
    /// It only looks at commits, so an agent may be running.
    pub async fn copy_commit(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
        to: &Path,
        git: &Path,
    ) -> Result<Copied, GitError> {
        make_ready(to, git).await?;
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let tree = tree_of(&own, commit).await?;
        let place = CopyPlace { folder, to, git };
        self.write_copy(&own, commit, tree, None, place).await
    }

    /// The files of a commit.
    pub async fn tree_at(&self, folder: &WorkFolder, commit: &Commit) -> Result<Tree, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        tree_of(&own, commit).await
    }

    /// `objects` is where the new files are that no commit has yet.
    async fn write_copy(
        &self,
        own: &StandIn<'_>,
        tip: &Commit,
        tree: Tree,
        objects: Option<&Path>,
        CopyPlace { folder, to, git }: CopyPlace<'_>,
    ) -> Result<Copied, GitError> {
        self.fill_with(own, folder, tip, &tree, objects, git)
            .await?;
        // With the times of the files, or Git would have to look into each of them.
        let call = own.call(["checkout-index", "--all", "--index"]).long();
        let call = call.with("GIT_INDEX_FILE", git.join("index"));
        own.ask(&see(call.with("GIT_WORK_TREE", to), objects))
            .await?;
        Ok(Copied {
            tree,
            git: AgentGit {
                folder: to.into(),
                git: git.into(),
                reads: vec![self.objects()],
                submodules: Vec::new(),
                left_behind: LeftBehind::default(),
            },
        })
    }

    /// Makes a repo in the empty folder `git`: the branch is at this commit, and all of these
    /// files are staged.
    pub(super) async fn fill_with(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        tip: &Commit,
        tree: &Tree,
        objects: Option<&Path>,
        git: &Path,
    ) -> Result<(), GitError> {
        let wanted = format!("{tip}\n{tree}\n{}", own.without_known().await?);
        let packed = pack_with(own, &wanted, None, |call| see(call, objects)).await?;
        self.fill_repo(folder, git, tip, &packed, None).await?;
        // In an index of its own there are no marks of the user, such as those for files
        // that Git should not look at.
        let call = own.call(["read-tree", tree.as_str()]).long();
        let call = call.with("GIT_INDEX_FILE", git.join("index"));
        own.ask(&see(call, objects)).await.map(drop)
    }
}

/// With the objects that no commit has yet.
pub(super) fn see(call: Call, objects: Option<&Path>) -> Call {
    match objects {
        Some(objects) => call.with("GIT_OBJECT_DIRECTORY", objects),
        None => call,
    }
}

/// Where a copy comes from and where it goes.
struct CopyPlace<'a> {
    folder: &'a WorkFolder,
    to: &'a Path,
    git: &'a Path,
}

/// Both folders have to be empty.
async fn make_ready(to: &Path, git: &Path) -> Result<(), GitError> {
    let (root, data) = (to.to_path_buf(), git.to_path_buf());
    on_disk(move || {
        for folder in [&root, &data] {
            check_empty(folder).map_err(|error| GitError::file(folder, &error))?;
        }
        let place = root.join(".git");
        fs::create_dir(&place).map_err(|error| GitError::file(&place, &error))
    })
    .await
}

/// Git leaves files that are there already as they are.
fn check_empty(folder: &Path) -> io::Result<()> {
    if fs::read_dir(folder)?.next().is_some() {
        return Err(ErrorKind::DirectoryNotEmpty.into());
    }
    Ok(())
}
