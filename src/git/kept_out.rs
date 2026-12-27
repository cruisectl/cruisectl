//! Keeps the copies of files that Git ignores out of every commit and push.
//!
//! They often hold secrets, and a commit that was pushed can't be taken back. So nobody can
//! agree to one, and a file that a later commit takes out again counts too: it would still be
//! in the history.
//!
//! A copy is known by its path, whatever Git ignores by now, or by its content, whatever its
//! name is. Not found are, at another path:
//! - A value from the file inside another text.
//! - A copy that somebody has changed and then moved, so that the changed text isn't at the
//!   path of the copy any more.
//! - A file with less than 16 bytes.
//! - One that Git saves in another form than with plain ends of lines, such as in another
//!   encoding.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::blobs::sizes_of;
use super::compare::parted;
use super::differ::{Change, differ};
use super::doubts::changed;
use super::error::GitError;
use super::given_area::Area;
use super::listing::Listing;
use super::refused::{Refused, first_ones, readable};
use super::repo::Commit;
use super::stand_in::StandIn;
use super::tree::{Tree, tree_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// In bytes. Shorter files are often the same by chance, such as one with `{}`.
const LEAST: u64 = 16;

/// A file that may not get into a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptOut {
    pub path: PathBuf,
    pub why: CopyOf,
}

/// The paths are those of the ignored files that were given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyOf {
    /// It is the given file.
    Itself,
    /// It has what the user had in this one when it was given. That can be at its own path,
    /// if the repo has a file there by now.
    Given(PathBuf),
    /// It has what is in this one now, which somebody has written there since. Nobody can
    /// tell which of the two was first, so it can also be harmless.
    Now(PathBuf),
}

/// A file that is new or different, with the ID of its content.
type Taken = (PathBuf, String);

impl WorkFolders {
    /// The files up to `tip` that are such a copy, in all commits that the remote didn't have
    /// at the last fetch. [`WorkFolders::push`] refuses them.
    pub async fn given_in(
        &self,
        folder: &WorkFolder,
        tip: &Commit,
    ) -> Result<Vec<KeptOut>, GitError> {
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
    ) -> Result<Vec<KeptOut>, GitError> {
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
    ) -> Result<Vec<KeptOut>, GitError> {
        let list = area.list().await?;
        let main = self.store.tip(&self.store.repo().default_branch).await?;
        // What the branch has from main belongs to the repo by now, whoever changes it. But
        // main may have taken it out since, because it was a secret.
        let mut in_repo = HashSet::new();
        let mut public: HashSet<String> = HashSet::new();
        if let Some(main) = &main {
            let now = Listing::read(own, main.as_str()).await?;
            public.extend(now.ids().map(String::from));
            if let Some(base) = parted(own, main, tip).await? {
                let before = Listing::read(own, base.as_str()).await?;
                public.extend(before.ids().map(String::from));
                in_repo.extend(before.pick(&list.paths()).into_keys());
                let now = now.pick(&list.paths());
                in_repo.retain(|path| now.contains_key(path));
            }
        }
        if let Some(merged) = merged {
            let listing = Listing::read(own, merged.as_str()).await?;
            public.extend(listing.ids().map(String::from));
            in_repo.extend(listing.pick(&list.paths()).into_keys());
        }
        let mut contents: HashMap<String, CopyOf> = HashMap::new();
        for (path, id) in list.contents() {
            let given = || CopyOf::Given(path.clone());
            contents.entry(id.into()).or_insert_with(given);
        }
        for path in list.paths().difference(&in_repo) {
            // Somebody may have changed the copy, or it was never one.
            for id in area.ids_now(own, path).await? {
                let now = || CopyOf::Now(path.clone());
                contents.entry(id).or_insert_with(now);
            }
        }
        contents.retain(|id, _| !public.contains(id));
        let is_at = |path: &Path| list.has(path) && !in_repo.contains(path);
        let same: Vec<String> = taken
            .iter()
            .filter(|(path, id)| !is_at(path) && contents.contains_key(id))
            .map(|(_, id)| id.clone())
            .collect();
        let sizes = sizes_of(own, &same).await?;
        let long = same.into_iter().zip(sizes);
        let long: HashSet<String> = long
            .filter(|(_, size)| is_long(*size))
            .map(|(id, _)| id)
            .collect();
        let copies = taken.into_iter().filter_map(|(path, id)| {
            let why = if is_at(&path) {
                CopyOf::Itself
            } else {
                contents.get(&id).filter(|_| long.contains(&id))?.clone()
            };
            Some((path, why))
        });
        let mut copies: Vec<(PathBuf, CopyOf)> = copies.collect();
        // A file can be in many commits. The last reason stays, and what helps against this
        // one doesn't help against the others.
        copies.sort_by_key(|(_, why)| !matches!(why, CopyOf::Now(_)));
        let copies: BTreeMap<PathBuf, CopyOf> = copies.into_iter().collect();
        let copies = copies.into_iter().map(|(path, why)| KeptOut { path, why });
        Ok(copies.collect())
    }
}

/// One that nobody could find out may be long.
fn is_long(size: Option<u64>) -> bool {
    size.is_none_or(|size| size >= LEAST)
}

fn refuse(copies: Vec<KeptOut>) -> Result<(), GitError> {
    super::commit::refuse(copies, Refused::Given)
}

/// What the user can do about each kind.
pub(super) fn ways_out(copies: &[KeptOut]) -> String {
    const OUT: &str = "take them out of all commits that aren't pushed yet";
    let named = |name: fn(&KeptOut) -> Option<String>| {
        let names: Vec<String> = copies.iter().filter_map(name).collect();
        (!names.is_empty()).then(|| first_ones(names))
    };
    let itself = named(|copy| (copy.why == CopyOf::Itself).then(|| readable(&copy.path)));
    let given = named(|copy| match &copy.why {
        CopyOf::Given(of) if *of == copy.path => Some(readable(of)),
        CopyOf::Given(of) => Some(format!("{} of {}", readable(&copy.path), readable(of))),
        _ => None,
    });
    let now = named(|copy| match &copy.why {
        CopyOf::Now(of) => Some(format!("{} like {}", readable(&copy.path), readable(of))),
        _ => None,
    });
    let ways = [
        itself.map(|names| {
            format!(
                " These are such files: {names}. Let Git ignore them, and {OUT}. They can stay \
                 in the work folder."
            )
        }),
        given.map(|names| {
            format!(
                " These are copies: {names}. Delete them or put something else into them, and \
                 {OUT}."
            )
        }),
        now.map(|names| {
            format!(
                " These have the same content by now: {names}. If nothing in them is secret, \
                 change a line in the ignored file. Otherwise delete them or put something else \
                 into them, and {OUT}."
            )
        }),
    ];
    ways.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_that_nobody_knows_is_no_short_one() {
        let sizes = [None, Some(LEAST), Some(LEAST - 1)];
        assert_eq!(sizes.map(is_long), [true, true, false]);
    }
}
