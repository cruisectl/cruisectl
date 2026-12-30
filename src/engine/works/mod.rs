//! Drives the works of the automatic loop, each by itself.
//!
//! What to do is decided in [`crate::domain::work`]. Here a work is loaded, saved
//! and moved on, and its orders are carried out. A step begins only after the work
//! says so on disk. If anything ends in between, the next start looks what became
//! of it before it does anything again.

mod agree;
mod agreed;
mod answers;
mod app_place;
mod book;
mod bots;
mod build;
mod carry_out;
mod deeds;
mod drive;
mod entries;
mod evidence;
mod facts;
mod farewell;
mod findings;
mod first_tests;
mod fix;
mod found_places;
mod judged;
mod left;
mod look_up;
mod noticed;
mod old;
mod open_points;
mod outside;
mod own_commits;
mod page;
mod people;
mod plan;
mod proofs;
mod questions;
mod readiness;
mod reasons;
mod record;
pub(in crate::engine) mod review;
mod reword;
mod saying;
mod seen_notes;
mod seen_trial;
mod sent;
mod settle;
mod shelf;
mod test_run;
#[cfg(test)]
pub(super) mod tests;
mod texts;
mod tidy_up;
mod try_app;
mod wake;
mod words;

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use uuid::Uuid;

pub use self::app_place::{
    AppFault, AppPlace, BrokenApp, ChangedFiles, FileStamp, FileStamps, ReadyApp, TrialRequest,
};
pub use self::book::{StoreBook, number_of_save};
pub(super) use self::bots::is_trusted;
pub(super) use self::carry_out::run_notes;
use self::drive::{Driver, MISTAKE, Mail, NOTHING_CHANGED, Said, trouble};
pub use self::evidence::{KnownPictures, Pictures};
pub use self::farewell::{Farewell, farewell};
use self::findings::Findings;
pub use self::outside::{
    AnswerChange, Answers, Assignment, Book, Changed, Clock, Cut, Failure, FolderHands, Folders,
    Given, Guide, LocalIssues, LoopCommit, Newest, OR_DROP, Outside, Page, PartStart, Prepared,
    Readied, Reading, RealClock, RepoTemplate, Reviewer, Script, Settings, Start, TestRun, Tested,
};
pub use self::proofs::Around;
use self::readiness::Anyway;
pub use self::readiness::{Asked, FirstLook, Judge};
pub(super) use self::review::compared;
pub(super) use self::settle::{make_safe, safe_change};
use self::shelf::Hub;
pub use self::shelf::WorkState;
pub(super) use self::test_run::why_not_set_up;
pub use self::test_run::{seen_now, why_app_not_known};
pub(super) use self::texts::no_kind;
pub use self::texts::{PrMeans, ReasonTurn};
pub use self::tidy_up::tidy_up_task;
pub(crate) use self::try_app::reader_of;
pub use self::words::{Means, Sources, Words};
use crate::clean::clean;
use crate::domain::noticed::StepNoticed;
use crate::domain::review::{Decision, Said as UserWords};
use crate::domain::work::{
    Event, Hold, LeftOver, LoopRules, MOST_PICKED, NotNoted, NotPicked, Noted, Open, PartOf,
    Picked, Running, WeakId, Wish, Work, WorkId,
};
use crate::domain::{Actor, JiraAccount, StoryKey, push_first};
use crate::store::{Beside, Loaded, NoteKind, SavedWork, StoreError};

const LOADING: &str = "cruisectl is still loading. Try again in a moment.";
const GONE: &str = "This work isn't there any more.";
const ENDING: &str = "cruisectl is ending, so nothing was changed. Try again after the next start.";
const TOO_MANY_NOTES: &str =
    "The agent can have 30 notes at once. Leave some out and send them later.";
const TOO_LONG_NOTES: &str = "The agent can have 40,000 characters of notes at once. Leave some \
    out or make them shorter.";
const NOT_OVER: &str = "This work isn't over. Drop it first.";
/// For an answer to what the user saw, if it is something else by now.
pub const MOVED_ON: &str =
    "This work has moved on since you looked, so nothing was changed. Look at it again.";
