//! What an AI says about a pull request: to its reviewer or to its author. Only these
//! questions give code to an AI, so the repo has to allow it. The answer is kept, and
//! nobody pays twice for the same.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use jiff::Timestamp;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::rules::NamedProjects;
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, AiDesk, Engine, in_background};
use crate::ai::{Answer, Choice, Job, for_each_text};
use crate::domain::{AboutPr, AiTarget, PrId, Sha, StoryAnswer, StoryKey};
use crate::engine::linking::{NamedByPr, StoryOfPr};
use crate::engine::report::MOST_KEYS;
use crate::engine::said::KeptSaid;
use crate::engine::state::State;
use crate::engine::text::Label;
use crate::github::every_story_in;
use crate::store::{LostWork, SavedSaid, SavedWork, Store};

const NO_AI: &str = "No AI can look at pull requests here. Look at it yourself.";
const LOGIN_CHANGED: &str = "The login changed meanwhile, so what the AI said is gone. Once \
                             you are logged in, ask again.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so nothing was sent. Ask again.";
const NO_PERSON: &str = "GitHub hasn't said yet who you are, so nothing was sent. Sync, then ask \
                         again.";

/// The list also keeps those that were closed in the last days.
pub(super) fn not_open(pr: &PrId) -> String {
    format!("{pr} isn't among the open pull requests. Look at it on GitHub.")
}

fn kept_promise(story: &StoryKey) -> String {
    format!(
        "When you handed over {story}, cruisectl said that its code goes to no AI service, so \
         nothing was sent."
    )
}

fn lost_promise(story: &StoryKey) -> String {
    format!(
        "What you agreed to when you handed over {story} can't be read any more, so its code goes \
         to no AI service."
    )
}

/// GitHub doesn't tell repos apart by capital letters, and a text can write them in any way.
fn has_key(keys: &[StoryKey], story: &StoryKey) -> bool {
    let mut keys = keys.iter();
    keys.any(|key| key.0.eq_ignore_ascii_case(&story.0))
}

/// Another site can have a story with the same key.
fn is_on_site_of(saved: &SavedWork, account: &Account) -> bool {
    let whose = saved.beside.account.as_ref();
    let ours = account.as_ref();
    whose.is_none_or(|whose| ours.is_some_and(|ours| ours.has_same_site(whose)))
}

/// Something to ask about a pull request.
pub(super) trait Wish: Sync {
    type Said: KeptSaid;
    const PURPOSE: Purpose;
    const KIND: LookKind;
    /// What the program does, for the log.
    const DOES: &str;

    fn pr(&self) -> &PrId;
    /// For an answer that isn't one.
    fn unreadable() -> String;
    /// What this program has done.
    fn done(&self, program: &str) -> String;

    /// Whether a new answer may take the place of this one. The user can have changed it.
    fn may_replace(&self, _known: &Self::Said) -> Result<(), String> {
        Ok(())
    }

    /// Reads all of it anew. Whatever can't be read stops it, so that the AI never takes it
    /// for something that isn't there.
    fn question(
        &self,
        engine: &Engine,
        account: &Account,
        logins: &Logins,
    ) -> impl Future<Output = Result<Question<Self::Said>, String>> + Send;
}

/// Whose texts they are. After a logout, the account can still look the same.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Logins {
    jira: u64,
    pub github: u64,
    /// `gh` can log in somebody else, and only the next sync notices.
    person: String,
}

pub(super) struct Question<T> {
    pub named: NamedByPr,
    /// The present key of its story, or of each that can be it. A move to another project
    /// changes it.
    pub keys_now: BTreeMap<StoryKey, StoryKey>,
    /// The commit that the pull request has.
    pub head: Sha,
    pub asked: Asked<T>,
}

/// It can only read an answer to its own job.
pub(super) struct Asked<T> {
    job: Job,
    read: Read<T>,
    renew: Renew<T>,
    /// See [`print`].
    print: String,
}

/// The field of a question that has code.
const CODE: &str = "lines";

