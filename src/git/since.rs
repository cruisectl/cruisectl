//! The commits that were made while a merge of main waited.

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
        let call = own.call(["for-each-ref", "--format=%(objectname) %(refname)", REMOTES]);
        let seen = String::from_utf8_lossy(&own.ask(&call).await?).into_owned();
        let seen: Vec<_> = seen
            .lines()
            .filter_map(|line| line.split_once(' '))
            .collect();
        // The user can have merged a newer main than we did.
        let main = format!("/{}", own.default_branch());
        let is_main = |name: &str| {
            let rest = name
                .strip_prefix(REMOTES)
                .and_then(|name| name.strip_prefix('/'));
            rest.and_then(|name| name.find('/').map(|at| &name[at..])) == Some(&main)
        };
        let mains = seen
            .iter()
            .filter(|(_, name)| is_main(name))
            .map(|(id, _)| *id);
        let mains = mains
            .map(ToString::to_string)
            .chain(own.newest_main().await?);
        let old = [to, &half.main].map(ToString::to_string);
        let without: String = old
            .into_iter()
            .chain(mains)
            .map(|id| format!("^{id}\n"))
            .collect();
        // The branch was there when they were kept.
        let kept: String = half
            .kept
            .iter()
            .map(|commit| format!("{commit}^1\n"))
            .collect();
        let sent = own
            .sent()
            .await?
            .into_iter()
            .map(|commit| commit.to_string());
        let sent = sent.chain(seen.iter().map(|(id, _)| (*id).to_string()));
        let sent: String = sent.map(|id| format!("^{id}\n")).collect();
        Ok(Self {
            list: kept + &without,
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

async fn count(own: &StandIn<'_>, list: &str) -> Result<usize, GitError> {
    let call = own.call(["rev-list", "--count", "--stdin"]).long();
    let count = own.ask(&call.input(own.list(list.as_bytes())?)).await?;
    let count = String::from_utf8_lossy(&count);
    count
        .trim()
        .parse()
        .map_err(|_| GitError::Failed("rev-list gave no number".into()))
}
