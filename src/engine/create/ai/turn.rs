//! The one way to give an AI something that was just read: who may get it, whether the user
//! agrees, whose turn it is, and whether all of that still holds then.
//!
//! What differs, such as the texts and the limits that count for them, comes from the caller.
//! Questions about code go through [`super::inquiry`], which also keeps the answers.

use serde_json::Value;
use tokio::sync::MutexGuard;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::rules::Rules;
use super::secrets::ShownSecrets;
use super::suggest::unless_stopped;
use super::{Account, AiDesk, Engine, STOPPED, in_background};
use crate::ai::{Answer, Choice, Job};
use crate::domain::{AiTarget, PrId, StoryAnswer, StoryKey};
use crate::engine::text::Label;

/// What stays the same, however often somebody looks.
pub(super) struct AiQuestion<'a> {
    pub account: &'a Account,
    pub cancel: &'a CancellationToken,
    /// What the user is asked about.
    pub about: (&'static str, Purpose),
    /// To which program the user has said yes.
    pub agreed: Option<&'a AiTarget>,
    /// What the user hears if somebody else has logged in meanwhile.
    pub other_login: &'static str,
    /// Whether each look costs requests. Then there is no second one if nobody was ahead.
    pub is_costly: bool,
}

/// What an AI would get, and all that decides which one may.
pub(super) struct JustRead<T> {
    /// As they were read. Nobody looks for secrets in them or asks the user about any, so the
    /// job has to hide them, with [`crate::domain::pr_text::without_secrets`].
    pub texts: T,
    pub rules: Rules,
    /// Whose code or texts it is about. If the user was told that the code of one of them stays
    /// here, that holds for this too.
    pub prs: Vec<PrId>,
    /// The same for stories, also for those that are only named.
    pub keys: Vec<StoryKey>,
}

pub(super) enum AiTurn<'a, T> {
    /// The user has to say yes first.
    Ask(StoryAnswer),
    Go(AllowedAi<'a>, T),
}

/// It may get the texts now. Nobody else has the turn as long as this is there.
pub(super) struct AllowedAi<'a> {
    ai: &'a AiDesk,
    choice: Choice,
    cancel: &'a CancellationToken,
    _turn: MutexGuard<'a, ()>,
}

impl AllowedAi<'_> {
    pub fn name(&self) -> &'static str {
        self.choice.program.name()
    }
}

impl Engine {
    /// Sends nothing. `read` reads all of it anew each time.
    pub(super) async fn wait_for_ai<'a, T, F>(
        &self,
        ai: &'a AiDesk,
        question: &AiQuestion<'a>,
        read: impl Fn() -> F,
    ) -> Result<AiTurn<'a, T>, String>
    where
        F: Future<Output = Result<JustRead<T>, String>>,
    {
        let cancel = question.cancel;
        let look = async || {
            let JustRead {
                texts,
                mut rules,
                prs,
                keys,
            } = read().await?;
            let account = question.account;
            if rules.stays_here.is_none() {
                let prs: Vec<&PrId> = prs.iter().collect();
                rules.stays_here = self.promise_about_prs(account, &prs, &keys).await?;
            }
            if rules.stays_here.is_none() {
                rules.stays_here = self.promise_by_old_key(account, &keys).await?;
            }
            // The yes can be for a program that may not read all of it any more. Another one may,
            // after a yes of its own.
            let agreed = question.agreed.filter(|agreed| {
                let mut programs = rules.programs.iter();
                programs.any(|(program, _)| program.command() == agreed.program)
            });
            // The job hides them, see [`JustRead::texts`].
            let none = ShownSecrets::default();
            let chosen = ai.choose(account, question.about, &rules, agreed, &none);
            let chosen = chosen.await?;
            self.check_same_login(account)
                .map_err(|_| question.other_login)?;
            Ok::<_, String>((texts, chosen))
        };
        let mut now = unless_stopped(cancel, look()).await?;
        // Whoever has to say yes first doesn't wait for the questions before this one.
        if let (_, Chosen::Ask(first)) = now {
            return Ok(AiTurn::Ask(needs_yes(first)));
        }
        let free = ai.turn.try_lock().ok();
        let is_known = question.is_costly && free.is_some();
        let turn = match free {
            Some(turn) => turn,
            None => {
                let turn = async { Ok::<_, String>(ai.turn.lock().await) };
                unless_stopped(cancel, turn).await?
            }
        };
        if !is_known {
            // It can have waited for long, and all of it may be different by now.
            now = unless_stopped(cancel, look()).await?;
        }
        Ok(match now {
            (_, Chosen::Ask(first)) => AiTurn::Ask(needs_yes(first)),
            (texts, Chosen::Go { choice, .. }) => {
                let allowed = AllowedAi {
                    ai,
                    choice,
                    cancel,
                    _turn: turn,
                };
                AiTurn::Go(allowed, texts)
            }
        })
    }

    /// Gives the job to the program and reads what it says. `does` is for the log, which gets
    /// neither the texts nor the answer. `unreadable` is for an answer in no form at all.
    pub(super) async fn answer_of<T: Send + 'static>(
        &self,
        allowed: AllowedAi<'_>,
        does: &str,
        job: &Job,
        unreadable: String,
        read: impl FnOnce(&Value) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let program = allowed.name();
        let log = |result| {
            let label = Label {
                what: format!("{does} with {program}"),
                target: None,
                done: String::new(),
            };
            self.change(|state| state.log_action(&label, result));
        };
        let AllowedAi {
            ai, choice, cancel, ..
        } = &allowed;
        let reply = ai.programs.run(choice, job, cancel).await;
        if cancel.is_cancelled() {
            log("stopped");
            return Err(STOPPED.into());
        }
        let said = match reply.map(|reply| reply.answer) {
            Ok(Answer::Checked(value)) => in_background(move || read(&value)).await?,
            Ok(Answer::Raw(_)) => Err(unreadable),
            Err(error) => Err(error.to_string()),
        };
        log(match &said {
            Ok(_) => "ok",
            Err(_) => "the AI said nothing of use",
        });
        said
    }

    /// Ends what [`Self::begin_look`] has begun.
    pub(super) fn ended_look(
        &self,
        id: Uuid,
        cancel: &CancellationToken,
        answer: Result<StoryAnswer, String>,
    ) -> Result<StoryAnswer, String> {
        self.end_look(id);
        // What was paid for stays, also if the stop came a moment later.
        answer.map_err(|why| {
            if cancel.is_cancelled() {
                self.lock().new_stories.why_stopped().into()
            } else {
                why
            }
        })
    }
}
