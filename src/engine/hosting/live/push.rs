//! Pushes the branch of a session whose agent has ended. The user sees first what goes to
//! GitHub, and which checks it weakens.
//!
//! A push sends code out, so whatever isn't certain ends without one.

use std::sync::Arc;

use jiff::ZonedDateTime;
use tokio::time::timeout;
use uuid::Uuid;

use super::follow::is_not_taken;
use super::resume::find;
use super::{Claim, Live};
use crate::clean::{clean, cut_after};
use crate::domain::weakened::WeakChange;
use crate::domain::work::WorkPlace;
use crate::domain::{AgentAnswer, PushOrder, ToPush};
use crate::engine::Engine;
use crate::engine::action_log::NOTE_LIMIT;
use crate::engine::hosting::Host;
use crate::engine::hosting::folders::{NotPushed, PushStep, SayPushStep};
use crate::engine::trouble::Source;
use crate::store::OpenPush;

const STILL_WORKS: &str = "The agent still works. Stop it first, then push.";
const NOT_THERE: &str = "This session isn't there any more.";
const NO_FOLDER: &str = "Its work folder is gone, so there is nothing to push.";
const NOTHING_PUSHED: &str = "Nothing was pushed.";
const NO_REASON: &str = "Write why the weakened checks are fine.";
const LONG_REASON: &str = "Your reason is longer than 300 characters. Make it shorter.";
const NOT_SAVED: &str = "cruisectl can't save your yes on this computer. Look whether the disk is full, \
     then push again.";
/// Then come the commits.
const NOT_CLEAR: &str = "Nobody knows yet whether GitHub got";
const FIND_OUT: &str = "GitHub may have the commits all the same. Push again to find out.";
const PUSHES: &str = "sends the commits to GitHub";

/// Files in a note.
const MOST_FILES: usize = 3;
const LONGEST_PATH: usize = 80;

impl Engine {
    /// What a push would send. Nothing is pushed.
    pub(super) async fn look_at_push(
        &self,
        host: &Host,
        live: &Live,
        session: Uuid,
    ) -> Result<AgentAnswer, String> {
        // The engine waits for it when it stops.
        let _token = live.tasks.token();
        let (place, _claim) = self.claim_to_push(host, live, session).await?;
        let seen = self.what_to_push(live, &place, session).await?;
        Ok(AgentAnswer::ToPush(Box::new(seen)))
    }

    /// Looks once more, and pushes only if it is still what the user has seen.
    pub(super) async fn push_session(
        &self,
        host: &Host,
        live: &Live,
        order: PushOrder,
    ) -> Result<AgentAnswer, String> {
        let _token = live.tasks.token();
        let session = order.session;
        let reason = reason_in(&order).map_err(|why| format!("{NOTHING_PUSHED} {why}"))?;
        let (place, _claim) = self.claim_to_push(host, live, session).await?;
        let now = self.what_to_push(live, &place, session).await;
        let now = now.map_err(|why| format!("{NOTHING_PUSHED} {why}"))?;
        if !is_what_was_seen(&now, &order) {
            return Ok(AgentAnswer::ToPush(Box::new(now)));
        }

        self.save_push(session, open_push(&now, reason.as_deref()))
            .await?;
        self.say_push(session, PUSHES);
        match live.folders.push_seen(&place, &now.commit).await {
            Ok(()) => self.change(|state| state.end_push(session, true)),
            Err(NotPushed::Refused(failure)) => {
                let why = format!("{}.", failure.why);
                // The window can be closed by now.
                let note = format!("The push failed: {why}");
                self.change(|state| {
                    state.end_push(session, false);
                    state.remark(session, vec![note]);
                });
                return Err(why);
            }
            Err(NotPushed::Unclear(failure)) => {
                let result = format!("{NOT_CLEAR} {}.", count(now.commits));
                self.change(|state| {
                    state.remark(session, Vec::new());
                    state.log_push(session, &result);
                });
                return Err(format!("{}. {FIND_OUT}", failure.why));
            }
        }
        Ok(AgentAnswer::Pushed {
            branch: now.branch,
            commits: now.commits,
        })
    }

    /// Returns once it is on disk what is pushed and why. Otherwise nothing may be: after a
    /// crash, nobody would know of it.
    async fn save_push(&self, session: Uuid, push: OpenPush) -> Result<(), String> {
        let commit = push.commit.clone();
        self.change(|state| state.begin_push(session, push));
        // The engine takes no more changes while it ends.
        let (disk, is_noted) = {
            let state = self.lock();
            let open = state.own.open_pushes(session);
            (state.store.clone(), open.contains(&(session, commit)))
        };
        // What the disk still lacks then says enough.
        let _ = timeout(NOTE_LIMIT, disk.until_idle()).await;
        if !is_noted || disk.lacks(Source::OwnSessions) {
            self.change(|state| state.end_push(session, false));
            return Err(format!("{NOTHING_PUSHED} {NOT_SAVED}"));
        }
        Ok(())
    }

