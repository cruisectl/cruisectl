//! The work folder of a story while an agent works in it in a terminal, with the user
//! beside it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::beside::{Beside, note};
use super::failure::without_work;
use super::prepare::variables;
use super::push::{NotPushed, SayPushStep};
use super::{GitFolders, failed, is_folder_quiet, main_of, question, sha, without_stop};
use crate::agent::AgentPlace;
use crate::clean::{clean, cut_after};
use crate::config::{Prepare, RepoConfig};
use crate::domain::work::WorkPlace;
use crate::domain::{OpenWork, Sha, ToPush};
use crate::engine::sessions::HAS_NO_SANDBOX;
use crate::engine::works::{Failure, FolderHands, Readied};
use crate::git::{
    AgentGit, Commit, Created, GitError, Had, Harmless, Imported, LostCommit, Trashed, WorkFolder,
    WorkFolders,
};

/// Names in a text for the user.
const MOST_NAMES: usize = 3;
/// Letters of the ID of a commit.
const SHORT_ID: usize = 8;
/// Letters of the title of a commit.
const LONGEST_TITLE: usize = 60;

/// How the user gets the commits of an agent. Its files are in the folder already, so Git
/// of the user would refuse to merge over them. Only after a hard reset, they aren't.
pub(super) const MERGE: &str = "Its files can lie in the folder already, and all that is there \
     gets committed. So look there with \"git status\" first, and move away what doesn't belong in \
     the repo, such as a file with a password. Then run: \"git add --all\", \"git commit -m \
     agent\", \"git merge refs/agent/head\". If Git finds nothing to commit, go on with the merge.";

/// Where an agent begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub place: AgentPlace,
    /// The newest commit of the branch.
    pub commit: Sha,
    /// What the user should know about the folder.
    pub notes: Vec<String>,
}

/// Where an agent begins that starts without our sandbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenFolder {
    /// The work folder. The agent commits there with the Git of the user, right on the branch.
    pub folder: PathBuf,
    /// For the file with its task.
    pub temp: PathBuf,
    /// What the user should know about the folder.
    pub notes: Vec<String>,
}

/// Who begins in the work folder of a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveStart {
    /// It finds the newest main there if nobody has done anything on the branch yet.
    New {
        /// Why the user wants a fresh Git folder for it. The one before is put aside then, with
        /// all that is in it.
        fresh: Option<String>,
    },
    /// The one that was here goes on, and knows the files as they are.
    GoesOn,
}

/// Why no agent can begin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotOpen {
    Failed(Failure),
    /// The Git folder of the agent before has something that isn't on the branch. It can go out
    /// of the way if the user agrees to `why`.
    NeedsFresh {
        /// In whole sentences, for the user.
        why: String,
        /// What they can do in place of that, if there is something.
        instead: String,
    },
}

impl NotOpen {
    /// Whether it is the question that the user has said yes to. Another agent may have been
    /// here since.
    fn is_agreed(&self, fresh: Option<&str>) -> bool {
        matches!(self, Self::NeedsFresh { why, .. } if fresh == Some(&**why))
    }
}

impl From<Failure> for NotOpen {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// What the user has said yes to before an agent starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgreedSetup {
    pub prepare: Prepare,
    /// If one of these files may hold a secret by now, nothing is copied.
    pub harmless: Harmless,
}

/// Why nothing ran in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotReady {
    Failed(Failure),
    /// They name something else than the user has agreed to, so nothing was copied either.
    OtherSettings,
    /// These may hold secrets by now, and the user doesn't know it, so nothing was copied.
    MayBeSecret(String),
}

impl From<Failure> for NotReady {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// How a work folder looks while its agent works.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// `None` if another branch or commit is checked out.
    pub commit: Option<Sha>,
    /// What the user should know about it now.
    pub remarks: Vec<String>,
}

/// The work folders, for agents in terminals.
#[async_trait]
pub trait LiveFolders: Send + Sync {
    /// The branch of the work folder at this path, if it is one of the repo.
    async fn branch_at(&self, repo: &str, path: &Path) -> Result<Option<String>, Failure>;

    /// The name and address that commits on this branch will carry, now or once it is there. They
    /// become as public as the repo.
    async fn who_commits(&self, repo: &str, branch: &str) -> Result<String, Failure>;

    /// What the user should know before a new agent begins on this branch, if it is one from
    /// earlier and the main branch has moved on since. It asks the remote, but not for long.
    async fn since_main(&self, repo: &str, branch: &str) -> Result<Option<String>, Failure>;

