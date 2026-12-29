//! What a push from a session would send, and the yes to it.

use uuid::Uuid;

use super::settling::to_settle;
use super::sha;
use crate::domain::weakened::WeakChange;
use crate::domain::work::Unsettled;
use crate::domain::{PushOrder, ToPush};

/// A change of each kind.
pub fn weak_changes() -> Vec<WeakChange> {
    let asked = to_settle().into_iter().find_map(|what| match what {
        Unsettled::Weakened(asked) => Some(asked),
        _ => None,
    });
    let asked = asked.expect("a question about checks").into_iter();
    asked.filter_map(|asked| asked.change).collect()
}

pub fn to_push() -> ToPush {
    ToPush {
        repo: "shop/pay".into(),
        branch: "feat/PAY-1-pay-by-card".into(),
        commit: sha(),
        titles: vec!["feat: pay by card".into()],
        commits: 21,
        files: 2,
        weakened: weak_changes(),
        folder: "/works/pay".into(),
        is_again: true,
    }
}

pub fn push_order() -> PushOrder {
    PushOrder {
        session: Uuid::nil(),
        commit: sha(),
        weakened: to_push().weak_ids(),
        is_again: true,
        reason: Some("The test was wrong.".into()),
    }
}
