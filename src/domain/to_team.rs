//! What the user reads before a pull request goes to the team, beside its state on GitHub.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::pr_text::left_out;
use super::proof::{Fit, ProofPage, ProofState, SeenCheck, SeenProof, SeenWay, Why};
use super::quote::without_quotes;
use super::size::HowBig;
use super::work::{LeftOut, Open};

const PROOFS_UNREAD: &str = "cruisectl couldn't read which criteria have a proof.";

/// As the user saw it when they decided.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToTeam {
    pub owners: Owners,
    #[serde(default)]
    pub size: HowBig,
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
    /// What the merges of the main branch may lack, because the user has agreed to it.
    #[serde(default)]
    pub left_out: Vec<LeftOut>,
    /// Comments and findings that somebody has rejected.
    pub rejected: Vec<Left>,
    /// Comments and findings that the agent has rejected, and our reviewer hasn't agreed.
    #[serde(default)]
    pub disputed: Vec<Left>,
    /// What our reviewer has found and nobody has fixed or rejected. Of the parts that the
    /// story doesn't need, only the first few.
    pub findings: Vec<Left>,
    /// How many more parts it doesn't need, as our reviewer says.
    #[serde(default)]
    pub more_needless: usize,
    /// The criteria of the story that nothing surely shows to be met.
    pub unproven: Vec<Unproven>,
    /// What could not be read, such as `the weakened checks`.
    pub unread: Vec<String>,
    /// The same in whole sentences.
    pub notes: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unproven {
    /// Its text.
    pub criterion: String,
    /// If there is a proof all the same, somebody disputes it, or `open` says more.
    pub state: ProofState,
    pub open: Option<OpenCheck>,
}

/// What the check that was planned before the build leaves to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenCheck {
    /// They have to look at it themselves.
    Look,
    /// The proof is another kind of check, or another run.
    OtherProof,
    /// Whoever named the proof didn't know this check.
    NotCompared,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub point: Open,
    /// `None` if nobody can read it any more.
    pub what: Option<String>,
    pub reason: Option<String>,
    /// Our reviewer says that the story doesn't need this part. Its words may only name it.
    #[serde(default)]
    pub is_needless: bool,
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
            .field("left_out", &self.left_out.len())
            .field("rejected", &self.rejected)
            .field("disputed", &self.disputed)
            .field("findings", &self.findings)
            .field("more_needless", &self.more_needless)
            .field("unproven", &self.unproven)
            .field("unread", &self.unread)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Left");
        shown.field("point", &self.point).finish_non_exhaustive()
    }
}

impl fmt::Debug for Unproven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Unproven");
        shown.field("state", &self.state);
        shown.field("open", &self.open).finish_non_exhaustive()
    }
}

impl ToTeam {
    /// Each is a line of its own, and none of a text from outside.
    pub fn lines(&self) -> Vec<String> {
        let work = self.work.iter().flat_map(AboutWork::lines);
        let size = self.size.lines();
        let owners = self.owners.lines().into_iter();
        owners.chain(size).chain(work).collect()
    }

