//! The works as the user sees them.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::{sleep, timeout};

use super::AsideFolders;
use crate::clean::clean;
use crate::demo;
use crate::domain::proof::{CriterionId, ProofFile, ProofPage};
use crate::domain::put_aside::{AsideEntry, AsideId, AsideList, OnlyAside};
use crate::domain::work::{Wish, WorkId, WorkPage, WorkView};
use crate::domain::{AboutWork, Answered, PrId, Remark, Snapshot, StoryKey, Talk};
use crate::engine::Engine;
use crate::engine::linking::{LinkStories, story_of_branch};
use crate::engine::text::sentence;
use crate::engine::works::{Around, Failure, Guide, WorkState};

/// Whoever sends something to the team waits for that.
const LONGEST_LOOK: Duration = Duration::from_secs(20);
const BEFORE_NEXT_TRY: Duration = Duration::from_secs(10);
const MADE_UP: &str = "In the demo, saved work is only made up, so nothing was changed.";
const NO_REPOS: &str = "The demo has no repos on this computer.";
const NO_WORKS: &str = "The demo has no works of agents.";

impl Engine {
    /// All that is known about a work. An error is for the user.
    pub(in crate::engine) async fn work_page(&self, work: WorkId) -> Result<WorkPage, String> {
        let host = self.host().ok_or(NO_WORKS)?;
        host.works.page(work).await
    }

    /// Where a picture is that an agent has made while it tried an app. An error is for the user.
    pub(in crate::engine) async fn picture(
        &self,
        work: WorkId,
        name: &str,
    ) -> Result<String, String> {
        let host = self.host().ok_or(NO_WORKS)?;
        host.works.picture(work, name).await
    }

    /// What was put aside in all repos, with its stories.
    pub(in crate::engine) async fn put_aside(&self) -> Result<AsideList, String> {
        let mut list = self.aside()?.put_aside().await.map_err(|why| whole(&why))?;
        let works = self.updates().borrow().works.clone();
        let works = works.unwrap_or_default();
        let stories = {
            let state = self.lock();
            let keys = state.shown_stories().into_iter().map(|story| story.key);
            LinkStories::of(state.service(), keys)
        };
        for entry in &mut list.entries {
            entry.story = story_of(entry, &works, &stories);
        }
        Ok(list)
    }

    pub(in crate::engine) async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, String> {
        self.aside()?
            .only_aside(id)
            .await
            .map_err(|why| whole(&why))
    }

    /// What a repo tells everybody who works in it, as its main branch has it now.
    pub(in crate::engine) async fn guide_of(&self, repo: &str) -> Result<Guide, Failure> {
        if self.has_made_up_repos() {
            return Ok(Guide {
                files: demo::guide(repo).into_iter().collect(),
                left_out: Vec::new(),
            });
        }
        let host = self.host();
        let guides = host.and_then(|host| host.guides.clone());
        let guides = guides.ok_or_else(|| Failure {
            why: NO_REPOS.into(),
            again: false,
        })?;
        guides.guide_of(repo).await
    }

