//! What a reviewer should look at in the pull request of a colleague. It is the only
//! question that gives code to an AI, so the repo has to allow it, and it is about the
//! commit that the user sees or not asked at all.

use std::fmt::Write as _;
use std::sync::Arc;

use jiff::Timestamp;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::rules::NamedProjects;
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, AiDesk, Engine, in_background};
use crate::ai::{Answer, BadHints, Choice, Job, ToReviewWithHints, hints_job, read_hints};
use crate::domain::{
    AiTarget, Changes, Content, KnownHints, PrId, ReviewHints, Sha, StoryAnswer, StoryDetails,
    StoryKey, StoryService, Subject,
};
use crate::engine::linking::{NamedByPr, StoryOfPr};
use crate::engine::state::State;
use crate::engine::text::{Label, REPORT};
use crate::ports::PrTexts;
use crate::store::{SavedHints, SavedWork, Store};

const NO_AI: &str = "No AI can look at pull requests here.";
const LOGIN_CHANGED: &str = "The login changed meanwhile, so what the AI said is gone. Once \
                             you are logged in, ask again.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so nothing was sent. Ask again.";
const NO_PERSON: &str = "GitHub hasn't said yet who you are, so nothing was sent. Sync, then ask \
                         again.";
const NOTHING_TO_SEE: &str = "This pull request has no changed line that an AI may see, so \
                              nothing was sent.";

pub(super) struct Wanted<'a> {
    pub pr: &'a PrId,
    /// The commit that the user sees.
    pub head: &'a Sha,
    pub agreed: Option<&'a AiTarget>,
}

/// Whose texts they are. After a logout, the account can still look the same.
#[derive(Clone, PartialEq, Eq)]
struct Logins {
    jira: u64,
    github: u64,
    /// `gh` can log in somebody else, and only the next sync notices.
    person: String,
}

/// All that a question needs, as it was just read.
struct Material {
    texts: PrTexts,
    story: Option<StoryDetails>,
    /// All keys that the pull request names, whether they are stories or not.
    keys: Vec<StoryKey>,
    changes: Changes,
}

impl Material {
    fn about(&self) -> ToReviewWithHints<'_> {
        ToReviewWithHints {
            title: &self.texts.title,
            text: &self.texts.body,
            story: self.story.as_ref(),
            perhaps_stories: if self.story.is_some() {
                &[]
            } else {
                &self.keys
            },
            changes: &self.changes,
        }
    }

    fn projects(&self) -> NamedProjects {
        let of = |key: &StoryKey| key.project().map(String::from);
        NamedProjects {
            of_story: self.story.as_ref().and_then(|story| of(&story.key)),
            mentioned: self.keys.iter().filter_map(of).collect(),
        }
    }
}

/// A question, and what it is made of.
struct Question {
    material: Arc<Material>,
    job: Job,
    /// See [`print`].
    print: String,
}

enum First {
    /// Nobody has to pay for this again.
    Known(StoryAnswer),
    Ask(Box<Question>),
}

impl Engine {
    /// The user can stop it from the first moment until there is an answer.
    pub(super) async fn look_for_reviewer(
        &self,
        account: &Account,
        id: Uuid,
        wanted: Wanted<'_>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, LookKind::Hints)?;
        let looked = self.look_at_pr(account, &wanted, &cancel).await;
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

    async fn look_at_pr(
        &self,
        account: &Account,
        wanted: &Wanted<'_>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let logins = self.logins_now(&self.lock()).ok_or(NO_PERSON)?;
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let read = || self.question_about(account, &logins, wanted);
        // The question hides them.
        let none = ShownSecrets::default();
        let choose = async |question: &Question| {
            let (repo, projects) = (&wanted.pr.repo, question.material.projects());
            let mut rules = desk.rules_for_code(repo, projects).await?;
            if rules.stays_here.is_none() {
                let keys = &question.material.keys;
                rules.stays_here = self.promise(account, wanted.pr, keys).await?;
            }
            ai.choose(
                account,
                (repo, Purpose::Hints),
                &rules,
                wanted.agreed,
                &none,
            )
            .await
        };
        let question = match unless_stopped(cancel, read()).await? {
            First::Known(answer) => return Ok(answer),
            First::Ask(question) => question,
        };
        // Whoever has to say yes first doesn't wait for the questions before this one.
        if let Chosen::Ask(first) = unless_stopped(cancel, choose(&question)).await? {
            return Ok(needs_yes(first));
        }
        drop(question);
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        // It can have waited for long: the commit, the story and the settings may be others
        // by now, and somebody else may have asked the same.
        let question = match unless_stopped(cancel, read()).await? {
            First::Known(answer) => return Ok(answer),
            First::Ask(question) => question,
        };
        let choice = match unless_stopped(cancel, choose(&question)).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(needs_yes(first)),
        };
        let Question {
            material,
            job,
            print,
        } = *question;
        let program = choice.program.name();
        let said = hints_of(ai, &choice, (&job, material), cancel).await;
        let hints = match said {
            _ if cancel.is_cancelled() => {
                self.log_hints(program, wanted.pr, "stopped");
                return Err(super::STOPPED.into());
            }
            Ok(hints) => hints,
            Err(why) => {
                self.log_hints(program, wanted.pr, "the AI said nothing of use");
                return Err(why);
            }
        };
        self.log_hints(program, wanted.pr, "ok");
        let saved = SavedHints {
            asked: print,
            whose: Some(logins.person.clone()),
            told: KnownHints {
                pr: wanted.pr.clone(),
                head: wanted.head.clone(),
                by: program.into(),
                at: Timestamp::now(),
                hints,
            },
        };
        self.keep_hints(account, &logins, saved)?;
        let text = format!("{program} has looked at {}.", wanted.pr);
        Ok(StoryAnswer::Done(text))
    }

