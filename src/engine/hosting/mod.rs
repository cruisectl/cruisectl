//! Runs the works of agents in the engine: it starts them, tells them the settings,
//! shows them and passes on what the user wants.

mod answers;
mod branches;
mod checks;
mod criteria;
mod finished;
mod folder_changes;
mod folders;
mod half_merge;
mod live;
mod logins;
mod put_back;
mod real;
mod requests;
mod reviewer;
mod settings;
mod shown;
mod sources;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval, sleep};
use tokio_util::sync::CancellationToken;

use self::branches::BranchCodes;
use self::checks::RepoChecks;
use self::finished::FinishedLooks;
pub(super) use self::folders::{
    AsideFolders, ChangedFolders, FinishedFolders, HalfMerges, RepoGuides,
};
use self::live::{Live, SaveSetup, SaveYes};
pub use self::logins::AgentLogins;
pub(super) use self::real::settings_in;
#[cfg(test)]
pub(super) use self::requests::model_of;
pub(super) use self::requests::{folders_of, projects_of, repos_of};
pub use self::settings::ReadSettings;
pub(super) use self::settings::Reader;
use self::shown::view;
pub(super) use self::shown::whole;
pub(super) use self::sources::hides_key;
#[cfg(test)]
pub(super) use self::{answers::Here, shown::view as seen, sources::Now};
use super::Engine;
use super::state::State;
use super::trouble::Source;
use super::works::{Book, FolderHands, Outside, Settings, StoreBook, WorkState, Works};
use crate::agent::StepRunner;
use crate::config::{Config, Notifications, Sounds};
use crate::domain::work::WorkView;
use crate::store::SavedWork;

/// How often the user sees anew how far a step is.
const BETWEEN_LOOKS: Duration = Duration::from_secs(2);
/// How often somebody looks whether the clock has jumped.
const BETWEEN_CLOCKS: Duration = Duration::from_secs(10);
/// How often the settings are read again, and the logins are looked at.
const PAUSE: Duration = Duration::from_secs(60);
/// The longest pause between two tries to check a login.
const LONGEST_PAUSE: Duration = Duration::from_secs(5 * 60);

/// The works and what the engine needs for them.
pub struct Host {
    works: Works,
    folders: Arc<dyn FolderHands>,
    runner: Arc<dyn StepRunner>,
    logins: Arc<dyn AgentLogins>,
    settings: Reader,
    /// Whether works wait for the settings, or may do so.
    has_waiting: AtomicBool,
    /// For agents in terminals. Without it, there are none.
    live: Option<Live>,
    /// Looks what repos lack. Without it, nobody can ask for that.
    checks: Option<RepoChecks>,
    /// Writes into the settings what the user says yes to. Without it, that isn't possible.
    save_setup: Option<SaveSetup>,
    /// The same for a yes to an agent.
    save_yes: Option<SaveYes>,
    /// What was put aside. Without it, nothing ever is.
    aside: Option<Arc<dyn AsideFolders>>,
    /// What the repos tell everybody who works in them. Without it, nobody knows.
    guides: Option<Arc<dyn RepoGuides>>,
    /// The merges that wait in work folders. Without it, none ever does.
    merges: Option<Arc<dyn HalfMerges>>,
    /// The work folders that can go some day. Without it, none ever does.
    finished: Option<FinishedLooks>,
    /// What work folders have changed. Without it, there are none.
    changed: Option<Arc<dyn ChangedFolders>>,
    ending: CancellationToken,
    codes: BranchCodes,
    /// Whether the logins were looked at since the start.
    is_settled: watch::Sender<bool>,
}

impl Host {
    pub fn new(outside: Outside, logins: Arc<dyn AgentLogins>, settings: ReadSettings) -> Self {
        Self {
            folders: outside.folders.clone(),
            runner: outside.runner.clone(),
            works: Works::new(outside, Settings::default()),
            logins,
            settings: Reader::new(settings),
            // Nobody has looked yet.
            has_waiting: AtomicBool::new(true),
            live: None,
            checks: None,
            save_setup: None,
            save_yes: None,
            aside: None,
            guides: None,
            merges: None,
            finished: None,
            changed: None,
            ending: CancellationToken::new(),
            codes: BranchCodes::default(),
            is_settled: watch::Sender::new(false),
        }
    }