    /// Goes on in the work folder of the branch, or makes one. Nobody but the user may be
    /// at work in there.
    async fn open(&self, work: &WorkPlace, start: &LiveStart) -> Result<Opening, NotOpen>;

    /// The same for a new agent that starts without our sandbox, so it gets no Git folder of its
    /// own.
    async fn open_unguarded(&self, work: &WorkPlace) -> Result<OpenFolder, Failure>;

    /// Copies what the settings name into the folder and runs their setup there, see
    /// [`FolderHands::prepare`]. If the user has agreed to something else, nothing of that happens.
    /// It can take many minutes.
    async fn prepare(
        &self,
        work: &WorkPlace,
        agreed: &AgreedSetup,
        stop: CancellationToken,
    ) -> Result<Readied, NotReady>;

    /// Whether the folder has had this already, for an agent that goes on: nobody is shown
    /// what is new.
    async fn had(&self, work: &WorkPlace, prepare: &Prepare) -> Result<Had, Failure>;

    /// The user knows now which changes are gone, see [`Readied::lost`].
    async fn told_of_lost(&self, work: &WorkPlace) -> Result<(), Failure>;

    /// The folders with programs that an agent of this repo gets now.
    async fn tools(&self, repo: &RepoConfig) -> Result<Vec<PathBuf>, Failure>;

    /// Keeps the user's Git away from what the agent may have put there, and looks what is
    /// checked out. To be called every few seconds.
    async fn look(&self, work: &WorkPlace) -> Result<Look, Failure>;

    /// What the agent in the folder has not saved yet. It can go on meanwhile.
    async fn open_work(&self, work: &WorkPlace) -> Result<OpenWork, Failure>;

    /// Takes over the commits of an agent that has ended. Says what became of them.
    async fn take_over(&self, work: &WorkPlace) -> Result<Option<String>, Failure>;

    /// Takes over the commits of an agent that has ended, and looks what a push of the branch
    /// would send. It pushes nothing, and fails if a push may not be. `say` hears of each step,
    /// since all of them can take minutes. `unclear` are the commits of earlier pushes of this
    /// branch whose answers were lost: they may be sent again.
    async fn to_push(
        &self,
        work: &WorkPlace,
        unclear: &[Sha],
        say: SayPushStep,
    ) -> Result<ToPush, Failure>;

    /// Pushes the branch if this is still its newest commit, and never with force.
    async fn push_seen(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        unclear: &[Sha],
    ) -> Result<(), NotPushed>;

    /// Whether GitHub had this commit on the branch when cruisectl last heard from it.
    async fn has_got(&self, work: &WorkPlace, commit: &Sha) -> Result<bool, Failure>;

    /// Deletes the temporary folder of an agent that has ended or didn't start.
    async fn leave(&self, place: &AgentPlace);

    /// The same after [`LiveFolders::open_unguarded`].
    async fn leave_unguarded(&self, place: &OpenFolder);
}

#[async_trait]
impl LiveFolders for GitFolders {
    async fn branch_at(&self, repo: &str, path: &Path) -> Result<Option<String>, Failure> {
        let folders = self.linked.folders(repo).await?;
        let all = folders.list().await.map_err(failed)?;
        let found = all.iter().find(|folder| folder.path() == path);
        Ok(found.map(|folder| folder.branch().into()))
    }

    async fn who_commits(&self, repo: &str, branch: &str) -> Result<String, Failure> {
        self.linked.who_commits(repo, branch).await
    }

    async fn since_main(&self, repo: &str, branch: &str) -> Result<Option<String>, Failure> {
        self.look_since_main(repo, branch).await
    }

    async fn open(&self, work: &WorkPlace, start: &LiveStart) -> Result<Opening, NotOpen> {
        let mut aside = PutAside::default();
        let opened = self.open_for_agent(work, start, &mut aside).await;
        opened.map_err(|refused| aside.told_with(refused, &work.branch))
    }

    async fn open_unguarded(&self, work: &WorkPlace) -> Result<OpenFolder, Failure> {
        let mut aside = PutAside::default();
        let opened = self.open_for_user(work, &mut aside).await;
        opened.map_err(|refused| match aside.told_with(refused, &work.branch) {
            NotOpen::Failed(failure) => failure,
            // Only the sandbox leaves such a Git folder behind.
            NotOpen::NeedsFresh { why, instead } => Failure {
                why: without_stop(&sentences([Some(why), Some(instead)])),
                again: false,
            },
        })
    }

