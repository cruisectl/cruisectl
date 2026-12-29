//! What the files of a work folder have changed, as they are right now.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::time::timeout;

use super::compare::{FilePair, FileSide, Text, pairs, parted};
use super::error::GitError;
use super::files::on_disk;
use super::fresh::Fresh;
use super::nested::repos_in;
use super::private::is_private;
use super::program::NO_REASON;
use super::repo::Commit;
use super::seen::START;
use super::stand_in::StandIn;
use super::state::on_branch;
use super::submodules::read_index;
use super::tree::{Files, Purpose, Tree, tip_of};
use super::walk::Place;
use super::work_folder::{WorkFolder, WorkFolders};
use crate::domain::folder_changes::WhyLeftOut;

/// As many as GitHub lists of a pull request.
pub(crate) const MOST_CHANGED: usize = 3_000;
/// Somebody waits for it.
const LONGEST_LOOK: Duration = Duration::from_secs(60);

/// What [`WorkFolders::changes_now`] has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangesNow {
    /// The commit of main that the files are compared with.
    pub from: Commit,
    /// The files as a commit would have them. The same files always have the same one.
    pub files: Tree,
    /// Those after the first 3,000 have no text.
    pub changes: Vec<FilePair>,
    /// What isn't among the changes, in the order of the paths.
    pub left_out: BTreeMap<PathBuf, WhyLeftOut>,
}

impl WorkFolders {
    /// What the files have changed since the branch and `main` parted, whether somebody has
    /// committed that or not. What came from main doesn't count, also not while a merge of it
    /// waits.
    ///
    /// An agent may be running: it changes nothing in the folder and waits for nobody. It reads
    /// every file that Git knows, so in a very large repo it takes a while. Files that Git
    /// ignores aren't there, also if the agent has committed them.
    pub async fn changes_now(
        &self,
        folder: &WorkFolder,
        main: &Commit,
    ) -> Result<ChangesNow, GitError> {
        self.changes_within(LONGEST_LOOK, folder, main).await
    }

    pub(super) async fn changes_within(
        &self,
        limit: Duration,
        folder: &WorkFolder,
        main: &Commit,
    ) -> Result<ChangesNow, GitError> {
        let looks = async {
            match self.look_once(folder, main).await {
                // A build or a log can write into a file while Git reads it.
                Err(GitError::Changing | GitError::Failed(_)) => self.look_once(folder, main).await,
                looked => looked,
            }
        };
        let looked = timeout(limit, looks).await;
        looked.unwrap_or(Err(GitError::TimedOut))
    }

    async fn look_once(&self, folder: &WorkFolder, main: &Commit) -> Result<ChangesNow, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        if !on_branch(&own, &folder.branch).await? {
            return Err(GitError::OtherHead);
        }
        let half = self.read_half(&own, folder).await?;
        if half.as_ref().is_some_and(|half| !half.is_ready) {
            return Err(GitError::HalfWritten);
        }
        let tip = tip_of(&own, folder).await?;
        // The files have all of main already, but the branch doesn't.
        let merged = half.as_ref().filter(|half| !half.is_over);
        let from = match merged {
            Some(half) => Some(half.main.clone()),
            None => parted(&own, main, &tip).await?,
        };
        let nothing = || GitError::Failed("the branch has nothing in common with main".to_string());
        let from = from.ok_or_else(nothing)?;
        check_rules(folder).await?;
        let files = self.files_now(&own, folder, half.as_ref(), &Purpose::Look);
        let files = files.await.map_err(|error| match error {
            GitError::Failed(why) if why == NO_REASON => GitError::Changing,
            error => error,
        })?;
        let mut left_out = unseen(&own, folder, &files).await?;
        // Otherwise files of a merge that began meanwhile would count as ours.
        if self.read_half(&own, folder).await? != half || tip_of(&own, folder).await? != tip {
            return Err(GitError::Changing);
        }
        let own = own.seeing(files.objects);
        let (from_id, files_id) = (from.as_str(), files.tree.as_str());
        let mut changes = pairs(&own, from_id, files_id, MOST_CHANGED).await?;
        changes.retain(|pair| {
            let sides = [&pair.now, &pair.was];
            let mut sides = sides.into_iter().flatten();
            let name = sides.clone().next().map(|side| side.path.clone());
            let is_secret = |path| files.private.iter().any(|(known, _)| known == path);
            let is_shown = !sides.any(|side| looks_private(side) || is_secret(&side.path));
            if let Some(name) = name.filter(|_| !is_shown) {
                left_out.insert(name, WhyLeftOut::LooksPrivate);
            }
            is_shown
        });
        Ok(ChangesNow {
            from,
            files: files.tree,
            changes,
            left_out,
        })
    }
}

/// By its name, or by the start of its text.
fn looks_private(side: &FileSide) -> bool {
    let text = match &side.text {
        Text::Whole(text) => text.as_bytes(),
        Text::NotText | Text::NotRead => &[],
    };
    is_private(&side.path, &text[..text.len().min(START)])
}

/// Fails if Git would wait forever for its own rules, because they are no file.
async fn check_rules(folder: &WorkFolder) -> Result<(), GitError> {
    let root = folder.path.clone();
    let inside = on_disk(move || {
        let inside = Place::open(&root).and_then(|place| repos_in(&place));
        inside.map_err(|error| GitError::file(&root, &error))
    });
    let mut no_files = inside.await?.no_files.into_iter();
    no_files
        .next()
        .map_or(Ok(()), |file| Err(GitError::NotAFile(file)))
}

/// What `files` don't say, or nobody looks at.
async fn unseen(
    own: &StandIn<'_>,
    folder: &WorkFolder,
    files: &Files,
) -> Result<BTreeMap<PathBuf, WhyLeftOut>, GitError> {
    // The index of the user doesn't have the submodules of a merge that waits.
    let index = read_index(own, |call| call.with("GIT_INDEX_FILE", &files.index)).await?;
    let root = folder.path.clone();
    let filled = on_disk(move || {
        let place = Place::open(&root).map_err(|error| GitError::file(&root, &error))?;
        let submodules = index.submodules.into_iter();
        Ok(submodules
            .filter(|path| !is_empty(&place, path))
            .collect::<Vec<_>>())
    });
    let filled = filled.await?;
    let index = Fresh::of(own, files);
    let hidden = index.changed_while_hidden(folder, &files.hidden).await?;
    let all = [
        // The later ones say more about the same path.
        (files.left_out.clone(), WhyLeftOut::NotForGit),
        (files.secret.clone(), WhyLeftOut::LooksPrivate),
        (hidden, WhyLeftOut::Hidden),
        (files.repos.clone(), WhyLeftOut::OtherRepo),
        (filled, WhyLeftOut::Submodule),
    ];
    let all = all.into_iter();
    Ok(all
        .flat_map(|(paths, why)| paths.into_iter().map(move |path| (path, why)))
        .collect())
}

/// One that can't be read counts as filled, and so does anything else in its place.
fn is_empty(place: &Place, path: &Path) -> bool {
    let names = place.below(path).and_then(|inside| inside.names());
    names.is_ok_and(|names| names.is_empty())
}
