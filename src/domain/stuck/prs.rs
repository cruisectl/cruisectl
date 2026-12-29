//! What stops an open pull request, apart from its checks.

use std::collections::HashSet;

use jiff::Timestamp;

use super::{About, StuckBy, StuckPlace, StuckReason, StuckTurn, StuckUnread, is_work_of};
use crate::domain::numbers::StopKind;
use crate::domain::{Flaw, Gap, MergeBlock, MergeState, Pr, RemarkHead, Review, RunState, Verdict};

impl About<'_> {
    pub(super) fn of_pr(&self, pr: &Pr) -> Vec<StuckReason> {
        [
            self.of_checks(pr),
            self.of_weakened(pr).into_iter().collect(),
            self.of_blocks(pr),
            self.of_reviewers(pr),
            self.of_comments(pr),
        ]
        .concat()
    }

    fn of_blocks(&self, pr: &Pr) -> Vec<StuckReason> {
        let by = match &pr.merge {
            MergeState::Blocked { by, .. } => &by[..],
            MergeState::Ready | MergeState::Unknown(_) => &[],
        };
        // The list of pull requests and GitHub's word on merging can be of different ages.
        let others = [
            (pr.has_conflict(), MergeBlock::Conflict),
            (pr.draft, MergeBlock::Draft),
        ];
        let others = others.into_iter();
        let others = others.filter(|(is_so, block)| *is_so && !by.contains(block));
        let others = others.map(|(_, block)| block);
        let all = by.iter().cloned().chain(others);
        let all = all.filter(|block| self.is_unexplained(pr, block));
        all.map(|block| self.of_block(pr, block)).collect()
    }

    fn of_weakened(&self, pr: &Pr) -> Option<StuckReason> {
        let flaws = pr.clean.flaws().iter();
        let count = flaws
            .filter(|flaw| matches!(flaw, Flaw::Weakened(_)))
            .count();
        let work = self.works.iter().find(|work| is_work_of(work, pr));
        // Then the agent asks about it, which is a reason already. In trouble it only tells that.
        let asking = work.filter(|work| work.trouble.is_none());
        let hold = asking.and_then(|work| work.hold.as_ref());
        let is_asked = hold.is_some_and(|hold| StopKind::of(hold) == StopKind::WeakenedChecks);
        let opens = work.map_or(StuckPlace::Pr, |work| StuckPlace::Work(work.id));
        let why = StuckBy::Weakened(count);
        (count > 0 && !is_asked).then(|| about(pr, why, StuckTurn::You, None, opens))
    }

    /// Whether nothing else here says the same with more details.
    fn is_unexplained(&self, pr: &Pr, block: &MergeBlock) -> bool {
        let has = |verdict| {
            let mut people = pr.reviewers.iter().filter(|review| !is_ai(pr, review));
            people.any(|review| review.verdict == verdict)
        };
        match block {
            MergeBlock::CheckFailed(_)
            | MergeBlock::CheckMissing(_)
            | MergeBlock::CheckStale(_)
            | MergeBlock::CheckNeedsApproval(_)
            | MergeBlock::CheckRunning(_) => false,
            MergeBlock::ChangesRequested => !has(Verdict::ChangesRequested),
            MergeBlock::ReviewMissing => !has(Verdict::Waiting),
            MergeBlock::OpenThreads(count) => {
                pr.unread_threads().is_none() && commented_threads(pr) < *count as usize
            }
            // Others may still be able to merge it.
            MergeBlock::NoRight => self.snapshot.is_me(&pr.author),
            MergeBlock::InQueue
            | MergeBlock::Draft
            | MergeBlock::Conflict
            | MergeBlock::Behind
            | MergeBlock::NotSigned
            | MergeBlock::CodeOwnerMissing
            | MergeBlock::LastPushNotApproved
            | MergeBlock::UnknownReason => true,
        }
    }

    fn of_block(&self, pr: &Pr, block: MergeBlock) -> StuckReason {
        let mut people = pr.reviewers.iter().filter(|review| !is_ai(pr, review));
        let is_asked = people.any(|review| review.verdict == Verdict::Waiting);
        let turn = match block {
            MergeBlock::NoRight => StuckTurn::Somebody,
            MergeBlock::InQueue => StuckTurn::Nobody,
            MergeBlock::CodeOwnerMissing | MergeBlock::LastPushNotApproved if is_asked => {
                StuckTurn::Somebody
            }
            _ => self.turn_of_author(pr),
        };
        let opens = match block {
            MergeBlock::UnknownReason => StuckPlace::Web(pr.url.clone()),
            MergeBlock::OpenThreads(_) | MergeBlock::ChangesRequested => StuckPlace::Talk(None),
            _ => StuckPlace::Pr,
        };
        about(pr, StuckBy::Merge(block), turn, None, opens)
    }

    fn of_reviewers(&self, pr: &Pr) -> Vec<StuckReason> {
        let of_review = |review: &Review| {
            let name = review.name();
            let (why, turn) = match review.verdict {
                Verdict::Waiting if is_ai(pr, review) => {
                    (StuckBy::AiReviewOf(name), StuckTurn::Nobody)
                }
                Verdict::Waiting if self.snapshot.waits_for_my_review(review) => {
                    (StuckBy::ReviewOf(name), StuckTurn::You)
                }
                Verdict::Waiting if review.is_team => {
                    (StuckBy::ReviewOf(name), StuckTurn::Somebody)
                }
                Verdict::Waiting => (StuckBy::ReviewOf(name.clone()), StuckTurn::Person(name)),
                Verdict::ChangesRequested => {
                    (StuckBy::ChangesWanted(name), self.turn_of_author(pr))
                }
                Verdict::Approved | Verdict::Commented | Verdict::Dismissed => return None,
            };
            let opens = match why {
                StuckBy::ChangesWanted(_) => StuckPlace::Talk(None),
                _ => StuckPlace::Pr,
            };
            Some(about(pr, why, turn, review.asked, opens))
        };
        let listed: Vec<_> = pr.reviewers.iter().filter_map(of_review).collect();
        // One that is asked again can still stand there with its last review.
        let gaps = gaps_of_merge(pr).iter().chain(pr.clean.gaps());
        let pending = gaps.filter_map(|gap| match gap {
            Gap::AiReviewPending(who) => Some(StuckBy::AiReviewOf(who.clone())),
            _ => None,
        });
        let mut unlisted: Vec<StuckBy> = Vec::new();
        for why in pending {
            if !listed.iter().any(|reason| reason.why == why) && !unlisted.contains(&why) {
                unlisted.push(why);
            }
        }
        let unlisted = unlisted.into_iter();
        let unlisted = unlisted.map(|why| about(pr, why, StuckTurn::Nobody, None, StuckPlace::Pr));
        listed.into_iter().chain(unlisted).collect()
    }

    /// While an agent works on the pull request, its author still answers the comments.
    fn of_comments(&self, pr: &Pr) -> Vec<StuckReason> {
        let turn = if self.snapshot.is_me(&pr.author) {
            StuckTurn::You
        } else {
            StuckTurn::Person(pr.author.name.clone())
        };
        let mut by_person: Vec<Vec<&RemarkHead>> = Vec::new();
        for remark in waiting_remarks(pr).filter(|remark| !remark.from_ai) {
            let is_same = |known: &&mut Vec<&RemarkHead>| known[0].author.id == remark.author.id;
            match by_person.iter_mut().find(is_same) {
                Some(known) => known.push(remark),
                None => by_person.push(vec![remark]),
            }
        }
        let reason = |why, remarks: &[&RemarkHead]| {
            let oldest = remarks.iter().min_by_key(|remark| remark.at);
            let opens = StuckPlace::Talk(oldest.map(|remark| remark.id.clone()));
            let since = oldest.map(|remark| remark.at);
            about(pr, why, turn.clone(), since, opens)
        };
        let of_people = by_person.iter().map(|remarks| {
            let by = remarks[0].author.name.clone();
            let count = remarks.len();
            reason(StuckBy::Comments { by, count }, remarks)
        });
        let of_ai = pr.clean.flaws().iter();
        let of_ai = of_ai.filter(|flaw| matches!(flaw, Flaw::OpenAiRemark(_)));
        let of_ai = Some(of_ai.count()).filter(|count| *count > 0);
        let of_ai = of_ai.map(|count| {
            let known: Vec<_> = waiting_remarks(pr)
                .filter(|remark| remark.from_ai)
                .collect();
            reason(StuckBy::AiComments(count), &known)
        });
        let unread = pr.unread_threads();
        let unread = unread.map(|count| reason(StuckBy::UnreadThreads(count), &[]));
        of_people.chain(of_ai).chain(unread).collect()
    }

    pub(super) fn unread_of(&self, pr: &Pr) -> Vec<StuckUnread> {
        let mut all: Vec<Gap> = Vec::new();
        for gap in gaps_of_merge(pr).iter().chain(pr.clean.gaps()) {
            let is_ours = *gap != Gap::RightUnknown || self.snapshot.is_me(&pr.author);
            // Two comments can have the same gap.
            let is_told = all.iter().any(|known| known.to_string() == gap.to_string());
            if is_ours && self.hides_reasons(pr, gap) && !is_told {
                all.push(gap.clone());
            }
        }
        // The checks can be newer than what was said about them.
        let checks = self.runs.newest_checks(pr).into_iter();
        let unclear = checks.filter(|check| check.state == RunState::Other);
        let unclear = unclear.map(|check| Gap::CheckUnclear(check.name));
        let remarks = pr.remarks.is_none().then_some(Gap::NotReadYet);
        for gap in unclear.chain(remarks) {
            if !all.contains(&gap) {
                all.push(gap);
            }
        }
        all.sort();
        let of_pr = |gap| StuckUnread::OfPr(pr.id.clone(), gap);
        all.into_iter().map(of_pr).collect()
    }

    /// Whether something can stop the pull request that nobody sees because of this gap. The
    /// others are reasons already, or only matter for "clean".
    fn hides_reasons(&self, pr: &Pr, gap: &Gap) -> bool {
        match gap {
            Gap::NotReadYet
            | Gap::JustChanged
            | Gap::ChecksNotReadable
            | Gap::SourceFailed(_)
            | Gap::MoreThanWeRead(_)
            | Gap::MaybeReplaced(_)
            | Gap::RequiredUnknown
            | Gap::RequiredAppUnknown(_)
            | Gap::CheckUnclear(_)
            | Gap::FixUnconfirmed(_)
            | Gap::RightUnknown
            | Gap::QueueUnknown
            | Gap::MergeStateUnclear
            | Gap::MergeStatePending => true,
            // They may still be to come, but not in a repo without any.
            Gap::NoCheckRan => self.snapshot.runs.iter().any(|run| run.repo == pr.id.repo),
            Gap::RequiredMissing(_)
            | Gap::CheckStale(_)
            | Gap::StillRunning(_)
            | Gap::ApprovalPending(_)
            | Gap::CancelledThenSkipped { .. }
            | Gap::AiReviewPending(_)
            | Gap::ChecksChanged(_)
            | Gap::AiReviewUnclear { .. }
            | Gap::AiReviewOutdated(_) => false,
        }
    }
}