    async fn prepare(
        &self,
        work: &WorkPlace,
        agreed: &AgreedSetup,
        stop: CancellationToken,
    ) -> Result<Readied, NotReady> {
        self.prepare_agreed(work, agreed, stop).await
    }

    async fn had(&self, work: &WorkPlace, prepare: &Prepare) -> Result<Had, Failure> {
        self.had_before(work, prepare).await
    }

    async fn told_of_lost(&self, work: &WorkPlace) -> Result<(), Failure> {
        FolderHands::told_of_lost(self, work).await
    }

    async fn tools(&self, repo: &RepoConfig) -> Result<Vec<PathBuf>, Failure> {
        self.tools_for(repo).await
    }

    async fn look(&self, work: &WorkPlace) -> Result<Look, Failure> {
        let (folders, folder) = GitFolders::open(self, work).await?;
        let guarded = folders.guard(&folder).await.map_err(failed)?;
        let commit = folders.checked_out(&folder).await.map_err(failed)?;
        let mut remarks = Vec::new();
        let repos: Vec<PathBuf> = guarded
            .repos
            .iter()
            .map(|repo| repo_at(&repo.path))
            .collect();
        if !repos.is_empty() {
            remarks.push(format!(
                "There are other Git repos in its folder: {}. Don't use Git inside of them: it \
                 could run what the agent has written there.",
                names(folder.path(), &repos)
            ));
        }
        if !guarded.unseen.is_empty() {
            remarks.push(format!(
                "Nobody could look into {}, so there may be other Git repos in there.",
                names(folder.path(), &guarded.unseen)
            ));
        }
        Ok(Look {
            commit: commit.as_ref().map(sha),
            remarks,
        })
    }

    async fn open_work(&self, work: &WorkPlace) -> Result<OpenWork, Failure> {
        let (folders, folder) = GitFolders::open(self, work).await?;
        // The user can have pushed with their own Git since the last fetch, and a branch can be
        // gone on the remote.
        match timeout(self.waits.stop, folders.store().fetch()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("could not ask what is pushed: {error}"),
            Err(_) => tracing::warn!("could not ask what is pushed in time"),
        }
        if HAS_NO_SANDBOX {
            return open_work_of_user(&folders, &folder).await;
        }
        let found = folders.open_work(&folder).await.map_err(failed)?;
        Ok(OpenWork {
            files: found.files,
            commits: found.commits,
            has_more: found.has_more,
            has_repos: found.has_repos,
        })
    }

    async fn take_over(&self, work: &WorkPlace) -> Result<Option<String>, Failure> {
        let (folders, folder) = GitFolders::open(self, work).await?;
        if !is_folder_quiet(&folder).await? {
            return Err(Failure {
                why: "One of its programs still runs".into(),
                again: true,
            });
        }
        let imported = folders.import(&folder).await.map_err(failed)?;
        Ok(match imported {
            Imported::Nothing => None,
            Imported::Commits { to, .. } => {
                let done = format!("Its commits are on the branch {}.", work.branch);
                let copies = given_in(&folders, &folder, &to, Next::Push).await;
                Some(sentences([Some(done), copies]))
            }
            other => Some(not_on_branch(&folders, &folder, other, &work.branch).await),
        })
    }

    async fn to_push(
        &self,
        work: &WorkPlace,
        unclear: &[Sha],
        say: SayPushStep,
    ) -> Result<ToPush, Failure> {
        self.look_at_push(work, unclear, &say).await
    }

    async fn push_seen(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        unclear: &[Sha],
    ) -> Result<(), NotPushed> {
        self.push_branch(work, commit, unclear).await
    }

    async fn has_got(&self, work: &WorkPlace, commit: &Sha) -> Result<bool, Failure> {
        self.has_got(work, commit).await
    }

    async fn leave(&self, place: &AgentPlace) {
        self.leave_place(place).await;
    }

    async fn leave_unguarded(&self, place: &OpenFolder) {
        self.temps.delete(&place.temp).await;
    }
}

/// What isn't saved where an agent works with the Git of the user, as far as the last fetch
/// tells.
pub(super) async fn open_work_of_user(
    folders: &WorkFolders,
    folder: &WorkFolder,
) -> Result<OpenWork, Failure> {
    let store = folders.store();
    let pushed = store.tip(folder.branch()).await.map_err(failed)?;
    let other = match pushed {
        Some(pushed) => pushed,
        // Nobody has pushed it yet, so all that main lacks is only here.
        None => main_of(folders).await?,
    };
    let state = folders.state(folder, Some(&other)).await.map_err(failed)?;
    let commits = state
        .ahead
        .ok_or_else(|| question("Nobody can tell which commits are only here"))?;
    Ok(OpenWork {
        files: state.changed + state.untracked,
        commits,
        has_more: false,
        has_repos: !state.repos.is_empty() || !state.unseen.is_empty(),
    })
}

