//! An engine in the made-up world, which can die and start again.

use tempfile::TempDir;

use super::*;
use crate::secrets::Hidden;

/// Longer than anything here takes.
const FOREVER: Duration = Duration::from_secs(100 * 60 * 60);

/// The database, in which the engine can die too.
pub struct Fused {
    book: StoreBook,
    world: Arc<World>,
    pub is_full: AtomicBool,
    /// Only texts for the pull request can't be saved.
    pub is_without_texts: AtomicBool,
    /// Saving a work takes a moment.
    pub is_slow: AtomicBool,
}

impl Fused {
    /// As SQLite says it.
    fn has_space(&self) -> Result<(), StoreError> {
        space(!self.is_full.load(Ordering::Relaxed))
    }
}

fn space(is_there: bool) -> Result<(), StoreError> {
    let full = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL);
    let full = rusqlite::Error::SqliteFailure(full, None);
    if is_there { Ok(()) } else { Err(full.into()) }
}

#[async_trait]
impl Book for Fused {
    async fn works(&self) -> Result<Loaded<SavedWork>, StoreError> {
        if self.is_slow.load(Ordering::Relaxed) {
            sleep(SHORT).await;
        }
        self.book.works().await
    }

    async fn lost(&self) -> Result<Vec<LostWork>, StoreError> {
        self.book.lost().await
    }

    async fn queue(&self) -> Result<Loaded<WorkId>, StoreError> {
        self.book.queue().await
    }

    async fn records(&self) -> Result<Loaded<WorkRecord>, StoreError> {
        self.book.records().await
    }

    async fn steps(&self, work: WorkId) -> Result<Loaded<StepLine>, StoreError> {
        self.book.steps(work).await
    }

    async fn notes(&self, kind: NoteKind, work: WorkId) -> Result<Loaded<Note>, StoreError> {
        self.book.notes(kind, work).await
    }

    async fn accepted(&self, work: WorkId) -> Result<Vec<(WeakId, Agreed)>, StoreError> {
        self.book.accepted(work).await
    }

    async fn ready(
        &self,
        site: String,
        story: StoryKey,
    ) -> Result<Option<ReadyRecord>, StoreError> {
        self.book.ready(site, story).await
    }

    async fn save_ready(&self, ready: SavedReady) -> Result<(), StoreError> {
        self.world.point().await;
        self.has_space()?;
        self.book.save_ready(ready).await?;
        self.world.point().await;
        Ok(())
    }

    async fn save(&self, page: Page) -> Result<(), StoreError> {
        self.world.point().await;
        if self.is_slow.load(Ordering::Relaxed) {
            sleep(SHORT).await;
        }
        self.has_space()?;
        self.book.save(page).await?;
        self.world.point().await;
        Ok(())
    }

    async fn save_corrected(&self, work: WorkId, corrected: Corrected) -> Result<(), StoreError> {
        self.world.point().await;
        self.has_space()?;
        self.book.save_corrected(work, corrected).await?;
        self.world.point().await;
        Ok(())
    }

    async fn keep(&self, work: WorkId, kind: NoteKind, note: Note) -> Result<(), StoreError> {
        self.world.point().await;
        self.has_space()?;
        space(!self.is_without_texts.load(Ordering::Relaxed))?;
        self.book.keep(work, kind, note).await?;
        self.world.point().await;
        Ok(())
    }

    async fn forget(&self, work: WorkId, lines: Vec<LogEntry>) -> Result<(), StoreError> {
        self.world.point().await;
        if self.is_slow.load(Ordering::Relaxed) {
            sleep(SHORT).await;
        }
        self.has_space()?;
        self.book.forget(work, lines).await?;
        self.world.point().await;
        Ok(())
    }

    async fn save_queue(&self, queue: Vec<WorkId>) -> Result<(), StoreError> {
        self.has_space()?;
        self.book.save_queue(queue).await
    }
}

pub struct Stage {
    pub world: Arc<World>,
    pub store: Arc<Mutex<Store>>,
    pub book: Arc<Fused>,
    pub works: Works,
    settings: Settings,
    /// Agents that get the words of real works, if there are any.
    pub team: Option<Arc<Team>>,
    _dir: TempDir,
}

/// All that can be asked for on the way.
pub fn settings() -> Settings {
    let rules = LoopRules {
        copilot: true,
        ..LoopRules::default()
    };
    Settings {
        rules,
        ..Settings::default()
    }
}

/// All that is made up. The book is the real one.
pub(in crate::engine) fn outside(world: &Arc<World>, book: Arc<dyn Book>) -> Outside {
    Outside {
        runner: world.clone(),
        folders: world.clone(),
        github: world.clone(),
        hands: world.clone(),
        clock: world.clone(),
        script: world.clone(),
        book,
        pictures: Arc::new(Pictures::new(world.data.path())),
    }
}

fn works(
    world: &Arc<World>,
    book: &Arc<Fused>,
    settings: &Settings,
    team: Option<&Arc<Team>>,
) -> Works {
    let outside = outside(world, book.clone());
    let outside = match team {
        Some(team) => team.in_place_of(outside, world),
        None => outside,
    };
    Works::new(outside, settings.clone())
}

pub fn new_work(number: usize) -> NewWork {
    NewWork {
        story: fixtures::key(&format!("PAY-{number}")),
        repo: "shop/pay".into(),
        branch: format!("feat/pay-{number}"),
        up_to_key: format!("feat/pay-{number}"),
        part: None,
        beside: Beside {
            me: Some(ME.into()),
            ..Beside::default()
        },
    }
}

impl Stage {
    /// Before the first start.
    pub fn new(plan: Plan, settings: Settings) -> Self {
        Self::with_team(plan, settings, None)
    }

