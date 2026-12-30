//! A question to an AI about code. Only these give code to an AI, so the repo has to allow it.
//! The answer is kept, and nobody pays twice for the same.

use std::fmt::Write as _;
use std::iter;

use jiff::Timestamp;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::rules::Rules;
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, AiDesk, Engine, in_background};
use crate::ai::{Answer, Choice, Job, for_each_text};
use crate::domain::{Actor, AiTarget, StoryAnswer, StoryKey};
use crate::engine::create::desk::Desk;
use crate::engine::state::State;
use crate::engine::text::Label;
use crate::github::every_story_in;

const NO_AI: &str = "No AI can look at code here. Look at it yourself.";
const LOGIN_CHANGED: &str = "The login changed meanwhile, so what the AI said is gone. Once \
                             you are logged in, ask again.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so nothing was sent. Ask again.";
const NO_PERSON: &str = "GitHub hasn't said yet who you are, so nothing was sent. Sync, then ask \
                         again.";

/// The field of a question that has code.
const CODE: &str = "lines";

/// Something to ask about code.
pub(super) trait Inquiry: Sync {
    type Said: Send + 'static;
    /// What belongs to the question, but not to what the AI gets.
    type Beside: Send + Sync;
    const PURPOSE: Purpose;
    const KIND: LookKind;
    /// What the program does, for the log.
    const DOES: &str;

    fn repo(&self) -> &str;
    /// What it is about, for the log.
    fn target(&self) -> String;
    /// For an answer that isn't one.
    fn unreadable() -> String;
    /// What this program has done.
    fn done(&self, program: &str) -> String;

    /// What can say which program may do it, from this computer alone: the least and the most
    /// that it can be about. If all lead to the same question, the user is asked it before
    /// anybody else gets a request. None if only [`Self::read`] knows it.
    fn glance(
        &self,
        _: &Engine,
        _: &Logins,
    ) -> impl Future<Output = Result<Vec<Self::Beside>, String>> + Send {
        async { Ok(Vec::new()) }
    }

    /// Reads all of it anew. Whatever can't be read stops it, so that the AI never takes it
    /// for something that isn't there.
    fn read(
        &self,
        engine: &Engine,
        account: &Account,
        logins: &Logins,
    ) -> impl Future<Output = Result<(Self::Beside, Asked<Self::Said>), String>> + Send;

    /// What the settings say about it, and what the user was told before. That can ask Jira
    /// which key a story has now.
    fn rules(
        &self,
        engine: &Engine,
        account: &Account,
        desk: &Desk,
        beside: &Self::Beside,
    ) -> impl Future<Output = Result<Rules, String>> + Send;

    /// What an AI has said to the same question, if nobody has to pay for it again.
    fn known(
        &self,
        engine: &Engine,
        logged_in: (&Account, &Logins),
        beside: &Self::Beside,
        asked: &Asked<Self::Said>,
    ) -> Option<StoryAnswer>;

    /// Whether a new answer may take the place of the one that is kept. The user can have
    /// changed that.
    fn may_replace(&self, _: &State) -> Result<(), String> {
        Ok(())
    }

    /// The last thing before the program starts. Since the question was read, the program has
    /// said who gets the texts, which can take a while.
    fn may_begin(
        &self,
        _: &Engine,
        _: &Self::Beside,
    ) -> impl Future<Output = Result<(), String>> + Send {
        async { Ok(()) }
    }

    /// The program starts now, which can cost usage, whatever comes of it.
    fn begin(&self, _: &mut State, _: &Self::Beside) {}

    fn keep(&self, state: &mut State, beside: Self::Beside, answered: Answered<Self::Said>);

    /// Who wants to know it, for the log.
    fn actor(&self) -> Actor {
        Actor::Me
    }
}

/// Whose texts they are. After a logout, the account can still look the same.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Logins {
    jira: u64,
    pub github: u64,
    /// `gh` can log in somebody else, and only the next sync notices.
    pub person: String,
}

/// It can only read an answer to its own job.
pub(super) struct Asked<T> {
    job: Job,
    read: Read<T>,
    renew: Renew<T>,
    /// See [`print`].
    print: String,
}

type Read<T> = Box<dyn FnOnce(&Value) -> Result<T, String> + Send>;
type Renew<T> = Box<dyn Fn(&mut T) + Send>;

/// What a program has said, and to whom.
pub(super) struct Answered<T> {
    /// The name of the program.
    pub by: String,
    pub at: Timestamp,
    /// The ID of the user on GitHub.
    pub whose: String,
    /// See [`Asked::print`].
    pub print: String,
    pub said: T,
}