impl GitFolders {
    async fn open_for_agent(
        &self,
        work: &WorkPlace,
        start: &LiveStart,
        aside: &mut PutAside,
    ) -> Result<Opening, NotOpen> {
        let fresh = match start {
            LiveStart::New { fresh } => fresh.as_deref(),
            LiveStart::GoesOn => None,
        };
        // Before anything is made for it.
        let (_, repo) = self.linked.settings_of(work).await?;
        let tools = self.tools_for(&repo).await?;
        let (folders, folder, news) = self.find_or_make(work, start, aside).await?;
        let git = match folders.prepare_agent(&folder).await {
            Ok(git) => git,
            Err(error) => {
                let refused = refused(&folders, &folder, error).await;
                if !refused.is_agreed(fresh) {
                    return Err(refused);
                }
                let (git, old) = folders.prepare_fresh(&folder).await.map_err(failed)?;
                aside.git = old;
                git
            }
        };
        let lacks = folders.look_again(&folder).await.map_err(failed)?;
        let left = left_behind(&folders, &folder, &git).await;
        let notes = news.into_iter().chain(missing_in(&lacks));
        let old = aside.in_words(&work.branch);
        let notes = notes.chain(left).chain(old).collect();
        let commit = folders.checked_out(&folder).await.map_err(failed)?;
        let commit = commit.ok_or_else(|| question("Another branch was just checked out here"))?;
        let variables = variables(&folders, &folder, &repo).await?;
        let temp = self.temps.create().await?;
        Ok(Opening {
            place: AgentPlace {
                network: repo.network,
                tools,
                variables,
                ..AgentPlace::new(&git, temp)
            },
            commit: sha(&commit),
            notes,
        })
    }

    /// See [`LiveFolders::open_unguarded`].
    async fn open_for_user(
        &self,
        work: &WorkPlace,
        aside: &mut PutAside,
    ) -> Result<OpenFolder, NotOpen> {
        // Before anything is made for it.
        self.linked.settings_of(work).await?;
        let start = LiveStart::New { fresh: None };
        let (folders, folder, news) = self.find_or_make(work, &start, aside).await?;
        let commit = folders.checked_out(&folder).await.map_err(failed)?;
        if commit.is_none() {
            return Err(refused(&folders, &folder, GitError::OtherHead).await);
        }
        let lacks = folders.look_again(&folder).await.map_err(failed)?;
        let notes = news.into_iter().chain(missing_in(&lacks));
        Ok(OpenFolder {
            folder: folder.path().into(),
            temp: self.temps.create().await?,
            notes: notes.chain(aside.in_words(&work.branch)).collect(),
        })
    }

    /// The work folder of the branch, in which nothing runs, and what is new about it.
    async fn find_or_make(
        &self,
        work: &WorkPlace,
        start: &LiveStart,
        aside: &mut PutAside,
    ) -> Result<(WorkFolders, WorkFolder, Option<String>), NotOpen> {
        let folders = self.linked.folders(&work.repo).await?;
        let found = folders.find(&work.branch).await.map_err(failed)?;
        let (found, fresh) = match (found, start) {
            (Some(folder), LiveStart::New { fresh }) => {
                let trashed = &mut aside.folder;
                let found = self.for_new_agent(&folders, folder, work, trashed).await?;
                (found, fresh.as_deref())
            }
            (None, LiveStart::New { fresh }) => (None, fresh.as_deref()),
            (found, LiveStart::GoesOn) => (found.map(|folder| (folder, None)), None),
        };
        let (folders, folder, news) = match found {
            Some((folder, news)) => (folders, folder, news),
            None => self.make_or_adopt(work, fresh, aside).await?,
        };
        if !is_folder_quiet(&folder).await? {
            return Err(Failure {
                why: format!(
                    "A program from earlier still runs in the work folder {}",
                    folder.path().display()
                ),
                again: true,
            }
            .into());
        }
        Ok((folders, folder, news))
    }

