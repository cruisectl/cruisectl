//! Pushes the branch of a story, and nothing else.

use std::collections::HashSet;
use std::sync::Arc;

use super::blobs::one_line;
use super::commit::refuse;
use super::compare::parted;
use super::deadline::Deadline;
use super::error::GitError;
use super::filters::check_filters;
use super::lock::Lock;
use super::lost::{LostCommit, lines, lost_commits};
use super::markers::{ExampleMarks, marked};
use super::memory::tips;
use super::program::failure;
use super::refused::Refused;
use super::repo::Commit;
use super::run::Output;
use super::stand_in::StandIn;
use super::state::{check_idle, leads_to, own_tip};
use super::to_send::BEHIND;
use super::tree::tree_of;
use super::work_folder::{WorkFolder, WorkFolders, is_shared};

/// A branch that the remote has deleted, with those of its commits that the
/// story has. It can also be the branch of the story itself, which may only be
/// set back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppedBranch {
    pub name: String,
    pub commits: Vec<LostCommit>,
}

impl WorkFolders {
    /// Sends `commit` to the branch of the same name at the linked address.
    /// `commit` is the one that was looked at before, and it has to be the
    /// newest one of the branch. Never with force: if the remote has other
    /// commits, it is [`GitError::Rejected`]. Commits of an agent have to be
    /// imported first. While a merge of main is open, it is
    /// [`Refused::MergeWaits`], also if someone else has ended it and nobody has
    /// looked at the files yet. If the commit has marks of a conflict that main
    /// doesn't have, it is [`Refused::Markers`], apart from the `examples` that
    /// the user has agreed to. If any commit that is new there has a copy of a file
    /// that Git ignores, it is [`Refused::Given`].
    ///
    /// If the remote has rewritten another branch that this one is based on, it
    /// is [`GitError::Removed`]: the push would bring the old commits back. If it
    /// has deleted that branch, or dropped commits from the one of the story, it
    /// is [`GitError::Deleted`], and the push needs `agreed` with the IDs of all
    /// commits in there. If there are others by now, all are returned again.
    pub async fn push(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
        agreed: &[Commit],
        examples: &[ExampleMarks],
    ) -> Result<(), GitError> {
        let branch = folder.branch.as_str();
        if is_shared(self.store.repo(), branch) {
            return Err(GitError::Protected(branch.to_string()));
        }
        let lock = self.lock(branch).await?;
        let mut deadline = Deadline::new(folder, self.store.git.times.story);
        deadline.limit(self.look_after(folder)).await?;
        let own = deadline.limit(self.check_tip(folder, commit)).await?;
        // Commits of others that came by hand are not new.
        deadline.outside(self.store.fetch()).await?;
        let checked = self.check_history(&own, folder, commit, agreed, examples);
        deadline.limit(checked).await?;
        let remote = self.store.ask_remote(branch).await?;
        let default = remote.default_branch.ok_or(GitError::NoDefaultBranch)?;
        if default == branch {
            return Err(GitError::Protected(branch.to_string()));
        }
        if remote.tip.as_ref() == Some(commit) {
            return Ok(());
        }
        // Without the limit: cut off here, there would be a note but no push.
        let is_new = own.note_sent(commit).await?;
        let sent = self.send(folder, commit, &lock).await;
        self.settle(&own, folder, (commit, is_new), sent).await
    }

    /// Fails if [`WorkFolders::push`] would refuse to send this commit, for all that is known
    /// since the last fetch. So nobody has to say yes to it first.
    ///
    /// `unclear` are the commits of earlier pushes of this branch whose answers were lost. The
    /// remote could have had them and deleted them, but most likely they never arrived. The
    /// push needs the returned commits as `agreed`, and the user has to know of them.
    pub async fn check_before_push(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
        unclear: &[Commit],
    ) -> Result<Vec<Commit>, GitError> {
        let deadline = Deadline::new(folder, self.store.git.times.story);
        let own = deadline.limit(self.check_tip(folder, commit)).await?;
        let checked = self.check_history(&own, folder, commit, &[], &[]);
        let dropped = match deadline.limit(checked).await {
            Err(GitError::Deleted(dropped)) if !unclear.is_empty() => dropped,
            checked => return checked.map(|()| Vec::new()),
        };
        let never_seen = self.never_seen(&own, &dropped, unclear);
        let agreed = deadline.limit(never_seen).await?;
        // If there are more than these, it fails with all of them.
        let checked = self.check_history(&own, folder, commit, &agreed, &[]);
        deadline.limit(checked).await?;
        Ok(agreed)
    }

