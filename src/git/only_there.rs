//! What would be gone with something that was put aside.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::error::GitError;
use super::files::on_disk;
use super::import::in_trash;
use super::lost::{LostCommit, lost_commits};
use super::nested::repos_in;
use super::program::failure;
use super::remove::{OWN, repos_of_agent};
use super::staged::LeftBehind;
use super::stand_in::StandIn;
use super::state::{look, own_tip};
use super::trash::Trashed;
use super::walk::Place;
use super::work_folder::WorkFolders;

/// What only a removed work folder has, or the old Git folder of an agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnlyThere {
    /// Commits in the user's Git folder that the remote didn't have when it was last loaded.
    pub own: Vec<LostCommit>,
    /// The same in the Git folder of the agent, and what is only staged there. These commits
    /// are not compared with the branch, so none is marked as amended.
    pub agent: LeftBehind,
    /// `None` if there are other repos among the files. Git would obey their settings, so it
    /// wasn't asked.
    pub files: Option<OpenFiles>,
    /// They can have commits of their own. Nobody looked into them.
    pub repos: Vec<PathBuf>,
    /// So deep that nobody looked into them either.
    pub too_deep: Vec<PathBuf>,
}

/// Files that are not committed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenFiles {
    pub changed: Vec<PathBuf>,
    /// A folder stands for all that is in it, here and below.
    pub new: Vec<PathBuf>,
    pub ignored: Vec<PathBuf>,
}

impl OnlyThere {
    /// Whether nothing at all would be gone with it.
    pub fn is_empty(&self) -> bool {
        self.own.is_empty()
            && self.agent.is_empty()
            && self.files.as_ref().is_some_and(OpenFiles::is_empty)
            && self.repos.is_empty()
            && self.too_deep.is_empty()
    }
}

impl OpenFiles {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.new.is_empty() && self.ignored.is_empty()
    }
}

impl WorkFolders {
    /// Looks into an entry of [`WorkFolders::trash`] or [`WorkFolders::old_agents`] and
    /// changes nothing in it: that would count as new work, and it would stay forever. Doesn't
    /// ask the remote. It is an error if any part can't be read.
    pub async fn only_there(&self, trashed: &Trashed) -> Result<OnlyThere, GitError> {
        let missing = || GitError::Missing(trashed.path.clone());
        let place = trashed.path.parent();
        let is_agent = place == Some(&self.place("git/old"));
        if !(is_agent || place == Some(&self.place("trash"))) || !trashed.path.exists() {
            return Err(missing());
        }
        let found = if is_agent {
            self.only_in_old_agent(&trashed.path).await
        } else {
            self.only_in_folder(trashed).await
        };
        // Nobody waits for this look, so it can be put back or deleted meanwhile.
        if trashed.path.exists() {
            found
        } else {
            Err(missing())
        }
    }

    async fn only_in_old_agent(&self, git: &Path) -> Result<OnlyThere, GitError> {
        check_branches(&StandIn::of_agent(&self.store, git).await?).await?;
        Ok(OnlyThere {
            agent: self.only_in_agent(git, None).await?,
            files: Some(OpenFiles::default()),
            repos: without(git, repos_of_agent(git).await?),
            ..OnlyThere::default()
        })
    }

    async fn only_in_folder(&self, trashed: &Trashed) -> Result<OnlyThere, GitError> {
        let folder = &trashed.path;
        let own = StandIn::of_folder(&self.store, folder).await?;
        let mut found = other_repos(folder).await?;
        if found.repos.is_empty() {
            let status = look(folder, &own).await?;
            found.files = Some(OpenFiles {
                changed: status.changed.into_iter().collect(),
                new: status.untracked,
                ignored: status.ignored,
            });
        }
        found
            .repos
            .extend(without(folder, repos_of_agent(&folder.join(".git")).await?));
        found.own = self.only_in_own(&own, &trashed.branch).await?;
        let git = in_trash(folder);
        if git.exists() {
            found
                .repos
                .extend(without(folder, repos_of_agent(&git).await?));
            check_branches(&StandIn::of_agent(&self.store, &git).await?).await?;
            found.agent = self.only_in_agent(&git, Some(&own)).await?;
            let is_new = |commit: &LostCommit| found.own.iter().all(|own| own.id != commit.id);
            found.agent.commits.retain(is_new);
        }
        Ok(found)
    }

    /// A branch of the user counts until the remote has it. What came with the clone doesn't,
    /// also if the remote has deleted it since.
    async fn only_in_own(
        &self,
        own: &StandIn<'_>,
        branch: &str,
    ) -> Result<Vec<LostCommit>, GitError> {
        check_branches(own).await?;
        let tip = own_tip(own, branch).await?;
        let known = self.store.without_known().await?;
        let start = self.start_of(own).await?;
        let of_branches = lost_commits(own, &OWN, &(known.clone() + &start), tip.as_ref()).await?;
        let known = known + &self.cloned_ones(own).await?;
        let mut found = lost_commits(own, &["--all", "--reflog"], &known, tip.as_ref()).await?;
        found.retain(|commit| of_branches.iter().all(|own| own.id != commit.id));
        found.splice(0..0, of_branches);
        Ok(found)
    }
}

/// Fails if a name that isn't from the clone leads to nothing. The other commands here have to
/// leave out what is missing, and then they don't mention such a name.
async fn check_branches(stand_in: &StandIn<'_>) -> Result<(), GitError> {
    let words = [
        "for-each-ref",
        "--format=%(objecttype)",
        "refs/heads",
        "refs/stash",
        "refs/agent",
    ];
    let answer = stand_in.answer(&stand_in.call(words)).await?;
    // A name that can't be read at all is only a warning.
    if answer.code != Some(0) || !answer.errors.is_empty() {
        return Err(failure(&answer));
    }
    Ok(())
}

/// The repos among the files, and what is too deep to look for some there.
async fn other_repos(folder: &Path) -> Result<OnlyThere, GitError> {
    let path = folder.to_path_buf();
    let inside = on_disk(move || {
        let inside = Place::open(&path).and_then(|place| repos_in(&place));
        inside.map_err(|error| GitError::file(&path, &error))
    });
    let inside = inside.await?;
    if let Some(file) = inside.no_files.first() {
        return Err(GitError::NotAFile(folder.join(file)));
    }
    if let Some(closed) = inside.unseen.closed.first() {
        let denied = ErrorKind::PermissionDenied.into();
        return Err(GitError::file(folder.join(closed), &denied));
    }
    Ok(OnlyThere {
        repos: inside.repos,
        too_deep: inside.unseen.too_deep,
        ..OnlyThere::default()
    })
}

fn without(folder: &Path, paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let short = |path: PathBuf| {
        path.strip_prefix(folder)
            .map(Path::to_path_buf)
            .unwrap_or(path)
    };
    paths.into_iter().map(short).collect()
}