    /// `None` as long as GitHub hasn't said who is logged in.
    fn logins_now(&self, state: &State) -> Option<Logins> {
        Some(Logins {
            jira: *self.logins().borrow(),
            github: *self.github_logins().borrow(),
            person: state.github_id()?.into(),
        })
    }

    /// Reads all of it anew. Whatever can't be read stops it, so that the AI never takes it
    /// for something that isn't there.
    async fn question_about(
        &self,
        account: &Account,
        logins: &Logins,
        wanted: &Wanted<'_>,
    ) -> Result<First, String> {
        let pr = wanted.pr;
        let named = self.lock().named_by_pr(pr);
        let NamedByPr { story, keys } = named.ok_or_else(|| {
            format!("{pr} isn't among the open pull requests. Look at it on GitHub.")
        })?;
        let changes = self.changes_now(logins, wanted).await?;
        let (github, asked) = (self.ports().github.clone(), pr.clone());
        let texts = async move { github.pr_texts(&asked).await };
        let texts = self.ask_github_for_user(logins.github, texts).await?;
        let story = match story {
            StoryOfPr::Unread => return Err(unread(StoryService::of(account.as_ref()), pr, &keys)),
            StoryOfPr::None | StoryOfPr::Unsure => None,
            StoryOfPr::Known(key) => Some(self.story_for_hints(account, pr, key, "").await?),
            StoryOfPr::Elsewhere(key) => {
                let but = " If it isn't its story, link the pull request to another one or to \
                           none.";
                Some(self.story_for_hints(account, pr, key, but).await?)
            }
        };
        let material = Arc::new(Material {
            texts,
            story,
            keys,
            changes,
        });
        let of = material.clone();
        let job = in_background(move || {
            let job = hints_job(&of.about())?;
            let print = print(&job);
            Some((job, print))
        });
        let (job, print) = job.await?.ok_or(NOTHING_TO_SEE)?;
        if self.logins_now(&self.lock()).as_ref() != Some(logins) {
            return Err(OTHER_LOGIN.into());
        }
        if let Some(answer) = self.known_hints(account, logins, wanted, &print) {
            return Ok(First::Known(answer));
        }
        Ok(First::Ask(Box::new(Question {
            material,
            job,
            print,
        })))
    }

    /// Why the code of this pull request goes to no AI service, if the user was told so when
    /// they handed over its story, or another one that it names. That stays true, whatever
    /// the settings say later, for as long as cruisectl knows the work.
    async fn promise(
        &self,
        account: &Account,
        pr: &PrId,
        keys: &[StoryKey],
    ) -> Result<Option<String>, String> {
        let branch = {
            let state = self.lock();
            let mut prs = state.github.data.prs.iter();
            prs.find(|known| known.id == *pr)
                .map(|pr| pr.branch.clone())
        };
        let is_its_place = |repo: &str, of: &str| {
            repo.eq_ignore_ascii_case(&pr.repo) && branch.as_deref() == Some(of)
        };
        let read = |store: &mut Store| Ok((store.works()?.items, store.lost_works()?));
        let (works, lost) = self.book().call(read).await.map_err(|error| {
            format!(
                "The stories that you handed over couldn't be read, so nothing was sent to an \
                 AI: {error}"
            )
        })?;
        if let Some(lost) = lost
            .iter()
            .find(|lost| keys.contains(&lost.story) || is_its_place(&lost.repo, &lost.branch))
        {
            return Ok(Some(format!(
                "What you agreed to when you handed over {} can't be read any more, so its code \
                 goes to no AI service.",
                lost.story
            )));
        }
        let is_about_it = |saved: &&SavedWork| {
            let (work, whose) = (&saved.work, &saved.beside.account);
            // Another site can have a story with the same key.
            let is_same_site = whose.as_ref().is_none_or(|whose| {
                let ours = account.as_ref();
                ours.is_some_and(|ours| ours.has_same_site(whose))
            });
            work.pr.as_ref() == Some(pr)
                || is_its_place(&work.repo, &work.branch)
                || is_same_site && keys.contains(&work.story)
        };
        let mut promised = works.iter().filter(|saved| saved.beside.only_here);
        Ok(promised.find(is_about_it).map(|saved| {
            format!(
                "When you handed over {}, cruisectl said that its code goes to no AI service, \
                 so nothing was sent.",
                saved.work.story
            )
        }))
    }