impl<T> Asked<T> {
    /// This takes a moment for much text.
    pub fn new(job: Job, read: impl FnOnce(&Value) -> Result<T, String> + Send + 'static) -> Self {
        let print = print(&job);
        Self {
            job,
            read: Box::new(read),
            renew: Box::new(|_| {}),
            print,
        }
    }

    /// For an answer that also holds what the AI doesn't get, such as IDs. That can change
    /// while the question stays the same, so `renew` brings a kept answer up to date.
    pub fn renewed_by(mut self, renew: impl Fn(&mut T) + Send + 'static) -> Self {
        self.renew = Box::new(renew);
        self
    }

    /// Another question if this is something else, even if the AI gets the same.
    pub fn also_about(mut self, beside: &str) -> Self {
        let mut all = Sha256::new();
        all.update(&self.print);
        all.update(beside);
        self.print = hex(&all.finalize());
        self
    }

    /// All that the texts can name which the AI would get. They are about this repo and stories
    /// of these projects.
    pub fn stories_in_texts(
        &self,
        repo: &str,
        projects: impl Iterator<Item = String>,
    ) -> Vec<StoryKey> {
        let own: Vec<String> = iter::once(repo.into()).chain(projects).collect();
        let mut found = Vec::new();
        for_each_text(&self.job.data, &mut |field, text| {
            // A number alone is mostly a color there.
            let own = if field == CODE { &[][..] } else { &own };
            found.extend(every_story_in(text, own));
        });
        found
    }

    /// Stands for the question.
    pub fn print(&self) -> &str {
        &self.print
    }

    pub fn renew(&self, said: &mut T) {
        (self.renew)(said);
    }
}

enum First<I: Inquiry> {
    /// Nobody has to pay for this again.
    Known(StoryAnswer),
    Ask(Box<(I::Beside, Asked<I::Said>)>),
}

