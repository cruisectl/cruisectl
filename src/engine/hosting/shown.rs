//! The works as the user sees them.

use crate::domain::Snapshot;
use crate::domain::proof::{CriterionId, ProofFile, ProofPage};
use crate::domain::work::{WorkId, WorkPage, WorkView};
use crate::engine::Engine;
use crate::engine::works::{Around, WorkState};

const NO_WORKS: &str = "The demo has no works of agents.";

impl Engine {
    /// All that is known about a work. An error is for the user.
    pub(in crate::engine) async fn work_page(&self, work: WorkId) -> Result<WorkPage, String> {
        let host = self.host().ok_or(NO_WORKS)?;
        host.works.page(work).await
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

/// What is known about a work without asking anybody. Another site can have a story with
/// the same key.
fn around(work: WorkId, snapshot: &Snapshot) -> Around {
    let mut works = snapshot.works.iter().flatten();
    let Some(work) = works.find(|known| known.id == work) else {
        return Around::default();
    };
    let is_here = snapshot.is_same_site(work.account.as_ref());
    let mut stories = snapshot.stories.iter().filter(|_| is_here);
    let story = stories.find(|story| story.key == work.story);
    let mut prs = snapshot.prs.iter();
    let pr = prs.find(|pr| Some(&pr.id) == work.pr.as_ref());
    Around {
        criteria: story.map(|story| story.criteria.clone()),
        pr: pr.cloned(),
    }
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
    let step = work.step.as_ref().filter(|_| is_busy);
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
    }
}
