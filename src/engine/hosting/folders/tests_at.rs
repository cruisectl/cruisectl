//! The files of a commit, for the proofs that a review names.

use std::collections::HashMap;

use super::failure::failed;
use super::inspect::{beside, text};
use super::{GitFolders, commit_of, folder_of};
use crate::domain::Sha;
use crate::domain::proof::{HeadTests, Proposal, WantedFiles};
use crate::domain::weakened::Text;
use crate::domain::work::WorkPlace;
use crate::engine::works::Failure;
use crate::git::{self, FileKind, FileSide, WorkFolder, WorkFolders};

/// The files of one commit by their paths.
struct Listed {
    folders: WorkFolders,
    folder: WorkFolder,
    files: HashMap<String, FileSide>,
}

impl GitFolders {
    pub(super) async fn find_tests(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        proposals: &[Proposal],
    ) -> Result<HeadTests, Failure> {
        let listed = self.list(work, commit).await?;
        let (submodules, files): (Vec<_>, Vec<_>) = listed
            .files
            .iter()
            .map(|(path, file)| (path.clone(), file.kind == FileKind::Submodule))
            .partition(|(_, is_submodule)| *is_submodule);
        let paths: Vec<String> = files.into_iter().map(|(path, _)| path).collect();
        let (commit, proposals) = (commit.clone(), proposals.to_vec());
        let begun = beside(move || {
            let wanted = WantedFiles::new(&commit, &proposals, &paths);
            (wanted.wanted(), wanted)
        });
        let (needed, mut wanted) = begun.await?;
        let texts = listed.texts(&needed).await?;
        beside(move || {
            for (path, _) in submodules {
                wanted.read(&path, &Text::Submodule(String::new()));
            }
            for (path, text) in needed.iter().zip(texts) {
                wanted.read(path, &text);
            }
            wanted.done()
        })
        .await
    }

    /// `None` for each path that the commit doesn't have.
    pub(super) async fn read_texts(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        paths: &[String],
    ) -> Result<Vec<Option<Text>>, Failure> {
        let listed = self.list(work, commit).await?;
        let kind = |path: &String| listed.files.get(path).map(|file| file.kind);
        let has_text = |path: &&String| !matches!(kind(path), None | Some(FileKind::Submodule));
        let needed: Vec<String> = paths.iter().filter(has_text).cloned().collect();
        let mut texts = listed.texts(&needed).await?.into_iter();
        let texts = paths.iter().map(|path| match kind(path) {
            None => None,
            Some(FileKind::Submodule) => Some(Text::Submodule(String::new())),
            Some(_) => texts.next(),
        });
        Ok(texts.collect())
    }

    pub(super) async fn comes_before(
        &self,
        work: &WorkPlace,
        old: &Sha,
        new: &Sha,
    ) -> Result<bool, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        let (old, new) = (commit_of(old)?, commit_of(new)?);
        let is_before = folders.is_before(&folder, &old, &new).await;
        is_before.map_err(failed)
    }

    async fn list(&self, work: &WorkPlace, commit: &Sha) -> Result<Listed, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        let files = folders.files_at(&folder, &commit_of(commit)?).await;
        let files = files.map_err(failed)?.into_iter();
        let named = files.map(|file| (file.path.to_string_lossy().into_owned(), file));
        Ok(Listed {
            files: named.collect(),
            folder,
            folders,
        })
    }
}

impl Listed {
    /// The texts of these files, in their order. For a link it is that of the file that it
    /// leads to. One that leads anywhere else can't be read, and that isn't the same as an
    /// empty file.
    async fn texts(&self, paths: &[String]) -> Result<Vec<Text>, Failure> {
        let links = paths.iter().filter_map(|path| self.files.get(path));
        let links: Vec<FileSide> = links
            .filter(|file| file.kind == FileKind::Link)
            .cloned()
            .collect();
        let mut leads: HashMap<String, String> = HashMap::new();
        for link in self.read(links).await? {
            if let git::Text::Whole(to) = &link.text {
                let path = link.path.to_string_lossy().into_owned();
                leads.extend(led_to(&path, to).map(|to| (path, to)));
            }
        }
        let is_plain = |file: &&FileSide| matches!(file.kind, FileKind::Plain | FileKind::Program);
        let file_of = |path: &String| {
            let file = self.files.get(leads.get(path).unwrap_or(path));
            file.filter(is_plain).cloned()
        };
        let files: Vec<Option<FileSide>> = paths.iter().map(file_of).collect();
        let read = self.read(files.iter().flatten().cloned().collect()).await?;
        let mut read = read.into_iter();
        let unread = || Text::TooLarge(String::new());
        let texts = files.into_iter().map(|file| match file {
            Some(_) => read.next().map_or_else(unread, text),
            None => unread(),
        });
        Ok(texts.collect())
    }

    async fn read(&self, files: Vec<FileSide>) -> Result<Vec<FileSide>, Failure> {
        if files.is_empty() {
            return Ok(files);
        }
        let read = self.folders.with_texts(&self.folder, files).await;
        read.map_err(failed)
    }
}

/// The path from the top of the repo that a link there leads to. `None` if it leads out.
fn led_to(link: &str, to: &str) -> Option<String> {
    if to.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = link.split('/').collect();
    parts.pop();
    for part in to.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}
