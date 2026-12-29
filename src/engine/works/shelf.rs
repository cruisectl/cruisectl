//! All works as they are saved, for those who look at them.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::{SignedDuration, Timestamp};
use tokio::sync::{Mutex as TurnMutex, OwnedMutexGuard, Semaphore, mpsc::UnboundedSender, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::drive::{Mail, trouble};
use super::outside::{Outside, Settings};
use crate::agent::News;
use crate::domain::work::{AgentNow, LoopRules, Phase, Running, Step, Work, WorkId, WorkPlace};
use crate::store::{LostWork, SavedWork};

/// So many works may look up at once what became of their steps after a start.
const LOOKS_AT_ONCE: usize = 2;

/// Less than this isn't worth a word to all windows. A clock is set right a bit at a time.
const SMALL_JUMP: SignedDuration = SignedDuration::from_secs(5);

/// A work as others see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkState {
    /// As it was saved last.
    pub saved: SavedWork,
    /// Why it does nothing although it could, for the user.
    pub trouble: Option<String>,
    /// Whether a step runs or is being looked up. While it does, nobody else may
    /// use the folder.
    pub is_busy: bool,
}

/// A step that runs. It counts as ended once this is gone.
pub(super) struct Runs {
    hub: Arc<Hub>,
    work: WorkId,
}

impl Drop for Runs {
    fn drop(&mut self) {
        let work = self.work;
        let is_other = |(id, _): &(WorkId, Running)| *id != work;
        self.hub.running.send_modify(|all| all.retain(is_other));
    }
}

struct Entry {
    state: WorkState,
    /// Why its next part can't begin. Its own driver knows nothing of that.
    part_trouble: Option<String>,
    mail: UnboundedSender<Mail>,
}

#[derive(Default)]
struct Shelf {
    entries: Vec<Entry>,
    queue: Vec<WorkId>,
    /// The works that can't be read.
    lost: Vec<LostWork>,
}

/// What the works share.
pub(super) struct Hub {
    pub outside: Outside,
    pub looks: Semaphore,
    pub closing: CancellationToken,
    /// Its number says nothing but that something is new.
    pub changed: watch::Sender<u64>,
    /// The steps that run. They have a sign of their own, since their agents tell something all
    /// the time.
    pub running: watch::Sender<Vec<(WorkId, Running)>>,
    /// The same moment on the clock and in the time by which the limits of steps count. That
    /// one stands still while the computer sleeps.
    moment: Mutex<(Timestamp, Instant)>,
    settings: Mutex<Settings>,
    shelf: Mutex<Shelf>,
    /// Whoever loads or adds works or changes the queue has to be alone.
    pub entrance: TurnMutex<()>,
    /// Before that, nobody knows which works there are.
    pub is_loaded: AtomicBool,
    folders: Mutex<Vec<(Branch, Arc<TurnMutex<()>>)>>,
}

/// Each branch of a repo has one folder. GitHub doesn't tell repos apart by
/// large and small letters.
#[derive(Clone, PartialEq, Eq)]
struct Branch {
    repo: String,
    branch: String,
}

