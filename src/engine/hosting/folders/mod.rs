//! The work folders on Git, and what the steps of a work do in them.
//!
//! The steps come one after the other, and the engine sees to it that nobody else is
//! in the folder of a work. What the user has to decide first is an error that ends in
//! a question, and by then nothing has changed.

mod beside;
mod failure;
mod finished;
mod half_merge;
mod inspect;
mod linked;
mod live;
mod logins;
mod lost;
mod main_tests;
mod prepare;
mod put_aside;
mod quiet;
mod review;
mod temp;
mod template;
mod tests_at;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jiff::Timestamp;
use tokio_util::sync::CancellationToken;

pub(super) use self::beside::Beside;
use self::failure::{failed, question};
pub(super) use self::finished::REST;
pub(in crate::engine) use self::finished::{FinishedFolders, MadeFolder};
pub(in crate::engine) use self::half_merge::HalfMerges;
use self::linked::Linked;
pub(super) use self::linked::repo_in;
pub(super) use self::live::{AgreedSetup, LiveFolders, Look, NotOpen, NotReady, Opening};
pub(super) use self::main_tests::{MainRan, MainTests, NO_COMMAND};
use self::prepare::{ended, place, variables};
pub(in crate::engine) use self::put_aside::AsideFolders;
use self::temp::Temps;
use super::ReadSettings;
use crate::agent::{AgentPlace, LoginValues, Runner};
use crate::clean::clean;
use crate::config::{Config, HOLDS_LOGINS, RepoConfig, holds_logins};
use crate::domain::Sha;
use crate::domain::pr_text::Places;
use crate::domain::proof::{HeadTests, Proposal};
use crate::domain::tidy_up::{TidyChange, judge};
use crate::domain::weakened::{FilePair, Judged, Text, WeakChange};
use crate::domain::work::{AgreedLoss, GivenBack, LostInMerge, Merged, Tree, WorkPlace};
use crate::engine::create::on_disk;
use crate::engine::works::{
    Changed, Cut, Failure, Folders, Guide, LoopCommit, Newest, PartStart, Readied, RepoTemplate,
    Start, TestRun, Tested,
};
use crate::git::{
    AgentGit, Agreed, AgreedFiles, Commit, Committed, GitError, Head, Kept, LostLook, MainMerged,
    Missing, MissingChange, PartFolder, PartOfChange, Refused, Taken, WorkFolder, WorkFolders,
};

/// Where a repo says how to work in it.
const GUIDES: [&str; 3] = ["CLAUDE.md", "GEMINI.md", "AGENTS.md"];

/// What ran in a copy, and how long. If the setup failed, the tests didn't run.
#[derive(Default)]
struct Ran {
    setup: Option<(TestRun, Duration)>,
    tests: Option<(TestRun, Duration)>,
}

pub(super) struct GitFolders {
    linked: Linked,
    runner: Arc<Runner>,
    temps: Temps,
    home: Option<PathBuf>,
    /// What a merge lacked at the last look. An open page asks for it again and again.
    lost: Mutex<Option<LostLook>>,
}

impl GitFolders {
    /// Everything is kept in `data_dir`, and the runner has to be the one for all steps.
    pub fn new(data_dir: &Path, runner: Arc<Runner>, settings: ReadSettings) -> Self {
        Self {
            linked: Linked::new(data_dir, settings),
            runner,
            temps: Temps::new(data_dir),
            home: std::env::home_dir(),
            lost: Mutex::default(),
        }
    }

    /// With this Git in place of the one that is installed.
    #[cfg(test)]
    fn with_git(self, git: crate::git::Git) -> Self {
        Self {
            linked: self.linked.with_git(git),
            ..self
        }
    }

    async fn tools_for(&self, repo: &RepoConfig) -> Result<Vec<PathBuf>, Failure> {
        tools_of(repo, self.home.clone()).await
    }

    async fn clean_up_at(&self, now: Timestamp) {
        self.temps.delete_old().await;
        self.linked.clean_up(now).await;
    }