    pub(super) fn aside(&self) -> Result<Arc<dyn AsideFolders>, String> {
        let host = self.host();
        let aside = host.and_then(|host| host.aside.clone());
        aside.ok_or_else(|| MADE_UP.into())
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

    /// What the work on this pull request has left, and which proofs are missing. `None` if
    /// there is no such work.
    pub(in crate::engine) async fn left_as_it_is(&self, pr: &PrId) -> Option<AboutWork> {
        let (work, mut about) = self.host()?.works.left_as_it_is(pr).await?;
        let proofs = timeout(LONGEST_LOOK, self.work_proofs(work)).await;
        about.take_proofs(proofs.unwrap_or_else(|_| Err("It takes too long.".into())));
        Some(about)
    }

    /// Lets nothing begin for the work before [`Self::end_of_sending`]. An error is for the
    /// user, and then nothing may go out.
    pub(in crate::engine) async fn stand_still(&self, work: WorkId) -> Result<(), String> {
        // In the demo, nobody works on it.
        if self.has_made_up_repos() {
            return Ok(());
        }
        let host = self.host().ok_or(NO_WORKS)?;
        host.works.stand_still(work).await
    }

    /// Tells the work what became of its pull request: [`Wish::Sent`], [`Wish::NotSent`] or
    /// [`Wish::MaybeSent`].
    pub(in crate::engine) async fn end_of_sending(&self, work: WorkId, end: Wish) {
        let Some(host) = self.host() else {
            return;
        };
        let Err(why) = host.works.wish(work, end.clone()).await else {
            return;
        };
        tracing::warn!("a work didn't hear what became of its pull request: {why}");
        // It would stand still until the next start.
        tokio::spawn(async move {
            while host.works.is_sending(work) {
                sleep(BEFORE_NEXT_TRY).await;
                if host.works.wish(work, end.clone()).await.is_ok() {
                    return;
                }
            }
        });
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

/// A failure as a text of its own. It can have names in it that others chose.
pub(in crate::engine) fn whole(failure: &Failure) -> String {
    sentence(&failure.why)
}

/// Its work also knows the story if that isn't on the board any more.
fn story_of(entry: &AsideEntry, works: &[WorkView], stories: &LinkStories) -> Option<StoryKey> {
    let repo = &entry.id.repo;
    let is_its = |work: &&WorkView| {
        work.repo.eq_ignore_ascii_case(repo) && clean(&work.branch) == entry.branch
    };
    let story = works.iter().find(is_its).map(|work| work.story.clone());
    story.or_else(|| story_of_branch(&entry.branch, repo, stories))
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
    let (wrong_words, puts_back) = (work.wrong_words(), work.puts_back());
    let may_run = is_busy || work.may_be_in_folder();
    let step = work.step.as_ref().filter(|_| may_run);
    let conflict = work.conflict_for_user();
    // While it is held, it waits for the user.
    let wait = work.wait.filter(|_| work.hold.is_none());
    let was_stopped = work.was_stopped();
    let message_is = work.message_is();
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
        // Whoever shows the works knows it.
        running: None,
        hold: work.hold,
        wait,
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
        puts_back,
        left,
        conflict,
        part: work.part,
        parts: work.parts,
        was_stopped,
        message_is,
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use crate::domain::StoryService;
    use crate::domain::fixtures::{pr, pr_id, snapshot, work};
    use crate::domain::put_aside::AsideKind;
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
    fn what_was_put_aside_has_the_story_of_its_work_or_else_of_its_branch() {
        let works = [work("PAY-1", Phase::Clean, 1)];
        let on_board = ["PAY-2", "shop/pay#12"].map(|key| StoryKey(key.into()));
        let stories = LinkStories::of(StoryService::GitHub, on_board);
        let story = |repo: &str, branch: &str| {
            let id = AsideId {
                repo: repo.into(),
                kind: AsideKind::WorkFolder,
                folder: String::new(),
            };
            let entry = AsideEntry {
                id,
                branch: branch.into(),
                story: None,
                since: Timestamp::UNIX_EPOCH,
                stays_until: None,
                path: String::new(),
            };
            story_of(&entry, &works, &stories).map(|key| key.0)
        };
        let known = |key: &str| Some(key.to_string());
        // Not on the board, but its work is there.
        assert_eq!(story("Shop/pay", "feat/PAY-1"), known("PAY-1"));
        assert_eq!(story("shop/other", "feat/PAY-1"), None);
        assert_eq!(story("shop/pay", "fix/PAY-1-again"), None);
        assert_eq!(story("shop/pay", "feat/PAY-2"), known("PAY-2"));
        assert_eq!(story("shop/pay", "feat/12-new-card"), known("shop/pay#12"));
        assert_eq!(story("shop/other", "feat/12-new-card"), None);
    }

    #[test]
    fn proofs_are_about_the_pull_request_of_the_work() {
        assert_eq!(known(|_| {}).pr.map(|pr| pr.id), Some(pr_id(2)));
        assert_eq!(known(|s| s.works = None).pr, None);
    }
}
