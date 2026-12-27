//! The works as the user sees them.

use crate::domain::proof::{CriterionId, ProofFile, ProofPage};
use crate::domain::work::{WorkId, WorkPage, WorkView};
use crate::domain::{Answered, PrId, Remark, Snapshot, Talk};
use crate::engine::Engine;
use crate::engine::works::{Around, WorkState};

const NO_WORKS: &str = "The demo has no works of agents.";

impl Engine {
    /// All that is known about a work. An error is for the user.
    pub(in crate::engine) async fn work_page(&self, work: WorkId) -> Result<WorkPage, String> {
        let host = self.host().ok_or(NO_WORKS)?;
        host.works.page(work).await
    }

    /// With what others may read of the reasons for which an agent has rejected remarks.
    pub(in crate::engine) async fn with_reasons(&self, pr: &PrId, talk: Talk) -> Talk {
        let rejected = |remark: &Remark| match &remark.answer {
            Some(Answered::Rejected(why)) if remark.by_agent => {
                Some((remark.id.clone(), why.clone()))
            }
            _ => None,
        };
        let remarks = talk.threads.iter().flat_map(|thread| &thread.remarks);
        let (ids, reasons): (Vec<_>, Vec<_>) = remarks.filter_map(rejected).unzip();
        let Some(host) = self.host().filter(|_| !ids.is_empty()) else {
            return talk;
        };
        let texts = host.works.for_others(pr, &reasons).await;
        let for_others = ids.into_iter().zip(texts);
        let for_others = for_others.filter_map(|(id, text)| Some((id, text?)));
        Talk {
            for_others: for_others.collect(),
            ..talk
        }
    }

    /// What shows that the criteria of its story are met. An error is for the user.
    pub(in crate::engine) async fn work_proofs(&self, work: WorkId) -> Result<ProofPage, String> {
        let host = self.host().ok_or(NO_WORKS)?;
        let snapshot = self.updates().borrow().clone();
        host.works.proofs(work, around(work, &snapshot)).await
    }

    /// The file with one of these proofs. An error is for the user.
    pub(in crate::engine) async fn proof_file(
        &self,
        work: WorkId,
        criterion: &CriterionId,
    ) -> Result<ProofFile, String> {
        let host = self.host().ok_or(NO_WORKS)?;
        host.works.proof_file(work, criterion).await
    }
}

/// What is known about a work without asking anybody.
fn around(work: WorkId, snapshot: &Snapshot) -> Around {
    let mut works = snapshot.works.iter().flatten();
    let Some(work) = works.find(|known| known.id == work) else {
        return Around::default();
    };
    let mut prs = snapshot.prs.iter();
    let pr = prs.find(|pr| Some(&pr.id) == work.pr.as_ref());
    Around { pr: pr.cloned() }
}

/// `asks_copilot` is what the settings say about the repo of the work.
pub(in crate::engine) fn view(state: WorkState, queue: &[WorkId], asks_copilot: bool) -> WorkView {
    let WorkState {
        saved,
        trouble,
        is_busy,
    } = state;
    let (work, beside) = (saved.work, saved.beside);
    let (left, has_begun) = (work.left_over(), work.has_begun());
    let copilot = work.copilot_view(asks_copilot);
    let wrong_words = work.wrong_words();
    let may_run = is_busy || work.may_be_in_folder();
    let step = work.step.as_ref().filter(|_| may_run);
    let conflict = work.conflict_for_user();
    WorkView {
        id: work.id,
        account: beside.account,
        me: beside.me,
        story: work.story,
        repo: work.repo,
        branch: work.branch,
        agent: beside.agent,
        phase: work.phase,
        step: step.map(|record| record.step),
        hold: work.hold,
        wait: work.wait,
        since: work.since,
        round: work.round,
        pr: work.pr,
        copilot,
        spent: work.spent,
        place: queue.iter().position(|id| *id == work.id),
        trouble,
        last_run: beside.last_run,
        has_begun,
        wrong_words,
        left,
        conflict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::{pr, pr_id, snapshot, work};
    use crate::domain::work::Phase;

    fn known(change: impl FnOnce(&mut Snapshot)) -> Around {
        let its = WorkView {
            pr: Some(pr_id(2)),
            ..work("PAY-1", Phase::Clean, 1)
        };
        let id = its.id;
        let mut known = Snapshot {
            prs: vec![pr(1), pr(2)],
            works: Some(vec![its]),
            ..snapshot()
        };
        change(&mut known);
        around(id, &known)
    }

    #[test]
    fn proofs_are_about_the_pull_request_of_the_work() {
        assert_eq!(known(|_| {}).pr.map(|pr| pr.id), Some(pr_id(2)));
        assert_eq!(known(|s| s.works = None).pr, None);
    }
}
