//! What the steps of a work and the page about it read in the work folders.

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use super::failure::{failed, question};
use super::{
    GitFolders, commit_of, folder_of, inspect, is_folder_quiet, look_at_programs, main_of, quiet,
    sha, template, tree_of, untouched, without_stop,
};
use crate::agent::LoginValues;
use crate::clean::clean;
use crate::domain::Sha;
use crate::domain::pr_text::Places;
use crate::domain::proof::{HeadTests, Proposal};
use crate::domain::weakened::{Text, WeakChange};
use crate::domain::work::{Tree, WorkPlace};
use crate::engine::create::on_disk;
use crate::engine::works::{Changed, Failure, Folders, Guide, Newest, RepoTemplate, Start};
use crate::git::GitError;

/// Where a repo says how to work in it.
const GUIDES: [&str; 3] = ["CLAUDE.md", "GEMINI.md", "AGENTS.md"];

#[async_trait]
impl Folders for GitFolders {
    async fn find(&self, work: &WorkPlace) -> Result<Option<Start>, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        match folders.find(&work.branch).await.map_err(failed)? {
            // One with changes isn't the one that was just made.
            Some(folder) => untouched(&folders, &folder).await,
            None => Ok(None),
        }
    }

    async fn path(&self, work: &WorkPlace) -> Result<Option<PathBuf>, Failure> {
        let Some(folders) = self.linked.existing(&work.repo).await? else {
            return Ok(None);
        };
        let folder = folders.find(&work.branch).await.map_err(failed)?;
        Ok(folder.map(|folder| folder.path().to_path_buf()))
    }

    async fn is_quiet(&self, work: &WorkPlace) -> Result<bool, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let Some(folder) = folders.find(&work.branch).await.map_err(failed)? else {
            return Ok(true);
        };
        is_folder_quiet(&folder).await
    }

    async fn tree(&self, work: &WorkPlace) -> Result<Tree, Failure> {
        let (folders, folder) = self.open(work).await?;
        let tree = folders.tree(&folder).await.map_err(failed)?;
        Ok(tree_of(&tree))
    }

    async fn tree_of_agent(&self, work: &WorkPlace) -> Result<Tree, Failure> {
        let (folders, folder) = self.open(work).await?;
        self.tree_without_login(work, (&folders, &folder)).await
    }

    async fn logins_of(&self, work: &WorkPlace) -> Result<LoginValues, Failure> {
        self.read_logins(work).await
    }

    async fn given_back(&self, work: &WorkPlace, since: &Sha) -> Result<Tree, Failure> {
        let (folders, folder) = self.open(work).await?;
        let path = clean(&folder.path().to_string_lossy());
        if look_at_programs(&folder, quiet::has_visitor).await? {
            return Err(question(format!(
                "A terminal or another program is still open in the work folder {path}"
            )));
        }
        // The commit would refuse a rewritten branch too, but only after the tests.
        let checked = folders.check_since(&folder, &commit_of(since)?).await;
        checked.map_err(failed)?;
        self.tree_without_login(work, (&folders, &folder)).await
    }

    async fn changed(&self, work: &WorkPlace, commit: &Sha) -> Result<Changed, Failure> {
        self.changed_by(work, commit).await
    }

    async fn tests_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        proposals: &[Proposal],
    ) -> Result<HeadTests, Failure> {
        self.find_tests(work, commit, proposals).await
    }

    async fn text_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        path: &str,
    ) -> Result<Option<Text>, Failure> {
        self.read_text(work, commit, path).await
    }

    async fn is_before(&self, work: &WorkPlace, old: &Sha, new: &Sha) -> Result<bool, Failure> {
        self.comes_before(work, old, new).await
    }

    async fn guide(&self, work: &WorkPlace) -> Result<Guide, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let main = main_of(&folders).await?;
        let mut guide = Guide::default();
        for name in GUIDES {
            match folders.store().file_at(&main, name).await {
                Ok(Some(text)) => guide.files.push((name.into(), text)),
                Ok(None) => {}
                Err(GitError::File { why, .. }) => {
                    let why = without_stop(&why);
                    guide.left_out.push(format!("{name}, since {why}"));
                }
                Err(error) => return Err(failed(error)),
            }
        }
        Ok(guide)
    }

    async fn template(
        &self,
        work: &WorkPlace,
        wanted: Option<&str>,
    ) -> Result<RepoTemplate, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let main = main_of(&folders).await?;
        template::read(folders.store(), &main, wanted).await
    }

    async fn places(&self, work: &WorkPlace) -> Result<Places, Failure> {
        // A work can still tell what it did when its folder is gone.
        let path = self.open(work).await.ok();
        let path = path.map(|(_, folder)| folder.path().to_path_buf());
        let temps = self.temps.root().to_path_buf();
        let home = self.home.clone();
        let named = on_disk(move || Places {
            work: path.as_deref().map(names_of).unwrap_or_default(),
            copies: names_of(&temps),
            home: home.as_deref().map(names_of).unwrap_or_default(),
        });
        named.await.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })
    }

    async fn newest(&self, work: &WorkPlace) -> Result<Newest, Failure> {
        let (folders, folder) = self.open(work).await?;
        let half = folders.half_merge(&folder).await.map_err(failed)?;
        let newest = folders.newest(&folder).await.map_err(failed)?;
        Ok(Newest {
            commit: sha(&newest.commit),
            parents: newest.parents.iter().map(sha).collect(),
            tree: tree_of(&newest.tree),
            open_merge: half.map(|half| tree_of(&half.tree)),
        })
    }

    async fn inspect(&self, work: &WorkPlace, commit: &Sha) -> Result<Vec<WeakChange>, Failure> {
        // The last fetch can be hours ago, and what the checks use can have changed since.
        let folders = self.linked.newest(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        let (_, repo) = self.linked.settings_of(work).await?;
        let main = main_of(&folders).await?;
        // A script that only the setup runs decides about the tests too.
        let commands: Vec<String> = [repo.prepare.setup, repo.test]
            .into_iter()
            .flatten()
            .collect();
        let commit = commit_of(commit)?;
        inspect::weakened(&folders, &folder, &main, &commit, &commands.join("\n")).await
    }

    async fn remote(&self, work: &WorkPlace) -> Result<Option<Sha>, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let store = folders.store();
        store.fetch().await.map_err(failed)?;
        let tip = store.tip(&work.branch).await.map_err(failed)?;
        Ok(tip.as_ref().map(sha))
    }
}

/// Programs name a folder as they were given it, or without the links on the way to it.
fn names_of(folder: &Path) -> Vec<String> {
    let real = folder.canonicalize().ok();
    let mut names: Vec<String> = [Some(folder.to_path_buf()), real]
        .into_iter()
        .flatten()
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.dedup();
    names
}
