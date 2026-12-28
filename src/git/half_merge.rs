//! Notes a merge of main that is under way in the files.
//!
//! Git's own mark, `MERGE_HEAD`, would stop everything else that works on the
//! folder, and the index would be full of conflicts that no agent sees. So the
//! branch and the index stay as they were, and one file of ours says what the
//! files are: `begun` while they are written, then `ready` for whoever solves
//! the conflict, and `undoing` while they are put back. When the branch has
//! main, the note stays until somebody has looked at what was merged. It never
//! goes because of what the files look like: the user can have thrown the merge
//! away, but nobody can tell (see `forget`).

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use super::aside::Aside;
use super::error::GitError;
use super::files::on_disk;
use super::fresh::SAVED;
use super::import::drop_ref;
use super::lost::{LostCommit, lost_commits};
use super::nested::with_ends;
use super::repo::Commit;
use super::rescue::KEPT;
use super::since::Since;
use super::stand_in::StandIn;
use super::state::{check_idle, leads_to, on_branch};
use super::status::paths_in;
use super::tree::{Tree, tip_of, tree_of};
use super::work_folder::{WorkFolder, WorkFolders};
use crate::files::replace;

const NOTE: &str = "cruisectl-merge";
/// Names the files as they were merged. Otherwise Git could delete them while the
/// merge waits, since no commit has them.
const FILES: &str = "refs/agent/merge";
const READY: &str = "ready";
const BEGUN: &str = "begun";
const UNDOING: &str = "undoing";
const NO_COMMIT: &str = "-";

/// A merge of main that is neither done nor undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HalfMerge {
    /// Where the branch was.
    pub ours: Commit,
    pub main: Commit,
    /// The files as they were merged, some with marks of a conflict.
    pub tree: Tree,
    /// Files that both sides have changed, in an order that stays the same.
    pub files: Vec<PathBuf>,
    /// `false` if it was cut off while files were written. Then it can't be
    /// finished, only undone, or forgotten.
    pub is_ready: bool,
    /// The branch has main already, because someone else has ended the merge.
    /// [`WorkFolders::finish_merge`] looks at what they did.
    pub is_over: bool,
    /// An undo has begun, so files can be missing even if the branch has all.
    pub(super) goes_back: bool,
    /// What undos that were cut off have kept already, the newest last.
    pub(super) kept: Vec<Commit>,
    /// Commits from before the merge that such an undo no longer found on the branch.
    pub(super) taken_back: Vec<Commit>,
}

/// What [`WorkFolders::look_at_merge`] has seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeLook {
    pub half: HalfMerge,
    /// So many commits were made since the merge began, without those of main. An undo takes them
    /// from the branch, or one that was cut off has done so.
    pub commits: usize,
    /// Why nobody can end the merge right now.
    pub in_the_way: Option<GitError>,
}

impl HalfMerge {
    /// Notes that files are about to be written.
    pub(super) async fn begin(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
    ) -> Result<(), GitError> {
        let words = ["update-ref", "--no-deref", FILES, self.tree.as_str()];
        own.ask(&own.words(&[&SAVED[..], &words].concat())).await?;
        self.save(folder).await
    }

    pub(super) async fn save(&self, folder: &WorkFolder) -> Result<(), GitError> {
        let state = match (self.goes_back, self.is_ready) {
            (true, _) => UNDOING,
            (false, true) => READY,
            (false, false) => BEGUN,
        };
        let (kept, taken_back) = (in_note(&self.kept), in_note(&self.taken_back));
        let facts = format!(
            "{state} {} {} {} {kept} {taken_back}\0",
            self.ours, self.main, self.tree
        );
        let text = [facts.as_bytes(), &with_ends(&self.files)].concat();
        let file = folder.data().join(NOTE);
        on_disk(move || replace(&file, text).map_err(|error| GitError::file(&file, &error))).await
    }

    fn parse(text: &[u8]) -> Option<Self> {
        let end = text.iter().position(|byte| *byte == 0)?;
        let facts = std::str::from_utf8(&text[..end]).ok()?;
        let mut facts = facts.split(' ');
        let state = facts.next()?;
        let mut commit = || Commit::parse(facts.next()?);
        let (ours, main) = (commit()?, commit()?);
        let tree = Tree::parse(facts.next()?)?;
        let kept = from_note(facts.next()?)?;
        // Notes of older versions end here.
        let taken_back = from_note(facts.next().unwrap_or(NO_COMMIT))?;
        Some(Self {
            ours,
            main,
            tree,
            files: paths_in(&text[end..]).collect(),
            is_ready: state == READY,
            is_over: false,
            goes_back: state == UNDOING,
            kept,
            taken_back,
        })
    }

    /// Where an undo goes: back to the commit from before the merge, or if somebody has rewritten
    /// that, to the newest one.
    pub(super) async fn goes_to(
        &self,
        own: &StandIn<'_>,
        tip: &Commit,
    ) -> Result<Commit, GitError> {
        let is_there = leads_to(own, &self.ours, tip).await?;
        Ok(if is_there { &self.ours } else { tip }.clone())
    }
}

