//! A push of the branch of a story after the agent in its terminal has ended. The user sees
//! first what it would send.

use std::sync::Arc;

use super::failure::{failed, question};
use super::live::{Next, given_in, not_on_branch};
use super::{GitFolders, commit_of, folder_of, is_folder_quiet, sha, without_stop};
use crate::clean::{clean, cut_after};
use crate::domain::work::WorkPlace;
use crate::domain::{Sha, ToPush};
use crate::engine::works::{Failure, safe_change};
use crate::git::{GitError, Imported};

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

impl GitFolders {
    pub(super) async fn look_at_push(
        &self,
        work: &WorkPlace,
        say: &SayPushStep,
    ) -> Result<ToPush, Failure> {
        say(PushStep::TakesOver);
        let (folders, folder) = self.open(work).await?;
        if !is_folder_quiet(&folder).await? {
            return Err(question("One of the programs of the agent still runs"));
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

        say(PushStep::SearchesLogins);
        self.check_all_logins(&folders, &folder, &found.commit)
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
        })
    }

    pub(super) async fn push_branch(&self, work: &WorkPlace, commit: &Sha) -> Result<(), Failure> {
        let (folders, folder) = self.open(work).await?;
        let commit = commit_of(commit)?;
        // An agent somewhere else can have got a new login since the look.
        self.check_all_logins(&folders, &folder, &commit).await?;
        let pushed = folders.push(&folder, &commit, &[], &[]).await;
        pushed.map_err(|error| refused(error, &work.branch))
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