    #[must_use]
    fn saving_setups(self, save: SaveSetup) -> Self {
        Self {
            save_setup: Some(save),
            ..self
        }
    }

    #[must_use]
    fn saving_yes(self, save: SaveYes) -> Self {
        Self {
            save_yes: Some(save),
            ..self
        }
    }

    #[must_use]
    fn with_live(self, live: Live) -> Self {
        Self {
            live: Some(live),
            ..self
        }
    }

    #[must_use]
    pub(super) fn with_aside(self, aside: Arc<dyn AsideFolders>) -> Self {
        Self {
            aside: Some(aside),
            ..self
        }
    }

    #[must_use]
    pub(super) fn with_guides(self, guides: Arc<dyn RepoGuides>) -> Self {
        Self {
            guides: Some(guides),
            ..self
        }
    }

    #[must_use]
    pub(super) fn with_merges(self, merges: Arc<dyn HalfMerges>) -> Self {
        Self {
            merges: Some(merges),
            ..self
        }
    }

    #[must_use]
    pub(super) fn with_finished(self, finished: FinishedLooks) -> Self {
        Self {
            finished: Some(finished),
            ..self
        }
    }

    #[must_use]
    pub(super) fn with_changed(self, changed: Arc<dyn ChangedFolders>) -> Self {
        Self {
            changed: Some(changed),
            ..self
        }
    }
}

impl Engine {
    /// The place where works are saved.
    pub(super) fn book(&self) -> StoreBook {
        let engine = self.weak();
        let store = self.lock().store.shared();
        StoreBook::new(store, self.hidden_in_comments()).telling(move |ready, number| {
            if let Some(engine) = engine.upgrade() {
                engine.learn_mark(ready, number);
            }
        })
    }

    /// Whether an engine before has left works that aren't over, or may have.
    async fn has_open_works(&self) -> bool {
        let is_open = |saved: &SavedWork| !saved.work.phase.is_over();
        self.book().works().await.map_or(true, |works| {
            !works.problems.is_empty() || works.items.iter().any(is_open)
        })
    }

    /// Runs the works until the engine stops. Call it once, when surely no other
    /// engine of this profile runs.
    pub(super) async fn run_works(&self) {
        let Some(host) = self.host() else {
            return;
        };
        let running = async {
            let has_waiting = self.has_open_works().await;
            host.has_waiting.store(has_waiting, Ordering::Relaxed);
            tokio::join!(
                self.look_after_logins(&host),
                self.drive(&host),
                self.follow_running(&host),
                host.folders.clean_up(),
                async {
                    // What an agent has left can be nowhere else until then.
                    self.take_over_left(&host).await;
                    self.look_after_finished(&host).await;
                },
            )
        };
        host.ending.run_until_cancelled(running).await;
    }

    /// Lets no step begin any more, and waits until those that run have ended and are
    /// saved.
    pub(super) async fn close_works(&self) {
        if let Some(host) = self.host() {
            host.ending.cancel();
            let checks = async {
                if let Some(checks) = &host.checks {
                    checks.close().await;
                }
            };
            tokio::join!(host.works.close(), host.close_live(), checks);
            self.show_works(&host);
        }
    }

    /// Settles what an engine before has left, and also what steps leave from now on.
    async fn look_after_logins(&self, host: &Host) {
        let mut pause = PAUSE;
        loop {
            let logins = host.logins.settle().await;
            self.tell(Source::AgentLogins, logins.about.into_iter().collect());
            host.is_settled.send_replace(true);
            sleep(pause).await;
            pause = if logins.is_open {
                (pause * 2).min(LONGEST_PAUSE)
            } else {
                PAUSE
            };
        }
    }