    /// The same about what the story doesn't need. It matters least, and there can be much of
    /// it, so it belongs below everything else.
    pub fn needless(&self) -> Vec<String> {
        self.work.iter().flat_map(AboutWork::needless).collect()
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
    /// Keeps what the user has to know of the proofs. An error is for the user.
    pub fn take_proofs(&mut self, page: Result<ProofPage, String>) {
        let page = page.unwrap_or_else(|why| ProofPage {
            unread: vec![PROOFS_UNREAD.into(), why],
            ..ProofPage::default()
        });
        let is_silent = page.criteria.is_none() && page.unread.is_empty();
        self.notes
            .extend(is_silent.then(|| PROOFS_UNREAD.to_string()));
        self.notes.extend(page.unread);
        let mut criteria = page.criteria.unwrap_or_default();
        criteria.retain(|proof| !proof.holds() || proof.needs_look());
        criteria.sort_by_key(SeenProof::rank);
        let unproven = criteria.into_iter().map(|proof| Unproven {
            open: OpenCheck::of(&proof),
            criterion: proof.text,
            state: proof.state,
        });
        self.unproven.extend(unproven);
    }

    fn lines(&self) -> Vec<String> {
        let findings = self.findings.iter().filter(|left| !left.is_needless);
        let parts = [
            (
                "You accepted these changes that may weaken the checks:",
                self.accepted.iter().collect(),
            ),
            (
                "These points stay as they are:",
                self.rejected.iter().collect(),
            ),
            (
                "The agent rejected these points, but our reviewer hasn't agreed:",
                self.disputed.iter().collect(),
            ),
            ("Our reviewer still says:", findings.collect::<Vec<_>>()),
        ];
        let parts = parts.into_iter().filter(|(_, points)| !points.is_empty());
        let parts = parts.flat_map(|(title, points)| {
            let points = points.into_iter().map(|left| left.line(left.is_needless));
            std::iter::once(title.into()).chain(points)
        });
        let unread = self.unread.iter();
        let unread =
            unread.map(|what| format!("cruisectl couldn't read {}.", without_quotes(what)));
        let notes = self.notes.iter().map(|note| without_quotes(note));
        let (proven, unproven): (Vec<_>, Vec<_>) =
            self.unproven.iter().partition(|one| one.state.holds());
        let unproven = [
            ("These criteria have no proof:", unproven),
            ("These criteria have a proof, but need your look:", proven),
        ];
        let unproven = unproven.into_iter().filter(|(_, all)| !all.is_empty());
        let unproven = unproven.flat_map(|(title, all)| {
            let all = all.into_iter().map(Unproven::line);
            std::iter::once(title.into()).chain(all)
        });
        let lost = left_out(&self.left_out, whole);
        let lost = lost.map(|text| text + " You have kept the merge as it is.");
        unproven
            .chain(lost)
            .chain(parts)
            .chain(unread)
            .chain(notes)
            .collect()
    }

    fn needless(&self) -> Vec<String> {
        let parts = self.findings.iter().filter(|left| left.is_needless);
        let parts = parts.map(|left| left.line(false));
        let more = (self.more_needless > 0).then(|| format!("- and {} more", self.more_needless));
        let parts: Vec<String> = parts.chain(more).collect();
        let title = "Our reviewer says that the story doesn't need these parts:";
        let title = (!parts.is_empty()).then(|| title.into());
        title.into_iter().chain(parts).collect()
    }

    /// All that the user has read about. It is no news for them afterwards.
    pub fn points(&self) -> impl Iterator<Item = &Open> {
        let all = self.accepted.iter().chain(&self.rejected);
        let all = all.chain(&self.disputed);
        all.chain(&self.findings).map(|left| &left.point)
    }
}

impl OpenCheck {
    /// If somebody disputes a proof that holds, that comes first.
    fn of(proof: &SeenProof) -> Option<Self> {
        if proof.holds() && proof.is_disputed() {
            return None;
        }
        match &proof.check {
            Some(SeenCheck::Planned {
                way: SeenWay::Look { .. },
                ..
            }) => Some(Self::Look),
            Some(SeenCheck::Planned {
                fit: Some(Fit::NotCompared),
                ..
            }) => Some(Self::NotCompared),
            Some(check) if check.needs_look() => Some(Self::OtherProof),
            _ => None,
        }
    }
}

impl Left {
    /// `says_so` if nothing else says that the story doesn't need it.
    fn line(&self, says_so: bool) -> String {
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
        let needless = if says_so {
            " (the story doesn't need it, our reviewer says)"
        } else {
            ""
        };
        format!("- {what}{needless}{}", reason.unwrap_or_default())
    }
}

impl Unproven {
    fn line(&self) -> String {
        let why = match &self.state {
            ProofState::Holds { .. } => {
                return self.with(match self.open {
                    None => "the proof is disputed",
                    Some(OpenCheck::Look) => "you have to look at it yourself",
                    Some(OpenCheck::OtherProof) => "the proof isn't the check that was planned",
                    Some(OpenCheck::NotCompared) => {
                        "the reviewing agent hasn't compared the proof with the planned check"
                    }
                });
            }
            ProofState::Old => "the review was for an older commit",
            ProofState::Missing(why) => match why {
                Why::NotReviewed => "no review has looked at it yet",
                Why::NotMet => "the reviewing agent says that it isn't met",
                Why::Unsure => "the reviewing agent can't tell whether it is met",
                Why::NoTarget => "the reviewing agent names nothing that shows it",
                Why::NotThere => "cruisectl can't find what should show it in this commit",
                Why::Skipped => "what should show it was skipped",
                Why::Failed => "what should show it failed",
                Why::NotSeen => "nobody has seen it pass on this commit",
                Why::SeveralTests => "several tests can be the one that shows it",
                Why::NotRead => "cruisectl can't tell",
            },
        };
        if self.open == Some(OpenCheck::Look) {
            return self.with(&format!("{why}, and you have to look at it yourself"));
        }
        self.with(why)
    }

    fn with(&self, why: &str) -> String {
        format!("- {}: {why}", whole(&self.criterion))
    }
}

/// All of a text from outside, on one line.
fn whole(text: &str) -> String {
    format!("\"{}\"", without_quotes(text))
}

#[cfg(test)]
mod tests;
