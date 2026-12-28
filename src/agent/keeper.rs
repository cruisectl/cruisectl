//! Watches the login of a step, and takes back what the program has renewed.
//!
//! That happens while the step still runs, so that steps that begin meanwhile get the
//! new one: the service may not take the old one any more.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use super::about::About;
use super::agents::Care;
use super::copy::{StepCopy, Taken};
use super::leak::{self, LoginValues, Seen};
use super::login::{Tokens, tokens_in};
use super::owner::{Owner, Registry};
use super::verdict::Verdict;

/// How long to wait before the service is asked about the same login again.
const NEXT_TRY: Duration = Duration::from_secs(30);
/// No program renews its login that often in one step. An agent could put a new one
/// there each time, until nobody looks any more.
const MOST_CHANGES: usize = 20;

pub(super) struct Keeper {
    copy: StepCopy,
    registry: Arc<dyn Registry>,
    /// All values that no result may hold.
    seen: Arc<Mutex<Seen>>,
    /// How often to look for a new login.
    pause: Duration,
    /// The last new one, what came of it, and when.
    last: Option<(Tokens, Verdict, Instant)>,
    changes: usize,
    /// All that the step had, as far as we saw it.
    had: LoginValues,
    /// Whether a later engine would know them too.
    is_noted: bool,
    is_renewed: bool,
    is_foreign: bool,
}

/// What came of the login of a step.
pub(super) struct Finished {
    pub verdict: Verdict,
    /// Whether a renewed one was taken back, whatever came after it.
    pub was_renewed: bool,
    /// Whether another one counts by now. So one that didn't work was only an old one.
    pub is_outdated: bool,
    /// What the user should know about the login that counts now.
    pub about: Option<About>,
    /// Whether the copy is still there, so that a later look can do more.
    pub is_left: bool,
}

#[async_trait]
impl Care for Keeper {
    /// Wait for the end, and don't drop it before. A look that is cut off can have put a
    /// renewed login in its place already, and then nobody knows of it.
    async fn watch(&mut self, over: &CancellationToken) {
        while !matches!(self.look(false).await, Verdict::Foreign | Verdict::Restless) {
            tokio::select! {
                () = over.cancelled() => return,
                () = sleep(self.pause) => {}
            }
        }
    }

    /// It knows by now, and asks nobody again.
    async fn verdict(&mut self) -> Verdict {
        self.look(false).await
    }

    async fn finish(self: Box<Self>) -> Finished {
        self.finish_with(Verdict::about).await
    }
}

impl Keeper {
    pub fn new(
        copy: StepCopy,
        registry: Arc<dyn Registry>,
        seen: Arc<Mutex<Seen>>,
        pause: Duration,
    ) -> Self {
        Self {
            is_renewed: copy.is_renewed,
            had: tokens_in(&copy.login),
            is_noted: true,
            copy,
            registry,
            seen,
            pause,
            last: None,
            changes: 0,
            is_foreign: false,
        }
    }

    async fn finish_with(mut self, about: fn(Verdict, bool) -> Option<About>) -> Finished {
        let verdict = match self.look(true).await {
            // The agent can have put the old one back.
            Verdict::Ours if self.is_renewed => Verdict::Renewed,
            verdict => verdict,
        };
        let (copy, is_noted) = (self.copy, self.is_noted);
        let about = about(verdict, self.is_renewed);
        let finishing = spawn_blocking(move || {
            let is_outdated = copy.is_outdated();
            // Without the copy nobody would find out any more what is to be told.
            let noted = about.map_or(Ok(()), |about| copy.note(about));
            if let Err(error) = &noted {
                tracing::warn!("could not note what became of a login: {}", error.kind());
            }
            // The next look can ask again, and note what the step had.
            let is_left = verdict == Verdict::NoAnswer || !is_noted || noted.is_err();
            if !is_left {
                copy.delete();
            }
            (is_outdated, is_left)
        });
        let (is_outdated, is_left) = finishing.await.unwrap_or((false, true));
        Finished {
            verdict,
            was_renewed: self.is_renewed,
            is_outdated,
            // There is nothing to do about a login that doesn't count.
            about: about.filter(|_| !is_outdated),
            is_left,
        }
    }

