//! The repos of the settings, linked for the works.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use tokio::time::timeout;

use super::failure::{OR_DROP, failed, question};
use super::fix_place::FixPlace;
use super::without_stop;
use crate::clean::clean;
use crate::config::{Config, MissingRepo, RepoConfig};
use crate::domain::StoryKey;
use crate::domain::work::WorkPlace;
use crate::engine::create::{DISK_LIMIT, on_disk};
use crate::engine::hosting::ReadSettings;
use crate::engine::hosting::requests::{is_missing, missing_for, repo_for, repos_of};
use crate::engine::hosting::settings::Reader;
use crate::engine::text::SLOW_DISK;
use crate::engine::works::Failure;
use crate::git::{Address, Git, GitError, Repo, RepoName, Store, TrashList, WorkFolders};

/// The place of all that was ever linked, in the data folder.
const STORES: &str = "git/stores";

pub(super) struct Linked {
    data_dir: PathBuf,
    settings: Reader,
    git: Arc<Mutex<Option<Git>>>,
    /// By the name that the work has for its repo. The fixes share them, so these are the work
    /// folders of the stories.
    repos: Arc<Mutex<HashMap<String, WorkFolders>>>,
    /// Where all work folders are instead, for the steps of a fix.
    fix: Option<FixPlace>,
}

impl Linked {
    pub fn new(data_dir: &Path, settings: ReadSettings) -> Self {
        Self {
            data_dir: data_dir.into(),
            settings: Reader::new(settings),
            git: Arc::default(),
            repos: Arc::default(),
            fix: None,
        }
    }

    /// The same repos, but all of their work folders are in the place of this fix.
    pub fn for_fix(&self, fix: FixPlace) -> Self {
        Self {
            data_dir: self.data_dir.clone(),
            settings: self.settings.clone(),
            git: Arc::clone(&self.git),
            repos: Arc::clone(&self.repos),
            fix: Some(fix),
        }
    }

    pub fn is_of_fix(&self) -> bool {
        self.fix.is_some()
    }