const STILL_ENDS: &str =
    "Its last step is still ending, so nothing was changed. Try again in a moment.";
/// Once a work is over, only a start of the engine looks for the end of its step.
const NO_END: &str = "Nobody can tell whether its last step has ended, so nothing was changed. The \
    next start of the engine looks again: close cruisectl, run cruisectl stop, and open it.";
const HAS_BEGUN: &str =
    "This work doesn't wait to begin any more, so it has no place in the queue.";
/// Without the work, the one that was split would never know how its part has ended.
const NOT_HEARD: &str = "The work that was split hasn't heard yet how this part of it ended, so \
    nothing was changed. Try again in a moment. If that doesn't help, close cruisectl, run \
    cruisectl stop, and open it.";
const IS_SPLIT: &str = "This work was split, so its parts go to the team first. Nothing was sent.";
const NO_TEXT: &str = "This comment has no text.";
const HAS_COMMENT: &str = "The agent has this comment already.";
const NO_REASON: &str = "Write why this is fine. Nothing was changed.";
const NO_QUEUE: &str = "Could not read in which order new works begin, so the oldest comes first. \
     Move them if you want another order.";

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

/// All works of a profile. They stop at once when this is dropped, as if the
/// engine had been killed.
pub struct Works {
    hub: Arc<Hub>,
    tasks: Mutex<JoinSet<()>>,
    proofs: proofs::Memory,
}

impl Works {
    pub fn new(outside: Outside, settings: Settings) -> Self {
        Self {
            hub: Arc::new(Hub::new(outside, settings)),
            tasks: Mutex::default(),
            proofs: proofs::Memory::default(),
        }
    }

    /// Loads all works and lets them go on. Call it once, when surely no other
    /// engine of this profile runs. Returns what couldn't be read, for the user.
    pub async fn start(&self) -> Result<Vec<String>, StoreError> {
        let _alone = self.hub.entrance.lock().await;
        if self.hub.closing.is_cancelled() {
            return Ok(Vec::new());
        }
        let book = &self.hub.outside.book;
        let works = book.works().await?;
        let lost = book.lost().await?;
        let records = book.records().await?;
        let queue = book.queue().await.unwrap_or_else(|_| Loaded {
            items: Vec::new(),
            problems: vec![NO_QUEUE.into()],
        });
        if self.hub.closing.is_cancelled() {
            return Ok(Vec::new());
        }
        self.hub.set_queue(queue.items);
        self.hub.set_lost(lost);
        if !records.problems.is_empty() {
            // Whoever looks at the figures hears of it.
            tracing::warn!("some records of works can't be read");
        }
        let records = records.items.into_iter();
        let mut records: HashMap<_, _> = records.map(|record| (record.work, record)).collect();
        for saved in works.items {
            let record = records.remove(&saved.work.id);
            self.drive(saved, |driver| driver.after_restart(record));
        }
        self.spawn(wake::wake(self.hub.clone()));
        self.spawn(old::forget_old(self.hub.clone()));
        self.hub.is_loaded.store(true, Ordering::Release);
        Ok([works.problems, queue.problems].concat())
    }

    fn drive(&self, saved: SavedWork, begin: impl FnOnce(Driver) -> Driver) {
        let (sender, mail) = mpsc::unbounded_channel();
        self.hub.put(saved.clone(), sender);
        let driver = Driver::new(self.hub.clone(), saved, mail);
        self.spawn(begin(driver).drive());
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        tasks.spawn(task);
    }

    /// Before that, nobody knows which works there are.
    pub fn is_loaded(&self) -> bool {
        self.hub.is_loaded.load(Ordering::Acquire)
    }

    fn check_loaded(&self) -> Result<(), String> {
        self.is_loaded().then_some(()).ok_or_else(|| LOADING.into())
    }

