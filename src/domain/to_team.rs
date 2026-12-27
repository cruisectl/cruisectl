//! What the user reads before a pull request goes to the team, beside its state on GitHub.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::quote::without_quotes;
use super::work::Open;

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
    /// Comments and findings that somebody has rejected.
    pub rejected: Vec<Left>,
    /// What our reviewer has found and nobody has fixed or rejected.
    pub findings: Vec<Left>,
    /// What could not be read, such as `the weakened checks`.
    pub unread: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub point: Open,
    /// `None` if nobody can read it any more.
    pub what: Option<String>,
    pub reason: Option<String>,
}

/// Its texts must not get into a log.
impl fmt::Debug for ToTeam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("ToTeam");
        shown.field("work", &self.work).finish_non_exhaustive()
    }
}

/// The same holds for these.
impl fmt::Debug for AboutWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AboutWork")
            .field("accepted", &self.accepted)
            .field("rejected", &self.rejected)
            .field("findings", &self.findings)
            .field("unread", &self.unread)
            .finish()
    }
}

impl fmt::Debug for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Left");
        shown.field("point", &self.point).finish_non_exhaustive()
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
    /// Each is a line of its own, and none of a text from outside.
    pub fn lines(&self) -> Vec<String> {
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
        let parts = [
            ("You accepted these weakened checks:", &self.accepted),
            ("These points stay as they are:", &self.rejected),
            ("Our reviewer still says:", &self.findings),
        ];
        let parts = parts.into_iter().filter(|(_, points)| !points.is_empty());
        let parts = parts.flat_map(|(title, points)| {
            let points = points.iter().map(Left::line);
            std::iter::once(title.into()).chain(points)
        });
        let unread = self.unread.iter();
        let unread =
            unread.map(|what| format!("cruisectl couldn't read {}.", without_quotes(what)));
        parts.chain(unread).collect()
    }

    /// All that the user has read about. It is no news for them afterwards.
    pub fn points(&self) -> impl Iterator<Item = &Open> {
        let all = self.accepted.iter().chain(&self.rejected);
        all.chain(&self.findings).map(|left| &left.point)
    }
}

impl Left {
    fn line(&self) -> String {
        let what = self.what.as_ref().map(|what| whole(what));
        let what = what.unwrap_or_else(|| {
            let what = match self.point {
                Open::Remark(_) => "a comment",
                Open::Weakened(_) => "a weakened check",
                _ => "a finding",
            };
            format!("{what} whose words can't be read any more")
        });
        let reason = self.reason.as_ref();
        let reason = reason.map(|reason| format!(", because: {}", whole(reason)));
        format!("- {what}{}", reason.unwrap_or_default())
    }
}

/// All of a text from outside, on one line.
fn whole(text: &str) -> String {
    format!("\"{}\"", without_quotes(text))
}

#[cfg(test)]
mod tests;
