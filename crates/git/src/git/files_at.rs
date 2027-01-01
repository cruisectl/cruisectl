//! The files of a commit of a work folder, which the remote may not have yet.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

use super::blobs::{Most, read_blobs};
use super::compare::{FileKind, FileSide, Text, text_of};
use super::differ::{LINK, SUBMODULE};
use super::error::GitError;
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::leads_to;
use super::work_folder::{WorkFolder, WorkFolders};

const MB: u64 = 1024 * 1024;
/// How much is read. The files after that are named all the same.
const MOST: Most = Most {
    each: MB,
    together: 64 * MB,
};

impl WorkFolders {
    /// All that a commit has but folders, still without the texts.
    ///
    /// Only looks at commits, so an agent may be running.
    pub async fn files_at(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
    ) -> Result<Vec<FileSide>, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        must_have(&own, commit).await?;
        let words = ["ls-tree", "-r", "-z", "--full-tree", commit.as_str()];
        let files = own.ask(&own.call(words).long()).await?;
        let files = files
            .split(|byte| *byte == 0)
            .filter(|file| !file.is_empty());
        files
            .map(|file| listed(file).ok_or_else(unreadable))
            .collect()
    }

    /// Whether `new` comes after `old`. `false` if `old` isn't here, but `new` has to be.
    pub async fn is_before(
        &self,
        folder: &WorkFolder,
        old: &Commit,
        new: &Commit,
    ) -> Result<bool, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        must_have(&own, new).await?;
        Ok(old != new && leads_to(&own, old, new).await?)
    }

    /// The same files with their texts, as far as there is room. What is a submodule or too
    /// large stays [`Text::NotRead`].
    pub async fn with_texts(
        &self,
        folder: &WorkFolder,
        files: Vec<FileSide>,
    ) -> Result<Vec<FileSide>, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let ids = files.iter().map(|file| file.id.clone()).collect();
        let texts = read_blobs(&own, ids, MOST, |_, blob| text_of(blob)).await?;
        let files = files.into_iter().zip(texts);
        Ok(files
            .map(|(file, text)| FileSide { text, ..file })
            .collect())
    }
}

async fn must_have(own: &StandIn<'_>, commit: &Commit) -> Result<(), GitError> {
    let name = format!("{commit}^{{commit}}");
    let call = own.call(["cat-file", "-e", &name]);
    if own.answer(&call).await?.code == Some(0) {
        Ok(())
    } else {
        Err(GitError::NoCommit(commit.to_string()))
    }
}

pub(super) fn unreadable() -> GitError {
    GitError::Failed("the files of a commit can't be read".to_string())
}

/// `100644 blob 5626abf<tab>src/pay.rs`
fn listed(file: &[u8]) -> Option<FileSide> {
    let tab = file.iter().position(|byte| *byte == b'\t')?;
    let (facts, path) = (std::str::from_utf8(&file[..tab]).ok()?, &file[tab + 1..]);
    let mut facts = facts.split(' ');
    let kind = match facts.next()? {
        "100755" => FileKind::Program,
        LINK => FileKind::Link,
        SUBMODULE => FileKind::Submodule,
        _ => FileKind::Plain,
    };
    Some(FileSide {
        path: OsString::from_vec(path.to_vec()).into(),
        kind,
        id: facts.nth(1)?.into(),
        text: Text::NotRead,
    })
}