impl Engine {
    /// The user can stop it from the first moment until there is an answer.
    pub(super) async fn ask_about_code<I: Inquiry>(
        &self,
        account: &Account,
        id: Uuid,
        wish: &I,
        agreed: Option<&AiTarget>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, I::KIND)?;
        let looked = self.look_at_code(account, wish, agreed, &cancel).await;
        let mut state = self.lock();
        state.new_stories.looks.retain(|look| look.id != id);
        // What was paid for stays, also if the stop came a moment later.
        looked.map_err(|why| {
            if cancel.is_cancelled() {
                state.new_stories.why_stopped().into()
            } else {
                why
            }
        })
    }

    async fn look_at_code<I: Inquiry>(
        &self,
        account: &Account,
        wish: &I,
        agreed: Option<&AiTarget>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let logins = self.logins_now(&self.lock()).ok_or(NO_PERSON)?;
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let read = || self.known_or_question(account, &logins, wish);
        // The questions hide them.
        let none = ShownSecrets::default();
        let choose = async |beside: &I::Beside| {
            let rules = wish.rules(self, account, &desk, beside).await?;
            ai.choose(account, (wish.repo(), I::PURPOSE), &rules, agreed, &none)
                .await
        };
        let mut same: Option<StoryAnswer> = None;
        for beside in unless_stopped(cancel, wish.glance(self, &logins)).await? {
            // It can be about more than the question in the end, so a no says nothing yet.
            let first = match unless_stopped(cancel, choose(&beside)).await {
                Ok(Chosen::Ask(first)) => Some(needs_yes(first)),
                Ok(Chosen::Go { .. }) | Err(_) => None,
            };
            let is_same = same
                .as_ref()
                .is_none_or(|same| first.as_ref() == Some(same));
            same = first.filter(|_| is_same);
            if same.is_none() {
                break;
            }
        }
        if let Some(first) = same {
            return Ok(first);
        }
        let question = match unless_stopped(cancel, read()).await? {
            First::Known(answer) => return Ok(answer),
            First::Ask(question) => question,
        };
        // Whoever has to say yes first doesn't wait for the questions before this one.
        if let Chosen::Ask(first) = unless_stopped(cancel, choose(&question.0)).await? {
            return Ok(needs_yes(first));
        }
        drop(question);
        // Whoever asks for rules waits for a look that does the same, and pays only once.
        let rules = async {
            match I::KIND {
                LookKind::Rules => Ok::<_, String>(Some(ai.rules_turn.lock().await)),
                _ => Ok(None),
            }
        };
        let _rules = unless_stopped(cancel, rules).await?;
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let turn = unless_stopped(cancel, turn).await?;
        // It waits for the questions of the user, but none of them waits for it.
        let _turn = (wish.actor() == Actor::Me).then_some(turn);
        // It can have waited for long: the commit, the texts and the settings may be others
        // by now, and somebody else may have asked the same.
        let question = match unless_stopped(cancel, read()).await? {
            First::Known(answer) => return Ok(answer),
            First::Ask(question) => question,
        };
        let choice = match unless_stopped(cancel, choose(&question.0)).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(needs_yes(first)),
        };
        let (beside, asked) = *question;
        let program = choice.program.name();
        let print = asked.print.clone();
        unless_stopped(cancel, wish.may_begin(self, &beside)).await?;
        let begun = self.keep_for(account, &logins, |state| wish.begin(state, &beside));
        begun.map_err(|_| OTHER_LOGIN)?;
        let said = match answer_to(ai, &choice, asked, I::unreadable, cancel).await {
            _ if cancel.is_cancelled() => {
                self.log_inquiry(wish, program, "stopped");
                return Err(super::STOPPED.into());
            }
            Ok(said) => said,
            Err(why) => {
                self.log_inquiry(wish, program, "the AI said nothing of use");
                return Err(why);
            }
        };
        self.log_inquiry(wish, program, "ok");
        let answered = Answered {
            by: program.into(),
            at: Timestamp::now(),
            whose: logins.person.clone(),
            print,
            said,
        };
        self.keep_for(account, &logins, |state| {
            wish.may_replace(state)?;
            wish.keep(state, beside, answered);
            Ok::<_, String>(())
        })??;
        Ok(StoryAnswer::Done(wish.done(program)))
    }

    /// `None` as long as GitHub hasn't said who is logged in.
    pub(super) fn logins_now(&self, state: &State) -> Option<Logins> {
        Some(Logins {
            jira: *self.logins().borrow(),
            github: *self.github_logins().borrow(),
            person: state.github_id()?.into(),
        })
    }

    async fn known_or_question<I: Inquiry>(
        &self,
        account: &Account,
        logins: &Logins,
        wish: &I,
    ) -> Result<First<I>, String> {
        let (beside, asked) = wish.read(self, account, logins).await?;
        if self.logins_now(&self.lock()).as_ref() != Some(logins) {
            return Err(OTHER_LOGIN.into());
        }
        if let Some(known) = wish.known(self, (account, logins), &beside, &asked) {
            return Ok(First::Known(known));
        }
        // Before anybody pays for an answer that would go nowhere.
        wish.may_replace(&self.lock())?;
        Ok(First::Ask(Box::new((beside, asked))))
    }

    /// Nobody gets to see what an AI said about the texts of another login.
    pub(super) fn keep_for<R>(
        &self,
        account: &Account,
        logins: &Logins,
        keep: impl FnOnce(&mut State) -> R,
    ) -> Result<R, String> {
        let mut state = self.lock();
        let now = self.logins_now(&state);
        if state.whose.account != *account || now.as_ref() != Some(logins) {
            return Err(LOGIN_CHANGED.into());
        }
        Ok(keep(&mut state))
    }

    /// Without any text of GitHub or the AI, as the log is kept.
    fn log_inquiry<I: Inquiry>(&self, wish: &I, program: &str, result: &str) {
        let label = Label {
            what: format!("{} with {program}", I::DOES),
            target: Some(wish.target()),
            done: String::new(),
        };
        self.change(|state| state.log_event(wish.actor(), &label, state.site(), result));
    }
}

/// Only this gives code to a program.
async fn answer_to<T: Send + 'static>(
    ai: &AiDesk,
    choice: &Choice,
    asked: Asked<T>,
    unreadable: fn() -> String,
    cancel: &CancellationToken,
) -> Result<T, String> {
    let reply = ai.programs.run(choice, &asked.job, cancel).await;
    let reply = reply.map_err(|error| error.to_string())?;
    let Answer::Checked(value) = reply.answer else {
        return Err(unreadable());
    };
    in_background(move || (asked.read)(&value)).await?
}

/// Stands for all that we ask and tell. An update with better instructions asks anew.
///
/// The program isn't in it: which one works is only known after asking each, and as long as
/// the first choice is out of order, the user would pay for both in turn.
fn print(job: &Job) -> String {
    let mut all = Sha256::new();
    all.update(&job.instructions);
    all.update([0]);
    all.update(job.data.to_string());
    hex(&all.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ai::Shape;

    #[test]
    fn other_words_or_other_data_are_another_question() {
        let job = |instructions: &str, data: &str| Job {
            instructions: instructions.into(),
            data: json!(data),
            shape: Shape::Flag,
        };
        let first = print(&job("Look", "at this"));
        assert_eq!(first, print(&job("Look", "at this")));
        assert_ne!(first, print(&job("Look closely", "at this")));
        assert_ne!(first, print(&job("Look", "at that")));
    }
}
