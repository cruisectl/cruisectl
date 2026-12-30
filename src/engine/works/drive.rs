//! Drives one work: an event, what follows from it, the save, and only then the
//! deed.

use std::collections::VecDeque;
use std::future::{Future, pending};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::agreed::{AboutChecks, answered, instead_of_going_on, settled, with_check};
use super::carry_out::{Task, TextNow, carry_out};
use super::entries::{
    accepted, agreed, learned, lines, with_login, with_secrets, with_text, with_word,
    without_request,
};
use super::look_up::look_up;
use super::outside::{Book, Page};
use super::record::{Change, with_clean_point};
use super::shelf::Hub;
use crate::domain::Fingerprint;
use crate::domain::found_places::FoundPlaces;
use crate::domain::noticed::StepNoticed;
use crate::domain::numbers::{Model, WorkRecord};
use crate::domain::weakened::SeenChange;
use crate::domain::work::{
    Event, Hold, LoopRules, Next, Order, Phase, PriceBefore, RunNotes, Spent, Step, StepRecord,
    Wish, Work, WorkId, WorkPlace, after_restart, inspect_anew, next,
};
use crate::store::{
    Beside, Note, NoteKind, SavedWork, SentDeed, StoreError, StoryCheck, ToldStory, TrialSecrets,
};

/// How long a deed waits for the time of GitHub. Without it, one whose answer
/// gets lost can be harder to find.
const TIME_LIMIT: Duration = Duration::from_secs(10);

pub(super) const NOTHING_CHANGED: &str = "That isn't possible at this point, so nothing was changed. \
     Look at the work again.";
/// After a mistake of ours.
pub(super) const MISTAKE: &str = "Something went wrong with this work. Restart cruisectl to go on.";

/// Something for a work. The sender hears whether it was saved, and gets an error
/// too if it changed nothing.
pub(super) struct Mail {
    pub event: Event,
    pub done: Option<oneshot::Sender<Result<(), String>>>,
    pub said: Said,
}

/// What the user says besides a wish. It is saved together with it.
pub(super) enum Said {
    Nothing,
    /// Why weakened checks are fine.
    Reason(String),
    /// About findings, one for each.
    Decisions(Vec<Note>),
}

/// What came of an order.
pub(super) struct Outcome {
    pub event: Event,
    /// What the conversation has cost by now.
    pub price: Option<(Uuid, PriceBefore)>,
    pub run: Option<RunNotes>,
    /// The agent of this run could start programs, and did begin.
    pub ran_programs: bool,
    /// The model of an agent that could write files, or plan them.
    pub model: Option<Model>,
    /// The story that the agent was told.
    pub story: Option<ToldStory>,
    /// What an inspection has found.
    pub weakened: Option<Vec<SeenChange>>,
    /// The story as it was looked at to find out whether it is ready.
    pub checked: Option<Fingerprint>,
    pub text: Option<TextNow>,
    /// What an agent has said about the checks for the criteria.
    pub about_checks: Option<AboutChecks>,
    pub notes: Vec<(NoteKind, Note)>,
    /// The event names changes that are gone since a setup.
    pub has_lost: bool,
    /// Files that may hold secrets, which the event asks about.
    pub new_secrets: Vec<String>,
    /// The same, if it asks for the program that tries the app.
    pub trial_secrets: Option<TrialSecrets>,
    /// What an agent has noticed outside of its story.
    pub noticed: StepNoticed,
    pub found_places: Option<FoundPlaces>,
}