    async fn placed(&self, folders: WorkFolders) -> Result<WorkFolders, Failure> {
        let Some(fix) = &self.fix else {
            return Ok(folders);
        };
        let (path, name) = fix.find().await?;
        Ok(folders.apart(&path, name))
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    #[cfg(test)]
    pub fn with_git(self, git: Git) -> Self {
        Self {
            git: Arc::new(Mutex::new(Some(git))),
            ..self
        }
    }

    /// What the user has set for the repo of a story. Without it, nothing happens there any
    /// more.
    pub async fn settings_of(&self, work: &WorkPlace) -> Result<(Config, RepoConfig), Failure> {
        let config = self.config().await?;
        let of = repo_in(&config, &work.repo, &work.story)?.clone();
        Ok((config, of))
    }

    /// The same without a story: the first folder of the repo counts.
    pub async fn settings_for(&self, repo: &str) -> Result<(Config, RepoConfig), Failure> {
        let config = self.config().await?;
        let of = repos_of(&config, repo).next().cloned();
        let of = of.ok_or_else(|| not_there(&config, repo))?;
        Ok((config, of))
    }

    async fn config(&self) -> Result<Config, Failure> {
        // There is a work, so there were settings.
        let config = self.settings.read(true).await;
        let (config, _) = config.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        Ok(config)
    }

    /// The work folders of a repo, which is linked first if it isn't yet.
    pub async fn folders(&self, repo: &str) -> Result<WorkFolders, Failure> {
        let (git, path, repo) = self.place(repo).await?;
        let address = address(&git, &path).await?;
        let folders = match self.known_at(&repo, &git, &path, address.as_ref()) {
            Some(folders) => folders,
            None => self.link(&git, &repo, path).await?,
        };
        self.placed(folders).await
    }

    /// The same, with all that the remote has now.
    pub async fn newest(&self, repo: &str) -> Result<WorkFolders, Failure> {
        let (git, path, repo) = self.place(repo).await?;
        let folders = self.link(&git, &repo, path).await?;
        folders.store().fetch().await.map_err(failed)?;
        self.placed(folders).await
    }

    /// The first folder of the repo, for each of its stories: all copies have the same
    /// remote, and with another one everything would be linked anew.
    ///
    /// Also the name under which it is linked. A work keeps the one it began with. That of a fix
    /// comes from GitHub, which can write it in other letters than the settings, and then all of
    /// the repo would be here twice.
    async fn place(&self, repo: &str) -> Result<(Git, PathBuf, String), Failure> {
        let config = self.config().await?;
        let of = repos_of(&config, repo).next();
        let of = of.ok_or_else(|| not_there(&config, repo))?;
        let name = of.github.as_deref().filter(|_| self.fix.is_some());
        let name = name.unwrap_or(repo).to_owned();
        Ok((self.git().await?, of.path.clone(), name))
    }

    /// Without a sandbox, it looks again each time: the user can have installed it since,
    /// or the computer was too busy.
    async fn git(&self) -> Result<Git, Failure> {
        let known = lock(&self.git).clone();
        let git = match known {
            Some(git) if git.has_sandbox() => return Ok(git),
            Some(git) => git.look_for_sandbox().await,
            None => Git::find().await,
        };
        let git = git.map_err(failed)?;
        *lock(&self.git) = Some(git.clone());
        Ok(git)
    }

    /// The work folders of each repo in the settings that was ever linked. It asks no remote.
    pub async fn all_existing(&self) -> Result<Vec<(String, WorkFolders)>, Failure> {
        let stores = self.data_dir.join(STORES);
        let had_works = on_disk(move || stores.exists()).await;
        if !had_works.map_err(|why| Failure { why, again: true })? {
            return Ok(Vec::new());
        }
        let config = self.config().await?;
        let mut all: Vec<(String, WorkFolders)> = Vec::new();
        for name in config.repos.into_iter().filter_map(|repo| repo.github) {
            // A repo can have several folders, and the first one counts.
            if all
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            match self.existing(&name).await {
                Ok(Some(folders)) => all.push((name, folders)),
                Ok(None) => {}
                Err(failure) => tracing::warn!("could not look into a repo: {}", failure.why),
            }
        }
        Ok(all)
    }

    /// Cleans up in the repos of the settings that had works. It asks no remote.
    pub async fn clean_up(&self, now: Timestamp) {
        let stores = self.data_dir.join(STORES);
        if !on_disk(move || stores.exists()).await.unwrap_or(false) {
            return;
        }
        let config = match self.settings.read(false).await {
            Ok((config, _)) => config,
            Err(why) => {
                tracing::warn!("no old work folders were deleted: {why}");
                return;
            }
        };
        for repo in config.repos {
            let Some(name) = repo.github else {
                continue;
            };
            if let Err(failure) = self.clean_up_in(&name, repo.path, now).await {
                tracing::warn!("could not clean up in a repo: {}", failure.why);
            }
        }
    }

    async fn clean_up_in(&self, name: &str, path: PathBuf, now: Timestamp) -> Result<(), Failure> {
        let git = self.git().await?;
        let Some(folders) = self.opened(git, name, path).await? else {
            return Ok(());
        };
        folders.clean_up(now).await.map(drop).map_err(failed)
    }

    /// The work folders of a repo, if it was ever linked. It asks no remote.
    pub async fn existing(&self, repo: &str) -> Result<Option<WorkFolders>, Failure> {
        let (git, path, repo) = self.place(repo).await?;
        self.opened(git, &repo, path).await
    }

    /// Whom the commits on this branch will name, also before there is a work folder for it.
    pub async fn who_commits(&self, repo: &str, branch: &str) -> Result<String, Failure> {
        let (git, path, repo) = self.place(repo).await?;
        let looks = async {
            if let Some(folders) = self.opened(git.clone(), &repo, path.clone()).await?
                && let Some(folder) = folders.find(branch).await.map_err(failed)?
            {
                return folders.who_commits(&folder).await.map_err(failed);
            }
            // A new one takes over what the user has set in the last one.
            let (data, name) = (
                self.data_dir.clone(),
                RepoName::parse(&repo).map_err(failed)?,
            );
            let trash = on_disk(move || TrashList::of_work_folders(&data, &name)).await;
            let trash = trash.map_err(|why| Failure { why, again: true })?;
            let last = trash.last_of(branch).map_err(failed)?;
            let who = git.who_commits(&path, last.as_ref()).await;
            who.map_err(failed)
        };
        timeout(DISK_LIMIT, looks).await.unwrap_or_else(|_| {
            Err(Failure {
                why: without_stop(SLOW_DISK),
                again: true,
            })
        })
    }

    /// The same for somebody who also needs the main branch. That is the one that the remote
    /// had when the repo was last linked.
    pub async fn existing_with_main(&self, repo: &str) -> Result<Option<WorkFolders>, Failure> {
        let (git, path, repo) = self.place(repo).await?;
        let address = address(&git, &path).await?;
        if let Some(known) = self.known_at(&repo, &git, &path, address.as_ref()) {
            return self.placed(known).await.map(Some);
        }
        let Some(store) = self.store(git, &repo, path).await? else {
            return Ok(None);
        };
        let store = store.with_noted_branch().await;
        let folders = WorkFolders::new(store.map_err(failed)?);
        self.placed(folders).await.map(Some)
    }

    /// Whether we have Git data of the repo, also if that is from another address.
    pub async fn has_store(&self, repo: &RepoName) -> Result<bool, Failure> {
        let store = self.data_dir.join(STORES).join(repo.as_str());
        let has_store = on_disk(move || store.exists()).await;
        has_store.map_err(|why| Failure { why, again: true })
    }

    async fn opened(
        &self,
        git: Git,
        name: &str,
        path: PathBuf,
    ) -> Result<Option<WorkFolders>, Failure> {
        let Some(store) = self.store(git, name, path).await? else {
            return Ok(None);
        };
        self.placed(WorkFolders::new(store)).await.map(Some)
    }

    async fn store(&self, git: Git, name: &str, path: PathBuf) -> Result<Option<Store>, Failure> {
        let Some(address) = address(&git, &path).await? else {
            return Ok(None);
        };
        let repo = Repo {
            name: RepoName::parse(name).map_err(failed)?,
            path,
            address,
            // Nobody asks for it here.
            default_branch: "main".into(),
        };
        match Store::open(git, &self.data_dir, &repo).await {
            Err(GitError::NotLinked(_)) => {
                // What was linked before is no longer there, so the next work links it anew.
                lock(&self.repos).remove(name);
                Ok(None)
            }
            store => store.map(Some).map_err(failed),
        }
    }

    pub async fn link(&self, git: &Git, name: &str, path: PathBuf) -> Result<WorkFolders, Failure> {
        let short = RepoName::parse(name).map_err(failed)?;
        // Before anything is asked at that address.
        if let Some(address) = address(git, &path).await?
            && !address.is_of(name)
        {
            return Err(question(format!(
                "The repo in {} doesn't push to {name}. Its remote is {address}",
                path.display()
            )));
        }
        let repo = Repo::find(git, &self.data_dir, short, path);
        let repo = repo.await.map_err(failed)?;
        let known = self.known(name, git);
        if let Some(known) = known.filter(|known| *known.store().repo() == repo) {
            return Ok(known);
        }
        let store = match Store::open(git.clone(), &self.data_dir, &repo).await {
            Err(GitError::NotLinked(_)) => Store::link(git.clone(), &self.data_dir, &repo).await,
            store => store,
        };
        let store = store.map_err(failed)?;
        store.note_branch().await.map_err(failed)?;
        let folders = WorkFolders::new(store);
        lock(&self.repos).insert(name.into(), folders.clone());
        Ok(folders)
    }

    /// Only if the repo is still in the same place and has the same address.
    fn known_at(
        &self,
        repo: &str,
        git: &Git,
        path: &Path,
        address: Option<&Address>,
    ) -> Option<WorkFolders> {
        self.known(repo, git).filter(|folders| {
            let known = folders.store().repo();
            known.path == path && Some(&known.address) == address
        })
    }

    /// With a sandbox if there is one by now.
    fn known(&self, repo: &str, git: &Git) -> Option<WorkFolders> {
        let mut repos = lock(&self.repos);
        let known = repos.get_mut(repo)?;
        if git.has_sandbox() && !known.store().has_sandbox() {
            *known = WorkFolders::new(known.store().clone().with_git(git.clone()));
        }
        Some(known.clone())
    }
}

/// The user's repo can be on a disk that hangs.
async fn address(git: &Git, path: &Path) -> Result<Option<Address>, Failure> {
    let address = timeout(DISK_LIMIT, git.address(path)).await;
    let address = address.map_err(|_| Failure {
        why: without_stop(SLOW_DISK),
        again: true,
    })?;
    address.map_err(failed)
}

/// What the user has set for the repo of a work on this story.
pub(in crate::engine::hosting) fn repo_in<'a>(
    config: &'a Config,
    repo: &str,
    story: &StoryKey,
) -> Result<&'a RepoConfig, Failure> {
    repo_for(config, repo, story).ok_or_else(|| match missing_for(config, repo, story) {
        Some(missing) => away(missing),
        None => not_there(config, repo),
    })
}

/// A repo without its folder counts as missing in the settings, for example while its disk
/// isn't connected. Nobody should drop a work for that.
fn not_there(config: &Config, repo: &str) -> Failure {
    let name = clean(repo);
    let mut missing = config.missing_repos.iter();
    match missing.find(|missing| missing.github.eq_ignore_ascii_case(repo)) {
        Some(missing) => away(missing),
        None => question(format!(
            "Your settings have no repo {name} any more, or its folder is missing. Bring it \
             back{OR_DROP}"
        )),
    }
}

fn away(missing: &MissingRepo) -> Failure {
    Failure {
        why: is_missing(missing),
        again: true,
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
