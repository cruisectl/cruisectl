//! Pushes the branch of a session whose agent has ended. The user sees first what goes to
//! GitHub, and which checks it weakens.
//!
//! A push sends code out, so whatever isn't certain ends without one.

use std::sync::Arc;

use jiff::ZonedDateTime;
use uuid::Uuid;

use super::resume::find;
use super::{Claim, Live};
use crate::clean::{clean, cut_after};
use crate::domain::weakened::WeakChange;
use crate::domain::work::WorkPlace;
use crate::domain::{AgentAnswer, PushOrder, ToPush};
use crate::engine::Engine;
use crate::engine::hosting::Host;
use crate::engine::hosting::folders::{PushStep, SayPushStep};

const STILL_WORKS: &str = "The agent still works. Stop it first, then push.";
const NOT_THERE: &str = "This session isn't there any more.";
const NO_FOLDER: &str = "Its work folder is gone, so there is nothing to push.";
const NOTHING_PUSHED: &str = "Nothing was pushed.";
const NO_REASON: &str = "Write why the weakened checks are fine.";
const LONG_REASON: &str = "Your reason is longer than 300 characters. Make it shorter.";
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

        self.say_push(session, PUSHES);
        if let Err(failure) = live.folders.push_seen(&place, &now.commit).await {
            let why = format!("{}.", failure.why);
            // The window can be closed by now.
            let note = format!("The push failed: {why}");
            self.change(|state| {
                state.remark(session, vec![note]);
            });
            return Err(why);
        }
        self.change(|state| {
            state.note(session, vec![pushed(&now, reason.as_deref())]);
            // Without the reason, which only belongs to the session.
            state.log_push(session, &in_short(&now));
        });
        Ok(AgentAnswer::Pushed {
            branch: now.branch,
            commits: now.commits,
        })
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
        self.change_if(|state| state.remark(session, Vec::new()));
        looked.map_err(|failure| format!("{}.", failure.why))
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

/// For the log.
fn in_short(sent: &ToPush) -> String {
    let commits = count(sent.commits);
    match sent.weakened.len() {
        0 => format!("Pushed {commits}."),
        1 => format!("Pushed {commits}, with 1 weakened check."),
        weak => format!("Pushed {commits}, with {weak} weakened checks."),
    }
}

/// The note that stays at the session.
fn pushed(sent: &ToPush, reason: Option<&str>) -> String {
    let now = ZonedDateTime::now().strftime("%-d %b, %H:%M");
    let commits = count(sent.commits);
    let done = format!("Pushed {commits} to {} on {now}.", clean(&sent.branch));
    match reason {
        None => done,
        Some(reason) => format!(
            "{done} It weakens checks in {}. Your reason: {reason}",
            files(&sent.weakened)
        ),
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