impl From<Event> for Outcome {
    fn from(event: Event) -> Self {
        Self {
            event,
            price: None,
            run: None,
            ran_programs: false,
            model: None,
            story: None,
            weakened: None,
            checked: None,
            text: None,
            about_checks: None,
            notes: Vec::new(),
            has_lost: false,
            new_secrets: Vec::new(),
            trial_secrets: None,
            noticed: StepNoticed::default(),
            found_places: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Step(Uuid),
    Look(Uuid),
    Facts,
}

struct Running {
    what: Doing,
    stop: CancellationToken,
    end: Pin<Box<dyn Future<Output = Outcome> + Send>>,
}

pub(super) enum News {
    /// The engine has just started.
    Restart,
    Outcome(Box<Outcome>),
    Mail(Box<Mail>),
}

impl News {
    /// What happened outside, so that nobody will tell it again.
    fn has_to_stay(&self) -> bool {
        let Self::Outcome(outcome) = self else {
            return matches!(self, Self::Restart);
        };
        matches!(outcome.event, Event::Ended { .. } | Event::Found { .. })
    }
}

pub(super) struct Driver {
    hub: Arc<Hub>,
    saved: SavedWork,
    /// How it went so far, as it was saved with it.
    record: Option<WorkRecord>,
    mail: UnboundedReceiver<Mail>,
    /// What happened and couldn't be saved yet, the oldest first.
    news: VecDeque<News>,
    /// The newest order that nobody has begun with.
    order: Option<Order>,
    /// What the conversation of the ordered step had cost before it.
    price: PriceBefore,
    running: Option<Running>,
    looked_at_github: Option<Timestamp>,
    /// The first look after a start waits for its turn.
    is_restart: bool,
    is_closing: bool,
}

impl Driver {
    pub fn new(hub: Arc<Hub>, saved: SavedWork, mail: UnboundedReceiver<Mail>) -> Self {
        Self {
            hub,
            saved,
            record: None,
            mail,
            news: VecDeque::new(),
            order: None,
            price: PriceBefore::Unknown,
            running: None,
            looked_at_github: None,
            is_restart: false,
            is_closing: false,
        }
    }

    /// For a work that an earlier engine has left.
    pub fn after_restart(self, record: Option<WorkRecord>) -> Self {
        Self {
            record,
            news: VecDeque::from([News::Restart]),
            is_restart: true,
            ..self
        }
    }

    pub async fn drive(mut self) {
        let _watch = Watch(self.hub.clone(), self.id());
        self.work_off().await;
        loop {
            self.begin();
            if self.is_closing && self.running.is_none() {
                return;
            }
            let closing = self.hub.closing.clone();
            tokio::select! {
                biased;
                () = closing.cancelled(), if !self.is_closing => self.close(),
                outcome = end_of(&mut self.running) => {
                    self.running = None;
                    self.news.push_back(News::Outcome(Box::new(outcome)));
                }
                mail = self.mail.recv(), if !self.is_closing => match mail {
                    Some(mail) => self.news.push_back(News::Mail(Box::new(mail))),
                    None => return,
                },
            }
            self.work_off().await;
        }
    }

    fn id(&self) -> WorkId {
        self.saved.work.id
    }

    /// Lets a step come to its end. All else only looks, and is done again later.
    fn close(&mut self) {
        self.is_closing = true;
        match &self.running {
            Some(Running {
                what: Doing::Step(_),
                stop,
                ..
            }) => stop.cancel(),
            _ => self.running = None,
        }
    }

    /// Takes in the news one by one. If one can't be saved, those behind it wait,
    /// since they may only be true after it.
    async fn work_off(&mut self) {
        while let Some(news) = self.news.pop_front() {
            let is_new = match self.take(&news).await {
                Ok(is_new) => is_new,
                Err(error) => {
                    tracing::warn!("a work could not be saved, so it waits");
                    let trouble = trouble(&error);
                    self.news.push_front(news);
                    self.give_up(&trouble);
                    self.hub.set_trouble(self.id(), Some(trouble));
                    return;
                }
            };
            if let News::Mail(mail) = news {
                let nothing = || Err(NOTHING_CHANGED.into());
                answer(*mail, if is_new { Ok(()) } else { nothing() });
            }
        }
        self.hub.set_trouble(self.id(), None);
    }

    /// Keeps only what nobody will tell again.
    fn give_up(&mut self, trouble: &str) {
        let (kept, others) = std::mem::take(&mut self.news)
            .into_iter()
            .partition(News::has_to_stay);
        self.news = kept;
        for news in others {
            if let News::Mail(mail) = news {
                answer(*mail, Err(trouble.into()));
            }
        }
    }

    /// Finds out what follows from the news, and saves it. Only then it counts.
    /// Returns whether anything follows.
    async fn take(&mut self, news: &News) -> Result<bool, StoreError> {
        let now = self.hub.outside.clock.now();
        let before = &self.saved;
        let rules = self.hub.rules_for(before);
        let (event, outcome) = match news {
            News::Restart => (None, None),
            News::Mail(mail) => (Some(&mail.event), None),
            News::Outcome(outcome) => (Some(&outcome.event), Some(&**outcome)),
        };
        let (settled, list) = about_checks(&self.hub, before, event, outcome)
            .await?
            .unzip();
        let event = settled.as_ref().or(event);
        let Next { work, order } = match event {
            Some(event) => next(&before.work, event, &rules, now),
            None => begun_again(before, &rules, now),
        };
        let mut work = with_text(work, outcome);
        let order = order.or_else(|| self.look_at_github(&work, event, now));
        if order == Some(Order::Stop) {
            // It ends even if this can't be saved: that does no harm.
            self.stop_step();
        }
        let beside = learned(&before.beside, &before.work, outcome);
        let beside = with_secrets(beside, outcome, &work);
        let beside = without_request(beside, &before.work, event, &work);
        let beside = with_login(beside, &before.work, event);
        let beside = with_clean_point(beside, self.record.as_ref(), &work, now);
        let mut beside = with_word(beside, &before.work, event, &work, now);
        let mut price = self.price;
        if let Some(Order::Do(record)) = &order {
            if self.is_closing {
                // The next start finds that nothing was done, and that is no
                // failed try.
                work.step = work.step.map(stopped);
            }
            // Nothing begins any more, so there is nothing to look for later either.
            if !self.is_closing {
                price = prepare(&self.hub, &mut beside, record, work.spent).await;
            }
        }
        let mut notes = notes_of(news, &before.work, &mut beside, now);
        let book = &*self.hub.outside.book;
        let answered = answered(book, &before.work, event, &work).await?;
        let set = with_check(book, &before.work, event).await?;
        let lists = list.flatten().into_iter().chain(answered).chain(set);
        notes.extend(lists.map(|list| (NoteKind::Proof, list)));
        let saved = SavedWork { work, beside };
        let lines = lines(&before.work, event, &saved.work, now);
        let has_changed = saved != *before || !lines.is_empty() || !notes.is_empty();
        let is_new = has_changed || order.is_some();
        let change = Change {
            before,
            after: &saved,
            event,
            model: outcome.and_then(|outcome| outcome.model.as_ref()),
            now,
        };
        let record = change.record(self.record.as_ref());
        if has_changed {
            let page = Page {
                saved: saved.clone(),
                lines,
                notes,
                record: record.clone(),
                noticed: outcome.map_or_else(StepNoticed::default, |it| it.noticed.clone()),
            };
            self.hub.outside.book.save(page).await?;
            self.saved = saved;
        } else {
            save_corrected(
                &*self.hub.outside.book,
                self.record.as_ref(),
                record.as_ref(),
            )
            .await?;
        }
        // The rest of a new record waits for the next change. To save it now would also replace
        // what can't be read of the work, and the user hasn't said yet that this is fine.
        self.record = record;
        self.price = price;
        told_of_lost(&self.hub, news, &self.saved.work.place()).await;
        if matches!(event, Some(Event::Facts(_))) {
            self.looked_at_github = Some(now);
        }
        let is_decision =
            matches!(news, News::Mail(mail) if matches!(mail.said, Said::Decisions(_)));
        let is_sent = matches!(event, Some(Event::User(Wish::Sent(_) | Wish::MaybeSent)));
        if (is_decision || is_sent)
            && self
                .running
                .as_ref()
                .is_some_and(|it| it.what == Doing::Facts)
        {
            // They can be from before the decision, and would ask for it once more. Or they
            // would say that the pull request is still a draft.
            self.running = None;
        }
        self.accept(order);
        self.hub.publish(&self.saved, self.is_busy());
        Ok(is_new)
    }

    /// Works that wait for people have to hear from GitHub too, and only a look
    /// can tell that a pull request was merged.
    fn look_at_github(&self, work: &Work, event: Option<&Event>, now: Timestamp) -> Option<Order> {
        let is_due = self.looked_at_github.is_none_or(|last| {
            let gap = now.duration_since(last);
            gap >= work.time_between_facts(now) || gap.is_negative()
        });
        let is_open = matches!(work.phase, Phase::Checking | Phase::Clean | Phase::WithTeam);
        let is_free = work.step.is_none() && work.hold != Some(Hold::TakenOver);
        let is_wanted = event == Some(&Event::Time) && is_due && is_open && is_free;
        (is_wanted && work.pr.is_some()).then_some(Order::ReadFacts)
    }

    /// Whether something of a step runs, or is about to.
    fn is_busy(&self) -> bool {
        let doing = self.running.as_ref().map(|running| running.what);
        matches!(doing, Some(Doing::Step(_) | Doing::Look(_)))
            || matches!(self.order, Some(Order::Do(_) | Order::LookUp(_)))
    }

    fn stop_step(&self) {
        if let Some(Running {
            what: Doing::Step(_),
            stop,
            ..
        }) = &self.running
        {
            stop.cancel();
        }
    }

    /// The newest order counts.
    fn accept(&mut self, order: Option<Order>) {
        let doing = self.running.as_ref().map(|running| running.what);
        match (order, doing) {
            // Facts that are read anew every minute would never come if GitHub is
            // slow.
            (None, _) | (Some(Order::ReadFacts), Some(Doing::Facts)) => {}
            // Its end answers.
            (Some(Order::Stop), Some(Doing::Step(_) | Doing::Look(_))) => self.order = None,
            // Nothing runs that could be stopped, but it has to be known what the
            // step did.
            (Some(Order::Stop), _) => {
                self.running = None;
                self.order = self.saved.work.step.clone().map(Order::LookUp);
            }
            (Some(Order::LookUp(record)), Some(Doing::Look(id))) if record.id == id => {}
            (Some(order), doing) => {
                if doing == Some(Doing::Facts) {
                    // They would be from before this step.
                    self.running = None;
                }
                self.order = Some(order);
            }
        }
    }

    /// Begins with the order if nothing else runs, and if it still fits.
    fn begin(&mut self) {
        if self.running.is_some() || self.is_closing {
            return;
        }
        let open = self.saved.work.step.as_ref().map(|record| record.id);
        let (hub, saved) = (self.hub.clone(), self.saved.clone());
        let stop = CancellationToken::new();
        let (what, end): (_, Pin<Box<dyn Future<Output = Outcome> + Send>>) =
            match self.order.take() {
                Some(Order::Do(record)) if open == Some(record.id) => {
                    let what = Doing::Step(record.id);
                    let task = Task {
                        hub,
                        saved,
                        record,
                        price: self.price,
                        stop: stop.clone(),
                    };
                    (what, Box::pin(carry_out(task)))
                }
                Some(Order::LookUp(record)) if open == Some(record.id) => {
                    let what = Doing::Look(record.id);
                    let is_restart = std::mem::take(&mut self.is_restart);
                    (what, Box::pin(look(hub, saved, record, is_restart)))
                }
                Some(Order::ReadFacts) if open.is_none() => {
                    (Doing::Facts, Box::pin(read_facts(hub, saved)))
                }
                _ => {
                    self.hub.set_busy(self.id(), false);
                    return;
                }
            };
        self.running = Some(Running { what, stop, end });
        self.hub.set_busy(self.id(), self.is_busy());
    }
}

/// Notes what a step needs to be found or counted later. Returns what its
/// conversation had cost before.
async fn prepare(hub: &Hub, beside: &mut Beside, record: &StepRecord, spent: Spent) -> PriceBefore {
    if record.step.needs_agent() {
        let Some(conversation) = record.before.conversation else {
            return PriceBefore::Unknown;
        };
        if record.step == Step::Readiness {
            // Another try of the same check goes on with what the first one had.
            let before = beside.check.take().and_then(|check| check.before);
            beside.check = Some(StoryCheck {
                before: before.or(Some(spent)),
                ..StoryCheck::default()
            });
        }
        let price = beside.price_before(&conversation);
        beside.set_price(conversation.id, PriceBefore::Unknown);
        return price;
    }
    if record.step == Step::AskCopilot {
        // Only the time tells this request from others.
        let time = timeout(TIME_LIMIT, hub.outside.hands.now()).await;
        beside.sent = Some(SentDeed {
            step: record.step,
            head: record.before.head.clone(),
            since: time.ok().flatten(),
        });
    }
    PriceBefore::Unknown
}

/// Tells the user if a mistake of ours ends the work, or it would look as if it
/// still went on.
struct Watch(Arc<Hub>, WorkId);

impl Drop for Watch {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.set_busy(self.1, false);
            self.0.set_trouble(self.1, Some(MISTAKE.into()));
        }
    }
}