    /// In a copy with a Git folder of its own, so that nothing the tests do there can be
    /// taken for the work of the agent.
    async fn test_copy(
        &self,
        work: &WorkPlace,
        [copy, git, temp]: &[PathBuf; 3],
        stop: CancellationToken,
    ) -> Result<Cut<Tested>, Failure> {
        let (folders, folder) = self.open(work).await?;
        if !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        let copied = folders.copy(&folder, copy, git).await.map_err(failed)?;
        let tree = tree_of(&copied.tree);
        // Only now: the copy can take minutes, and the user may change something meanwhile.
        let (config, repo) = self.linked.settings_of(work).await?;
        let copy = (&folders, &folder, &copied.git, temp.as_path());
        let ran = self.run_in_copy(copy, (&config, &repo), stop).await?;
        Ok(ran.map(|ran| Tested {
            tree,
            run: ran.tests.or(ran.setup).map(|(run, _)| run),
        }))
    }

    /// Prepares a copy and runs the tests there, if the settings name a command for them. After a
    /// setup that failed, they don't run.
    async fn run_in_copy(
        &self,
        (folders, folder, git, temp): (&WorkFolders, &WorkFolder, &AgentGit, &Path),
        (config, repo): (&Config, &RepoConfig),
        stop: CancellationToken,
    ) -> Result<Cut<Ran>, Failure> {
        let Some(command) = &repo.test else {
            return Ok(Cut::Done(Ran::default()));
        };
        let tools = self.tools_for(repo).await?;
        let variables = variables(folders, folder, repo).await?;
        let place = place(repo, tools, variables, git, temp);
        let begun = (folders, folder);
        let since = Instant::now();
        let setup = match self.prepare_copy(begun, repo, &place, stop.clone()).await? {
            Cut::Done(run) => run.map(|run| (run, since.elapsed())),
            Cut::Stopped => return Ok(Cut::Stopped),
        };
        if setup.as_ref().is_some_and(|(run, _)| !run.has_passed()) {
            return Ok(Cut::Done(Ran { setup, tests: None }));
        }
        let limit = Duration::from_secs(u64::from(config.of_loop.minutes) * 60);
        let since = Instant::now();
        let run = self.runner.run_test(&place, command, limit, stop).await;
        let end = run.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        let run = ended(command, end, "the tests were")?;
        Ok(run.map(|run| Ran {
            setup,
            tests: Some((run, since.elapsed())),
        }))
    }

    fn lost_lock(&self) -> MutexGuard<'_, Option<LostLook>> {
        self.lost.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// See [`make_room`].
    async fn make_room(
        &self,
        folders: &WorkFolders,
        folder: &WorkFolder,
        work: &WorkPlace,
    ) -> Result<(), Failure> {
        // Without it, the copies of its files are a question like all others.
        let settings = self.linked.settings_of(work).await.ok();
        let originals = settings.map(|(_, repo)| repo.path);
        make_room(folders, folder, originals).await
    }

    /// The folder of a work that has one.
    async fn open(&self, work: &WorkPlace) -> Result<(WorkFolders, WorkFolder), Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        Ok((folders, folder))
    }

    /// All that the branch has changed up to this commit, and what that does to the checks.
    async fn look_at(
        &self,
        work: &WorkPlace,
        commit: &Sha,
    ) -> Result<(Vec<FilePair>, Judged), Failure> {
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
        inspect::judged(&folders, &folder, &main, &commit, &commands.join("\n")).await
    }
}

#[async_trait]
impl Folders for GitFolders {
    async fn make(&self, work: &WorkPlace) -> Result<Start, Failure> {
        let folders = self.linked.newest(&work.repo).await?;
        let main = main_of(&folders).await?;
        match folders.create(&work.branch, &main).await {
            Ok(created) => {
                let newest = folders.newest(&created.folder).await.map_err(failed)?;
                Ok(start(&newest))
            }
            Err(GitError::Taken(Taken::WorkFolder(folder))) => {
                self.make_room(&folders, &folder, work).await?;
                let created = folders.create(&work.branch, &main).await.map_err(failed)?;
                let newest = folders.newest(&created.folder).await.map_err(failed)?;
                Ok(start(&newest))
            }
            Err(error) => Err(failed(error)),
        }
    }