impl Branch {
    fn of(place: &WorkPlace) -> Self {
        Self {
            repo: place.repo.to_ascii_lowercase(),
            branch: place.branch.clone(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing in here panics halfway through a change.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hub {
    pub fn new(outside: Outside, settings: Settings) -> Self {
        let moment = (outside.clock.now(), Instant::now());
        Self {
            outside,
            moment: Mutex::new(moment),
            looks: Semaphore::new(LOOKS_AT_ONCE),
            closing: CancellationToken::new(),
            changed: watch::Sender::new(0),
            running: watch::Sender::default(),
            settings: Mutex::new(settings),
            shelf: Mutex::default(),
            entrance: TurnMutex::default(),
            is_loaded: AtomicBool::new(false),
            folders: Mutex::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn set_settings(&self, settings: Settings) {
        *lock(&self.settings) = settings;
        self.has_changed();
    }

    pub fn rules_for(&self, saved: &SavedWork) -> LoopRules {
        lock(&self.settings).rules_for(saved)
    }

    fn has_changed(&self) {
        self.changed
            .send_modify(|number| *number = number.wrapping_add(1));
    }

    /// A step of this work begins now.
    pub fn runs(self: &Arc<Self>, work: WorkId, step: Step) -> Runs {
        let running = Running {
            step,
            began: self.time(),
            limit: None,
            heard: None,
            agent: AgentNow::default(),
        };
        self.running.send_modify(|all| {
            all.retain(|(id, _)| *id != work);
            all.push((work, running));
        });
        let hub = Arc::clone(self);
        Runs { hub, work }
    }

    /// Its agent begins now, and may take so many seconds.
    pub fn agent_begins(&self, work: WorkId, limit: u64) {
        let now = self.time();
        self.change_running(work, |running| {
            *running = Running {
                step: running.step,
                began: now,
                limit: Some(limit),
                heard: None,
                agent: AgentNow::default(),
            };
        });
    }

    pub fn agent_told(&self, work: WorkId, agent: AgentNow, news: News) {
        let now = self.time();
        self.change_running(work, |running| {
            if news == News::Line {
                running.heard = Some(now);
            }
            running.agent = agent;
        });
    }

    /// The time for a step that runs. Its other times follow the clock first.
    fn time(&self) -> Timestamp {
        self.follow_clock();
        self.outside.clock.now()
    }

    /// Moves the times of all steps that run if the clock went on alone, such as while the
    /// computer slept, or if somebody has set it. Else a step would look longer than it is.
    pub fn follow_clock(&self) {
        let mut moment = lock(&self.moment);
        let (clock, then) = *moment;
        let (now, passed) = (self.outside.clock.now(), then.elapsed());
        let passed = SignedDuration::try_from(passed).unwrap_or(SignedDuration::MAX);
        let jump = now.duration_since(clock).saturating_sub(passed);
        if jump.abs() < SMALL_JUMP {
            return;
        }
        *moment = (now, Instant::now());
        let moved = |time: Timestamp| time.saturating_add(jump).unwrap_or(time);
        self.running.send_if_modified(|all| {
            for (_, running) in &mut *all {
                running.began = moved(running.began);
                running.heard = running.heard.map(moved);
            }
            !all.is_empty()
        });
    }

    fn change_running(&self, work: WorkId, change: impl FnOnce(&mut Running)) {
        self.running.send_if_modified(|all| {
            let its = all.iter_mut().find(|(id, _)| *id == work);
            its.map(|(_, running)| change(running)).is_some()
        });
    }

    pub fn put(&self, saved: SavedWork, mail: UnboundedSender<Mail>) {
        let state = WorkState {
            // Its driver looks first what became of it.
            is_busy: saved.work.step.is_some(),
            saved,
            trouble: None,
        };
        lock(&self.shelf).entries.push(Entry {
            state,
            part_trouble: None,
            mail,
        });
        self.has_changed();
    }

    /// Whether a work that was split still has to hear how this one ended.
    pub fn waits_for(&self, part: &Work) -> bool {
        let states = self.states();
        let mut works = states.iter().map(|state| &state.saved.work);
        works.any(|work| work.waits_for(part))
    }

    /// Its driver ends too, as nobody can send it anything any more.
    pub fn remove(&self, id: WorkId) {
        let is_other = |entry: &Entry| entry.state.saved.work.id != id;
        lock(&self.shelf).entries.retain(is_other);
        self.has_changed();
    }

    pub fn states(&self) -> Vec<WorkState> {
        let shelf = lock(&self.shelf);
        shelf
            .entries
            .iter()
            .map(|entry| {
                let state = entry.state.clone();
                let trouble = state.trouble.or_else(|| entry.part_trouble.clone());
                WorkState { trouble, ..state }
            })
            .collect()
    }

    /// The works that wait to begin, in the order in which they will. Those without
    /// a place come last.
    pub fn queue(&self) -> Vec<WorkId> {
        let shelf = lock(&self.shelf);
        let works = shelf.entries.iter().map(|entry| &entry.state.saved.work);
        let waiting = works.filter(|work| work.phase == Phase::Queued);
        let mut waiting: Vec<WorkId> = waiting.map(|work| work.id).collect();
        let place = |id: &WorkId| shelf.queue.iter().position(|other| other == id);
        waiting.sort_by_key(|id| place(id).unwrap_or(usize::MAX));
        waiting
    }

    /// The works that count for the number of agents and pull requests.
    pub fn works_in_use(&self) -> Vec<SavedWork> {
        let shelf = lock(&self.shelf);
        // After a mistake of ours nobody drives a work any more, and its agent has
        // ended. But colleagues still see its pull request.
        let is_in_use = |entry: &&Entry| {
            !entry.mail.is_closed() || entry.state.saved.work.phase == Phase::WithTeam
        };
        let entries = shelf.entries.iter().filter(is_in_use);
        entries.map(|entry| entry.state.saved.clone()).collect()
    }

    pub fn set_queue(&self, queue: Vec<WorkId>) {
        lock(&self.shelf).queue = queue;
        self.has_changed();
    }

    pub async fn save_queue(&self, queue: Vec<WorkId>) -> Result<(), String> {
        let saved = self.outside.book.save_queue(queue.clone()).await;
        saved.map_err(|error| trouble(&error))?;
        self.set_queue(queue);
        Ok(())
    }

    pub fn set_lost(&self, lost: Vec<LostWork>) {
        lock(&self.shelf).lost = lost;
    }

    /// The branch of a work that can't be read, if it has had this folder or this story.
    pub fn lost_branch(&self, place: &WorkPlace, up_to_key: &str) -> Option<String> {
        let shelf = lock(&self.shelf);
        let mut lost = shelf.lost.iter();
        let lost = lost.find(|lost| {
            let is_same =
                lost.branch == place.branch || is_branch_of_same_story(lost, place, up_to_key);
            is_same && lost.repo.eq_ignore_ascii_case(&place.repo)
        });
        lost.map(|lost| lost.branch.clone())
    }

    pub fn mail_of(&self, id: WorkId) -> Option<UnboundedSender<Mail>> {
        let shelf = lock(&self.shelf);
        let mut entries = shelf.entries.iter();
        let entry = entries.find(|entry| entry.state.saved.work.id == id);
        entry.map(|entry| entry.mail.clone())
    }

    /// Changes the state of a work, and tells the others if it is another one now.
    fn change(&self, id: WorkId, change: impl FnOnce(&mut WorkState)) {
        let mut shelf = lock(&self.shelf);
        let mut entries = shelf.entries.iter_mut();
        let Some(entry) = entries.find(|entry| entry.state.saved.work.id == id) else {
            return;
        };
        let before = entry.state.clone();
        change(&mut entry.state);
        let is_new = entry.state != before;
        drop(shelf);
        if is_new {
            self.has_changed();
        }
    }

    /// Both at once, or somebody could take a folder for free in between.
    pub fn publish(&self, saved: &SavedWork, is_busy: bool) {
        self.change(saved.work.id, |state| {
            state.saved = saved.clone();
            state.is_busy = is_busy;
        });
    }

    pub fn set_trouble(&self, id: WorkId, trouble: Option<String>) {
        self.change(id, |state| state.trouble = trouble);
    }

    pub fn set_part_trouble(&self, id: WorkId, trouble: Option<String>) {
        let mut shelf = lock(&self.shelf);
        let mut entries = shelf.entries.iter_mut();
        let entry = entries.find(|entry| entry.state.saved.work.id == id);
        let Some(entry) = entry.filter(|entry| entry.part_trouble != trouble) else {
            return;
        };
        entry.part_trouble = trouble;
        drop(shelf);
        self.has_changed();
    }

    pub fn set_busy(&self, id: WorkId, is_busy: bool) {
        self.change(id, |state| state.is_busy = is_busy);
    }

    /// The other work that has this folder and isn't over yet.
    pub fn owner(&self, place: &WorkPlace) -> Option<WorkPlace> {
        let shelf = lock(&self.shelf);
        let works = shelf.entries.iter().map(|entry| &entry.state.saved.work);
        let places = works.filter(|work| !work.phase.is_over()).map(Work::place);
        let mut others = places.filter(|other| other.id != place.id);
        others.find(|other| Branch::of(other) == Branch::of(place))
    }

    /// Waits until nothing else happens in the folder. It is free again when this
    /// is dropped.
    pub async fn folder(&self, place: &WorkPlace) -> OwnedMutexGuard<()> {
        let branch = Branch::of(place);
        let turn = {
            let mut folders = lock(&self.folders);
            let known = folders.iter().find(|(known, _)| *known == branch);
            let known = known.map(|(_, turn)| turn.clone());
            known.unwrap_or_else(|| {
                let turn = Arc::<TurnMutex<()>>::default();
                folders.push((branch, turn.clone()));
                turn
            })
        };
        turn.lock_owned().await
    }
}

/// Whether it had this story, and the setting for branches is still the same up to the key.
/// What comes after the key can be the title, which only a repo that isn't public has there.
fn is_branch_of_same_story(lost: &LostWork, place: &WorkPlace, up_to_key: &str) -> bool {
    let branch = lost.branch.to_ascii_lowercase();
    lost.story == place.story && branch.starts_with(&up_to_key.to_ascii_lowercase())
}
