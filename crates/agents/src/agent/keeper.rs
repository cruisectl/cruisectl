//! Watches the login of a step: ends the step if the agent changes it, and gives it the newer
//! one if another counts meanwhile.
//!
//! When a login is renewed, the service refuses the old one at once. So that can't wait until
//! the step ends.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::agents::Care;
use super::copy::StepCopy;
use super::had;
use super::home::HomeError;
use super::leak::{LoginValues, Seen};
use super::login::{self, tokens_in};
use super::plain::is_passing;
use super::renew::{Renewer, SOON};
use super::verdict::Verdict;

pub(super) struct Keeper {
    copy: StepCopy,
    renewer: Renewer,
    /// All values that no result may hold.
    seen: Arc<Mutex<Seen>>,
    /// How often to look.
    pause: Duration,
    /// All that the step had, as far as we saw it.
    had: LoginValues,
    /// Whether a later engine would know them too.
    is_noted: bool,
    /// The agent can put the old one back before it ends.
    is_changed: bool,
    is_handed_over: bool,
}

/// What came of the login of a step.
pub(super) struct Finished {
    pub verdict: Verdict,
    /// Whether the step may have had an old one, so one that didn't work says nothing about
    /// the one that counts now.
    pub is_outdated: bool,
}

#[async_trait]
impl Care for Keeper {
    /// Wait for the end, and don't drop it before: it would forget what the step has got.
    async fn watch(&mut self, over: &CancellationToken) {
        loop {
            match self.look().await {
                Verdict::Changed => return,
                Verdict::Ours => self.freshen(over).await,
                Verdict::Broken => {}
            }
            tokio::select! {
                () = over.cancelled() => return,
                () = sleep(self.pause) => {}
            }
        }
    }

    async fn verdict(&mut self) -> Verdict {
        self.look().await
    }

    async fn finish(mut self: Box<Self>) -> Finished {
        let verdict = self.look().await;
        let Self {
            copy,
            is_noted,
            is_handed_over,
            ..
        } = *self;
        let finishing = spawn_blocking(move || {
            // Somebody can just be renewing it, and then the service refuses this one already.
            let ends_soon = login::ends_within(&copy.counts, SOON);
            let is_outdated = is_handed_over || ends_soon || copy.is_outdated();
            // Otherwise the next look notes what the step had.
            if is_noted {
                copy.delete();
            }
            is_outdated
        });
        Finished {
            verdict,
            is_outdated: finishing.await.unwrap_or_default(),
        }
    }
}

impl Keeper {
    pub fn new(copy: StepCopy, renewer: Renewer, seen: Arc<Mutex<Seen>>, pause: Duration) -> Self {
        Self {
            copy,
            renewer,
            seen,
            pause,
            had: LoginValues::default(),
            is_noted: true,
            is_changed: false,
            is_handed_over: false,
        }
    }

    pub(super) async fn look(&mut self) -> Verdict {
        let copy = self.copy.clone();
        let read = spawn_blocking(move || copy.now()).await;
        let read = read.map_err(io::Error::other).flatten();
        // What it has can still be read later.
        self.is_noted &= !read.as_ref().is_err_and(is_passing);
        let now = read.ok();
        // First, since the agent had it, whatever else is known about it.
        if let Some(now) = &now {
            self.note(tokens_in(now)).await;
        }
        let verdict = now.as_ref().map(|now| login::judge(now, &self.copy.given));
        self.is_changed |= verdict == Some(Verdict::Changed);
        if self.is_changed {
            return Verdict::Changed;
        }
        verdict.unwrap_or(Verdict::Broken)
    }

    /// Notes what the step has now, for the search in what it makes.
    async fn note(&mut self, now: LoginValues) {
        if now.are_all_among(&self.had) && self.is_noted {
            return;
        }
        self.had = std::mem::take(&mut self.had).and(now);
        // An agent could plant a harmless word, and then no result would be shown any
        // more. So what didn't come from us only counts for this work.
        let (work, had) = (self.copy.work, self.had.clone());
        self.remember(|seen| seen.add_for(work, had.clone()));
        let folders = self.copy.folders.clone();
        let noting = spawn_blocking(move || had::note(&folders, &work, &had)).await;
        let noted = noting.map_err(io::Error::other).flatten();
        if let Err(error) = &noted {
            tracing::warn!("could not note the login of a step: {}", error.kind());
        }
        self.is_noted = noted.is_ok();
    }

    /// Makes sure that the step has the login that counts, and that this one doesn't end.
    async fn freshen(&mut self, over: &CancellationToken) {
        self.hand_over().await;
        // It goes on without us.
        let is_renewed = tokio::select! {
            () = over.cancelled() => false,
            is_renewed = self.renewer.renew_meanwhile(&self.copy) => is_renewed,
        };
        if is_renewed {
            self.hand_over().await;
        }
    }

    pub(super) async fn hand_over(&mut self) {
        let copy = self.copy.clone();
        let handing = spawn_blocking(move || {
            let now = copy.now()?;
            // The agent can have changed it since the look, and the next one has to see that.
            if login::judge(&now, &copy.given) != Verdict::Ours {
                return Ok(None);
            }
            // The program can have read the file before the last time, and have written it since.
            let is_earlier = login::access(&now).as_ref() != copy.given.last();
            if is_earlier || copy.is_outdated() {
                copy.hand_over()
            } else {
                Ok(None)
            }
        });
        match handing.await {
            Ok(Ok(Some((copy, logins)))) => {
                self.copy = copy;
                self.is_handed_over = true;
                self.remember(|seen| seen.add(logins));
            }
            // The user has to log in again, and the next step says so.
            Ok(Ok(None) | Err(HomeError::NoLogin | HomeError::OtherAccount)) | Err(_) => {}
            Ok(Err(_)) => tracing::warn!("could not give a step the newer login"),
        }
    }

    fn remember(&self, add: impl FnOnce(&mut Seen)) {
        add(&mut self.seen.lock().unwrap_or_else(PoisonError::into_inner));
    }
}