    /// Nobody else gets the branch as long as the claim is there.
    async fn claim_to_push(
        &self,
        host: &Host,
        live: &Live,
        session: Uuid,
    ) -> Result<(WorkPlace, Claim), String> {
        let saved = {
            let state = self.lock();
            if state.own.agent_at_work(session).is_some() {
                return Err(STILL_WORKS.into());
            }
            state.own.ended_agent(session).ok_or(NOT_THERE)?
        };
        let found = find(live, saved).await?.ok_or(NO_FOLDER)?;
        let claim = self.claim_for(host, live, &found.place).await?;
        claim.is_for_user();
        Ok((found.place, claim))
    }

    async fn what_to_push(
        &self,
        live: &Live,
        place: &WorkPlace,
        session: Uuid,
    ) -> Result<ToPush, String> {
        let engine = self.clone();
        let say: SayPushStep = Arc::new(move |step| engine.say_push(session, in_words(step)));
        let looked = live.folders.to_push(place, say).await;
        self.settle_pushes(live, place, session).await;
        self.change_if(|state| {
            // Only a look that has worked has all of them.
            let is_old = looked.is_ok() && state.unnote(session, is_not_taken);
            state.remark(session, Vec::new()) || is_old
        });
        looked.map_err(|failure| format!("{}.", failure.why))
    }

    /// The answer to an earlier push may have been lost. The look has asked GitHub, also if
    /// there is nothing to push any more.
    async fn settle_pushes(&self, live: &Live, place: &WorkPlace, session: Uuid) {
        let open = self.lock().own.open_pushes(session);
        for (session, commit) in open {
            match live.folders.has_got(place, &commit).await {
                Ok(true) => self.change(|state| state.end_push(session, true)),
                Ok(false) => {}
                Err(failure) => {
                    tracing::warn!("a push stays unclear: {}", failure.why);
                }
            }
        }
    }

    /// Each step can take minutes, so the session says which one runs.
    fn say_push(&self, session: Uuid, does: &str) {
        let now = ZonedDateTime::now().strftime("%H:%M");
        let text = format!("Push: cruisectl {does}, since {now}.");
        self.change_if(|state| state.remark(session, vec![text]));
    }
}

fn in_words(step: PushStep) -> &'static str {
    match step {
        PushStep::TakesOver => "takes over the commits of the agent",
        PushStep::Fetches => "gets the newest commits from GitHub",
        PushStep::SearchesLogins => "searches the commits for your logins",
        PushStep::LooksAtChecks => "looks whether they weaken checks",
    }
}

fn is_what_was_seen(now: &ToPush, order: &PushOrder) -> bool {
    let ids = now.weak_ids();
    now.commit == order.commit
        && ids.len() == order.weakened.len()
        && ids.iter().all(|id| order.weakened.contains(id))
}

/// `None` if there is nothing that needs one.
fn reason_in(order: &PushOrder) -> Result<Option<String>, &'static str> {
    if order.weakened.is_empty() {
        return Ok(None);
    }
    let reason = order.reason.as_deref().unwrap_or_default();
    let words: Vec<String> = reason.split_whitespace().map(clean).collect();
    let reason = words.join(" ").trim().to_string();
    if !reason.contains(char::is_alphanumeric) {
        return Err(NO_REASON);
    }
    if reason.chars().count() > PushOrder::LONGEST_REASON {
        return Err(LONG_REASON);
    }
    Ok(Some(reason))
}

fn count(commits: usize) -> String {
    match commits {
        1 => "1 commit".into(),
        _ => format!("{commits} commits"),
    }
}

fn open_push(sent: &ToPush, reason: Option<&str>) -> OpenPush {
    let now = ZonedDateTime::now().strftime("%-d %b, %H:%M");
    let (commits, branch) = (count(sent.commits), clean(&sent.branch));
    let why = reason.map_or_else(String::new, |reason| {
        let files = files(&sent.weakened);
        format!(" The branch weakens checks in {files}. Your reason: {reason}")
    });
    let weakens = match sent.weakened.len() {
        0 => String::new(),
        1 => " The branch weakens 1 check.".into(),
        weak => format!(" The branch weakens {weak} checks."),
    };
    OpenPush {
        commit: sent.commit.clone(),
        note: format!("{NOT_CLEAR} {commits} for {branch} on {now}. Push again to find out.{why}"),
        note_after: format!("Pushed {commits} to {branch} on {now}.{why}"),
        result: format!("Pushed {commits}.{weakens}"),
    }
}

fn files(weakened: &[WeakChange]) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut more = 0;
    for change in weakened {
        let paths: Vec<&str> = match change {
            WeakChange::Check(weak) => vec![&weak.path],
            WeakChange::Controls(controls) => {
                more += controls.more;
                controls.files.iter().map(|file| &*file.path).collect()
            }
        };
        for path in paths {
            let name = cut_after(&clean(path), LONGEST_PATH);
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    more += names.len().saturating_sub(MOST_FILES);
    names.truncate(MOST_FILES);
    if more > 0 {
        names.push(format!("{more} more"));
    }
    names.join(", ")
}
