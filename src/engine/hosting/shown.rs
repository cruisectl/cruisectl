//! The works as the user sees them.

use crate::domain::work::{WorkId, WorkPage, WorkView};
use crate::engine::Engine;
use crate::engine::works::WorkState;

impl Engine {
    /// All that is known about a work. An error is for the user.
    pub(in crate::engine) async fn work_page(&self, work: WorkId) -> Result<WorkPage, String> {
        let host = self.host().ok_or("The demo has no works of agents.")?;
        host.works.page(work).await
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