/// How a work goes on after a start of the engine.
fn begun_again(before: &SavedWork, rules: &LoopRules, now: Timestamp) -> Next {
    let is_lost = matches!(&before.work.hold,
        Some(Hold::Weakened(checks)) if !before.beside.knows(checks));
    // Nobody can judge what isn't shown.
    let anew = is_lost.then(|| inspect_anew(&before.work, rules, now));
    anew.flatten()
        .unwrap_or_else(|| after_restart(&before.work))
}

/// What is lost stays with the work once the news is saved, whatever happens.
async fn told_of_lost(hub: &Hub, news: &News, place: &WorkPlace) {
    if !matches!(news, News::Outcome(outcome) if outcome.has_lost) {
        return;
    }
    if let Err(failure) = hub.outside.folders.told_of_lost(place).await {
        tracing::warn!("the next setup says again what is lost: {}", failure.why);
    }
}

/// The end of a step that is about the checks for the criteria, and their list, or what a yes of
/// the user means for them. The user can
/// have decided something since the agent was asked, so call it only when the end is saved:
/// nothing else can come in between then.
async fn about_checks(
    hub: &Hub,
    saved: &SavedWork,
    event: Option<&Event>,
    outcome: Option<&Outcome>,
) -> Result<Option<(Event, Option<Note>)>, StoreError> {
    let book = &*hub.outside.book;
    match (event, outcome) {
        (Some(event), Some(outcome)) => {
            settled(book, saved, event, outcome.about_checks.as_ref()).await
        }
        (Some(Event::User(Wish::Go)), None) => {
            let instead = instead_of_going_on(book, &saved.work).await?;
            Ok(instead.map(|event| (event, None)))
        }
        _ => Ok(None),
    }
}