    /// Those of the `dropped` commits that are in an `unclear` push and that no fetch has ever
    /// found at the remote. What was seen there was surely deleted, such as all of other branches.
    async fn never_seen(
        &self,
        own: &StandIn<'_>,
        dropped: &[DroppedBranch],
        unclear: &[Commit],
    ) -> Result<Vec<Commit>, GitError> {
        let known = self.store.without_known().await?;
        let sent = up_to(own, &lines(unclear), &known).await?;
        let seen = tips(&self.store.removed().await?);
        let seen = up_to(own, &seen, &known).await?;
        let commits = dropped.iter().flat_map(|one| &one.commits);
        let ids = commits.map(|commit| commit.id.clone());
        Ok(ids
            .filter(|id| sent.contains(id) && !seen.contains(id))
            .collect())
    }

    /// Whether the remote had this commit on the branch of the story at the last fetch.
    pub async fn has_got(&self, folder: &WorkFolder, commit: &Commit) -> Result<bool, GitError> {
        let Some(tip) = self.store.tip(&folder.branch).await? else {
            return Ok(false);
        };
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        leads_to(&own, commit, &tip).await
    }

    /// After a push that failed: whether the remote may have the commit all the same, since
    /// nobody could ask it any more.
    pub async fn may_have_got(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
    ) -> Result<bool, GitError> {
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        Ok(own.sent().await?.contains(commit))
    }

