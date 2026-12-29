//! A merge of the main branch that waits in a work folder, and how the user ends it.

use std::path::PathBuf;

use async_trait::async_trait;

use super::beside::Beside;
use super::failure::without_work;
use super::put_aside::{check_folder, first_of, paths, shown};
use super::{GitFolders, failed, folder_on, lost, question, sha};
use crate::clean::clean;
use crate::domain::half_merge::{
    ForgottenMerge, KeptWork, LateInMerge, MergeAt, MergeEnd, MergeEnded, MergeFolder, MergeMark,
    MergeStage, OpenInMerge, UndoneMerge, WaitingMerge,
};
use crate::domain::put_aside::FirstOf;
use crate::domain::work::{LostChange, LostSeal, cut_to_room};
use crate::engine::hosting::shown::whole;
use crate::engine::works::{Failure, make_safe};
use crate::git::{
    Commit, GitError, HalfMerge, KeptCommit, Refused, StillOpen, WorkFolder, WorkFolders,
};

pub(super) const NONE_WAITS: &str = "No merge of the main branch waits here any more, so nothing \
     was changed";

/// The merges of the main branch that are neither done nor undone.
#[async_trait]
pub trait HalfMerges: Send + Sync {
    /// The one that waits in this work folder, and what was kept there. `None` if there is no
    /// such folder. It changes nothing, so an agent can work there.
    async fn look_at_merge(&self, at: &MergeAt) -> Result<Option<MergeFolder>, Failure>;

    /// Ends it. Nobody else may work on its branch meanwhile.
    async fn end(&self, at: &MergeAt, how: &MergeEnd) -> Result<MergeEnded, Failure>;
}

#[async_trait]
impl HalfMerges for GitFolders {
    async fn look_at_merge(&self, at: &MergeAt) -> Result<Option<MergeFolder>, Failure> {
        let folders = self.with_git_data(&at.repo).await?;
        let Some(folder) = folders.find(&at.branch).await.map_err(failed)? else {
            return Ok(None);
        };
        let look = folders.look_at_merge(&folder).await.map_err(failed)?;
        // If something of it is damaged, the merge can still be ended.
        let kept = folders.kept_work(&folder).await;
        Ok(Some(MergeFolder {
            path: shown(folder.path()),
            waiting: look.map(|look| WaitingMerge {
                stage: stage(&look.half),
                files: paths(&look.half.files),
                commits: look.commits,
                in_the_way: look.in_the_way.map(|error| whole(&failed(error))),
            }),
            kept: match kept {
                Ok(kept) => Ok(first_of(&kept, kept_work)),
                Err(error) => Err(whole(&failed(error))),
            },
        }))
    }

    async fn end(&self, at: &MergeAt, how: &MergeEnd) -> Result<MergeEnded, Failure> {
        let (folders, folder) = self.merge_folder(at).await?;
        check_folder(&folder).await?;
        match how {
            MergeEnd::Undo => undo(&folders, &folder).await,
            MergeEnd::Forget(agreed) => forget(&folders, &folder, agreed.as_ref()).await,
        }
    }
}

impl GitFolders {
    /// It asks no remote: whatever was pushed from this folder is noted here.
    async fn merge_folder(&self, at: &MergeAt) -> Result<(WorkFolders, WorkFolder), Failure> {
        let folders = self.with_git_data(&at.repo).await?;
        let folder = folder_on(&folders, &at.branch).await?;
        Ok((folders, folder))
    }
}

fn stage(half: &HalfMerge) -> MergeStage {
    match (half.is_ready, half.is_over) {
        (false, _) => MergeStage::CutOff,
        (true, true) => MergeStage::Unchecked,
        (true, false) => MergeStage::InConflict,
    }
}

async fn undo(folders: &WorkFolders, folder: &WorkFolder) -> Result<MergeEnded, Failure> {
    let undone = folders.undo_merge(folder).await.map_err(not_undone)?;
    let undone = undone.ok_or_else(|| question(NONE_WAITS))?;
    Ok(MergeEnded::Undone(UndoneMerge {
        path: shown(folder.path()),
        to: sha(&undone.to),
        kept: undone.kept.iter().map(sha).collect(),
        commits: undone.commits,
        is_agent_aside: undone.is_agent_aside,
        left_out: paths(&undone.left_out),
        late: late(&undone.taken_back, &undone.rescued),
    }))
}