    pub(super) async fn look(&mut self, is_last: bool) -> Verdict {
        let copy = self.copy.clone();
        let read = spawn_blocking(move || copy.now()).await;
        let now = read.ok().and_then(Result::ok);
        // First, since the agent had it, whatever else is known about it.
        let is_new = match &now {
            Some(now) => self.note(tokens_in(now)).await,
            None => false,
        };
        // The agent can put the old one back before it ends.
        if self.is_foreign {
            return Verdict::Foreign;
        }
        if self.changes > MOST_CHANGES {
            return Verdict::Restless;
        }
        let Some(now) = now else {
            return Verdict::Broken;
        };
        if now == self.copy.login {
            return Verdict::Ours;
        }
        let (Some(new), Some(old)) = (Tokens::read(&now), Tokens::read(&self.copy.login)) else {
            self.changes += usize::from(is_new);
            return if self.changes > MOST_CHANGES {
                Verdict::Restless
            } else if self.is_noted {
                Verdict::Broken
            } else {
                Verdict::NoAnswer
            };
        };
        if let Some((last, verdict, at)) = &self.last
            && *last == new
        {
            let is_worth_it = is_last || at.elapsed() >= NEXT_TRY;
            if *verdict != Verdict::NoAnswer || !is_worth_it {
                return *verdict;
            }
        } else if new == old {
            return Verdict::Ours;
        } else {
            self.changes += 1;
            if self.changes > MOST_CHANGES {
                return Verdict::Restless;
            }
        }
        let verdict = if self.is_noted {
            self.judge(&new, &old, now).await
        } else {
            // It may not count before that.
            Verdict::NoAnswer
        };
        self.last = Some((new, verdict, Instant::now()));
        verdict
    }

    /// Notes what the step has now, for the search in what it makes. Says whether any of it
    /// is new.
    async fn note(&mut self, now: LoginValues) -> bool {
        let is_new = !now.are_all_among(&self.had);
        if !is_new && self.is_noted {
            return false;
        }
        self.had = std::mem::take(&mut self.had).and(now);
        // An agent could plant a harmless word, and then no result would be shown any
        // more. So what nobody has confirmed only counts for this work.
        let (work, had) = (self.copy.work, self.had.clone());
        self.remember(|seen| seen.add_for(work, had.clone()));
        let copy = self.copy.clone();
        let noting = spawn_blocking(move || copy.had(&had)).await;
        let noted = noting.map_err(io::Error::other).flatten();
        if let Err(error) = &noted {
            tracing::warn!("could not note a renewed login: {}", error.kind());
        }
        self.is_noted = noted.is_ok();
        is_new
    }

    async fn judge(&mut self, new: &Tokens, old: &Tokens, file: Vec<u8>) -> Verdict {
        // Nobody could find it in a result later, or it would be in every one.
        let (Some(access), Some(_)) = (leak::one(&new.access), leak::one(&new.refresh)) else {
            return Verdict::Broken;
        };
        if new.is_half_of(old) {
            return Verdict::Unclear;
        }
        match self.registry.owner(&new.access).await {
            Owner::Is(account) if account.is_same_as(&self.copy.account) => {
                self.remember(|seen| seen.add(access));
                let copy = self.copy.clone();
                let taking = spawn_blocking(move || copy.take_back(&file));
                match taking.await {
                    Ok(Ok((taken, login))) => {
                        if taken == Taken::Yes {
                            self.copy.login = login;
                            self.is_renewed = true;
                        }
                        Verdict::Ours
                    }
                    _ => Verdict::NoAnswer,
                }
            }
            Owner::Is(_) => {
                self.is_foreign = true;
                Verdict::Foreign
            }
            Owner::Nobody => Verdict::Unclear,
            Owner::NoAnswer => Verdict::NoAnswer,
        }
    }

    fn remember(&self, add: impl FnOnce(&mut Seen)) {
        add(&mut self.seen.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// What came of the logins of steps that nobody ended.
#[derive(Debug, Default)]
pub(super) struct Settled {
    /// What the user should know.
    pub about: Option<About>,
    /// Whether some still wait for the next time.
    pub is_open: bool,
}

/// Takes back what steps have renewed that nobody ended, such as after a crash, and
/// says what the user should know about it. If the service can't be asked, they wait
/// for the next time.
pub(super) async fn settle(
    left: Vec<StepCopy>,
    registry: &Arc<dyn Registry>,
    seen: &Arc<Mutex<Seen>>,
) -> Settled {
    let mut settled = Settled::default();
    for copy in left {
        let (registry, seen) = (Arc::clone(registry), Arc::clone(seen));
        let keeper = Keeper::new(copy, registry, seen, Duration::ZERO);
        let finished = keeper.finish_with(Verdict::about_left).await;
        settled.is_open |= finished.is_left;
        if let Some(about) = finished.about {
            settled.about = Some(about.or_more_urgent(settled.about));
        }
        if finished.verdict == Verdict::NoAnswer {
            break;
        }
    }
    settled
}