impl<T> Question<T> {
    /// What the pull request names, and what the texts name that the AI would get.
    fn all_named(&self, repo: &str) -> (NamedProjects, Vec<StoryKey>) {
        let mut projects = NamedProjects::of(&self.named, &self.keys_now);
        let mut in_texts = Vec::new();
        // The text of its story can mean an issue beside that one.
        let mut own = vec![repo.to_owned()];
        own.extend(projects.of_story.iter().cloned());
        for_each_text(&self.asked.job.data, &mut |field, text| {
            // A number alone is mostly a color there.
            let own = if field == CODE { &[][..] } else { &own };
            in_texts.extend(every_story_in(text, own));
        });
        let of_texts = in_texts.iter().filter_map(StoryKey::project);
        let of_texts: BTreeSet<&str> = of_texts.collect();
        projects
            .mentioned
            .extend(of_texts.into_iter().map(String::from));
        in_texts.extend(self.keys_now.values().cloned());
        (projects, [self.named.keys.clone(), in_texts].concat())
    }
}

type Read<T> = Box<dyn FnOnce(&Value) -> Result<T, String> + Send>;
type Renew<T> = Box<dyn Fn(&mut T) + Send>;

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
}

enum First<T> {
    /// Nobody has to pay for this again.
    Known(StoryAnswer),
    Ask(Box<Question<T>>),
}

impl Engine {
    /// The user can stop it from the first moment until there is an answer.
    pub(super) async fn ask_about_pr<W: Wish>(
        &self,
        account: &Account,
        id: Uuid,
        wish: &W,
        agreed: Option<&AiTarget>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, W::KIND)?;
        let looked = self.look_at_pr(account, wish, agreed, &cancel).await;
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

