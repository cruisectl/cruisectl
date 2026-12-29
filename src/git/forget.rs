//! Forgets a merge of main that the user has sorted out by hand.
//!
//! No look at the files can tell for sure whether a merge was thrown away. So
//! nothing here guesses: what is still open is shown, and the user decides.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::aside::Aside;
use super::error::GitError;
use super::half_merge::{HalfMerge, drop_note};
use super::keep::keep_ours;
use super::lacking::lacking;
use super::markers::{MarkedFile, marked};
use super::missing::MissingChange;
use super::refused::Refused;
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::{check_idle, on_branch};
use super::status::paths_in;
use super::tree::{Purpose, Tree, tip_of, tree_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// What is left to do in a merge of main. Hand it to
/// [`WorkFolders::forget_merge`] to forget the merge all the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StillOpen {
    pub files: Unsettled,
    pub branch: Unsettled,
    /// The newest commit of the branch and all files in the work folder, as they
    /// were for this look.
    pub tip: Commit,
    pub tree: Tree,
}

/// What isn't sorted out in the work folder or on the branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unsettled {
    /// Files with marks of a conflict.
    pub marks: Vec<MarkedFile>,
    /// What main has changed, but isn't there.
    pub lacking: Vec<MissingChange>,
}

impl Unsettled {
    fn paths(&self) -> impl Iterator<Item = &Path> {
        let marks = self.marks.iter().map(|file| file.path.as_path());
        marks.chain(self.lacking.iter().map(|change| change.path.as_path()))
    }

    fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.lacking.is_empty()
    }
}

impl StillOpen {
    /// These are only open on the branch. The next commit takes them from the work
    /// folder, where they are sorted out.
    pub fn uncommitted(&self) -> Vec<&Path> {
        let open: HashSet<&Path> = self.files.paths().collect();
        let on_branch: BTreeSet<&Path> = self.branch.paths().collect();
        on_branch
            .into_iter()
            .filter(|path| !open.contains(path))
            .collect()
    }
}

/// What [`WorkFolders::forget_merge`] has done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgottenMerge {
    /// If an undo was cut off before, what it has kept, as in
    /// [`Undone::kept`](super::Undone::kept). The work folder can lack it.
    pub kept: Vec<Commit>,
    /// The commit from before the merge, if the branch no longer has it. It is
    /// kept under `refs/agent/kept`. After an undo that was cut off, there can be
    /// several.
    pub taken_back: Vec<Commit>,
    /// Late work, as in [`Committed::rescued`](super::Committed::rescued).
    pub rescued: Vec<PathBuf>,
}

impl WorkFolders {
    /// Forgets a merge of main that is still open, for a user who has sorted it
    /// out by hand. No branch changes and no file of the user: they are what the
    /// next commit takes. Only what a crash in the middle of the merge has moved
    /// away comes back. `None` if no merge is open.
    ///
    /// Without `agreed`, it is [`Refused::StillOpen`] as long as something is
    /// open. Hand that in to go on. If any file has changed since, it asks again.
    /// No agent may be running.
    pub async fn forget_merge(
        &self,
        folder: &WorkFolder,
        agreed: Option<&StillOpen>,
    ) -> Result<Option<ForgottenMerge>, GitError> {
        let _lock = self.enter(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let Some(mut half) = self.waiting(&own, folder).await? else {
            return Ok(None);
        };
        check_idle(&folder.data()).await?;
        self.take_over(folder).await?;
        if !on_branch(&own, &folder.branch).await? {
            return Err(GitError::OtherHead);
        }
        let tip = tip_of(&own, folder).await?;
        // Otherwise the next commit would delete them.
        let names = own.call(["ls-tree", "-r", "-z", "--name-only", tip.as_str()]);
        let names = own.ask(&names.long()).await?;
        let aside = Aside::of(folder);
        aside.put_back(Some(paths_in(&names).collect())).await?;
        let open = self.still_open(&own, folder, &half, tip).await?;
        let is_settled = open.files.is_empty() && open.branch.is_empty();
        if !is_settled && agreed != Some(&open) {
            return Err(Refused::StillOpen(Box::new(open)).into());
        }
        let taken_back = keep_ours(&own, &half, &open.tip).await?;
        half.taken_back.extend(taken_back);
        let rescued = aside.rescue(&own).await?;
        drop_note(&own, folder).await?;
        Ok(Some(ForgottenMerge {
            kept: half.kept,
            taken_back: half.taken_back,
            rescued,
        }))
    }

    async fn still_open(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        half: &HalfMerge,
        tip: Commit,
    ) -> Result<StillOpen, GitError> {
        let files = self.files_now(own, folder, Some(half), &Purpose::Commit);
        let tree = files.await?.tree;
        let branch = tree_of(own, &tip).await?;
        let olds = [&half.ours, &half.main].map(Commit::as_str);
        let unsettled = async |files: &Tree| {
            let mut marks = marked(own, &olds, files, &half.files, &[]).await?;
            let mut lacking = lacking(own, half, files).await?;
            marks.sort_by(|one, other| one.path.cmp(&other.path));
            lacking.sort_by(|one, other| one.path.cmp(&other.path));
            Ok::<_, GitError>(Unsettled { marks, lacking })
        };
        Ok(StillOpen {
            // The branch can have all while the files are the old ones, if an undo was
            // cut off. The next commit would take back what main has changed.
            files: unsettled(&tree).await?,
            branch: unsettled(&branch).await?,
            tip,
            tree,
        })
    }
}
