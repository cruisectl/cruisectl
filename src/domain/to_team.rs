//! What the user reads before a pull request goes to the team, beside its state on GitHub.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::quote::without_quotes;
use super::work::FindingId;

/// As the user saw it when they decided.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToTeam {
    pub owners: Owners,
    /// `None` if no agent works on it.
    pub work: Option<AboutWork>,
}

/// Whom GitHub asks for a review by itself as soon as it's no draft any more.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owners {
    /// As the file names them: `@lena`, `@shop/pay` or an address.
    pub names: Vec<String>,
    /// Why there may be others.
    pub unread: Option<String>,
}

/// What an agent and the user have left as it is, and nobody can read on GitHub yet.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutWork {
    /// The weakened checks that the user has accepted.
    pub accepted: Vec<Left>,
    /// Comments and findings that nobody has to do anything about.
    pub rejected: Vec<Left>,
    /// What our reviewer has found and nobody has fixed or rejected.
    pub findings: Vec<(FindingId, String)>,
    /// What could not be read, such as `the weakened checks`.
    pub unread: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub what: String,
    pub reason: String,
}

/// Its texts must not get into a log.
impl fmt::Debug for ToTeam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToTeam").finish_non_exhaustive()
    }
}

impl ToTeam {
    /// Each is a line of its own, and none of a text from outside.
    pub fn lines(&self) -> Vec<String> {
        let work = self.work.iter().flat_map(AboutWork::lines);
        self.owners.lines().into_iter().chain(work).collect()
    }
}

impl Owners {
    fn lines(&self) -> Vec<String> {
        let names: Vec<_> = self.names.iter().map(|name| whole(name)).collect();
        let is_known = !names.is_empty();
        let names = names.join(", ");
        let named = is_known.then(|| format!("GitHub also asks the owners of the code: {names}."));
        let unread = self.unread.as_ref().map(|why| {
            let what = if is_known {
                "There may be more owners"
            } else {
                "Nobody knows whom GitHub also asks by itself"
            };
            format!("{what}: {}", without_quotes(why))
        });
        named.into_iter().chain(unread).collect()
    }
}

impl AboutWork {
    fn lines(&self) -> Vec<String> {
        let left = |left: &Left| {
            let (what, reason) = (whole(&left.what), whole(&left.reason));
            format!("- {what}, because: {reason}")
        };
        let accepted: Vec<_> = self.accepted.iter().map(left).collect();
        let rejected: Vec<_> = self.rejected.iter().map(left).collect();
        let findings = self.findings.iter();
        let findings: Vec<_> = findings
            .map(|(_, words)| format!("- {}", whole(words)))
            .collect();
        let parts = [
            ("You accepted these weakened checks:", accepted),
            ("These points stay as they are:", rejected),
            ("Our reviewer still says:", findings),
        ];
        let parts = parts.into_iter().filter(|(_, points)| !points.is_empty());
        let parts = parts.flat_map(|(title, points)| std::iter::once(title.into()).chain(points));
        let unread = self.unread.iter().map(|what| {
            let what = without_quotes(what);
            format!("cruisectl couldn't read {what}. Look at them on GitHub.")
        });
        parts.chain(unread).collect()
    }
}

/// All of a text from outside, on one line.
fn whole(text: &str) -> String {
    format!("\"{}\"", without_quotes(text))
}

#[cfg(test)]
mod tests;