fn about(
    pr: &Pr,
    why: StuckBy,
    turn: StuckTurn,
    since: Option<Timestamp>,
    opens: StuckPlace,
) -> StuckReason {
    StuckReason {
        why,
        turn,
        since,
        pr: Some(pr.id.clone()),
        opens,
    }
}

/// Whether an AI was asked. GitHub doesn't mark that, but whoever reads it does.
fn is_ai(pr: &Pr, review: &Review) -> bool {
    let is_its = |gap: &Gap| matches!(gap, Gap::AiReviewPending(who) if *who == review.person.name);
    !review.is_team && pr.clean.gaps().iter().any(is_its)
}

pub(super) fn gaps_of_merge(pr: &Pr) -> &[Gap] {
    match &pr.merge {
        MergeState::Blocked { gaps, .. } | MergeState::Unknown(gaps) => gaps,
        MergeState::Ready => &[],
    }
}

/// Those that become a reason. Nobody has to answer what the author wrote, and of an AI only
/// counts what the state of the pull request names.
fn waiting_remarks(pr: &Pr) -> impl Iterator<Item = &RemarkHead> {
    let is_flaw = |remark: &RemarkHead| {
        let mut flaws = pr.clean.flaws().iter();
        flaws.any(|flaw| matches!(flaw, Flaw::OpenAiRemark(id) if *id == remark.id))
    };
    let waits = move |remark: &&RemarkHead| {
        if remark.from_ai {
            is_flaw(remark)
        } else {
            remark.open && remark.author.id != pr.author.id
        }
    };
    pr.remarks.iter().flatten().filter(waits)
}

/// In how many unresolved threads there is a comment that still waits.
fn commented_threads(pr: &Pr) -> usize {
    let threads = waiting_remarks(pr).filter_map(|remark| remark.thread.as_ref());
    let open = threads.filter(|thread| !thread.is_resolved);
    open.map(|thread| &thread.id).collect::<HashSet<_>>().len()
}
