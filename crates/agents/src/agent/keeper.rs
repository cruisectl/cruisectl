//! Watches the login of a step: ends the step if the agent changes it, and gives it the newer
//! one if another counts meanwhile.
//!
//! When a login is renewed, the service refuses the old one at once. So that can't wait until
//! the step ends.

use std::future::pending;
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use rustix::io::Errno;
use tokio::task::{JoinHandle, spawn_blocking};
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
    found: Found,
    is_handed_over: bool,
}

/// What the looks at the copy have found until now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Nothing,
    /// The last one found something that isn't the text of a login.
    Unreadable,
    /// This stays: the agent can put the old one back before it ends.
    Changed,
}

/// What came of the login of a step.
pub(super) struct Finished {
    pub verdict: Verdict,
    /// Whether the step may have had an old one, so one that didn't work says nothing about
    /// the one that counts now.
    pub is_outdated: bool,
    /// Whether it ends right now, and there is no other one yet.
    pub has_ended: bool,
}

/// What came of a try to give a step the newer login.
enum Handed {
    Not,
    Over(Box<StepCopy>, LoginValues),
    /// The agent has put this one there.
    Changed(LoginValues),
}

/// Waits for the renewal that runs, or without an end if there is none.
async fn ended<T>(renewing: &mut Option<JoinHandle<T>>) {
    match renewing {
        Some(running) => {
            let _ = running.await;
            *renewing = None;
        }
        None => pending().await,
    }
}

#[async_trait]
impl Care for Keeper {
    /// Wait for the end, and don't drop it before: it would forget what the step has got.
    async fn watch(&mut self, over: &CancellationToken) {
        let mut renewing = None;
        loop {
            if self.look().await == Verdict::Ours {
                self.hand_over().await;
                if renewing.is_none() {
                    renewing = self.renewer.renew_meanwhile(&self.copy);
                }
            }
            if self.found == Found::Changed {
                return;
            }
            // The renewal goes on without us.
            tokio::select! {
                () = over.cancelled() => return,
                () = ended(&mut renewing) => {}
                () = sleep(self.pause) => {}
            }
        }
    }

    async fn verdict(&mut self) -> Verdict {
        self.look().await
    }

    async fn finish(mut self: Box<Self>) -> Finished {
        let mut verdict = self.look().await;
        // Nobody writes it any more.
        if self.found == Found::Unreadable {
            verdict = Verdict::Changed;
        }
        let Self {
            copy,
            is_noted,
            is_handed_over,
            ..
        } = *self;
        let finishing = spawn_blocking(move || {
            // Somebody can just be renewing it, and then the service refuses this one already.
            let ends_soon = login::ends_within(&copy.counts, SOON);
            let is_outdated = is_handed_over || copy.is_outdated();
            // Otherwise the next look notes what the step had.
            if is_noted {
                copy.delete();
            }
            (is_outdated, ends_soon)
        });
        let (is_outdated, has_ended) = finishing.await.unwrap_or_default();
        Finished {
            verdict,
            is_outdated,
            has_ended,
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
            found: Found::Nothing,
            is_handed_over: false,
        }
    }

    pub(super) async fn look(&mut self) -> Verdict {
        let copy = self.copy.clone();
        let read = spawn_blocking(move || copy.now()).await;
        // That we couldn't look isn't the fault of the agent.
        let now = read.unwrap_or_else(|_| Err(Errno::IO.into()));
        let verdict = match &now {
            Ok(now) => {
                // First, since the agent had it, whatever else is known about it.
                self.note(tokens_in(now)).await;
                login::judge(now, &self.copy.given)
            }
            Err(error) if is_passing(error) => {
                // What it has can still be read later.
                self.is_noted = false;
                Some(Verdict::Broken)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Some(Verdict::Broken),
            // Such as a link, which the program follows.
            Err(_) => Some(Verdict::Changed),
        };
        self.found = match (self.found, verdict) {
            (Found::Changed, _) | (_, Some(Verdict::Changed)) | (Found::Unreadable, None) => {
                Found::Changed
            }
            (Found::Nothing, None) => Found::Unreadable,
            (_, Some(Verdict::Ours | Verdict::Broken)) => Found::Nothing,
        };
        if self.found == Found::Changed {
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

    /// Makes sure that the step has the login that counts.
    pub(super) async fn hand_over(&mut self) {
        let copy = self.copy.clone();
        let handing = spawn_blocking(move || {
            let now = copy.now()?;
            // The agent can have changed it since the look, and can put the old one back before
            // the next one.
            match login::judge(&now, &copy.given) {
                Some(Verdict::Ours) => {}
                Some(Verdict::Changed) => return Ok(Handed::Changed(tokens_in(&now))),
                Some(Verdict::Broken) | None => return Ok(Handed::Not),
            }
            // The program can have read the file before the last time, and have written it since.
            let is_earlier = login::access(&now).as_ref() != copy.given.last();
            if !is_earlier && !copy.is_outdated() {
                return Ok(Handed::Not);
            }
            let handed = copy.hand_over()?;
            Ok(handed.map_or(Handed::Not, |(copy, logins)| {
                Handed::Over(Box::new(copy), logins)
            }))
        });
        match handing.await {
            Ok(Ok(Handed::Changed(had))) => {
                self.found = Found::Changed;
                self.note(had).await;
            }
            Ok(Ok(Handed::Over(copy, logins))) => {
                self.copy = *copy;
                self.is_handed_over = true;
                self.remember(|seen| seen.add(logins));
            }
            // The user has to log in again, and the next step says so.
            Ok(Ok(Handed::Not) | Err(HomeError::NoLogin | HomeError::OtherAccount)) | Err(_) => {}
            Ok(Err(_)) => tracing::warn!("could not give a step the newer login"),
        }
    }

    fn remember(&self, add: impl FnOnce(&mut Seen)) {
        add(&mut self.seen.lock().unwrap_or_else(PoisonError::into_inner));
    }
}