    pub fn with_team(plan: Plan, settings: Settings, team: Option<Arc<Team>>) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = Store::open(&dir.path().join("data.db")).expect("open");
        let store = Arc::new(Mutex::new(store));
        let world = Arc::new(World::new(plan));
        let book = Arc::new(Fused {
            book: StoreBook::new(store.clone(), Hidden::default()),
            world: world.clone(),
            is_full: AtomicBool::new(false),
            is_without_texts: AtomicBool::new(false),
            is_slow: AtomicBool::new(false),
        });
        Self {
            works: works(&world, &book, &settings, team.as_ref()),
            world,
            store,
            book,
            settings,
            team,
            _dir: dir,
        }
    }

    /// With works that have just been handed over.
    pub async fn with(plan: Plan, settings: Settings, count: usize) -> (Self, Vec<WorkId>) {
        let stage = Self::new(plan, settings);
        stage.start().await;
        let mut ids = Vec::new();
        for number in 1..=count {
            ids.push(stage.works.add(new_work(number)).await.expect("add"));
        }
        (stage, ids)
    }

    pub async fn start(&self) {
        let problems = self.works.start().await.expect("start");
        assert_eq!(problems, Vec::<String>::new());
    }

    /// Kills the engine and starts the next one.
    pub async fn restart(&mut self) {
        self.kill();
        self.start().await;
    }

    /// Kills the engine. The next one is there, but it hasn't loaded anything.
    pub fn kill(&mut self) {
        self.works = works(&self.world, &self.book, &self.settings, self.team.as_ref());
    }

    /// Changes the database behind the back of the engine.
    pub fn damage(&self, sql: &str) {
        let path = self.store.lock().expect("the store").path().to_path_buf();
        let other = rusqlite::Connection::open(path).expect("open");
        other.execute_batch(sql).expect("damage");
    }

    pub fn state(&self, id: WorkId) -> WorkState {
        let states = self.works.states();
        let mut states = states.into_iter();
        let state = states.find(|state| state.saved.work.id == id);
        state.expect("a work")
    }

    pub fn work(&self, id: WorkId) -> Work {
        self.state(id).saved.work
    }

    /// Waits until this is true for the work.
    pub async fn until(&self, id: WorkId, what: &str, is_true: impl Fn(&WorkState) -> bool) {
        let mut changed = self.works.changed();
        let wait = async {
            while !is_true(&self.state(id)) {
                changed.changed().await.expect("an engine");
            }
        };
        if tokio::time::timeout(FOREVER, wait).await.is_err() {
            let work = self.work(id);
            panic!(
                "never {what}: {:?} {:?} {:?}",
                work.phase, work.hold, work.wait
            );
        }
    }

    /// The same for what no change of a work tells.
    pub async fn until_soon(&self, id: WorkId, is_true: impl Fn(&WorkState) -> bool) {
        let wait = async {
            while !is_true(&self.state(id)) {
                sleep(Duration::from_millis(10)).await;
            }
        };
        let end = tokio::time::timeout(FOREVER, wait).await;
        end.expect("it never came");
    }

    pub async fn until_step(&self, id: WorkId, step: Step) {
        let is_there = |state: &WorkState| {
            let open = state.saved.work.step.as_ref();
            open.is_some_and(|record| record.step == step && record.attempt > 0) && state.is_busy
        };
        self.until(id, &format!("{step:?}"), is_there).await;
    }

    pub async fn until_phase(&self, id: WorkId, phase: Phase) {
        let is_there = |state: &WorkState| state.saved.work.phase == phase;
        self.until(id, &format!("{phase:?}"), is_there).await;
    }

    pub async fn until_held(&self, id: WorkId) -> Hold {
        self.until(id, "held", |state| state.saved.work.hold.is_some())
            .await;
        self.work(id).hold.expect("a hold")
    }

    pub async fn wish(&self, id: WorkId, wish: Wish) {
        self.works.wish(id, wish).await.expect("saved");
    }

    pub fn steps(&self, id: WorkId) -> Vec<crate::store::StepLine> {
        let store = self.store.lock().expect("the store");
        store.work_steps(id).expect("load").items
    }

    /// The words that real works get.
    pub fn words(&self) -> Words {
        Words {
            sources: self.team.clone().expect("a team"),
            folders: self.world.clone(),
            book: self.book.clone(),
            github: self.world.clone(),
            answers: self.world.clone(),
            clock: self.world.clone(),
            hidden: self.team.as_ref().expect("a team").hidden.clone(),
            reasons: ReasonTurn::default(),
        }
    }

    /// How the work went, as it is on disk.
    pub fn record(&self, id: WorkId) -> Option<WorkRecord> {
        let store = self.store.lock().expect("the store");
        let records = store.work_records().expect("load");
        assert_eq!(records.problems, Vec::<String>::new());
        let mut records = records.items.into_iter();
        records.find(|record| record.work == id)
    }

    /// What agents have noticed, as it is on disk, and what is missing there.
    pub fn noticed(&self) -> (Vec<Noticed>, Vec<NoticedGap>) {
        let store = self.store.lock().expect("the store");
        let noticed = store.noticed().expect("load");
        assert_eq!(noticed.problems, Vec::<String>::new());
        (noticed.items, store.noticed_gaps().expect("load").items)
    }

    /// What is on disk about the work.
    pub fn saved(&self, id: WorkId) -> SavedWork {
        let store = self.store.lock().expect("the store");
        let works = store.works().expect("load").items;
        let mut works = works.into_iter();
        works.find(|saved| saved.work.id == id).expect("a work")
    }
}