    /// The changes, if they still lead to the commit that the user sees.
    async fn changes_now(&self, logins: &Logins, wanted: &Wanted<'_>) -> Result<Changes, String> {
        let github = self.ports().github.clone();
        let at = Subject::Changes(wanted.pr.clone());
        let look = async move { github.look(&at).await };
        let Content::Changes(changes) = self.ask_github_for_user(logins.github, look).await? else {
            return Err(REPORT.into());
        };
        if changes.head != *wanted.head {
            return Err(format!(
                "{} has new commits, so nothing was sent. Look at them first, then ask again.",
                wanted.pr
            ));
        }
        Ok(changes)
    }

    async fn story_for_hints(
        &self,
        account: &Account,
        pr: &PrId,
        key: StoryKey,
        but: &str,
    ) -> Result<StoryDetails, String> {
        let asked = key.clone();
        let read = self.ask_jira(account, async move |jira| jira.details(&asked, None).await);
        read.await.map_err(|why| {
            let mut text = format!(
                "{key}, the story of {pr}, couldn't be read, so nothing was sent to an AI: {why}"
            );
            let _ = write!(text, "{but}");
            text
        })
    }

    /// What an AI has said to the same question. A new commit can leave all as it was, for
    /// example after a rebase.
    fn known_hints(
        &self,
        account: &Account,
        logins: &Logins,
        wanted: &Wanted<'_>,
        print: &str,
    ) -> Option<StoryAnswer> {
        let known = self.lock().hints_about(wanted.pr).cloned();
        let mut known = known.filter(|known| known.asked == print)?;
        let text = format!(
            "Nothing has changed since {} looked at {}.",
            known.told.by, wanted.pr
        );
        if known.told.head != *wanted.head {
            known.told.head = wanted.head.clone();
            self.keep_hints(account, logins, known).ok()?;
        }
        Some(StoryAnswer::Done(text))
    }

    /// Nobody gets to see what an AI said about the texts of another login.
    fn keep_hints(
        &self,
        account: &Account,
        logins: &Logins,
        hints: SavedHints,
    ) -> Result<(), String> {
        let mut state = self.lock();
        let now = self.logins_now(&state);
        if state.whose.account != *account || now.as_ref() != Some(logins) {
            return Err(LOGIN_CHANGED.into());
        }
        state.keep_hints(hints);
        Ok(())
    }

    /// Without any text of the pull request or the AI, as the log is kept.
    fn log_hints(&self, program: &str, pr: &PrId, result: &str) {
        let label = Label {
            what: format!("look at a pull request with {program}"),
            target: Some(pr.to_string()),
            done: String::new(),
        };
        self.change(|state| state.log_action(&label, result));
    }
}

/// Only this gives code to a program.
async fn hints_of(
    ai: &AiDesk,
    choice: &Choice,
    (job, material): (&Job, Arc<Material>),
    cancel: &CancellationToken,
) -> Result<ReviewHints, String> {
    let reply = ai.programs.run(choice, job, cancel).await;
    let reply = reply.map_err(|error| error.to_string())?;
    let Answer::Checked(value) = reply.answer else {
        return Err(BadHints.to_string());
    };
    let read = in_background(move || read_hints(&value, &material.about()));
    read.await?.map_err(|bad| bad.to_string())
}

fn unread(service: StoryService, pr: &PrId, keys: &[StoryKey]) -> String {
    let keys: Vec<_> = keys.iter().map(StoryKey::to_string).collect();
    format!(
        "{pr} names {}, and {} hasn't said yet what is on your board, so nothing was sent to an \
         AI. Sync, then ask again.",
        keys.join(", "),
        service.name()
    )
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
