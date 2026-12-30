//! Saves works in the database, away from the thread of the engine.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};

use super::entries::ACCEPTED;
use super::findings::Findings;
use super::outside::{Book, Page};
use crate::domain::numbers::{Corrected, WorkRecord};
use crate::domain::rule::{KeptComment, finding_to_keep};
use crate::domain::weakened::Agreed;
use crate::domain::work::{WeakId, WorkId};
use crate::domain::{LogEntry, Person, ReadyBy, ReadyRecord, StoryKey};
use crate::secrets::Hidden;
use crate::store::{
    CommentedPrs, CommentsOfPr, Loaded, LostWork, Note, NoteKind, SavedReady, SavedWork, StepLine,
    Store, StoreError,
};

/// How long to try while another program has locked the database.
const LOCKED_LIMIT: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(100);

/// The store of a profile, which others may use as well.
#[derive(Clone)]
pub struct StoreBook {
    store: Arc<Mutex<Store>>,
    /// The logins that must not be in what outlasts a work.
    hidden: Hidden,
    /// Hears of each saved answer whether a story is ready.
    hears: Option<Hears>,
}

type Hears = Arc<dyn Fn(SavedReady, u64) + Send + Sync>;

/// Two answers that are saved at the same moment can be told the other way round.
static SAVES: AtomicU64 = AtomicU64::new(0);

/// A higher number is a later save. Take it while nobody else can save.
pub fn number_of_save() -> u64 {
    SAVES.fetch_add(1, Ordering::Relaxed) + 1
}

impl StoreBook {
    pub fn new(store: Arc<Mutex<Store>>, hidden: Hidden) -> Self {
        Self {
            store,
            hidden,
            hears: None,
        }
    }

    /// The number tells which of two answers was saved later.
    #[must_use]
    pub fn telling(self, hears: impl Fn(SavedReady, u64) + Send + Sync + 'static) -> Self {
        Self {
            hears: Some(Arc::new(hears)),
            ..self
        }
    }

    /// What is known about a story of this site.
    pub async fn ready_of(
        &self,
        site: &str,
        story: &StoryKey,
    ) -> Result<Option<ReadyRecord>, StoreError> {
        self.ready(site.into(), story.clone()).await
    }

    /// Saves this answer unless what is saved by now counts more, and returns the one that
    /// counts. `before` is what was known when somebody began to look.
    pub async fn keep_ready(
        &self,
        found: SavedReady,
        before: Option<ReadyRecord>,
    ) -> Result<ReadyRecord, StoreError> {
        let (told, counts) = self
            .call(move |store| {
                let kept = store.ready_record(&found.site, &found.story)?;
                let is_newer =
                    |kept: &ReadyRecord| kept.is_newer_than(&found.record, before.as_ref());
                // The user speaks about the story as it is right now.
                let is_mine = found.record.by == ReadyBy::Me;
                if !is_mine && kept.as_ref().is_some_and(is_newer) {
                    return Ok((None, found.record.clone()));
                }
                let record = if is_mine {
                    found.record.clone().over(kept)
                } else {
                    let record = found.record.clone().or_kept(kept, &found.record.story);
                    record.unwrap_or_else(|| found.record.clone())
                };
                let saved = SavedReady {
                    record: record.clone(),
                    ..found.clone()
                };
                store.save_ready(&saved)?;
                Ok((Some((saved, number_of_save())), record))
            })
            .await?;
        if let Some((hears, told)) = self.hears.as_ref().zip(told) {
            let (saved, number) = told;
            hears(saved, number);
        }
        Ok(counts)
    }

    /// The same answer with another time, unless there is a newer answer by now.
    pub async fn renew_ready(&self, old: SavedReady, new: SavedReady) -> Result<(), StoreError> {
        self.call(move |store| {
            let saved = store.ready_record(&old.site, &old.story)?;
            if saved.is_some_and(|saved| saved == old.record) {
                store.save_ready(&new)?;
            }
            Ok(())
        })
        .await
    }

