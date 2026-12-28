//! What the solution of a conflict lacks of the main branch.
//!
//! Git can only compare lines, so a solution can be right without them. The agent that has
//! solved the conflict looks at them first, and the user decides about what it leaves out.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::judge::is_rejected;
use super::rules::LOST_TRIES;
use super::turn::Turn;
use super::user::start_afresh;
use super::{Counts, Hold, Need, Next, Open, Phase, Step, Work};

/// So many files are named at most. Whoever undoes a whole merge lacks every file that the main
/// branch has changed. The rest is found with the next look.
pub const LOST_FILES: usize = 200;

/// Stands for what is missing in one file, as long as the same lines are missing at the same
/// places.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LostId(pub String);

/// Stands for the same, and for all that is in the file now. So a yes of the user counts for
/// nothing that they haven't seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostSeal(pub String);

/// A file that may stay without something of the main branch, because the user says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgreedLoss {
    pub file: LostFile,
    pub seal: LostSeal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostFile {
    pub id: LostId,
    /// Its path, safe to show.
    pub name: String,
}

/// A file that the agent leaves without something of the main branch, and why, if it says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftWithout {
    pub file: LostFile,
    pub reason: Option<String>,
}

/// What one file lacks. The lines are code of the repo, so there is no `Debug` with them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostChange {
    pub file: LostFile,
    pub seal: LostSeal,
    pub what: LostWhat,
    /// Never all of a long change.
    pub places: Vec<LostPlace>,
    /// How many lines are left out here.
    pub more: usize,
    /// Where lines of the main branch are that aren't at their place: a path and a line.
    pub elsewhere: Vec<(String, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LostWhat {
    Lines,
    /// The main branch has deleted or renamed it, but it is still there.
    Deletion,
    LineEnds,
    /// Whether it is a program or a link.
    Kind,
    /// Its lines can't be shown or compared.
    Content,
    /// It took too long to compare, so it may lack nothing.
    TooLong,
    /// Nothing is gone, but there is something that neither side has, and it can change what
    /// the lines of the main branch do.
    Besides,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostPlace {
    /// In the file as it is now, from 1.
    pub line: usize,
    pub was_in_conflict: bool,
    /// They should be there, but aren't.
    pub missing: Vec<String>,
    /// They are there, but shouldn't be.
    pub still_there: Vec<String>,
}

impl fmt::Debug for LostChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LostChange")
            .field("file", &self.file)
            .field("what", &self.what)
            .field("places", &self.places.len())
            .finish_non_exhaustive()
    }
}

impl Turn<'_> {
    /// The solution of a conflict isn't committed, because it lacks these. The agent that has
    /// written it is told first, and what it leaves out is a question to the user. None of that
    /// is a new round: with too many of those, the half merge would be thrown away.
    pub(super) fn lacks(self, work: Work, files: &[LostFile]) -> Next {
        let points: Vec<Open> = files.iter().cloned().map(Open::Lost).collect();
        let is_other = |open: &&Open| !matches!(open, Open::Lost(_));
        let others: Vec<Open> = work.open.iter().filter(is_other).cloned().collect();
        let has_no_reason = |point: &&Open| !is_rejected(&work, point);
        let new: Vec<Open> = points.iter().filter(has_no_reason).cloned().collect();
        if !new.is_empty() && work.counts.lost < LOST_TRIES {
            let counts = Counts {
                lost: work.counts.lost + 1,
                ..work.counts
            };
            let open = [new, others].concat();
            return self.repair(Work {
                open,
                counts,
                ..work
            });
        }
        let left = files.iter().map(|file| LeftWithout {
            file: file.clone(),
            reason: reason_for(&work, file),
        });
        let need = Need::LinesLost(left.collect());
        let open = [points, others].concat();
        // The user can have put it back when they go on.
        let work = self.enter(Work { open, ..work }, Phase::Doing(Step::Test));
        self.ask(work, need)
    }

    /// Nothing begins before the user has answered for each file. Then the agent puts back what
    /// they want back, or the merge is committed without the rest.
    pub(super) fn decide_loss(
        self,
        mut work: Work,
        file: &LostFile,
        agreed: Option<&LostSeal>,
    ) -> Next {
        let Some(Hold::Needs(Need::LinesLost(asked))) = &work.hold else {
            return Next::rest(work);
        };
        let left = asked.iter().filter(|one| one.file != *file);
        let left: Vec<LeftWithout> = left.cloned().collect();
        if left.len() == asked.len() {
            return Next::rest(work);
        }
        let point = Open::Lost(file.clone());
        if let Some(seal) = agreed {
            work.open.retain(|open| *open != point);
            work.agreed_losses.retain(|yes| yes.file != *file);
            work.agreed_losses.push(AgreedLoss {
                file: file.clone(),
                seal: seal.clone(),
            });
        } else {
            work.rejected.retain(|old| old.point != point);
        }
        if !left.is_empty() {
            work.hold = Some(Hold::Needs(Need::LinesLost(left)));
            return Next::rest(work);
        }
        let is_wanted_back = work.open.iter().any(|open| matches!(open, Open::Lost(_)));
        let work = start_afresh(work);
        if is_wanted_back {
            self.repair(work)
        } else {
            self.resume(work)
        }
    }
}

/// What the agent has said last about this file. A line above can have moved the place since.
fn reason_for(work: &Work, file: &LostFile) -> Option<String> {
    let mut all = work.rejected.iter().rev();
    let is_it = |point: &Open| matches!(point, Open::Lost(its) if its.name == file.name);
    let known = all.find(|old| is_it(&old.point))?;
    Some(known.reason.clone())
}

/// The merge is committed, or another one has begun, so nothing of this counts any more.
pub(super) fn without_lost(mut work: Work) -> Work {
    let is_lost = |point: &Open| matches!(point, Open::Lost(_));
    work.open.retain(|point| !is_lost(point));
    work.rejected.retain(|old| !is_lost(&old.point));
    work.agreed_losses.clear();
    work.counts.lost = 0;
    work
}