    async fn drive(&self, host: &Host) {
        // A step could begin with a login that isn't good any more, though the good
        // one is still there.
        let mut settled = host.is_settled.subscribe();
        let _ = settled.wait_for(|is_settled| *is_settled).await;
        let mut changed = host.works.changed();
        let mut minutes = interval(PAUSE);
        minutes.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = minutes.tick() => {
                    // Without the settings, a work could do what the user doesn't want.
                    let is_known = self.loop_settings(host).await.is_ok();
                    if is_known && !host.works.is_loaded() {
                        self.start(host).await;
                    }
                }
                _ = changed.changed() => {}
            }
            changed.borrow_and_update();
            self.show_works(host);
        }
    }

    /// Shows how far the steps are that run. A busy agent tells something many times in a
    /// second, and nobody can read that.
    async fn follow_running(&self, host: &Host) {
        let mut running = host.works.running();
        let mut clocks = interval(BETWEEN_CLOCKS);
        clocks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                changed = running.changed() => if changed.is_err() {
                    return;
                },
                _ = clocks.tick() => {
                    // Whatever that moves is a change like any other.
                    host.works.follow_clock();
                    continue;
                }
            }
            let now = running.borrow_and_update().clone();
            self.publish_running(now);
            sleep(BETWEEN_LOOKS).await;
        }
    }

    async fn start(&self, host: &Host) {
        let started = host.works.start().await;
        let problems = started.unwrap_or_else(|error| vec![error.to_string()]);
        let has_waiting = !host.works.is_loaded();
        host.has_waiting.store(has_waiting, Ordering::Relaxed);
        self.tell(Source::Works, problems);
    }

    /// Reads the settings, which count for the works from now on. If they can't be
    /// read, the last ones stay, and the user hears why.
    async fn loop_settings(&self, host: &Host) -> Result<Config, String> {
        let has_waiting = host.has_waiting.load(Ordering::Relaxed);
        let result = host.settings.read(has_waiting).await;
        let why = result.as_ref().err().map(|why| {
            if has_waiting {
                format!("No agent goes on before this is fixed: {why}")
            } else {
                why.clone()
            }
        });
        self.tell(Source::LoopSettings, why.into_iter().collect());
        let (config, settings) = result?;
        host.works.set_settings(settings);
        Ok(config)
    }

    /// What the user wants to be told on the desktop, and with which sounds. `None` if the
    /// settings can't be read, which the works tell the user.
    pub(super) async fn wanted_notifications(&self) -> Option<(Notifications, Sounds)> {
        let (config, _) = self.host()?.settings.read(false).await.ok()?;
        Some((config.notifications, config.sounds.clone()))
    }

    fn show_works(&self, host: &Host) {
        if !host.works.is_loaded() {
            return;
        }
        let queue = host.works.queue();
        let works = host.works.states();
        let judged = works.iter().filter_map(WorkState::judged).collect();
        let works = works.into_iter().map(|state| {
            let asks_copilot = host.works.rules_for(&state.saved).copilot;
            view(state, &queue, asks_copilot)
        });
        let mut works: Vec<WorkView> = works.collect();
        self.change_if(|state| {
            // How far a step is comes by itself, also before the step is seen here. Alone it
            // is no reason to show all anew.
            let running = self.subscribe_running();
            for work in &mut works {
                work.take_running(&running.borrow());
            }
            let works = Some(works);
            let is_new = state.github.set_judged(judged) || state.works != works;
            state.works = works;
            is_new
        });
    }

    /// These are all problems of this source now.
    fn tell(&self, source: Source, problems: Vec<String>) {
        self.change_if(|state| {
            let before = state.trouble.lines(false);
            state.trouble.clear(source);
            state.trouble.add(source, problems);
            state.trouble.lines(false) != before
        });
    }

    /// Shows the state only if something changed, since this is done all the time.
    fn change_if(&self, change: impl FnOnce(&mut State) -> bool) {
        let mut state = self.lock();
        if !state.stop.is_on && change(&mut state) {
            self.publish(&mut state);
        }
    }
}