    /// Puts a story at the end of the queue. An error is for the user.
    pub async fn add(&self, new: NewWork) -> Result<WorkId, String> {
        let _alone = self.hub.entrance.lock().await;
        self.check_loaded()?;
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
        let saved = SavedWork { work, beside };
        let page = Page {
            saved: saved.clone(),
            lines: Vec::new(),
            notes: Vec::new(),
            record: None,
            noticed: StepNoticed::default(),
        };
        let book = &self.hub.outside.book;
        book.save(page).await.map_err(|error| trouble(&error))?;
        self.drive(saved, |driver| driver);
        if self.save_queue(self.hub.queue()).await.is_err() {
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
        let states = self.states();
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

    /// Moves a work that hasn't begun to this place among those that wait. An error
    /// is for the user.
    pub async fn move_to(&self, id: WorkId, place: usize) -> Result<(), String> {
        let _alone = self.hub.entrance.lock().await;
        self.check_loaded()?;
        if self.hub.mail_of(id).is_none() {
            return Err(GONE.into());
        }
        let mut queue = self.hub.queue();
        let Some(old) = queue.iter().position(|other| *other == id) else {
            return Err(HAS_BEGUN.into());
        };
        queue.remove(old);
        queue.insert(place.min(queue.len()), id);
        self.save_queue(queue).await
    }

    async fn save_queue(&self, queue: Vec<WorkId>) -> Result<(), String> {
        let saved = self.hub.outside.book.save_queue(queue.clone()).await;
        saved.map_err(|error| trouble(&error))?;
        self.hub.set_queue(queue);
        Ok(())
    }

    /// Tells a work what the user wants. It counts once this returns without an
    /// error, which is for the user.
    pub async fn wish(&self, id: WorkId, wish: Wish) -> Result<(), String> {
        let anyway = Anyway::of(&self.hub, id, &wish);
        self.send(id, wish, Said::Nothing).await?;
        if let Some(anyway) = anyway {
            anyway.remember(&self.hub).await;
        }
        Ok(())
    }

    /// Lets nothing begin before the work hears what became of its pull request. An error is
    /// for the user, and then the work goes on.
    pub async fn stand_still(&self, id: WorkId) -> Result<(), String> {
        let states = self.states();
        let state = states.iter().find(|state| state.saved.work.id == id);
        let work = &state.ok_or(GONE)?.saved.work;
        if work.is_pushing() {
            return Err(push_first(work.hold.is_some()).into());
        }
        if work.is_split() {
            return Err(IS_SPLIT.into());
        }
        self.wish(id, Wish::StandStill).await
    }

    pub fn is_sending(&self, id: WorkId) -> bool {
        let is_it = |state: &WorkState| state.saved.work.id == id && state.saved.work.is_sending;
        self.states().iter().any(is_it)
    }

    /// Lets these weakened checks pass. The reason is saved with them, and others read it
    /// in the pull request.
    pub async fn accept(
        &self,
        id: WorkId,
        checks: Vec<WeakId>,
        reason: &str,
    ) -> Result<(), String> {
        if clean(reason).trim().is_empty() {
            return Err(NO_REASON.into());
        }
        let said = Said::Reason(reason.to_string());
        self.send(id, Wish::Accept(checks), said).await
    }

    /// Has a finding fixed that the agent has rejected or was never asked to fix, or leaves
    /// it for a reason. That counts more than what any agent says about it.
    pub async fn decide(&self, id: WorkId, point: Open, decision: Decision) -> Result<(), String> {
        self.check_loaded()?;
        let states = self.states();
        let state = states.iter().find(|state| state.saved.work.id == id);
        let work = &state.ok_or(GONE)?.saved.work;
        if work.phase.is_over() {
            return Err(NOTHING_CHANGED.into());
        }
        let notes = self.hub.outside.book.notes(NoteKind::Finding, id).await;
        let notes = notes.map_err(|error| trouble(&error))?;
        let known = Findings::of(&notes, work);
        let finding = known.decided(work, &point, &decision)?;
        let is_wanted = decision == Decision::Wants;
        let now = self.hub.outside.clock.now();
        let note = known.decision_note(&point, &finding, decision, now);
        let wish = Wish::Decide { point, is_wanted };
        self.send(id, wish, Said::Decisions(vec![note])).await
    }

    /// Leaves all that our agents have found, and that the question names, for this reason.
    pub async fn leave_rest(&self, id: WorkId, reason: UserWords) -> Result<(), String> {
        self.check_loaded()?;
        let states = self.states();
        let state = states.iter().find(|state| state.saved.work.id == id);
        let work = &state.ok_or(GONE)?.saved.work;
        let asked = work.hold.as_ref().map(Hold::findings_to_leave);
        let asked = asked.filter(|asked| !asked.is_empty());
        let asked = asked.ok_or(NOTHING_CHANGED)?;
        let notes = self.hub.outside.book.notes(NoteKind::Finding, id).await;
        let notes = notes.map_err(|error| trouble(&error))?;
        let known = Findings::of(&notes, work);
        let now = self.hub.outside.clock.now();
        let decision = Decision::Rejects(reason);
        let note = |point: &Open| {
            let finding = known.decided(work, point, &decision)?;
            Ok(known.decision_note(point, &finding, decision.clone(), now))
        };
        let notes = asked.iter().map(note).collect::<Result<_, String>>()?;
        self.send(id, Wish::LeaveRest(asked), Said::Decisions(notes))
            .await
    }

    /// Has an agent look into this comment of a person.
    pub async fn pick(&self, id: WorkId, comment: Picked) -> Result<(), String> {
        self.check_loaded()?;
        let comment = comment.tidy();
        let states = self.states();
        let state = states.iter().find(|state| state.saved.work.id == id);
        let work = &state.ok_or(GONE)?.saved.work;
        if let Some(why) = work.why_not_picked(&comment) {
            return Err(match why {
                NotPicked::Empty => NO_TEXT.into(),
                NotPicked::Known => HAS_COMMENT.into(),
                NotPicked::TooMany => format!(
                    "The agent has {MOST_PICKED} comments that it hasn't looked into yet. Give it \
                     more once it is done with those."
                ),
                NotPicked::NotNow => NOTHING_CHANGED.into(),
            });
        }
        self.wish(id, Wish::Pick(comment)).await
    }

    /// Sends a work back with these notes of the user, and with a text if there is one. Those
    /// that its agent has already are not given again.
    pub async fn send_notes(
        &self,
        id: WorkId,
        text: String,
        notes: Vec<Noted>,
    ) -> Result<(), String> {
        self.check_loaded()?;
        let states = self.states();
        let state = states.iter().find(|state| state.saved.work.id == id);
        let work = &state.ok_or(GONE)?.saved.work;
        let notes = work.new_notes(notes);
        if let Some(why) = work.why_not_noted(&notes) {
            return Err(match why {
                NotNoted::NotNow => NOTHING_CHANGED,
                NotNoted::TooMany => TOO_MANY_NOTES,
                NotNoted::TooLong => TOO_LONG_NOTES,
            }
            .into());
        }
        if notes.is_empty() && clean(&text).trim().is_empty() {
            return Ok(());
        }
        self.wish(id, Wish::SendNotes { text, notes }).await
    }

    /// Gives a work back that the user had taken over, with the files that are in its
    /// folder now.
    pub async fn hand_back(&self, id: WorkId) -> Result<(), String> {
        self.check_loaded()?;
        let states = self.states();
        let state = states.iter().find(|state| state.saved.work.id == id);
        let work = &state.ok_or(GONE)?.saved.work;
        if work.hold != Some(Hold::TakenOver) {
            return Err(NOTHING_CHANGED.into());
        }
        let place = work.place();
        // The step that the user has cut short can still be at its end.
        let _folder = self.hub.folder(&place).await;
        let since = work
            .head
            .as_ref()
            .or(work.base.as_ref())
            .ok_or(NOTHING_CHANGED)?;
        let back = self.hub.outside.folders.given_back(&place, since).await;
        let back = back.map_err(|failure| {
            let why = clean(&failure.why);
            format!("{why}. You still have the work. Put that right, then hand it back again.")
        })?;
        self.wish(id, Wish::HandBack(back)).await
    }

    /// Takes a work that is over off the lists, if the user saw all that it leaves behind:
    /// it still is as it was at `seen`, with this `left`. Its steps and its record stay in
    /// the database. It touches no folder, no branch and no pull request.
    pub async fn forget(
        &self,
        id: WorkId,
        seen: Timestamp,
        left: Option<&LeftOver>,
    ) -> Result<(), String> {
        // Whoever closes the works waits until this is done.
        let _alone = self.hub.entrance.lock().await;
        self.check_loaded()?;
        if self.hub.closing.is_cancelled() {
            return Err(ENDING.into());
        }
        let mut states = self.states().into_iter();
        let state = states.find(|state| state.saved.work.id == id);
        let state = state.ok_or(GONE)?;
        let work = &state.saved.work;
        if !work.phase.is_over() {
            return Err(NOT_OVER.into());
        }
        // Without the work, nobody would know of the program in its folder.
        if state.is_busy {
            return Err(STILL_ENDS.into());
        }
        if work.step.is_some() {
            return Err(NO_END.into());
        }
        if self.hub.waits_for(work) {
            return Err(NOT_HEARD.into());
        }
        // The last step can end long after the work, which changes only what is left.
        if work.since != seen || work.left_over().as_ref() != left {
            return Err(MOVED_ON.into());
        }
        let outside = &self.hub.outside;
        let gone = outside.pictures.forget(id).await;
        gone.map_err(|why| {
            let folder = outside.pictures.folder_of(id);
            format!(
                "The pictures of this work could not be deleted, so it stays. Try again, or delete \
                 {} yourself first. {why}",
                clean(&folder.to_string_lossy())
            )
        })?;
        let lines = farewell(&state.saved, Actor::Me, outside.clock.now());
        let forgotten = outside.book.forget(id, lines);
        forgotten.await.map_err(|error| trouble(&error))?;
        self.hub.remove(id);
        Ok(())
    }

    async fn send(&self, id: WorkId, wish: Wish, said: Said) -> Result<(), String> {
        self.check_loaded()?;
        let mail = self.hub.mail_of(id).ok_or(GONE)?;
        let (sender, saved) = oneshot::channel();
        let event = Event::User(wish);
        let done = Some(sender);
        // It has no driver if the engine is about to end, or after a mistake.
        let unheard = || {
            let is_closing = self.hub.closing.is_cancelled();
            if is_closing { ENDING } else { MISTAKE }.to_string()
        };
        mail.send(Mail { event, done, said })
            .map_err(|_| unheard())?;
        saved.await.unwrap_or_else(|_| Err(unheard()))
    }

    pub fn states(&self) -> Vec<WorkState> {
        self.hub.states()
    }

    /// The order in which the works that wait begin.
    pub fn queue(&self) -> Vec<WorkId> {
        self.hub.queue()
    }

    /// Gives a sign whenever something about a work is new.
    pub fn changed(&self) -> watch::Receiver<u64> {
        self.hub.changed.subscribe()
    }

    /// The steps that run now. Gives a sign whenever an agent tells something.
    pub fn running(&self) -> watch::Receiver<Vec<(WorkId, Running)>> {
        self.hub.running.subscribe()
    }

    /// Has to be done now and then, since nobody tells when the clock jumps.
    pub fn follow_clock(&self) {
        self.hub.follow_clock();
    }

    /// What counts for this work now.
    pub fn rules_for(&self, saved: &SavedWork) -> LoopRules {
        self.hub.rules_for(saved)
    }

    pub fn set_settings(&self, settings: Settings) {
        if self.hub.settings() != settings {
            self.hub.set_settings(settings);
        }
    }

    /// Lets no step begin any more, stops those that run and waits until their
    /// ends are saved. The next start goes on with them.
    pub async fn close(&self) {
        self.hub.closing.cancel();
        // Whoever loads or adds a work has to be done with it, or its driver would be
        // missed here.
        let _alone = self.hub.entrance.lock().await;
        let mut tasks = {
            let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *tasks)
        };
        while tasks.join_next().await.is_some() {}
    }
}