    /// The comments of reviews in this repo that this person has read, each with the time when
    /// it was kept. Findings of works that are still there aren't kept yet, but they count too.
    pub async fn review_comments(
        &self,
        whose: &str,
        repo: &str,
    ) -> Result<Loaded<(KeptComment, Timestamp)>, StoreError> {
        let (whose, repo) = (whose.to_string(), repo.to_string());
        let hidden = self.hidden.clone();
        self.call(move |store| {
            let mut known = store.kept_comments(&whose, &repo)?;
            for saved in store.works()?.items {
                let pr = saved.work.pr.as_ref();
                let is_here = pr.is_some_and(|pr| pr.repo.eq_ignore_ascii_case(&repo));
                if !is_here || saved.beside.me.as_ref() != Some(&whose) {
                    continue;
                }
                match findings_of(store, &saved, &hidden)? {
                    Some(found) => {
                        let since = saved.work.since;
                        let found = found.into_iter().map(|comment| (comment, since));
                        known.items.extend(found);
                    }
                    None => known.problems.push(format!(
                        "What the reviewer found for {} can't be read any more.",
                        saved.work.story
                    )),
                }
            }
            Ok(known)
        })
        .await
    }

    /// What is known about the pull requests of these comments.
    pub async fn commented_prs(&self, whose: &str, repo: &str) -> Result<CommentedPrs, StoreError> {
        let (whose, repo) = (whose.to_string(), repo.to_string());
        self.call(move |store| store.commented_prs(&whose, &repo))
            .await
    }

    /// Uses the store for this, away from the thread of the engine.
    pub(in crate::engine) async fn call<T: Send + 'static>(
        &self,
        call: impl Fn(&mut Store) -> Result<T, StoreError> + Send + Sync + 'static,
    ) -> Result<T, StoreError> {
        let began = Instant::now();
        let call = Arc::new(call);
        loop {
            let (store, once) = (self.store.clone(), call.clone());
            let result = spawn_blocking(move || {
                // A panic leaves the database as it was before or after a write.
                once(&mut store.lock().unwrap_or_else(PoisonError::into_inner))
            });
            match result.await.unwrap_or(Err(StoreError::Interrupted)) {
                Err(error) if error.is_locked() && began.elapsed() < LOCKED_LIMIT => {
                    sleep(PAUSE).await;
                }
                result => return result,
            }
        }
    }
}

#[async_trait]
impl Book for StoreBook {
    async fn works(&self) -> Result<Loaded<SavedWork>, StoreError> {
        self.call(|store| store.works()).await
    }

    async fn lost(&self) -> Result<Vec<LostWork>, StoreError> {
        self.call(|store| store.lost_works()).await
    }

    async fn queue(&self) -> Result<Loaded<WorkId>, StoreError> {
        self.call(|store| store.queue()).await
    }

    async fn records(&self) -> Result<Loaded<WorkRecord>, StoreError> {
        self.call(|store| store.work_records()).await
    }

    async fn steps(&self, work: WorkId) -> Result<Loaded<StepLine>, StoreError> {
        self.call(move |store| store.work_steps(work)).await
    }

    async fn notes(&self, kind: NoteKind, work: WorkId) -> Result<Loaded<Note>, StoreError> {
        self.call(move |store| store.notes(kind, work)).await
    }

    async fn accepted(&self, work: WorkId) -> Result<Vec<(WeakId, Agreed)>, StoreError> {
        let notes = self.notes(NoteKind::Accepted, work);
        // What can't be read is asked about once more.
        let notes = notes.await?.items.into_iter();
        let notes = notes.filter(|note| note.version == ACCEPTED);
        let agreed = notes.filter_map(|note| {
            let agreed = serde_json::from_value(note.json).ok()?;
            Some((WeakId(note.id), agreed))
        });
        Ok(agreed.collect())
    }