async fn end_of(running: &mut Option<Running>) -> Outcome {
    match running {
        Some(running) => running.end.as_mut().await,
        None => pending().await,
    }
}

async fn look(hub: Arc<Hub>, saved: SavedWork, record: StepRecord, is_restart: bool) -> Outcome {
    // After a start, not all of them at once.
    let _turn = if is_restart {
        hub.looks.acquire().await.ok()
    } else {
        None
    };
    let found = look_up(&hub, &saved, &record).await;
    let step = record.id;
    Event::Found {
        step,
        found,
        spent: None,
    }
    .into()
}

async fn read_facts(hub: Arc<Hub>, saved: SavedWork) -> Outcome {
    let outside = &hub.outside;
    let facts = outside.script.facts(&*outside.github, &saved).await;
    Event::Facts(Box::new(facts)).into()
}

fn of_kind(kind: NoteKind, notes: &[Note]) -> Vec<(NoteKind, Note)> {
    notes.iter().map(|note| (kind, note.clone())).collect()
}

fn answer(mail: Mail, result: Result<(), String>) {
    if let Some(done) = mail.done {
        // Whoever asked may be gone.
        let _ = done.send(result);
    }
}

pub(super) fn trouble(error: &StoreError) -> String {
    format!("This could not be saved, so nothing more is done for now. {error}")
}