    async fn look_at_pr<W: Wish>(
        &self,
        account: &Account,
        wish: &W,
        agreed: Option<&AiTarget>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let pr = wish.pr();
        let logins = self.logins_now(&self.lock()).ok_or(NO_PERSON)?;
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let read = || self.known_or_question(account, &logins, wish);
        // The questions hide them.
        let none = ShownSecrets::default();
        let choose = async |(projects, keys): (NamedProjects, Vec<StoryKey>)| {
            let mut rules = desk.rules_for_code(&pr.repo, projects).await?;
            if rules.stays_here.is_none() {
                rules.stays_here = self.promise(account, &[pr], &keys).await?;
            }
            if rules.stays_here.is_none() && !keys.is_empty() {
                rules.stays_here = self.promise_by_old_key(account, &keys).await?;
            }
            ai.choose(account, (&pr.repo, W::PURPOSE), &rules, agreed, &none)
                .await
        };
        let question = match unless_stopped(cancel, read()).await? {
            First::Known(answer) => return Ok(answer),
            First::Ask(question) => question,
        };
        // Whoever has to say yes first doesn't wait for the questions before this one.
        if let Chosen::Ask(first) =
            unless_stopped(cancel, choose(question.all_named(&pr.repo))).await?
        {
            return Ok(needs_yes(first));
        }
        drop(question);
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        // It can have waited for long: the commit, the texts and the settings may be others
        // by now, and somebody else may have asked the same.
        let question = match unless_stopped(cancel, read()).await? {
            First::Known(answer) => return Ok(answer),
            First::Ask(question) => question,
        };
        let choice = match unless_stopped(cancel, choose(question.all_named(&pr.repo))).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(needs_yes(first)),
        };
        let Question { head, asked, .. } = *question;
        let program = choice.program.name();
        let print = asked.print.clone();
        let said = match answer_to(ai, &choice, asked, W::unreadable, cancel).await {
            _ if cancel.is_cancelled() => {
                self.log_wish::<W>(program, pr, "stopped");
                return Err(super::STOPPED.into());
            }
            Ok(said) => said,
            Err(why) => {
                self.log_wish::<W>(program, pr, "the AI said nothing of use");
                return Err(why);
            }
        };
        self.log_wish::<W>(program, pr, "ok");
        let saved = SavedSaid {
            asked: print,
            whose: Some(logins.person.clone()),
            told: AboutPr {
                pr: pr.clone(),
                head,
                by: program.into(),
                at: Timestamp::now(),
                said,
            },
        };
        self.replace_what_was_said(account, &logins, saved, wish)?;
        Ok(StoryAnswer::Done(wish.done(program)))
    }

    /// `None` as long as GitHub hasn't said who is logged in.
    fn logins_now(&self, state: &State) -> Option<Logins> {
        Some(Logins {
            jira: *self.logins().borrow(),
            github: *self.github_logins().borrow(),
            person: state.github_id()?.into(),
        })
    }

    async fn known_or_question<W: Wish>(
        &self,
        account: &Account,
        logins: &Logins,
        wish: &W,
    ) -> Result<First<W::Said>, String> {
        let question = wish.question(self, account, logins).await?;
        if self.logins_now(&self.lock()).as_ref() != Some(logins) {
            return Err(OTHER_LOGIN.into());
        }
        if let Some(known) = self.known_answer(account, logins, wish.pr(), &question) {
            return Ok(First::Known(known));
        }
        // Before anybody pays for an answer that would go nowhere.
        may_replace(&self.lock(), wish)?;
        Ok(First::Ask(Box::new(question)))
    }

    /// The key that the story of a pull request has now, for a question without its texts. As
    /// long as nobody can tell which one it is, that of each story that it names.
    pub(super) async fn story_keys_now(
        &self,
        pr: &PrId,
        named: &NamedByPr,
    ) -> Result<BTreeMap<StoryKey, StoryKey>, String> {
        let asked = match &named.story {
            StoryOfPr::Known(key) | StoryOfPr::Elsewhere(key) => std::slice::from_ref(key),
            StoryOfPr::Unsure | StoryOfPr::Unread => &named.keys,
            StoryOfPr::None => &[],
        };
        let mut all = BTreeMap::new();
        // Each of them counts, so none is left out, however many there are.
        for some in asked.chunks(MOST_KEYS) {
            let (jira, login, _) = self.jira_of_now();
            let some = some.iter().cloned().collect();
            let (now, unknown) = self.keys_of_now(&jira, login, some).await;
            if let Some(key) = unknown.first() {
                return Err(format!(
                    "{key} can be the story of {pr} and couldn't be read, so nothing was sent to \
                     an AI. Try again."
                ));
            }
            all.extend(now);
        }
        Ok(all)
    }

    /// Why nothing of these pull requests goes to an AI service, if the user was told so when
    /// they handed over their story, or another one that they name. That stays true, whatever
    /// the settings say later, for as long as cruisectl knows the work.
    pub(super) async fn promise(
        &self,
        account: &Account,
        prs: &[&PrId],
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let places: Vec<(String, String)> = {
            let state = self.lock();
            let known = state.github.data.prs.iter();
            let known = known.filter(|known| prs.contains(&&known.id));
            known
                .map(|pr| (pr.id.repo.clone(), pr.branch.clone()))
                .collect()
        };
        let is_its_place = |repo: &str, of: &str| {
            let mut places = places.iter();
            places.any(|(known, branch)| repo.eq_ignore_ascii_case(known) && branch == of)
        };
        let (works, lost) = self.handed_over().await?;
        if let Some(lost) = lost
            .iter()
            .find(|lost| has_key(keys, &lost.story) || is_its_place(&lost.repo, &lost.branch))
        {
            return Ok(Some(lost_promise(&lost.story)));
        }
        let is_about_it = |saved: &&SavedWork| {
            let work = &saved.work;
            let is_same_site = is_on_site_of(saved, account);
            work.pr.as_ref().is_some_and(|pr| prs.contains(&pr))
                || is_its_place(&work.repo, &work.branch)
                || is_same_site && has_key(keys, &work.story)
        };
        let mut promised = works.iter().filter(|saved| saved.beside.only_here);
        let found = promised.find(is_about_it);
        Ok(found.map(|saved| kept_promise(&saved.work.story)))
    }

    /// The same for stories that have another key now. The work keeps the one from the day when
    /// it was handed over, so Jira is asked what has become of it. A task of our own is no story
    /// there and never gets another key.
    pub(super) async fn promise_by_old_key(
        &self,
        account: &Account,
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let (works, lost) = self.handed_over().await?;
        let promised = works.into_iter();
        let promised = promised.filter(|saved| saved.beside.only_here);
        let promised = promised.filter(|saved| is_on_site_of(saved, account));
        let stories = promised.map(|saved| saved.work.story);
        let stories: BTreeSet<StoryKey> = stories
            .chain(lost.iter().map(|lost| lost.story.clone()))
            .filter(|key| key.own_task().is_none())
            .collect();
        let stories: Vec<StoryKey> = stories.into_iter().collect();
        for some in stories.chunks(MOST_KEYS) {
            let (jira, login, _) = self.jira_of_now();
            let old = some.iter().cloned().collect();
            let (now, unknown) = self.keys_of_now(&jira, login, old).await;
            if let Some((old, _)) = now.iter().find(|(_, now)| has_key(keys, now)) {
                let is_lost = lost.iter().any(|lost| lost.story == *old);
                return Ok(Some(if is_lost {
                    lost_promise(old)
                } else {
                    kept_promise(old)
                }));
            }
            if let Some(story) = unknown.first() {
                return Ok(Some(format!(
                    "{story} was handed over, and its code may go to no AI service. Nobody could \
                     look up now whether this is about it, so nothing was sent. Try again."
                )));
            }
        }
        Ok(None)
    }

    async fn handed_over(&self) -> Result<(Vec<SavedWork>, Vec<LostWork>), String> {
        let read = |store: &mut Store| Ok((store.works()?.items, store.lost_works()?));
        self.book().call(read).await.map_err(|error| {
            format!(
                "The stories that you handed over couldn't be read, so nothing was sent to an \
                 AI: {error}"
            )
        })
    }

    /// What an AI has said to the same question. A new commit can leave all as it was, for
    /// example after a rebase.
    fn known_answer<T: KeptSaid>(
        &self,
        account: &Account,
        logins: &Logins,
        pr: &PrId,
        question: &Question<T>,
    ) -> Option<StoryAnswer> {
        // Nobody can change it until it is kept.
        let mut state = self.lock();
        let known: Option<SavedSaid<T>> = state.said_about(pr).cloned();
        let mut known = known.filter(|known| known.asked == question.asked.print)?;
        let text = format!(
            "Nothing has changed since {} looked at {pr}.",
            known.told.by
        );
        let before = known.told.clone();
        known.told.head = question.head.clone();
        (question.asked.renew)(&mut known.told.said);
        if known.told != before {
            self.keep_what_was_said(&mut state, account, logins, known)
                .ok()?;
        }
        Some(StoryAnswer::Done(text))
    }

    fn replace_what_was_said<W: Wish>(
        &self,
        account: &Account,
        logins: &Logins,
        said: SavedSaid<W::Said>,
        wish: &W,
    ) -> Result<(), String> {
        let mut state = self.lock();
        may_replace(&state, wish)?;
        self.keep_what_was_said(&mut state, account, logins, said)
    }

    /// Nobody gets to see what an AI said about the texts of another login.
    fn keep_what_was_said<T: KeptSaid>(
        &self,
        state: &mut State,
        account: &Account,
        logins: &Logins,
        said: SavedSaid<T>,
    ) -> Result<(), String> {
        let now = self.logins_now(state);
        if state.whose.account != *account || now.as_ref() != Some(logins) {
            return Err(LOGIN_CHANGED.into());
        }
        state.keep_said(said);
        Ok(())
    }

    /// Without any text of the pull request or the AI, as the log is kept.
    fn log_wish<W: Wish>(&self, program: &str, pr: &PrId, result: &str) {
        let label = Label {
            what: format!("{} with {program}", W::DOES),
            target: Some(pr.to_string()),
            done: String::new(),
        };
        self.change(|state| state.log_action(&label, result));
    }
}

fn may_replace<W: Wish>(state: &State, wish: &W) -> Result<(), String> {
    let known = state.said_about::<W::Said>(wish.pr());
    known.map_or(Ok(()), |known| wish.may_replace(&known.told.said))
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
    let mut print = String::new();
    for byte in all.finalize() {
        let _ = write!(print, "{byte:02x}");
    }
    print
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
