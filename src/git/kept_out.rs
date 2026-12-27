//! Keeps the copies of files that Git ignores out of every commit and push.
//!
//! They often hold secrets, and a commit that was pushed can't be taken back. So nobody can
//! agree to one, and a file that a later commit takes out again counts too: it would still be
//! in the history.
//!
//! A copy is known by its path, whatever Git ignores by now, or by its content, whatever its
//! name is. A value that somebody has put into another text isn't found.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::blobs::sizes_of;
use super::compare::parted;
use super::differ::{Change, differ};
use super::doubts::changed;
use super::error::GitError;
use super::given_area::Area;
use super::listing::Listing;
use super::refused::Refused;
use super::repo::Commit;
use super::stand_in::StandIn;
use super::tree::{Tree, sorted, tree_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// In bytes. Shorter files are often the same by chance, such as one with `{}`.
const LEAST: u64 = 16;

/// A file that is new or different, with the ID of its content.
type Taken = (PathBuf, String);

impl WorkFolders {
    /// The files up to `tip` that are such a copy, in all commits that the remote didn't have
    /// at the last fetch. [`WorkFolders::push`] refuses them.
    pub async fn given_in(
        &self,
        folder: &WorkFolder,
        tip: &Commit,
    ) -> Result<Vec<PathBuf>, GitError> {
        let _lock = self.enter(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        self.copies_up_to(&own, folder, tip).await
    }

    /// Fails if a commit that isn't pushed yet has such a copy.
    pub(super) async fn refuse_copies_up_to(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        tip: &Commit,
    ) -> Result<(), GitError> {
        refuse(self.copies_up_to(own, folder, tip).await?)
    }

    /// Fails if the next commit after `tip` would have such a copy. `main` is the commit of
    /// the main branch that is merged with it.
    pub(super) async fn refuse_copies_in(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        tip: &Commit,
        main: Option<&Commit>,
        files: &Tree,
    ) -> Result<(), GitError> {
        let area = Area::new(folder);
        if area.list().await?.is_empty() {
            return Ok(());
        }
        let old = tree_of(own, tip).await?;
        let changes = differ(own, old.as_str(), files.as_str(), &[]).await?;
        let taken = changes.into_iter().filter(Change::is_there);
        let taken = taken.map(|change| (change.path, change.id)).collect();
        refuse(self.copies(own, &area, tip, main, taken).await?)
    }

    async fn copies_up_to(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        tip: &Commit,
    ) -> Result<Vec<PathBuf>, GitError> {
        let area = Area::new(folder);
        if area.list().await?.is_empty() {
            return Ok(Vec::new());
        }
        let taken = changed(own, None, tip).await?;
        let taken = taken.into_iter().map(|file| (file.path, file.id)).collect();
        self.copies(own, &area, tip, None, taken).await
    }

    async fn copies(
        &self,
        own: &StandIn<'_>,
        area: &Area,
        tip: &Commit,
        merged: Option<&Commit>,
        taken: Vec<Taken>,
    ) -> Result<Vec<PathBuf>, GitError> {
        let list = area.list().await?;
        let main = self.store.tip(&self.store.repo().default_branch).await?;
        let base = match &main {
            Some(main) => parted(own, main, tip).await?,
            None => None,
        };
        // What the branch has from main belongs to the repo by now, whoever changes it.
        let mut in_repo = HashSet::new();
        let mut public: HashSet<String> = HashSet::new();
        for commit in base.iter().chain(merged) {
            let listing = Listing::read(own, commit.as_str()).await?;
            in_repo.extend(listing.pick(&list.paths()).into_keys());
            public.extend(listing.ids().map(String::from));
        }
        if let Some(main) = &main {
            let listing = Listing::read(own, main.as_str()).await?;
            public.extend(listing.ids().map(String::from));
        }
        let mut ids: HashSet<String> = list.ids().map(String::from).collect();
        for path in list.paths().difference(&in_repo) {
            // Somebody may have changed the copy, or it was never one.
            ids.extend(area.ids_now(own, path).await?);
        }
        ids.retain(|id| !public.contains(id));
        let is_at = |path: &Path| list.has(path) && !in_repo.contains(path);
        let same: Vec<String> = taken
            .iter()
            .filter(|(path, id)| !is_at(path) && ids.contains(id))
            .map(|(_, id)| id.clone())
            .collect();
        let sizes = sizes_of(own, &same).await?;
        let sizes: HashMap<String, Option<u64>> = same.into_iter().zip(sizes).collect();
        // One without a size can't be told from a long one.
        let is_same = |id: &String| {
            let size = sizes.get(id);
            size.is_some_and(|size| size.is_none_or(|size| size >= LEAST))
        };
        let copies = taken
            .into_iter()
            .filter(|(path, id)| is_at(path) || is_same(id));
        Ok(sorted(copies.map(|(path, _)| path).collect()))
    }
}

fn refuse(copies: Vec<PathBuf>) -> Result<(), GitError> {
    super::commit::refuse(copies, Refused::Given)
}
