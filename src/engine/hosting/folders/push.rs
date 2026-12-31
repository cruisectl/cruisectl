//! A push of the branch of a story after the agent in its terminal has ended. The user sees
//! first what it would send.

use std::sync::Arc;

use super::failure::{failed, question, without_work};
use super::live::{Next, given_in, not_on_branch};
use super::{GitFolders, commit_of, folder_of, quiet, sha, without_stop};
use crate::clean::{clean, cut_after};
use crate::domain::work::WorkPlace;
use crate::domain::{Sha, ToPush};
use crate::engine::works::{Failure, safe_change};
use crate::git::{Commit, GitError, Imported};

const LONGEST_TITLE: usize = 100;

/// What a look at a push does right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushStep {
    TakesOver,
    Fetches,
    SearchesLogins,
    LooksAtChecks,
}

pub type SayPushStep = Arc<dyn Fn(PushStep) + Send + Sync>;

/// Why a push failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotPushed {
    /// GitHub doesn't have the commits.
    Refused(Failure),
    /// Nobody knows whether it has them.
    Unclear(Failure),
}

impl GitFolders {
    pub(super) async fn look_at_push(
        &self,
        work: &WorkPlace,
        unclear: &[Sha],
        say: &SayPushStep,
    ) -> Result<ToPush, Failure> {
        let looked = self.what_to_push(work, unclear, say).await;
        looked.map_err(without_work)
    }

    async fn what_to_push(
        &self,
        work: &WorkPlace,
        unclear: &[Sha],
        say: &SayPushStep,
    ) -> Result<ToPush, Failure> {
        say(PushStep::TakesOver);
        let (folders, folder) = self.open(work).await?;
        if !self.is_folder_quiet(&folder).await? {
            let why = "One of the programs of the agent still runs";
            return Err(question(quiet::with_way_out(why)));
        }
        match folders.import(&folder).await.map_err(failed)? {
            Imported::Nothing | Imported::Commits { .. } => {}
            // Without those of the agent, all of its work would seem to be on GitHub.
            other => {
                let why = not_on_branch(&folders, &folder, other, &work.branch).await;
                return Err(question(without_stop(&why)));
            }
        }

        say(PushStep::Fetches);
        let folders = self.linked.newest(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        let found = folders.to_send(&folder).await;
        let found = found.map_err(|error| refused(error, &work.branch))?;
        let state = folders.state(&folder, None).await.map_err(failed)?;
        let files = state.changed + state.untracked;
        if found.commits.is_empty() {
            return Err(question(nothing_new(&work.branch, files)));
        }
        if let Some(copies) = given_in(&folders, &folder, &found.commit, Next::Push).await {
            return Err(question(format!(
                "Look at the commits of the branch {} first. {}",
                work.branch,
                without_stop(&copies)
            )));
        }

        let unclear = commits_of(unclear)?;
        let checked = folders.check_before_push(&folder, &found.commit, &unclear);
        let again = checked
            .await
            .map_err(|error| refused(error, &work.branch))?;

        say(PushStep::SearchesLogins);
        self.check_all_commits(&folders, &folder, &found.commit)
            .await?;

        say(PushStep::LooksAtChecks);
        let places = (&folders, &folder);
        let (_, judged) = self.judged_in(work, places, &found.commit).await?;
        let titles = found.commits.iter().take(ToPush::MOST_TITLES);
        Ok(ToPush {
            repo: work.repo.clone(),
            branch: work.branch.clone(),
            commit: sha(&found.commit),
            titles: titles
                .map(|commit| cut_after(&clean(&commit.title), LONGEST_TITLE))
                .collect(),
            commits: found.commits.len(),
            files,
            weakened: judged.changes().iter().map(safe_change).collect(),
            folder: folder.path().display().to_string(),
            is_again: !again.is_empty(),
        })
    }

    pub(super) async fn push_branch(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        unclear: &[Sha],
    ) -> Result<(), NotPushed> {
        let sure = |failure| NotPushed::Refused(without_work(failure));
        let (folders, folder) = self.open(work).await.map_err(sure)?;
        let commit = commit_of(commit).map_err(sure)?;
        // An agent somewhere else can have got a new login since the look.
        let checked = self.check_all_commits(&folders, &folder, &commit).await;
        checked.map_err(sure)?;
        let unclear = commits_of(unclear).map_err(sure)?;
        let checked = folders.check_before_push(&folder, &commit, &unclear).await;
        let again = checked.map_err(|error| sure(refused(error, &work.branch)))?;
        let Err(error) = folders.push(&folder, &commit, &again, &[]).await else {
            return Ok(());
        };
        // If nobody can tell, that is no sure no.
        let may_have_got = folders.may_have_got(&folder, &commit).await.unwrap_or(true);
        let is_unclear = may_have_arrived(&error, may_have_got);
        let failure = without_work(refused(error, &work.branch));
        Err(if is_unclear {
            NotPushed::Unclear(failure)
        } else {
            NotPushed::Refused(failure)
        })
    }

    /// As of the last fetch.
    pub(super) async fn has_got(&self, work: &WorkPlace, commit: &Sha) -> Result<bool, Failure> {
        let (folders, folder) = self.open(work).await?;
        let got = folders.has_got(&folder, &commit_of(commit)?).await;
        got.map_err(failed)
    }
}

fn commits_of(commits: &[Sha]) -> Result<Vec<Commit>, Failure> {
    commits.iter().map(commit_of).collect()
}

/// `may_have_got` is what Git knows after it has asked the remote.
pub(super) fn may_have_arrived(error: &GitError, may_have_got: bool) -> bool {
    match error {
        GitError::Rejected(_) => false,
        // It can still arrive after that.
        GitError::PushCut(_) => true,
        _ => may_have_got,
    }
}

/// The other texts are for a work, with which the user can go on afterwards.
pub(super) fn refused(error: GitError, branch: &str) -> Failure {
    if matches!(&error, GitError::Rejected(note) if note.contains("non-fast-forward")) {
        return question(format!(
            "GitHub has commits on the branch {branch} that yours lacks. Merge them into yours \
             first, then push again"
        ));
    }
    if matches!(error, GitError::PushCut(_)) {
        return question("Sending the commits took more than 10 minutes, so it was stopped");
    }
    let mut failure = failed(error);
    if let Some(why) = failure.why.strip_suffix(", then go on") {
        failure.why = why.into();
    }
    failure
}

fn nothing_new(branch: &str, files: usize) -> String {
    let nothing = format!(
        "GitHub has all commits of the branch {branch} already, so there is nothing to push"
    );
    match files {
        0 => nothing,
        1 => format!("{nothing}. In the work folder, 1 file has changes that are in no commit"),
        _ => format!(
            "{nothing}. In the work folder, {files} files have changes that are in no commit"
        ),
    }
}
