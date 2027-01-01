//! The commits that were made while a merge of main waited.

use std::fmt::Display;

use super::error::GitError;
use super::half_merge::HalfMerge;
use super::repo::Commit;
use super::stand_in::StandIn;

/// Where the remote's branches were at the last fetch or push in the work folder itself, which
/// may be the user's own.
const REMOTES: &str = "refs/remotes";

/// How many commits were made since a merge began, also those that an undo has taken from the
/// branch already.
pub(super) struct Since {
    /// The remote has these, or may have them.
    sent: usize,
    /// Nobody but us has these.
    only_here: usize,
}

impl Since {
    /// `to` is where an undo goes, and `tip` is where the branch is now.
    pub(super) async fn of(
        own: &StandIn<'_>,
        half: &HalfMerge,
        to: &Commit,
        tip: &Commit,
    ) -> Result<Self, GitError> {
        // The branch was there when they were kept.
        let kept = half.kept.iter().map(|commit| format!("{commit}^1\n"));
        let list = format!("{tip}\n") + &kept.collect::<String>() + &without([to, &half.main]);
        let known = known(own).await?;
        // The remote also has what a newer main or a colleague's branch brought in. That says
        // nothing about this branch, only the commits on its own line do. They can be in main
        // by now.
        let line = count(own, &["--first-parent"], &list).await?;
        let line_here = count(own, &["--first-parent"], &format!("{list}{known}")).await?;
        Ok(Self {
            sent: line.saturating_sub(line_here),
            only_here: count(own, &[], &format!("{list}{known}")).await?,
        })
    }

    /// Without what came in from the remote.
    pub(super) fn commits(&self) -> usize {
        self.sent + self.only_here
    }

    /// Whether the remote has any of them, or may have it from a push that nobody knows the end
    /// of.
    pub(super) fn is_sent(&self) -> bool {
        self.sent > 0
    }
}

/// Lines for Git that leave out what the remote has or may have, from all that we know.
async fn known(own: &StandIn<'_>) -> Result<String, GitError> {
    let seen = own.call(["for-each-ref", "--format=^%(objectname)", REMOTES]);
    let seen = own.ask(&seen).await?;
    let seen = String::from_utf8_lossy(&seen);
    Ok(own.without_known().await? + &without(own.sent().await?) + &seen)
}

/// Lines for Git that leave these out, with all that came before them.
fn without(commits: impl IntoIterator<Item = impl Display>) -> String {
    let commits = commits.into_iter();
    commits.map(|commit| format!("^{commit}\n")).collect()
}

async fn count(own: &StandIn<'_>, how: &[&str], list: &str) -> Result<usize, GitError> {
    let words = [&["rev-list", "--count", "--stdin"], how].concat();
    let call = own.words(&words).long();
    let count = own.ask(&call.input(own.list(list.as_bytes())?)).await?;
    let count = String::from_utf8_lossy(&count);
    count
        .trim()
        .parse()
        .map_err(|_| GitError::Failed("rev-list gave no number".into()))
}