    /// The work folder of a branch that has none yet.
    async fn make_or_adopt(
        &self,
        work: &WorkPlace,
        fresh: Option<&str>,
        aside: &mut PutAside,
    ) -> Result<(WorkFolders, WorkFolder, Option<String>), NotOpen> {
        let folders = self.linked.newest(&work.repo).await?;
        let is_known = folders.store().tip(&work.branch).await.map_err(failed)?;
        let news = is_known.is_some().then(|| {
            format!(
                "The branch {} was on GitHub already, so the agent goes on with it.",
                work.branch
            )
        });
        let main = match news {
            None => Some(main_of(&folders).await?),
            Some(_) => None,
        };
        let make = async || match &main {
            None => folders.adopt(&work.branch).await,
            Some(main) => folders.create(&work.branch, main).await,
        };
        let mut created = make().await;
        // The user has moved or deleted the work folder, and the agent's Git folder stayed.
        if created == Err(GitError::AgentWork) {
            let folder = folders.folder_of(&work.branch);
            let asks = asks(&folders, &folder, &Found::NoWorkFolder).await;
            if !asks.is_agreed(fresh) {
                return Err(asks);
            }
            let old = folders.put_agent_aside(&work.branch).await;
            aside.git = old.map_err(failed)?;
            created = make().await;
        }
        let created = created.map_err(failed)?;
        Ok((folders, created.folder, news))
    }
}

/// Why no agent may start in a folder, with a step that helps.
async fn refused(folders: &WorkFolders, folder: &WorkFolder, error: GitError) -> NotOpen {
    let (place, branch) = (folder.path().display(), folder.branch());
    let own = folders.agent_folder(folder);
    let mut has_copies = None;
    let found = match error {
        GitError::OtherHead => {
            return question(format!(
                "Another branch or commit is checked out in the work folder {place}. Run \"git \
                 switch {branch}\" there, then start the agent again"
            ))
            .into();
        }
        // It also gives the user a name for these commits.
        GitError::AgentWork => match folders.import(folder).await {
            Ok(Imported::Diverged { theirs, .. }) => {
                has_copies = given_in(folders, folder, &theirs, Next::Merge).await;
                Found::Both
            }
            Ok(Imported::TakenOut { theirs }) => {
                has_copies = given_in(folders, folder, &theirs, Next::Merge).await;
                Found::TakenOut
            }
            Ok(Imported::NeedsYou { submodules, theirs }) => {
                has_copies = given_in(folders, folder, &theirs, Next::Merge).await;
                Found::Submodules(names(folder.path(), &submodules))
            }
            Ok(Imported::Nothing | Imported::Commits { .. }) => Found::Other,
            Err(error) => return failed(error).into(),
        },
        GitError::TooBig(what) => Found::Unusable(what.to_string()),
        GitError::NotAFile(path) if path.starts_with(&own) => {
            Found::Unusable(format!("Git can't read {}.", path.display()))
        }
        error => return failed(error).into(),
    };
    match asks(folders, folder, &found).await {
        NotOpen::NeedsFresh { why, instead } => NotOpen::NeedsFresh {
            why,
            instead: sentences([has_copies, Some(instead)]),
        },
        failed @ NotOpen::Failed(_) => failed,
    }
}

async fn asks(folders: &WorkFolders, folder: &WorkFolder, found: &Found) -> NotOpen {
    let (place, branch) = (folder.path().display().to_string(), folder.branch());
    let commits = folders.only_agent_has(branch).await;
    let commits = commits.inspect_err(|error| {
        tracing::warn!("could not list the commits of an agent: {error}");
    });
    let (why, instead) = found.in_words(&place, branch, commits.ok().as_deref());
    NotOpen::NeedsFresh { why, instead }
}

/// Where that is which had to go out of the way.
#[derive(Default)]
struct PutAside {
    /// The Git folder of the agent before.
    git: Option<PathBuf>,
    /// The work folder of a branch that began again.
    folder: Option<PathBuf>,
}

impl PutAside {
    /// The reason together with what was put aside: the next start finds nothing any more that
    /// it could tell.
    fn told_with(&self, refused: NotOpen, branch: &str) -> NotOpen {
        match (refused, self.in_words(branch)) {
            (NotOpen::Failed(failure), told) if !told.is_empty() => {
                let why = format!("{}. {}", failure.why, told.join(" "));
                let why = without_stop(&why);
                Failure { why, ..failure }.into()
            }
            (refused, _) => refused,
        }
    }

    /// In whole sentences, for the user.
    fn in_words(&self, branch: &str) -> Vec<String> {
        let git = self.git.as_deref();
        let git = git.map(|old| format!("All that the agent before had is in {}.", old.display()));
        let folder = self.folder.as_deref().map(|old| {
            format!(
                "The branch {} had nothing of its own, so it began again. Its old work folder is \
                 in {} for at least two weeks, and :saved lists it.",
                clean(branch),
                old.display()
            )
        });
        git.into_iter().chain(folder).collect()
    }
}

