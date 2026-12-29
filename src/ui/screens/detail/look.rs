//! What the open tab reads from GitHub, or from the engine about works.

use super::{Detail, Prepared, Subject, Tab, half_merge, own_review, proofs};
use crate::domain::{self, Content, Run, RunState, Snapshot};
use crate::ui::screens::looks::{Looks, deployments_of, failure_of};

impl Detail {
    /// Nobody will answer any more.
    pub fn forget_questions(&mut self) {
        if let Some(reading) = &mut self.reading {
            reading.forget_question();
        }
        self.looks.forget_question();
    }

    /// What the open tab shows that is too long for a snapshot.
    pub fn looks_at(&self, s: &Snapshot) -> Vec<domain::Subject> {
        let Some(subject) = Subject::find(&self.item, s) else {
            return Vec::new();
        };
        let of_runs = |runs: Vec<&Run>| {
            let subject = |run: &Run| match run.state {
                // They are asked for one by one, and a decision waits for this.
                RunState::WaitingForApproval => Some(deployments_of(run)),
                state => state.has_failed().then(|| failure_of(run)),
            };
            runs.into_iter().filter_map(subject).collect()
        };
        let pr = self.shown_pr(&subject).map(|(_, pr)| pr);
        match (self.tab, pr) {
            (Tab::Overview, _) => {
                let works = proofs::works(&subject);
                let proofs = works.iter().map(|work| domain::Subject::Proofs(work.id));
                // Whether the tests of a work have passed.
                let pages = works.iter().map(|work| domain::Subject::Work(work.id));
                proofs.chain(pages).collect()
            }
            (Tab::Changes, Some(pr)) => {
                let all = domain::Subject::Changes(pr.id.clone());
                // Comments and hints stand between the changes, so these come first.
                let has_changes = self.looks.changes(&pr.id).is_some();
                let said = has_changes.then(|| {
                    let pr = &pr.id;
                    [
                        domain::Subject::Talk(pr.clone()),
                        domain::Subject::Hints(pr.clone()),
                        domain::Subject::Split(pr.clone()),
                    ]
                });
                let all = [all].into_iter().chain(self.wants_since());
                all.chain(said.into_iter().flatten()).collect()
            }
            (Tab::Changes, None) => {
                let folder = self.folder_in_front().map(domain::Subject::FolderChanges);
                folder.into_iter().collect()
            }
            (Tab::Review, Some(pr)) => {
                let me = s.github_me.as_ref();
                let is_mine = me.is_some_and(|me| me.id == pr.author.id);
                // The answers stand below the comments, so these come first.
                let has_answers = is_mine && self.looks.talk(&pr.id).is_some();
                let answers = has_answers.then(|| domain::Subject::Replies(pr.id.clone()));
                let talk = domain::Subject::Talk(pr.id.clone());
                let works = own_review::works(&subject, pr).into_iter();
                let pages = works.map(|work| domain::Subject::Work(work.id));
                [talk].into_iter().chain(pages).chain(answers).collect()
            }
            (Tab::Agent, _) => {
                let pages = subject.works.iter();
                let pages = pages.map(|work| domain::Subject::Work(work.id));
                let merges = subject.works.iter();
                let merges = merges.filter_map(|work| half_merge::place(work, s));
                pages
                    .chain(merges.map(domain::Subject::HalfMerge))
                    .collect()
            }
            (Tab::Checks, Some(pr)) => of_runs(subject.runs_of(pr).0),
            (Tab::Checks, None) => of_runs(subject.run.into_iter().collect()),
            _ => Vec::new(),
        }
    }

    pub(in crate::ui) fn looks(&self) -> &Looks {
        &self.looks
    }

    pub(in crate::ui) fn looks_mut(&mut self) -> &mut Looks {
        &mut self.looks
    }

    /// Takes what the engine read, and says whether the page reads differently.
    pub fn take_look(&mut self, ask: u64, answer: Result<Box<Content>, String>) -> bool {
        let pr = match self.looks.awaited() {
            Some(domain::Subject::Changes(pr)) => Some(pr.clone()),
            _ => None,
        };
        let is_beside = matches!(
            self.looks.awaited(),
            Some(
                domain::Subject::Talk(_)
                    | domain::Subject::Hints(_)
                    | domain::Subject::Split(_)
                    | domain::Subject::Replies(_)
            )
        );
        let head = |looks: &Looks| {
            let changes = looks.changes(pr.as_ref()?)?;
            Some(changes.head.clone())
        };
        let before = head(&self.looks);
        let is_new = self.looks.answer(ask, answer);
        let has_moved = before.is_some() && before != head(&self.looks);
        if is_new {
            self.prepared = Prepared::default();
        }
        // What comes between the lines doesn't change what is selected.
        if is_new && !is_beside {
            self.picked.end_selection();
        }
        self.moved.extend(pr.filter(|_| has_moved));
        is_new
    }

    /// What to tell the user about the changes in front, once: they may have been
    /// elsewhere when new commits came.
    pub fn news(&mut self) -> Option<String> {
        let arrived = self.arrived.take();
        // Whoever has gone elsewhere in the meantime sees something else.
        let arrived = arrived.filter(|pr| self.tab == Tab::Changes && self.pr() == Some(pr));
        if let Some(pr) = arrived {
            let number = pr.number;
            return Some(format!(
                "#{number} is there now. These are its changes, no longer those of the work folder."
            ));
        }
        let pr = self.pr().filter(|_| self.tab == Tab::Changes)?.clone();
        let is_new = self.moved.remove(&pr);
        is_new.then(|| format!("#{} has new commits. These are its changes now.", pr.number))
    }
}
