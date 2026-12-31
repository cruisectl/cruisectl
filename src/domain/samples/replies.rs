//! What an AI prepared for the comments of colleagues, with every variant.

use super::{at, pr_id, sha, talk};
use crate::domain::KnownReplies;
use crate::domain::replies::{AskedThread, Proposal, Proposed, Replies, ReplyGap, ThreadGap};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(Proposed, ReplyGap, ThreadGap) = |what, gap, of_thread| {
    match what {
        Proposed::Reply(_) | Proposed::Change(_) | Proposed::Decide(_) | Proposed::Nothing => {}
    }
    match gap {
        ReplyGap::Title | ReplyGap::Text | ReplyGap::MoreComments | ReplyGap::Thread(..) => {}
    }
    match of_thread {
        ThreadGap::NewestUnread
        | ThreadGap::NoRoom
        | ThreadGap::WaitingRemarks
        | ThreadGap::OlderRemarks
        | ThreadGap::OtherComments
        | ThreadGap::LongRemark
        | ThreadGap::Lines
        | ThreadGap::PrivateLines => {}
    }
};

pub fn known_replies() -> KnownReplies {
    let thread = talk().threads.remove(0);
    let whats = [
        Proposed::Reply("One call can fail.".into()),
        Proposed::Change("Call it once.".into()),
        Proposed::Decide("Only you know the plan.".into()),
        Proposed::Nothing,
    ];
    let proposal = |what| Proposal {
        what,
        asked: AskedThread::new(&thread),
        is_away: false,
    };
    let of_thread = [
        ThreadGap::NewestUnread,
        ThreadGap::NoRoom,
        ThreadGap::WaitingRemarks,
        ThreadGap::OlderRemarks,
        ThreadGap::OtherComments,
        ThreadGap::LongRemark,
        ThreadGap::Lines,
        ThreadGap::PrivateLines,
    ];
    let of_thread = of_thread.map(|gap| ReplyGap::Thread(thread.id.clone(), gap));
    let of_all = [ReplyGap::Title, ReplyGap::Text, ReplyGap::MoreComments];
    KnownReplies {
        pr: pr_id(),
        head: sha(),
        by: "Claude Code".into(),
        at: at(5),
        said: Replies {
            proposals: whats.map(proposal).into(),
            gaps: of_all.into_iter().chain(of_thread).collect(),
            made_up: 1,
        },
    }
}

/// The first of them put away.
pub fn replies_put_away() -> KnownReplies {
    let mut known = known_replies();
    known.said.proposals[0].is_away = true;
    known
}