/// What the Git folder of the agent before has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// Commits, and the user made some too.
    Both,
    /// Commits that were on the branch before.
    TakenOut,
    /// Commits that change the repos with these names inside of this one.
    Submodules(String),
    /// Something that isn't on its branch.
    Other,
    /// Something that nobody can take over, for this reason.
    Unusable(String),
    /// Something that is nowhere else, while its work folder is gone.
    NoWorkFolder,
}

impl Found {
    /// What it is, and what the user can do if they want to have it. `commits` are those that
    /// the branch lacks, or `None` if nobody can tell.
    pub fn in_words(
        &self,
        place: &str,
        branch: &str,
        commits: Option<&[LostCommit]>,
    ) -> (String, String) {
        let what = match self {
            Self::Both => format!(
                "You and the agent before both made commits, so its own are not on the branch \
                 {branch}."
            ),
            Self::TakenOut => format!(
                "The agent before still has commits that were taken out of the branch {branch}."
            ),
            Self::Submodules(names) => format!(
                "The commits of the agent before change other repos inside of this one ({names}), \
                 so they are not on the branch {branch}."
            ),
            Self::Other => format!(
                "The agent before has something in its Git folder that is not on the branch \
                 {branch}, such as another branch, a stash or a rebase that isn't finished."
            ),
            Self::Unusable(why) => format!(
                "Nothing new of the agent before can get onto the branch {branch}. {}",
                clean(why)
            ),
            Self::NoWorkFolder => format!(
                "The work folder of the branch {branch} was moved or deleted, but the agent before \
                 has something in its Git folder that is nowhere else."
            ),
        };
        let who = match self {
            Self::NoWorkFolder => "remote",
            _ => "branch",
        };
        let missing = match commits {
            None => format!("Nobody can tell which commits the {who} lacks."),
            Some([]) => String::new(),
            Some(commits) => format!("The {who} lacks {}.", listed(commits)),
        };
        let merge = format!("If you want them, go to {place}. {MERGE}");
        let instead = match self {
            Self::Both | Self::Submodules(_) => merge,
            Self::TakenOut => take_back(place),
            Self::NoWorkFolder => format!("If you have moved it, move it back to {place}."),
            Self::Other | Self::Unusable(_) => String::new(),
        };
        (format!("{what} {missing}").trim_end().into(), instead)
    }
}

/// An agent writes the titles.
fn listed(commits: &[LostCommit]) -> String {
    let named = |commit: &LostCommit| {
        let id: String = commit.id.as_str().chars().take(SHORT_ID).collect();
        let title = cut_after(&clean(&commit.title), LONGEST_TITLE);
        format!("{id} \"{title}\"")
    };
    let mut all: Vec<String> = commits.iter().take(MOST_NAMES).map(named).collect();
    if commits.len() > MOST_NAMES {
        all.push(format!("{} more", commits.len() - MOST_NAMES));
    }
    let count = match commits.len() {
        1 => "1 commit".into(),
        count => format!("{count} commits"),
    };
    format!("{count}: {}", all.join(", "))
}

/// How commits get back that were taken out of the branch.
fn take_back(place: &str) -> String {
    format!("If you want them back, go to {place}. {MERGE}")
}

/// Runs on the thread of the work folders.
#[async_trait]
impl LiveFolders for Beside<GitFolders> {
    async fn branch_at(&self, repo: &str, path: &Path) -> Result<Option<String>, Failure> {
        let (repo, path) = (repo.to_string(), path.to_path_buf());
        self.run(|inner| async move { inner.branch_at(&repo, &path).await })
            .await
            .map_err(without_work)
    }

    async fn who_commits(&self, repo: &str, branch: &str) -> Result<String, Failure> {
        let (repo, branch) = (repo.to_string(), branch.to_string());
        self.run(|inner| async move { inner.who_commits(&repo, &branch).await })
            .await
            .map_err(without_work)
    }

    async fn since_main(&self, repo: &str, branch: &str) -> Result<Option<String>, Failure> {
        let (repo, branch) = (repo.to_string(), branch.to_string());
        self.run(|inner| async move { inner.since_main(&repo, &branch).await })
            .await
            .map_err(without_work)
    }