fn kept_work(commit: &KeptCommit) -> KeptWork {
    KeptWork {
        id: sha(&commit.id),
        title: clean(&commit.title),
        date: commit.date,
        others: commit.others,
        is_on_branch: commit.is_on_branch,
    }
}

async fn forget(
    folders: &WorkFolders,
    folder: &WorkFolder,
    agreed: Option<&MergeMark>,
) -> Result<MergeEnded, Failure> {
    let mut forgotten = folders.forget_merge(folder, None).await;
    if let Err(GitError::Refused(Refused::StillOpen(open))) = &forgotten
        && agreed == Some(&mark(open))
    {
        // It looks once more, and only goes on if all is still like this.
        forgotten = folders.forget_merge(folder, Some(open)).await;
    }
    match forgotten {
        Ok(Some(forgotten)) => Ok(MergeEnded::Forgotten(ForgottenMerge {
            path: shown(folder.path()),
            kept: forgotten.kept.iter().map(sha).collect(),
            late: late(&forgotten.taken_back, &forgotten.rescued),
        })),
        Ok(None) => Err(question(NONE_WAITS)),
        Err(GitError::Refused(Refused::StillOpen(open))) => Ok(MergeEnded::Asks {
            open: open_in(&open),
            mark: mark(&open),
        }),
        Err(error) => Err(failed(error)),
    }
}

/// Everything is kept before the first file changes, and the next undo goes on from there.
pub(super) fn not_undone(error: GitError) -> Failure {
    let is_cut_off = matches!(error, GitError::Refused(Refused::Unfinished(_)));
    let mut failure = failed(error);
    if is_cut_off {
        failure.why.push_str(
            ". Nothing is lost: what was there is kept or still in the work folder. Undo the \
             merge again",
        );
    }
    failure
}

fn late(taken_back: &[Commit], rescued: &[PathBuf]) -> LateInMerge {
    LateInMerge {
        taken_back: taken_back.iter().map(sha).collect(),
        rescued: paths(rescued),
    }
}

pub(super) fn open_in(open: &StillOpen) -> OpenInMerge {
    let mut lacking: Vec<LostChange> = lost::changes(&open.files.lacking);
    lacking.iter_mut().for_each(make_safe);
    cut_to_room(&mut lacking);
    OpenInMerge {
        marks: first_of(&open.files.marks, |file| shown(&file.path)),
        lacking: FirstOf {
            first: lacking,
            total: open.files.lacking.len(),
        },
        uncommitted: first_of(&open.uncommitted(), |path| shown(path)),
    }
}

pub(super) fn mark(open: &StillOpen) -> MergeMark {
    let mut parts = vec![
        open.tip.to_string().into_bytes(),
        open.tree.to_string().into_bytes(),
    ];
    for (place, open) in [("files", &open.files), ("branch", &open.branch)] {
        parts.push(place.into());
        for file in &open.marks {
            parts.push(file.path.as_os_str().as_encoded_bytes().to_vec());
            parts.push(file.id.clone().into_bytes());
        }
        let seals = open.lacking.iter().map(lost::seal);
        parts.extend(seals.map(|LostSeal(seal)| seal.into_bytes()));
    }
    MergeMark(lost::digest(&parts))
}

/// Runs on the thread of the work folders.
#[async_trait]
impl HalfMerges for Beside<GitFolders> {
    async fn look_at_merge(&self, at: &MergeAt) -> Result<Option<MergeFolder>, Failure> {
        let at = at.clone();
        self.run(|inner| async move { inner.look_at_merge(&at).await })
            .await
            .map_err(without_work)
    }

    async fn end(&self, at: &MergeAt, how: &MergeEnd) -> Result<MergeEnded, Failure> {
        let (at, how) = (at.clone(), how.clone());
        self.run(|inner| async move { inner.end(&at, &how).await })
            .await
            .map_err(without_work)
    }
}