fn in_note(commits: &[Commit]) -> String {
    if commits.is_empty() {
        return NO_COMMIT.into();
    }
    let commits: Vec<&str> = commits.iter().map(Commit::as_str).collect();
    commits.join(",")
}

fn from_note(commits: &str) -> Option<Vec<Commit>> {
    if commits == NO_COMMIT {
        return Some(Vec::new());
    }
    commits.split(',').map(Commit::parse).collect()
}

impl WorkFolders {
    /// The merge of main that waits in this folder, for example after a new
    /// start of the program. `None` if there is none.
    pub async fn half_merge(&self, folder: &WorkFolder) -> Result<Option<HalfMerge>, GitError> {
        let _lock = self.enter(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        self.waiting(&own, folder).await
    }

    /// The same for somebody who only looks. It changes nothing and waits for nobody, since an
    /// agent can be at work there.
    pub async fn look_at_merge(&self, folder: &WorkFolder) -> Result<Option<MergeLook>, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let Some(half) = self.read_half(&own, folder).await? else {
            return Ok(None);
        };
        let tip = tip_of(&own, folder).await?;
        let to = half.goes_to(&own, &tip).await?;
        let commits = Since::of(&own, &half, &to, &tip).await?.commits();
        let in_the_way = check_free(&own, folder).await.err();
        Ok(Some(MergeLook {
            half,
            commits,
            in_the_way,
        }))
    }

    /// What was kept in this folder before something was undone or put back, the newest first. No
    /// branch has it. It changes nothing either.
    pub async fn kept_work(&self, folder: &WorkFolder) -> Result<Vec<LostCommit>, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let kept = format!("--glob={KEPT}*");
        lost_commits(&own, &["--no-walk=sorted", &kept], "", None).await
    }

    /// Like [`WorkFolders::read_half`], and tidies up if nothing waits: later,
    /// the branch could go back to where a merge that is done began. Only for
    /// those who hold the lock of the story.
    pub(super) async fn waiting(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
    ) -> Result<Option<HalfMerge>, GitError> {
        let half = self.read_half(own, folder).await?;
        if half.is_none() {
            drop_note(own, folder).await?;
        }
        Ok(half)
    }

    /// `None` also if we were done and only the note was left.
    pub(super) async fn read_half(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
    ) -> Result<Option<HalfMerge>, GitError> {
        let file = folder.data().join(NOTE);
        let text = match fs::read(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            text => text.map_err(|error| GitError::file(&file, &error))?,
        };
        let broken = || GitError::MergeNote {
            path: file.clone(),
            why: ErrorKind::InvalidData.to_string(),
        };
        let half = HalfMerge::parse(&text).ok_or_else(broken)?;
        let tip = tip_of(own, folder).await?;
        let is_over = leads_to(own, &half.main, &tip).await?;
        // Without a conflict, there was nothing that anyone could do wrong.
        let is_clean = is_over && !half.goes_back && half.files.is_empty();
        if is_clean
            && tree_of(own, &tip).await? == half.tree
            && Aside::of(folder).left().await?.is_empty()
        {
            return Ok(None);
        }
        Ok(Some(HalfMerge { is_over, ..half }))
    }
}

/// Fails while something of the user is under way that the end of a merge would disturb.
pub(super) async fn check_free(own: &StandIn<'_>, folder: &WorkFolder) -> Result<(), GitError> {
    check_idle(&folder.data()).await?;
    if on_branch(own, &folder.branch).await? {
        return Ok(());
    }
    Err(GitError::OtherHead)
}

/// Drops the note of a merge that is no longer open. Old files with work in them
/// have to be rescued before that; if some couldn't be, they stay.
pub(super) async fn drop_note(own: &StandIn<'_>, folder: &WorkFolder) -> Result<(), GitError> {
    let (note, name) = (folder.data().join(NOTE), folder.data().join(FILES));
    let is_there = on_disk(move || match fs::remove_file(&note) {
        // The name can be left alone after a crash.
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(name.exists()),
        gone => gone
            .map(|()| true)
            .map_err(|error| GitError::file(&note, &error)),
    });
    if is_there.await? {
        Aside::of(folder).tidy().await?;
        drop_ref(own, FILES).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(letter: &str) -> String {
        letter.repeat(40)
    }

    fn note(end: &str) -> Option<HalfMerge> {
        let ids = ["a", "b", "c"].map(id).join(" ");
        HalfMerge::parse(format!("undoing {ids} {end}\0total.rs\0").as_bytes())
    }

    /// Somebody can start a new version while a merge waits.
    #[test]
    fn a_note_of_an_older_version_is_read_too() {
        let commit = Commit::parse(&id("d")).expect("an ID");
        let old = note(commit.as_str()).expect("a note");
        assert_eq!((old.kept, old.taken_back), (vec![commit], vec![]));
        assert_eq!(note("-").expect("a note").kept, []);
    }

    /// Or else what it names would never be shown.
    #[test]
    fn a_note_with_a_commit_that_nobody_can_read_is_broken() {
        for end in [
            "-x".to_string(),
            format!("{},", id("d")),
            format!("- {}x", id("d")),
        ] {
            assert_eq!(note(&end), None, "{end}");
        }
    }
}