    async fn open(&self, work: &WorkPlace, start: &LiveStart) -> Result<Opening, NotOpen> {
        let (work, start) = (work.clone(), start.clone());
        let open = |inner: Arc<GitFolders>| async move {
            Ok(LiveFolders::open(&*inner, &work, &start).await)
        };
        match self.run(open).await.map_err(without_work)? {
            Err(NotOpen::Failed(failure)) => Err(without_work(failure).into()),
            opened => opened,
        }
    }

    async fn open_unguarded(&self, work: &WorkPlace) -> Result<OpenFolder, Failure> {
        let work = work.clone();
        self.run(|inner| async move { inner.open_unguarded(&work).await })
            .await
            .map_err(without_work)
    }

    async fn prepare(
        &self,
        work: &WorkPlace,
        agreed: &AgreedSetup,
        stop: CancellationToken,
    ) -> Result<Readied, NotReady> {
        let (work, agreed) = (work.clone(), agreed.clone());
        let prepare = |inner: Arc<GitFolders>| async move {
            Ok(LiveFolders::prepare(&*inner, &work, &agreed, stop).await)
        };
        match self.run(prepare).await.map_err(without_work)? {
            Err(NotReady::Failed(failure)) => Err(without_work(failure).into()),
            Err(refused) => Err(refused),
            Ok(readied) => Ok(Readied {
                how: readied.how.map_err(without_work),
                ..readied
            }),
        }
    }

    async fn had(&self, work: &WorkPlace, prepare: &Prepare) -> Result<Had, Failure> {
        let (work, prepare) = (work.clone(), prepare.clone());
        self.run(|inner| async move { inner.had(&work, &prepare).await })
            .await
            .map_err(without_work)
    }

    async fn told_of_lost(&self, work: &WorkPlace) -> Result<(), Failure> {
        let work = work.clone();
        self.run(|inner| async move { LiveFolders::told_of_lost(&*inner, &work).await })
            .await
            .map_err(without_work)
    }

    async fn tools(&self, repo: &RepoConfig) -> Result<Vec<PathBuf>, Failure> {
        let repo = repo.clone();
        self.run(|inner| async move { inner.tools_for(&repo).await })
            .await
            .map_err(without_work)
    }

    async fn look(&self, work: &WorkPlace) -> Result<Look, Failure> {
        let work = work.clone();
        self.run(|inner| async move { inner.look(&work).await })
            .await
            .map_err(without_work)
    }

    async fn open_work(&self, work: &WorkPlace) -> Result<OpenWork, Failure> {
        let work = work.clone();
        self.run(|inner| async move { LiveFolders::open_work(&*inner, &work).await })
            .await
            .map_err(without_work)
    }

    async fn take_over(&self, work: &WorkPlace) -> Result<Option<String>, Failure> {
        let work = work.clone();
        self.run(|inner| async move { inner.take_over(&work).await })
            .await
            .map_err(without_work)
    }

    async fn to_push(
        &self,
        work: &WorkPlace,
        unclear: &[Sha],
        say: SayPushStep,
    ) -> Result<ToPush, Failure> {
        let (work, unclear) = (work.clone(), unclear.to_vec());
        self.run(|inner| async move { inner.look_at_push(&work, &unclear, &say).await })
            .await
            .map_err(without_work)
    }

    async fn push_seen(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        unclear: &[Sha],
    ) -> Result<(), NotPushed> {
        let (work, commit, unclear) = (work.clone(), commit.clone(), unclear.to_vec());
        let push = |inner: Arc<GitFolders>| async move {
            Ok(inner.push_branch(&work, &commit, &unclear).await)
        };
        // Nobody knows how far it came.
        self.run(push).await.map_err(NotPushed::Unclear)?
    }

    async fn has_got(&self, work: &WorkPlace, commit: &Sha) -> Result<bool, Failure> {
        let (work, commit) = (work.clone(), commit.clone());
        self.run(|inner| async move { inner.has_got(&work, &commit).await })
            .await
            .map_err(without_work)
    }

    async fn leave(&self, place: &AgentPlace) {
        self.leave_place(place).await;
    }

    async fn leave_unguarded(&self, place: &OpenFolder) {
        let place = place.clone();
        let left = self.run(|inner| async move {
            inner.leave_unguarded(&place).await;
            Ok(())
        });
        note(left.await);
    }
}