    async fn ready(
        &self,
        site: String,
        story: StoryKey,
    ) -> Result<Option<ReadyRecord>, StoreError> {
        self.call(move |store| store.ready_record(&site, &story))
            .await
    }

    async fn save_ready(&self, ready: SavedReady) -> Result<(), StoreError> {
        let told = ready.clone();
        let save = move |store: &mut Store| {
            store.save_ready(&ready)?;
            Ok(number_of_save())
        };
        let number = self.call(save).await?;
        if let Some(hears) = &self.hears {
            hears(told, number);
        }
        Ok(())
    }

    async fn save(&self, page: Page) -> Result<(), StoreError> {
        self.call(move |store| {
            let Page {
                saved,
                lines,
                notes,
                record,
                noticed,
            } = &page;
            store.save_work_with(saved, lines, notes, record.as_ref(), noticed)
        })
        .await
    }

    async fn save_corrected(&self, work: WorkId, corrected: Corrected) -> Result<(), StoreError> {
        self.call(move |store| store.save_corrected(work, corrected))
            .await
    }

    async fn keep(&self, work: WorkId, kind: NoteKind, note: Note) -> Result<(), StoreError> {
        let notes = [note];
        self.call(move |store| store.save_notes(kind, work, &notes))
            .await
    }

    async fn forget(&self, work: WorkId, lines: Vec<LogEntry>) -> Result<(), StoreError> {
        let hidden = self.hidden.clone();
        self.call(move |store| {
            let mut works = store.works()?.items.into_iter();
            if let Some(saved) = works.find(|saved| saved.work.id == work) {
                keep_for_rules(store, &saved, &hidden)?;
            }
            store.forget_work(work, &lines)
        })
        .await
    }

    async fn save_queue(&self, queue: Vec<WorkId>) -> Result<(), StoreError> {
        self.call(move |store| store.save_queue(&queue)).await
    }
}

/// What was found for this work, and what the user was told about its story. Without the work,
/// nobody else has it, and rules of the repo can come from it later.
fn keep_for_rules(store: &mut Store, saved: &SavedWork, hidden: &Hidden) -> Result<(), StoreError> {
    // After a logout, nothing of GitHub may come back.
    let me = store.load::<Person>()?.items;
    let whose = saved.beside.me.clone();
    let whose = whose.filter(|whose| me.iter().any(|me| me.id == *whose));
    let own = saved.work.pr.as_ref();
    if saved.beside.only_here {
        let now = Timestamp::now();
        let story = (&saved.work.story, saved.beside.account.as_ref());
        store.keep_promise(story, own, whose.as_deref(), now)?;
    }
    let Some((pr, whose)) = own.cloned().zip(whose) else {
        return Ok(());
    };
    let Some(comments) = findings_of(store, saved, hidden)? else {
        return Ok(());
    };
    store.keep_comments(&CommentsOfPr {
        whose,
        comments,
        pr,
        is_whole: false,
        named: None,
        read_at: Timestamp::now(),
    })
}

/// What our own reviewer has found in the pull request of this work. `None` if some of it can't
/// be read: a finding that the user has rejected could look like one that counts.
fn findings_of(
    store: &Store,
    saved: &SavedWork,
    hidden: &Hidden,
) -> Result<Option<Vec<KeptComment>>, StoreError> {
    let Some(pr) = &saved.work.pr else {
        return Ok(Some(Vec::new()));
    };
    let notes = store.notes(NoteKind::Finding, saved.work.id)?;
    let known = Findings::of(&notes, &saved.work);
    if !known.is_complete {
        return Ok(None);
    }
    let since = saved.work.since;
    let hide = |text: &str| hidden.redact(text);
    let comments = known
        .own()
        .filter_map(|it| finding_to_keep(pr, it, since, hide));
    Ok(Some(comments.collect()))
}