    /// Fails unless this is the newest commit of the story, and no merge waits.
    pub(super) async fn check_tip(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
    ) -> Result<StandIn<'_>, GitError> {
        check_idle(&folder.data()).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        if self.waiting(&own, folder).await?.is_some() {
            return Err(Refused::MergeWaits.into());
        }
        if own_tip(&own, &folder.branch).await?.as_ref() == Some(commit) {
            return Ok(own);
        }
        Err(GitError::BranchMoved)
    }

    async fn check_history(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        commit: &Commit,
        agreed: &[Commit],
        examples: &[ExampleMarks],
    ) -> Result<(), GitError> {
        // Before any question: the remote wouldn't take it anyway.
        if let Some(theirs) = self.store.tip(&folder.branch).await? {
            own.forget_arrived(&theirs).await?;
            if !leads_to(own, &theirs, commit).await? {
                return Err(GitError::Rejected(BEHIND.to_string()));
            }
        }
        self.refuse_copies_up_to(own, folder, commit).await?;
        self.check_marks(own, commit, examples).await?;
        let known = self.store.without_known().await?;
        self.check_removed(own, folder, commit, &known, agreed)
            .await?;
        check_filters(own, commit, &known).await
    }

    /// Fails if the commit has marks of a conflict that main doesn't have. The
    /// user or an agent can have committed them without us.
    async fn check_marks(
        &self,
        own: &StandIn<'_>,
        commit: &Commit,
        examples: &[ExampleMarks],
    ) -> Result<(), GitError> {
        let main = self.store.tip(&self.store.repo().default_branch).await?;
        let olds = match &main {
            Some(main) => {
                let start = parted(own, main, commit).await?;
                let olds = start.iter().chain([main]);
                olds.map(Commit::to_string).collect()
            }
            // Then nothing is known, and an empty tree has nothing.
            None => vec![one_line(
                &own.ask(&own.call(["mktree"]).input(own.list(b"")?)).await?,
            )],
        };
        let olds: Vec<&str> = olds.iter().map(String::as_str).collect();
        let files = tree_of(own, commit).await?;
        refuse(
            marked(own, &olds, &files, &[], examples).await?,
            Refused::Markers,
        )
    }

    /// Finds out whether the commit has arrived, whatever Git said, and drops the
    /// note about it. If nobody can tell, or if the remote has deleted the branch
    /// already, the note stays, and the next push asks. An older note than this
    /// push stays too: it is about another one.
    async fn settle(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        (commit, is_new): (&Commit, bool),
        sent: Result<(), GitError>,
    ) -> Result<(), GitError> {
        let is_rejected = matches!(sent, Err(GitError::Rejected(_)));
        if !is_rejected {
            match self.has_arrived(own, folder, commit).await {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!("could not find out what the remote has: {error}");
                    return sent;
                }
            }
        }
        if sent.is_err() && is_new {
            let dropped = own.forget_sent(commit).await;
            // It is asked once more then.
            if let Err(error) = dropped {
                tracing::warn!("could not drop the note about a push: {error}");
            }
        }
        sent
    }

    async fn has_arrived(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        commit: &Commit,
    ) -> Result<bool, GitError> {
        self.store.fetch().await?;
        let Some(tip) = self.store.tip(&folder.branch).await? else {
            return Ok(false);
        };
        own.forget_arrived(&tip).await?;
        leads_to(own, commit, &tip).await
    }

    async fn send(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
        lock: &Arc<Lock>,
    ) -> Result<(), GitError> {
        // The commit, not the name of the branch: that can move meanwhile.
        let target = format!("{commit}:refs/heads/{}", folder.branch);
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let words = [
            "push",
            "--porcelain",
            "--no-verify",
            "--no-signed",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "--receive-pack=git-receive-pack",
            "--",
            self.store.repo().address.as_str(),
            &target,
        ];
        let call = own.adopt(self.store.call_remote(words).await?).keep(lock);
        let answer = own.answer(&call.within(self.store.git.times.upload)).await;
        let answer = answer.map_err(|error| match error {
            GitError::TimedOut => GitError::PushCut(folder.branch.clone()),
            error => error,
        })?;
        outcome(&answer, &target)
    }

    /// Fails if the push would bring back what the remote has removed.
    async fn check_removed(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        commit: &Commit,
        known: &str,
        agreed: &[Commit],
    ) -> Result<(), GitError> {
        let store = &self.store;
        let back = store.brought_back(own, commit, &folder.branch, known);
        let back = back.await?;
        if back.rewritten > 0 {
            return Err(GitError::Removed {
                count: back.rewritten,
                branch: folder.branch.clone(),
                base: store.repo().default_branch.clone(),
            });
        }
        let mut ids = back.deleted.iter().flat_map(|(_, commits)| commits);
        if ids.all(|id| agreed.contains(id)) {
            return Ok(());
        }
        let mut branches = Vec::new();
        for (name, ids) in back.deleted {
            let commits = lost_commits(own, &["--no-walk"], &lines(&ids), None).await?;
            branches.push(DroppedBranch { name, commits });
        }
        Err(GitError::Deleted(branches))
    }
}

/// These commits and all before them that the remote lacks.
async fn up_to(own: &StandIn<'_>, commits: &str, known: &str) -> Result<HashSet<Commit>, GitError> {
    if commits.is_empty() {
        return Ok(HashSet::new());
    }
    let call = own.call(["rev-list", "--ignore-missing", "--stdin"]).long();
    let list = own.list(format!("{commits}{known}").as_bytes())?;
    let answer = own.ask(&call.input(list)).await?;
    let ids = String::from_utf8_lossy(&answer);
    Ok(ids.lines().filter_map(Commit::parse).collect())
}

/// Reads lines such as `!<tab>from:to<tab>[rejected] (fetch first)`.
pub(super) fn outcome(answer: &Output, target: &str) -> Result<(), GitError> {
    let text = String::from_utf8_lossy(&answer.text);
    let mut lines = text.lines().map(|line| line.splitn(3, '\t'));
    let line = lines.find_map(|mut parts| {
        let (sign, names, note) = (parts.next()?, parts.next()?, parts.next()?);
        (names == target).then(|| (sign.to_string(), note.to_string()))
    });
    match line {
        Some((sign, _)) if answer.code == Some(0) && sign != "!" => Ok(()),
        // With `[remote failure]`, the remote has not said what it did.
        Some((sign, note)) if sign == "!" && !note.starts_with("[remote failure]") => {
            let note: String = note.chars().filter(|c| !c.is_control()).collect();
            Err(GitError::Rejected(note))
        }
        _ => Err(failure(answer)),
    }
}