/// Why the commits of an agent didn't get onto the branch, and how the user gets them.
pub(super) async fn not_on_branch(
    folders: &WorkFolders,
    folder: &WorkFolder,
    found: Imported,
    branch: &str,
) -> String {
    match found {
        Imported::Nothing | Imported::Commits { .. } => String::new(),
        // The user merges these with their own Git, and nothing else would stop a copied
        // file then. So that comes before how to do it.
        Imported::Diverged { theirs, .. } => sentences([
            Some(format!(
                "You and the agent both made commits, so its own are not on the branch {branch} yet."
            )),
            given_in(folders, folder, &theirs, Next::Merge).await,
            Some(MERGE.into()),
        ]),
        Imported::TakenOut { theirs } => sentences([
            Some(format!(
                "It still has commits that were taken out of the branch {branch}, so none of its \
                 own are there."
            )),
            given_in(folders, folder, &theirs, Next::Merge).await,
            Some(take_back(&folder.path().display().to_string())),
            Some("Otherwise the next agent can get a fresh Git folder.".into()),
        ]),
        Imported::NeedsYou { submodules, theirs } => sentences([
            Some(format!(
                "Its commits change other repos inside of this one ({}), so they are not on \
                     the branch {} yet. Look at them first.",
                names(folder.path(), &submodules),
                branch
            )),
            given_in(folders, folder, &theirs, Next::Merge).await,
            Some(MERGE.into()),
        ]),
    }
}

/// What the user does with the commits of an agent.
#[derive(Clone, Copy)]
pub(super) enum Next {
    Push,
    /// Into their own branch.
    Merge,
}

/// The user does that themselves, and nothing else would stop them then.
pub(super) async fn given_in(
    folders: &WorkFolders,
    folder: &WorkFolder,
    tip: &Commit,
    next: Next,
) -> Option<String> {
    let next = match next {
        Next::Push => "push",
        Next::Merge => "merge",
    };
    let found = match folders.given_in(folder, tip).await {
        Ok(found) => found,
        Err(error) => {
            return Some(format!(
                "cruisectl could not look whether they have one of your copied files: {}. So look \
                 yourself before you {next} them.",
                failed(error).why
            ));
        }
    };
    let files: Vec<PathBuf> = found.into_iter().map(|copy| copy.path).collect();
    (!files.is_empty()).then(|| {
        format!(
            "Don't {next} them yet: they have copies of files that you let Git ignore, which may \
             hold secrets ({}). Take these out of all of its commits first.",
            names(folder.path(), &files)
        )
    })
}

fn sentences(all: impl IntoIterator<Item = Option<String>>) -> String {
    let all: Vec<String> = all
        .into_iter()
        .flatten()
        .filter(|x| !x.is_empty())
        .collect();
    all.join(" ")
}

/// What a work folder lacks for an agent. The user may have loaded files since.
fn missing_in(found: &Created) -> Vec<String> {
    let filters = found.has_filters.then(|| {
        "Some files belong to a filter such as Git LFS. cruisectl doesn't load them, so they may \
         be there only as the repo stores them."
            .into()
    });
    let submodules = (!found.submodules.is_empty()).then(|| {
        format!(
            "Other repos inside of this one are empty for the agent: {}.",
            names(found.folder.path(), &found.submodules)
        )
    });
    filters.into_iter().chain(submodules).collect()
}

/// What only the Git folder of the last agent has, which was just put aside.
async fn left_behind(folders: &WorkFolders, folder: &WorkFolder, git: &AgentGit) -> Option<String> {
    if git.left_behind.is_empty() {
        return None;
    }
    let old = folders.old_agents().await.ok();
    let is_here = |old: &&Trashed| old.branch == folder.branch();
    // The newest comes first.
    let old = old
        .as_ref()
        .and_then(|old| old.entries.iter().find(is_here));
    let place = old.map_or_else(String::new, |old| {
        format!(" cruisectl keeps them in {}.", old.path.display())
    });
    Some(format!(
        "The agent before has left commits or staged files that are not on the branch.{place}"
    ))
}

/// The folder with the files of a repo, which has its data in `.git`.
fn repo_at(data: &Path) -> PathBuf {
    let of_files = data.parent().filter(|_| data.ends_with(".git"));
    of_files.unwrap_or(data).into()
}

/// An agent chooses these names. Those in the folder are short.
pub(super) fn names(folder: &Path, paths: &[PathBuf]) -> String {
    let short = |path: &PathBuf| {
        let path = path.strip_prefix(folder).unwrap_or(path);
        clean(&path.to_string_lossy())
    };
    let mut all: Vec<String> = paths.iter().take(MOST_NAMES).map(short).collect();
    if paths.len() > MOST_NAMES {
        all.push(format!("{} more", paths.len() - MOST_NAMES));
    }
    all.join(", ")
}