/// What to keep of the news. The checks that the user accepts with it are agreed on from now on.
fn notes_of(
    news: &News,
    before: &Work,
    beside: &mut Beside,
    now: Timestamp,
) -> Vec<(NoteKind, Note)> {
    match news {
        News::Outcome(outcome) => outcome.notes.clone(),
        News::Mail(mail) => match &mail.said {
            // Nobody will read it any more.
            Said::Decisions(_) if before.phase.is_over() => Vec::new(),
            Said::Decisions(notes) => of_kind(NoteKind::Finding, notes),
            _ => agreed(before, mail, now).map_or_else(Vec::new, |(checks, agreed)| {
                beside.agree(&checks, &agreed);
                accepted(&checks, &agreed)
            }),
        },
        News::Restart => Vec::new(),
    }
}

/// What people have corrected can be gone at the next look, and the engine can end before that.
async fn save_corrected(
    book: &dyn Book,
    known: Option<&WorkRecord>,
    new: Option<&WorkRecord>,
) -> Result<(), StoreError> {
    match (known, new) {
        (Some(known), Some(new)) if known.corrected != new.corrected => {
            book.save_corrected(new.work, new.corrected).await
        }
        _ => Ok(()),
    }
}

fn stopped(record: StepRecord) -> StepRecord {
    StepRecord {
        is_stopped: true,
        ..record
    }
}
