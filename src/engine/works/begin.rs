//! Adds a work and lets it go on by itself.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

use super::agreed;
use super::drive::{Driver, trouble};
use super::shelf::Hub;
use super::{ENDING, LOADING, Page};
use crate::clean::clean;
use crate::domain::noticed::StepNoticed;
use crate::domain::work::{PartOf, Work, WorkId};
use crate::domain::{JiraAccount, StoryKey};
use crate::store::{Beside, NoteKind, SavedWork};

/// All that runs for the works.
pub(super) type Tasks = Mutex<JoinSet<()>>;

/// A story that the user hands over.
#[derive(Clone, Debug)]
pub struct NewWork {
    pub story: StoryKey,
    pub repo: String,
    pub branch: String,
    /// The branch that the settings would give it now, without what comes after the key.
    pub up_to_key: String,
    /// If it is a part of a work that was split.
    pub part: Option<PartOf>,
    pub beside: Beside,
}

/// Lets works begin. It doesn't keep the tasks alive, so one of them can have it too.
#[derive(Clone)]
pub(super) struct Starter {
    pub hub: Arc<Hub>,
    pub tasks: Weak<Tasks>,
}

impl Starter {
    pub fn drive(&self, saved: SavedWork, begin: impl FnOnce(Driver) -> Driver) {
        let (sender, mail) = mpsc::unbounded_channel();
        self.hub.put(saved.clone(), sender);
        let driver = Driver::new(self.hub.clone(), saved, mail);
        self.spawn(begin(driver).drive());
    }

    pub fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        // Without the works, nothing may run any more.
        if let Some(tasks) = self.tasks.upgrade() {
            let mut tasks = tasks.lock().unwrap_or_else(PoisonError::into_inner);
            tasks.spawn(task);
        }
    }

    /// Puts a story at the end of the queue. An error is for the user.
    pub async fn add(&self, new: NewWork) -> Result<WorkId, String> {
        let _alone = self.hub.entrance.lock().await;
        if !self.hub.is_loaded.load(Ordering::Acquire) {
            return Err(LOADING.into());
        }
        if self.hub.closing.is_cancelled() {
            return Err(ENDING.into());
        }
        let id = WorkId(Uuid::new_v4());
        let now = self.hub.outside.clock.now();
        let work = Work {
            part: new.part,
            ..Work::new(id, new.story, new.repo, new.branch, now)
        };
        if let Some(owner) = self.hub.owner(&work.place()) {
            return Err(format!(
                "{} already works on the branch {}. Finish or drop that first.",
                owner.story.0, owner.branch
            ));
        }
        if let Some(branch) = self.hub.lost_branch(&work.place(), &new.up_to_key) {
            return Err(format!(
                "An earlier work on the branch {} of {} can't be read, so nobody knows how far \
                 it came. Look at that branch. If you want to begin anew, put something new at \
                 the start of \"branch\" for this repo in your settings.",
                clean(&branch),
                clean(&work.repo)
            ));
        }
        if let Some(why) = self.why_not_beside_others(&work, new.beside.account.as_ref()) {
            return Err(why);
        }
        let mut beside = new.beside;
        if work.story.own_task().is_some() {
            // It belongs to no site, and nothing of it may get to Jira.
            beside.account = None;
        }
        let book = &self.hub.outside.book;
        let checks = match work.part {
            Some(part) => {
                let notes = book.notes(NoteKind::Proof, part.split).await;
                agreed::for_part(&notes.map_err(|error| error.to_string())?)
            }
            None => None,
        };
        let saved = SavedWork { work, beside };
        let page = Page {
            saved: saved.clone(),
            lines: Vec::new(),
            notes: checks
                .map(|note| (NoteKind::Proof, note))
                .into_iter()
                .collect(),
            record: None,
            noticed: StepNoticed::default(),
        };
        book.save(page).await.map_err(|error| trouble(&error))?;
        self.drive(saved, |driver| driver);
        if self.hub.save_queue(self.hub.queue()).await.is_err() {
            // Without a place in it, the work comes last, which is right too.
            tracing::warn!("the queue of the works could not be saved");
        }
        Ok(id)
    }

    /// Why it can't begin, for the user. A story has one work that isn't over, whatever its
    /// branch is called. Only one that was split has another beside it: the part that comes
    /// next.
    fn why_not_beside_others(&self, new: &Work, account: Option<&JiraAccount>) -> Option<String> {
        let is_same_site = |saved: &SavedWork| match (&saved.beside.account, account) {
            (Some(its), Some(new)) => its.has_same_site(new),
            (its, new) => its.is_none() && new.is_none(),
        };
        let states = self.hub.states();
        let others = states.iter().map(|state| &state.saved);
        let others = others.filter(|saved| {
            is_same_site(saved) && saved.work.story == new.story && !saved.work.phase.is_over()
        });
        let is_split = |saved: &&SavedWork| Some(saved.work.id) == new.part.map(|part| part.split);
        let (split, others): (Vec<_>, Vec<_>) = others.partition(is_split);
        let story = clean(&new.story.0);
        if !others.is_empty() {
            return Some(format!(
                "{story} is with an agent already. Finish or drop that first."
            ));
        }
        let part = new.part?;
        let is_wanted = |saved: &SavedWork| {
            let is_its_repo = saved.work.repo.eq_ignore_ascii_case(&new.repo);
            let works = states.iter().map(|state| &state.saved.work);
            is_its_repo && saved.work.part_to_begin(works) == Some(part.number)
        };
        let is_wanted = split.first().is_some_and(|saved| is_wanted(saved));
        (!is_wanted).then(|| {
            format!("Nobody waits for this part of {story}. Look at the work that was split.")
        })
    }
}
