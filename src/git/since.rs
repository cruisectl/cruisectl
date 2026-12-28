//! The commits that were made while a merge of main waited.

use std::fmt::Display;

use super::error::GitError;
use super::half_merge::HalfMerge;
use super::repo::Commit;
use super::stand_in::StandIn;

/// Where the remote's branches were at the last fetch or push in the work folder itself, which
/// may be the user's own.
const REMOTES: &str = "refs/remotes";

/// What was made since a merge began.
pub(super) struct Since {
    /// Lines for Git: all that undos have kept, without what was there before and what main has.
    list: String,
    /// The remote has these, or may have them.
    sent: String,
}

impl Since {
    /// `to` is where an undo goes.
    pub(super) async fn of(
        own: &StandIn<'_>,
        half: &HalfMerge,
        to: &Commit,
    ) -> Result<Self, GitError> {
        let call = own.call([
            "for-each-ref",
            "--format=%(objectname) %(refname:lstrip=3)",
            REMOTES,
        ]);
        let seen = own.ask(&call).await?;
        let seen = String::from_utf8_lossy(&seen);
        let seen: Vec<_> = seen
            .lines()
            .filter_map(|line| line.split_once(' '))
            .collect();
        // The user can have merged a newer main than we did.
        let mains = seen
            .iter()
            .filter(|(_, branch)| *branch == own.default_branch());
        let mains = without(mains.map(|(commit, _)| commit)) + &without(own.newest_main().await?);
        // The branch was there when they were kept.
        let kept = half.kept.iter().map(|commit| format!("{commit}^1\n"));
        let list = kept.collect::<String>() + &without([to, &half.main]) + &mains;
        let sent = without(own.sent().await?) + &without(seen.iter().map(|(commit, _)| commit));
        Ok(Self {
            list,
            sent: own.without_known().await? + &sent,
        })
    }

    /// How many there are up to `tip`, also those that an undo has taken from the branch already.
    pub(super) async fn count(&self, own: &StandIn<'_>, tip: &Commit) -> Result<usize, GitError> {
        count(own, &format!("{tip}\n{}", self.list)).await
    }

    /// Whether the remote has any of them, or may have it from a push that nobody knows the end
    /// of.
    pub(super) async fn is_sent(&self, own: &StandIn<'_>, tip: &Commit) -> Result<bool, GitError> {
        let only_here = format!("{tip}\n{}{}", self.list, self.sent);
        Ok(self.count(own, tip).await? != count(own, &only_here).await?)
    }
}

/// Lines for Git that leave these out, with all that came before them.
fn without(commits: impl IntoIterator<Item = impl Display>) -> String {
    let commits = commits.into_iter();
    commits.map(|commit| format!("^{commit}\n")).collect()
}

async fn count(own: &StandIn<'_>, list: &str) -> Result<usize, GitError> {
    let call = own.call(["rev-list", "--count", "--stdin"]).long();
    let count = own.ask(&call.input(own.list(list.as_bytes())?)).await?;
    let count = String::from_utf8_lossy(&count);
    count
        .trim()
        .parse()
        .map_err(|_| GitError::Failed("rev-list gave no number".into()))
}