    async fn find(&self, work: &WorkPlace) -> Result<Option<Start>, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        match folders.find(&work.branch).await.map_err(failed)? {
            // One with changes isn't the one that was just made.
            Some(folder) => untouched(&folders, &folder).await,
            None => Ok(None),
        }
    }

    async fn make_part(
        &self,
        work: &WorkPlace,
        whole: &Sha,
        files: &[String],
    ) -> Result<PartStart, Failure> {
        let folders = self.linked.newest(&work.repo).await?;
        let main = main_of(&folders).await?;
        let part = PartOfChange {
            whole: &commit_of(whole)?,
            files: &paths_of(files),
        };
        let made = match folders.create_part(&work.branch, &main, &part).await {
            Err(GitError::Taken(Taken::WorkFolder(folder))) => {
                self.make_room(&folders, &folder, work).await?;
                folders.create_part(&work.branch, &main, &part).await
            }
            made => made,
        };
        part_start(&folders, made.map_err(failed)?).await
    }

    async fn find_part(
        &self,
        work: &WorkPlace,
        whole: &Sha,
        files: &[String],
    ) -> Result<Option<PartStart>, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let Some(folder) = folders.find(&work.branch).await.map_err(failed)? else {
            return Ok(None);
        };
        let part = PartOfChange {
            whole: &commit_of(whole)?,
            files: &paths_of(files),
        };
        let found = folders.untouched_part(&folder, &part).await;
        match found.map_err(failed)? {
            Some(part) => part_start(&folders, part).await.map(Some),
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

    async fn given_back(&self, work: &WorkPlace, since: &Sha) -> Result<GivenBack, Failure> {
        let (folders, folder) = self.open(work).await?;
        let path = clean(&folder.path().to_string_lossy());
        if look_at_programs(folder.path(), quiet::has_visitor).await? {
            return Err(question(format!(
                "A terminal or another program is still open in the work folder {path}"
            )));
        }
        // The commit would refuse a rewritten branch too, but only after the tests.
        let commit = folders.check_since(&folder, &commit_of(since)?).await;
        let commit = tree_of(&commit.map_err(failed)?);
        let files = self.tree_without_login(work, (&folders, &folder)).await?;
        Ok(GivenBack { files, commit })
    }

    async fn agent_place(&self, work: &WorkPlace) -> Result<AgentPlace, Failure> {
        let (folders, folder) = self.open(work).await?;
        let git = folders.prepare_unattended(&folder).await.map_err(failed)?;
        // Only now: Git can take minutes, and the user may take something out meanwhile.
        let (_, repo) = self.linked.settings_of(work).await?;
        let tools = self.tools_for(&repo).await?;
        let variables = variables(&folders, &folder, &repo).await?;
        let temp = self.temps.create().await?;
        Ok(AgentPlace {
            network: repo.network,
            tools,
            variables,
            ..AgentPlace::new(&git, temp)
        })
    }

    async fn reading_place(&self, work: &WorkPlace) -> Result<AgentPlace, Failure> {
        self.copy_for_reader(work, None).await
    }

    async fn review_place(&self, work: &WorkPlace, commit: &Sha) -> Result<AgentPlace, Failure> {
        self.copy_for_reader(work, Some(commit)).await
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

    async fn leave_place(&self, place: &AgentPlace) {
        // Only what lies among the temporary folders is deleted: a copy, but never the
        // work folder.
        for folder in [&place.temp, &place.git, &place.folder] {
            self.temps.delete(folder).await;
        }
    }

    async fn clean_up(&self) {
        self.clean_up_at(Timestamp::now()).await;
    }

    async fn prepare(
        &self,
        work: &WorkPlace,
        known_secrets: &[String],
        stop: CancellationToken,
    ) -> Result<Readied, Failure> {
        self.prepare_folder(work, known_secrets, stop).await
    }

    async fn told_of_lost(&self, work: &WorkPlace) -> Result<(), Failure> {
        let (folders, folder) = self.open(work).await?;
        folders.told_of_lost(&folder).await.map_err(failed)
    }

    async fn test(
        &self,
        work: &WorkPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Tested>, Failure> {
        let (_, repo) = self.linked.settings_of(work).await?;
        if repo.test.is_none() {
            let tree = self.tree(work).await?;
            return Ok(Cut::Done(Tested { tree, run: None }));
        }
        // A missing one is said before the copy, which can take minutes.
        self.tools_for(&repo).await?;
        let temps = self.temps.several().await?;
        let tested = self.test_copy(work, &temps, stop).await;
        self.temps.delete_all(&temps).await;
        tested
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

    async fn commit(
        &self,
        work: &WorkPlace,
        since: &Sha,
        files: &Tree,
        message: &str,
        agreed: &[AgreedLoss],
    ) -> Result<LoopCommit, Failure> {
        self.check_message(work, message).await?;
        let (folders, folder) = self.open(work).await?;
        // Only the files that were searched may get into the commit.
        if self.tree_without_login(work, (&folders, &folder)).await? != *files {
            return Err(failed(Refused::NotTested.into()));
        }
        let since = commit_of(since)?;
        let tested = crate::git::Tree::parse(&files.0);
        let mut allowed = AgreedFiles {
            tested: Some(tested.ok_or_else(|| question("Nobody knows which files were tested"))?),
            ..AgreedFiles::default()
        };
        let half = folders.half_merge(&folder).await.map_err(failed)?;
        let made = |committed: Committed| LoopCommit::Made(committed.commit.as_ref().map(sha));
        let Some(half) = half else {
            let commit = folders.commit_all(&folder, &since, message, &allowed);
            return commit.await.map(made).map_err(failed);
        };
        let lacks = |missing: &[MissingChange]| LoopCommit::Lacks {
            files: lost::files(missing),
            main: sha(&half.main),
        };
        let mut left_out = Vec::new();
        let mut committed = (folders.finish_merge(&folder, &since, &half.main, &allowed)).await;
        if let Err(GitError::Refused(Refused::Dropped(missing))) = committed {
            let (known, new) = lost::by_yes(missing, agreed);
            if !new.is_empty() {
                return Ok(lacks(&new));
            }
            // It looks once more, so nothing that changes meanwhile gets in.
            left_out = lost::left_out(&known);
            allowed.missing = known;
            committed = (folders.finish_merge(&folder, &since, &half.main, &allowed)).await;
        }
        match committed {
            Ok(committed) => Ok(match committed.commit.as_ref().map(sha) {
                Some(commit) if !left_out.is_empty() => {
                    LoopCommit::MadeWithout { commit, left_out }
                }
                commit => LoopCommit::Made(commit),
            }),
            Err(GitError::Refused(Refused::Dropped(missing))) => Ok(lacks(&missing)),
            Err(error) => Err(failed(error)),
        }
    }

    async fn lost(&self, work: &WorkPlace, agreed: &[AgreedLoss]) -> Result<LostInMerge, Failure> {
        let (folders, folder) = self.open(work).await?;
        let known = self.lost_lock().clone();
        let look = folders.lost_in_merge(&folder, known).await;
        let Some(look) = look.map_err(failed)? else {
            return Ok(LostInMerge::default());
        };
        // That tells how busy the computer was, and nothing about the files.
        let is_whole = look.missing.iter().all(|one| one.what != Missing::TooLong);
        *self.lost_lock() = is_whole.then(|| look.clone());
        let (agreed, new) = lost::by_yes(look.missing, agreed);
        Ok(LostInMerge {
            main: Some(sha(&look.half.main)),
            changes: lost::changes(&new),
            agreed: lost::files(&agreed),
        })
    }

    async fn inspect(&self, work: &WorkPlace, commit: &Sha) -> Result<Vec<WeakChange>, Failure> {
        let (_, judged) = self.look_at(work, commit).await?;
        Ok(judged.changes())
    }

    async fn judge_tidy_up(&self, work: &WorkPlace, commit: &Sha) -> Result<TidyChange, Failure> {
        let (changes, judged) = self.look_at(work, commit).await?;
        inspect::beside(move || judge(&changes, &judged)).await
    }

    async fn push(&self, work: &WorkPlace, commit: &Sha) -> Result<(), Failure> {
        let (folders, folder) = self.open(work).await?;
        let commit = commit_of(commit)?;
        self.check_commits(work, (&folders, &folder), &commit)
            .await?;
        let pushed = folders.push(&folder, &commit, &[], &[]).await;
        pushed.map_err(failed)
    }

    async fn remote(&self, work: &WorkPlace) -> Result<Option<Sha>, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let store = folders.store();
        store.fetch().await.map_err(failed)?;
        let tip = store.tip(&work.branch).await.map_err(failed)?;
        Ok(tip.as_ref().map(sha))
    }

    async fn merge_main(&self, work: &WorkPlace, since: &Sha) -> Result<Merged, Failure> {
        let folders = self.linked.newest(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        let (since, main) = (commit_of(since)?, main_of(&folders).await?);
        let merged = folders.merge_main(&folder, &since, &main).await;
        Ok(match merged.map_err(failed)? {
            MainMerged::Nothing => Merged::Nothing,
            MainMerged::Done(done) => Merged::Done {
                commit: done.commit.as_ref().map_or_else(|| sha(&since), sha),
                tree: tree_of(&done.tree),
            },
            MainMerged::Conflict { files, tree, .. } => Merged::Conflict {
                files: names_in(&files),
                tree: tree_of(&tree),
            },
        })
    }

    async fn leave_merge(&self, work: &WorkPlace, head: Option<&Sha>) -> Result<(), Failure> {
        let (folders, folder) = self.open(work).await?;
        let Some(half) = folders.half_merge(&folder).await.map_err(failed)? else {
            return Ok(());
        };
        let is_other = |commit: &Commit| head.is_some_and(|head| sha(commit) != *head);
        let other =
            || question("The branch has other commits than before the merge of the main branch");
        if is_other(&half.ours) {
            return Err(other());
        }
        match folders.undo_merge(&folder).await.map_err(failed)? {
            // Somebody has rewritten the commit from before meanwhile.
            Some(undone) if is_other(&undone.to) => Err(other()),
            _ => Ok(()),
        }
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

/// The folders with programs that the user has named. Without one of them the tests could
/// only fail, and an agent would try to repair that in the code.
pub(super) async fn tools_of(
    repo: &RepoConfig,
    home: Option<PathBuf>,
) -> Result<Vec<PathBuf>, Failure> {
    let tools = repo.tools.clone();
    let find = move || {
        let found = tools
            .iter()
            .map(|folder| find_tool(folder, home.as_deref()));
        found.collect::<Result<Vec<_>, _>>()
    };
    let looked = on_disk(find);
    let looked = looked.await.map_err(|why| Failure {
        why: without_stop(&why),
        again: true,
    })?;
    looked.map_err(|why| Failure { why, again: true })
}

/// Where the folder really is. The settings can't know that for sure: it may have become a
/// link since.
fn find_tool(folder: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    let name = clean(&folder.to_string_lossy());
    let real = folder.canonicalize().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => format!(
            "The folder {name} is missing. Install its programs again, or correct \"tools\" in \
             your settings"
        ),
        kind => format!("The folder {name} can't be read: {kind}"),
    })?;
    if !real.is_dir() {
        return Err(format!(
            "{name} is no folder. Correct \"tools\" in your settings"
        ));
    }
    if real != folder && !is_link_above_home(folder, &real, home) {
        let real = clean(&real.to_string_lossy());
        return Err(format!(
            "{name} is a link to {real}. Write that folder under \"tools\" in your settings"
        ));
    }
    if home.is_some_and(|home| holds_logins(&real, home)) {
        return Err(format!("{name} {}", without_stop(HOLDS_LOGINS)));
    }
    Ok(real)
}

/// Whether only the home folder or one above it is a link. The system or its owner has made
/// that one, and all paths of the user lead through it.
fn is_link_above_home(folder: &Path, real: &Path, home: Option<&Path>) -> bool {
    let mut above = home.into_iter().flat_map(Path::ancestors);
    above.any(|above| {
        let below = folder.strip_prefix(above).ok();
        let real_above = above.canonicalize().ok();
        real_above
            .zip(below)
            .is_some_and(|(above, below)| above.join(below) == real)
    })
}

async fn folder_of(folders: &WorkFolders, work: &WorkPlace) -> Result<WorkFolder, Failure> {
    folder_on(folders, &work.branch).await
}

async fn folder_on(folders: &WorkFolders, branch: &str) -> Result<WorkFolder, Failure> {
    let folder = folders.find(branch).await.map_err(failed)?;
    folder.ok_or_else(|| question("The work folder is gone. It was moved or deleted"))
}

async fn is_folder_quiet(folder: &WorkFolder) -> Result<bool, Failure> {
    look_at_programs(folder.path(), quiet::is_quiet).await
}

async fn look_at_programs(
    folder: &Path,
    look: fn(&Path) -> io::Result<bool>,
) -> Result<bool, Failure> {
    let path = folder.to_path_buf();
    let looked = on_disk(move || look(&path)).await;
    let looked = looked.map_err(|why| Failure {
        why: without_stop(&why),
        again: true,
    })?;
    looked.map_err(|error| Failure {
        why: format!("The programs that run here can't be listed: {error}"),
        again: true,
    })
}

/// Moves the folder of a work that was dropped to the trash, where it stays for two weeks.
/// It can be of an old main branch. Only one that nobody has changed: the rest is a
/// question, also files that Git ignores, since they can be all that the user has of them. What
/// a setup has installed and unchanged copies of the user's files are not.
async fn make_room(
    folders: &WorkFolders,
    folder: &WorkFolder,
    originals: Option<PathBuf>,
) -> Result<(), Failure> {
    let path = folder.path().display();
    let move_it = |what| {
        format!(
            "There are {what} from earlier in the work folder {path}. Move it elsewhere, then go on"
        )
    };
    if !is_folder_quiet(folder).await? {
        return Err(Failure {
            why: format!("A program from earlier still runs in the work folder {path}"),
            again: true,
        });
    }
    if look_at_programs(folder.path(), quiet::has_visitor).await? {
        return Err(question(format!(
            "A terminal or another program is still open in the work folder {path}. Close it, \
             then go on"
        )));
    }
    // Commits of an agent that nobody has taken over yet are changes too.
    folders.import(folder).await.map_err(failed)?;
    if untouched(folders, folder).await?.is_none() {
        return Err(question(move_it("changes")));
    }
    let agreed = Agreed {
        originals,
        ..Agreed::default()
    };
    match folders.remove(folder, &agreed, None).await {
        Ok(_) => Ok(()),
        Err(Kept::Busy(busy)) => Err(failed(busy.into())),
        Err(Kept::Unknown(error @ GitError::Damaged { .. })) => Err(question(format!(
            "{}. Repair it or move the work folder {path} elsewhere, then go on",
            failed(error).why
        ))),
        Err(Kept::Unknown(error)) => Err(failed(error)),
        Err(Kept::Ignored(_)) => Err(question(move_it("files that Git ignores"))),
        Err(_) => Err(question(move_it("changes"))),
    }
}

/// The newest commit of the main branch at the last fetch.
async fn main_of(folders: &WorkFolders) -> Result<Commit, Failure> {
    let name = &folders.store().repo().default_branch;
    let tip = folders.store().tip(name).await.map_err(failed)?;
    tip.ok_or_else(|| Failure {
        why: format!("The repo has no branch {} any more", clean(name)),
        again: true,
    })
}

/// The folder as if it was new, unless somebody has changed something in it. Files that
/// Git ignores don't count.
async fn untouched(folders: &WorkFolders, folder: &WorkFolder) -> Result<Option<Start>, Failure> {
    let main = main_of(folders).await?;
    let state = folders.state(folder, Some(&main)).await.map_err(failed)?;
    let is_new = state.head == Head::Branch(folder.branch().into())
        && state.doing.is_none()
        && state.changed == 0
        && state.untracked == 0
        && state.repos.is_empty()
        && state.unseen.is_empty()
        && state.ahead == Some(0);
    if !is_new {
        return Ok(None);
    }
    let newest = folders.newest(folder).await.map_err(failed)?;
    Ok(Some(start(&newest)))
}

fn start(newest: &crate::git::Newest) -> Start {
    Start {
        base: sha(&newest.commit),
        tree: tree_of(&newest.tree),
    }
}

async fn part_start(folders: &WorkFolders, part: PartFolder) -> Result<PartStart, Failure> {
    let newest = folders.newest(&part.created.folder).await;
    Ok(PartStart {
        start: start(&newest.map_err(failed)?),
        conflicts: names_in(&part.conflicts),
        missing: names_in(&part.missing),
        held_up: names_in(&part.held_up),
    })
}

fn paths_of(files: &[String]) -> Vec<PathBuf> {
    files.iter().map(PathBuf::from).collect()
}

/// They come from the repo, so they are made safe for the terminal.
fn names_in(files: &[PathBuf]) -> Vec<String> {
    let names = files.iter().map(|file| clean(&file.to_string_lossy()));
    names.collect()
}

fn sha(commit: &Commit) -> Sha {
    Sha(commit.to_string())
}

fn tree_of(tree: &crate::git::Tree) -> Tree {
    Tree(tree.to_string())
}

fn commit_of(sha: &Sha) -> Result<Commit, Failure> {
    Commit::parse(&sha.0).ok_or_else(|| question("Nobody knows which commit it is about"))
}

fn without_stop(text: &str) -> String {
    text.trim_end_matches('.').into()
}

#[cfg(test)]
pub(in crate::engine::hosting) mod tests;
