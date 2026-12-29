//! Finds the changes of a work that make checks weaker.
//!
//! What the checks use comes from the main branch at the remote, by its commit. An
//! agent could take a script out of its own branch, and choose where it has parted.

use tokio::task::spawn_blocking;

use super::failure::{OR_DROP, failed, question};
use super::{GitFolders, main_of};
use crate::domain::weakened::{self, Judged, NotRead, Text, WantedTexts, weakened_from};
use crate::domain::work::WorkPlace;
use crate::engine::works::Failure;
use crate::git::{
    self, Commit, FileKind, FilePair, FileSide, GitError, Store, WorkFolder, WorkFolders,
};

impl GitFolders {
    /// All that the branch has changed up to this commit, and what that does to the checks, seen
    /// from the main branch of the last fetch.
    pub(super) async fn judged_in(
        &self,
        work: &WorkPlace,
        (folders, folder): (&WorkFolders, &WorkFolder),
        commit: &Commit,
    ) -> Result<(Vec<weakened::FilePair>, Judged), Failure> {
        let (_, repo) = self.linked.settings_of(work).await?;
        let main = main_of(folders).await?;
        // A script that only the setup runs decides about the tests too.
        let commands: Vec<String> = [repo.prepare.setup, repo.test]
            .into_iter()
            .flatten()
            .collect();
        judged(folders, folder, &main, commit, &commands.join("\n")).await
    }
}

/// What `head` has changed since `main` and what that does to the checks, for a repo whose tests
/// are run with these commands, one in each line. `head` has to be the newest commit in
/// `folder`: with another one on top, it can't be pushed, and the user has to know that before
/// they judge its changes.
async fn judged(
    folders: &WorkFolders,
    folder: &WorkFolder,
    main: &Commit,
    head: &Commit,
    command: &str,
) -> Result<(Vec<weakened::FilePair>, Judged), Failure> {
    if folders.newest(folder).await.map_err(failed)?.commit != *head {
        let start: String = head.to_string().chars().take(8).collect();
        return Err(question(format!(
            "The branch has other commits by now. Move yours to another branch, and put this \
             one back to the commit {start}{OR_DROP}"
        )));
    }
    let changes = changes(folders, folder, main, head).await?;
    if changes.is_empty() {
        return Ok((changes, Judged::default()));
    }
    let paths = folders.store().paths_at(main).await.map_err(failed)?;
    let links = folders.store().links_at(main).await.map_err(failed)?;
    let command = command.to_string();
    let wanted = beside(move || {
        let wanted = WantedTexts::new(paths, &links, &command);
        (wanted.wanted(), wanted)
    });
    let (needed, mut wanted) = wanted.await?;
    let mut texts = Vec::new();
    for path in needed {
        let text = text_at(folders.store(), main, &path).await?;
        texts.push((path, text));
    }
    let judged = beside(move || {
        for (path, text) in texts {
            wanted.read(&path, &text);
        }
        let judged = weakened_from(&changes, &wanted.done()?);
        Ok((changes, judged))
    });
    judged.await?.map_err(|error: NotRead| Failure {
        why: error.to_string(),
        again: true,
    })
}

/// What `head` has changed since it parted from `main`.
pub(super) async fn changes(
    folders: &WorkFolders,
    folder: &WorkFolder,
    main: &Commit,
    head: &Commit,
) -> Result<Vec<weakened::FilePair>, Failure> {
    let changes = folders.changes(folder, main, head).await;
    let changes = changes.map_err(failed)?.into_iter();
    Ok(changes.filter_map(pair).collect())
}

/// In a large repo, it can take seconds.
pub(super) async fn beside<T: Send + 'static>(
    judge: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Failure> {
    spawn_blocking(judge).await.map_err(|_| Failure {
        why: "The changes couldn't be checked, because something went wrong in cruisectl".into(),
        again: false,
    })
}

/// One that nobody can read could name any file, so it counts as too large.
async fn text_at(store: &Store, main: &Commit, path: &str) -> Result<Text, Failure> {
    match store.file_at(main, path).await {
        Ok(Some(text)) => Ok(Text::Whole(text)),
        Ok(None) | Err(GitError::File { .. }) => Ok(Text::TooLarge(String::new())),
        Err(error) => Err(failed(error)),
    }
}

fn pair(FilePair { was, now }: FilePair) -> Option<weakened::FilePair> {
    let name = |side: &FileSide| side.path.to_string_lossy().into_owned();
    let (old, new) = (was.as_ref().map(name), now.as_ref().map(name));
    let path = new.or_else(|| old.clone())?;
    Some(weakened::FilePair {
        old_path: old.filter(|old| *old != path),
        path,
        was: was.map(text),
        now: now.map(text),
    })
}

pub(super) fn text(side: FileSide) -> Text {
    match (side.kind, side.text) {
        (FileKind::Submodule, _) => Text::Submodule(side.id),
        (FileKind::Link, git::Text::Whole(to)) => Text::Link(to),
        (FileKind::Link, _) => Text::Link(side.id),
        (_, git::Text::Whole(text)) => Text::Whole(text),
        (_, git::Text::NotText) => Text::NotText(side.id),
        (_, git::Text::NotRead) => Text::TooLarge(side.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What lies behind these isn't in the change, so nobody may take them for a text
    /// or for a large file.
    #[test]
    fn a_link_and_a_submodule_stay_what_they_are() {
        let side = |kind, id: &str, text| {
            let (path, id) = ("tools".into(), id.into());
            Some(FileSide {
                path,
                kind,
                id,
                text,
            })
        };
        let whole = git::Text::Whole("../a".into());
        let change = FilePair {
            was: side(FileKind::Link, "a1", whole),
            now: side(FileKind::Submodule, "b2", git::Text::NotRead),
        };
        let change = pair(change).expect("a change");
        assert_eq!(change.was, Some(Text::Link("../a".into())));
        assert_eq!(change.now, Some(Text::Submodule("b2".into())));
    }
}
