//! The works of a demo. Nobody carries them out, and they only follow their pull requests.

use super::Engine;
use crate::domain::work::{Phase, WorkView};
use crate::domain::{Pr, Snapshot};

impl Engine {
    /// Shows them for as long as the engine runs.
    pub(super) fn show_made_up_works(&self) {
        let works = self.ports().agents.works_of_demo();
        self.change(|state| state.works = Some(works));
        let mut updates = self.subscribe();
        let engine = self.clone();
        tokio::spawn(async move {
            while updates.changed().await.is_ok() {
                let works = as_on_github(&updates.borrow_and_update());
                if let Some(works) = works {
                    engine.change(|state| state.works = Some(works));
                }
            }
        });
    }
}

/// `None` if they are like that already.
fn as_on_github(snapshot: &Snapshot) -> Option<Vec<WorkView>> {
    let works = snapshot.works.as_ref()?;
    let follow = |work: &WorkView| {
        let mut prs = snapshot.prs.iter();
        let pr = prs.find(|pr| pr.is_open() && Some(&pr.id) == work.pr.as_ref());
        pr.map_or_else(|| work.clone(), |pr| after(work, pr))
    };
    let now: Vec<_> = works.iter().map(follow).collect();
    (now != *works).then_some(now)
}

/// Nobody merges it in a demo, so it is a draft or with the team.
fn after(work: &WorkView, pr: &Pr) -> WorkView {
    let phase = if pr.draft {
        Phase::Clean
    } else {
        Phase::WithTeam
    };
    if work.phase == phase {
        return work.clone();
    }
    WorkView {
        phase,
        since: pr.updated,
        ..work.clone()
    }
}
