//! Whether an agent can start on a story: `:ready`. What costs nothing comes first, and
//! nobody pays twice for the same text.

use std::fmt::Write as _;

use jiff::Timestamp;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::consent::{AskFirst, Chosen, Purpose};
use super::rules::projects_of;
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, AiDesk, Engine};
use crate::ai::{AiError, Answer, Choice};
use crate::clean::clean;
use crate::domain::{
    Actor, AiTarget, Fingerprint, Readiness, ReadyBy, ReadyRecord, StoryAnswer, StoryDetails,
    StoryKey, StoryRequest, StoryService, quoted,
};
use crate::engine::text::Label;
use crate::engine::works::number_of_save;
use crate::ports::PortError;
use crate::ready::{left_out, read_answer, ready_job, rules};
use crate::store::SavedReady;

const NO_AI: &str = "No AI can check stories here. You can say :ready yes yourself.";
const NOBODY_KNOWS: &str = "Jira hasn't said yet whose stories these are. Try again later.";
const BAD_ANSWER: &str = "The AI didn't answer as asked, so the story isn't checked. Try again.";

/// A story as it was just read.
pub(super) struct Story {
    site: String,
    /// The key by which somebody asked for it.
    asked: StoryKey,
    /// The one that it has now.
    key: StoryKey,
    details: StoryDetails,
    print: Fingerprint,
    /// What was known about it before.
    known: Option<ReadyRecord>,
}

impl Story {
    /// Whose limits count for it.
    fn projects(&self) -> Vec<String> {
        projects_of(&self.asked, &self.key)
    }
}

/// What can be told without an AI.
pub(super) enum First {
    Known(Told),
    Ask(Box<Story>),
}

/// What is known about a story now.
pub(super) struct Told {
    /// Unknown if somebody has changed the story during its check.
    pub readiness: Readiness,
    pub is_saved: bool,
    text: String,
}

impl Told {
    fn into_answer(self) -> StoryAnswer {
        StoryAnswer::Done(with_warning(self.text, self.is_saved))
    }
}

/// How one check went.
pub(super) enum Checked {
    /// No AI had to look at it any more.
    Known(Told),
    Judged(Told),
    /// The AI got nothing, because the user has to say yes to this first.
    NeedsYes(AskFirst),
}

/// Why a story isn't checked.
pub(super) struct Trouble {
    pub why: String,
    pub kind: TroubleKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TroubleKind {
    /// Another story would have the same.
    All,
    /// Only this story can't be read or judged, and no AI got it.
    Story,
    /// An AI got the story, and its answer is of no use.
    Answer,
}

impl From<String> for Trouble {
    fn from(why: String) -> Self {
        Self {
            why,
            kind: TroubleKind::All,
        }
    }
}

impl From<&'static str> for Trouble {
    fn from(why: &'static str) -> Self {
        String::from(why).into()
    }
}

impl From<PortError> for Trouble {
    fn from(error: PortError) -> Self {
        let kind = match error {
            PortError::Refused(_) | PortError::Other(_) => TroubleKind::Story,
            _ => TroubleKind::All,
        };
        Self {
            why: error.to_string(),
            kind,
        }
    }
}

impl From<AiError> for Trouble {
    fn from(error: AiError) -> Self {
        let kind = match error {
            AiError::TooSlow(_) | AiError::TooLarge(_) | AiError::Unusable(_) => {
                TroubleKind::Answer
            }
            _ => TroubleKind::All,
        };
        Self {
            why: error.to_string(),
            kind,
        }
    }
}

impl Trouble {
    fn bad_answer() -> Self {
        Self {
            why: BAD_ANSWER.into(),
            kind: TroubleKind::Answer,
        }
    }
}

impl Engine {
    /// The user can stop it from the first moment until there is an answer.
    pub(super) async fn check_story(
        &self,
        account: &Account,
        id: Uuid,
        key: &StoryKey,
        agreed: Option<&AiTarget>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, LookKind::Check)?;
        let work = async {
            let first = unless_stopped(&cancel, self.look_first(account, key)).await?;
            let story = match first {
                First::Known(told) => return Ok(told.into_answer()),
                First::Ask(story) => story,
            };
            let projects = story.projects();
            let named = projects.join(", ");
            // Whoever has to say yes first doesn't wait for the checks before this one.
            let choose = self.choose_checker(account, (&projects, &named), agreed);
            if let Chosen::Ask(first) = unless_stopped(&cancel, choose).await? {
                return Ok(needs_yes(first));
            }
            let checked = self.check_in_turn(account, key, agreed, &cancel).await?;
            Ok(match checked {
                Checked::Known(told) | Checked::Judged(told) => told.into_answer(),
                Checked::NeedsYes(first) => needs_yes(first),
            })
        };
        let checked: Result<_, Trouble> = work.await;
        self.end_look(id);
        // What was paid for stays, also if the stop came a moment later.
        checked.map_err(|trouble| {
            if cancel.is_cancelled() {
                self.lock().new_stories.why_stopped().into()
            } else {
                trouble.why
            }
        })
    }

    /// Which AI checks a story of these projects. `named` is what the question calls them.
    pub(super) async fn choose_checker(
        &self,
        account: &Account,
        (projects, named): (&[String], &str),
        agreed: Option<&AiTarget>,
    ) -> Result<Chosen, String> {
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let rules = desk.rules_for_story(projects).await?;
        // The question hides them.
        let none = ShownSecrets::default();
        ai.choose(account, (named, Purpose::Check), &rules, agreed, &none)
            .await
    }

    /// Waits until no other AI writes or checks.
    pub(super) async fn check_in_turn(
        &self,
        account: &Account,
        key: &StoryKey,
        agreed: Option<&AiTarget>,
        cancel: &CancellationToken,
    ) -> Result<Checked, Trouble> {
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let turn = async { Ok::<_, Trouble>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        // It can have waited for long, and somebody else may have asked the same.
        let story = match unless_stopped(cancel, self.look_first(account, key)).await? {
            First::Known(told) => return Ok(Checked::Known(told)),
            First::Ask(story) => story,
        };
        let projects = story.projects();
        let named = projects.join(", ");
        // The settings can have changed meanwhile too.
        let choose = self.choose_checker(account, (&projects, &named), agreed);
        let choice = match unless_stopped(cancel, choose).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(Checked::NeedsYes(first)),
        };
        let record = self.judge(ai, &choice, &story, cancel).await?;
        Ok(Checked::Judged(
            self.tell_judged(account, *story, record).await,
        ))
    }

    /// The user's own word, which counts more than any other, or takes it back.
    pub(in crate::engine::create) async fn say_ready(
        &self,
        account: &Account,
        key: &StoryKey,
        is_ready: bool,
        seen: Option<Timestamp>,
    ) -> Result<StoryAnswer, String> {
        let story = self.read_to_check(account, key).await;
        let story = story.map_err(|trouble| trouble.why)?;
        if is_ready {
            let Some(updated) = story.details.updated else {
                let service = StoryService::of(account.as_ref()).name();
                return Err(format!(
                    "{service} didn't say when {key} last changed, so cruisectl can't tell \
                     whether you have seen it as it is now. Try again."
                ));
            };
            if seen.is_none_or(|seen| updated > seen) {
                return Ok(ask_about_newer(&story.key, &story.details));
            }
        }
        let is_mine = |kept: &&ReadyRecord| {
            kept.by == ReadyBy::Me && kept.answer.readiness == Readiness::Ready
        };
        let key = story.key.clone();
        if !is_ready && !story.known.as_ref().is_some_and(|kept| is_mine(&kept)) {
            let text = format!("You haven't called {key} ready, so nothing has changed.");
            return Ok(StoryAnswer::Done(text));
        }
        let (readiness, text) = if is_ready {
            let text = format!(
                "{key} counts as ready until its title, description or criteria change. \
                 :ready no undoes it."
            );
            (Readiness::Ready, text)
        } else {
            let text = format!("{key} doesn't count as ready any more. :ready checks it.");
            (Readiness::Unknown, text)
        };
        let record = ReadyRecord::by_me(story.print.clone(), readiness, Timestamp::now());
        let (kept, is_saved) = self.keep_answer(&story, record).await;
        // What came back can be about an older text.
        self.compare_and_save(account, &story.details).await;
        let is_back = !is_ready && kept.readiness(&story.print) != Readiness::Unknown;
        let text = if is_back {
            format!(
                "Your word is gone, and the last check counts again: {}",
                told(&key, &kept)
            )
        } else {
            text
        };
        Ok(StoryAnswer::Done(with_warning(text, is_saved)))
    }

    async fn read_to_check(&self, account: &Account, key: &StoryKey) -> Result<Story, Trouble> {
        let site = match account {
            Some(account) => account.site.clone(),
            None if self.lock().demo => String::new(),
            None => return Err(self.lock().service().says(NOBODY_KNOWS).into()),
        };
        let asked = key.clone();
        let details = self.ask_jira(account, async move |jira| jira.details(&asked, None).await);
        let details = details.await?;
        self.compare_and_save(account, &details).await;
        let known = self.book().ready_of(&site, &details.key).await;
        Ok(Story {
            site,
            asked: key.clone(),
            key: details.key.clone(),
            print: Fingerprint::of_details(&details),
            details,
            known: known.map_err(|error| Trouble::from(error.to_string()))?,
        })
    }

    pub(super) async fn look_first(
        &self,
        account: &Account,
        key: &StoryKey,
    ) -> Result<First, Trouble> {
        let service = StoryService::of(account.as_ref());
        let story = self.read_to_check(account, key).await?;
        let kept = story.known.as_ref().filter(|kept| {
            kept.is_about(&story.print) && kept.answer.readiness != Readiness::Unknown
        });
        if let Some(mine) = kept.filter(|kept| kept.by == ReadyBy::Me) {
            return Ok(First::Known(
                self.tell_again(service, &story, mine.clone()).await,
            ));
        }
        match rules(&story.details) {
            Some(Readiness::Unknown) => {
                let why = story.details.comments_problem.unwrap_or_default();
                Err(Trouble {
                    why: format!(
                        "The comments of {} couldn't be read, so nobody can tell whether it's \
                         ready: {why}",
                        story.key
                    ),
                    kind: TroubleKind::Story,
                })
            }
            Some(readiness) => {
                let now = Timestamp::now();
                let found = ReadyRecord::by_rules(story.print.clone(), readiness, now);
                let (record, is_saved) = self.keep_answer(&story, found).await;
                if record.by == ReadyBy::Rules {
                    self.log_check(&story, None, readiness_result(&record.answer.readiness));
                }
                Ok(First::Known(Told {
                    text: told(&story.key, &record),
                    readiness: record.answer.readiness,
                    is_saved,
                }))
            }
            None => match kept.filter(|kept| kept.by != ReadyBy::Rules) {
                Some(kept) => Ok(First::Known(
                    self.tell_again(service, &story, kept.clone()).await,
                )),
                None => Ok(First::Ask(Box::new(story))),
            },
        }
    }

    /// Nothing has changed since this answer, so it holds again.
    async fn tell_again(&self, service: StoryService, story: &Story, kept: ReadyRecord) -> Told {
        let since = match kept.asked {
            Some(_) => service.says("you asked in Jira"),
            None => "the last check".into(),
        };
        let text = format!(
            "Nothing has changed since {since}: {}",
            told(&story.key, &kept)
        );
        let (record, is_saved) = self.keep_answer(story, kept).await;
        Told {
            readiness: record.answer.readiness,
            is_saved,
            text,
        }
    }

    async fn judge(
        &self,
        ai: &AiDesk,
        choice: &Choice,
        story: &Story,
        cancel: &CancellationToken,
    ) -> Result<ReadyRecord, Trouble> {
        let desk = self.desk().ok_or(NO_AI)?;
        let told_to = desk.told_to(choice, &story.asked, &story.details);
        let readable = unless_stopped(cancel, told_to).await?;
        let known = self.hidden_in_comments().for_agents();
        let job = ready_job(&readable, None, &known);
        let program = choice.program.name();
        let reply = ai.programs.run(choice, &job, cancel).await;
        let answer = reply.map_err(Trouble::from).and_then(|reply| {
            let Answer::Checked(value) = reply.answer else {
                return Err(Trouble::bad_answer());
            };
            let answer = read_answer(&value).map_err(|_| Trouble::bad_answer())?;
            if answer.readiness == Readiness::Unknown {
                return Err(Trouble::bad_answer());
            }
            Ok(answer)
        });
        match answer {
            Ok(answer) => Ok(ReadyRecord::by_agent(
                story.print.clone(),
                program.into(),
                answer,
                left_out(&readable, None, &known),
                Timestamp::now(),
            )),
            Err(trouble) => {
                let result = if cancel.is_cancelled() {
                    "stopped"
                } else {
                    "failed"
                };
                self.log_check(story, Some(program), result);
                Err(trouble)
            }
        }
    }

    /// Without any text of the story or the AI, as the log is kept.
    fn log_check(&self, story: &Story, program: Option<&str>, result: &str) {
        let what = match program {
            Some(name) => format!("check a story with {name}"),
            None => "check a story".into(),
        };
        let label = Label {
            what,
            target: Some(story.key.to_string()),
            done: String::new(),
        };
        let site = (!story.site.is_empty()).then(|| story.site.clone());
        self.change(|state| state.log_event(Actor::Me, &label, site, result));
    }

    async fn tell_judged(&self, account: &Account, story: Story, found: ReadyRecord) -> Told {
        let program = match &found.by {
            ReadyBy::Agent(name) => Some(name.clone()),
            _ => None,
        };
        let checked = readiness_result(&found.answer.readiness);
        let (record, is_saved) = self.keep_answer(&story, found).await;
        let mut told = Told {
            text: told(&story.key, &record),
            readiness: record.answer.readiness.clone(),
            is_saved,
        };
        // Whoever reads it also tells the board whether the answer still holds,
        // but only on the site where this story was checked.
        let now = self.story_of(story.key.clone(), account.as_ref()).await;
        // Without its comments, nobody knows whether it's another one.
        let now_print = now
            .ok()
            .filter(|now| now.comments_problem.is_none())
            .map(|now| Fingerprint::of_details(&now));
        let result = match &now_print {
            Some(print) if *print != story.print => format!("{checked}, changed during the check"),
            _ => checked.into(),
        };
        self.log_check(&story, program.as_deref(), &result);
        if now_print.is_some_and(|print| !record.is_about(&print)) {
            let but = " But somebody has changed it meanwhile. Check it again.";
            told.text.push_str(but);
            told.readiness = Readiness::Unknown;
        }
        told
    }

    /// Returns the answer that counts, since the user can have said something else
    /// meanwhile, and whether it is saved.
    async fn keep_answer(&self, story: &Story, found: ReadyRecord) -> (ReadyRecord, bool) {
        let saved = SavedReady {
            site: story.site.clone(),
            story: story.key.clone(),
            record: found.with_updated(story.details.updated),
        };
        match self
            .book()
            .keep_ready(saved.clone(), story.known.clone())
            .await
        {
            Ok(record) => (record, true),
            Err(error) => {
                tracing::warn!("whether a story is ready could not be saved: {error}");
                let record = saved.record.clone();
                self.learn_mark(saved, number_of_save());
                (record, false)
            }
        }
    }
}

/// The user speaks about what they have seen, which isn't what Jira has now.
fn ask_about_newer(key: &StoryKey, now: &StoryDetails) -> StoryAnswer {
    StoryAnswer::HasChanged {
        question: format!(
            "{key} may have changed since you last saw it. Its title is now:\n{}\n\
             Open the story to see the rest.\nCall it ready as it is now?",
            quoted(&clean(&now.title))
        ),
        yes: Box::new(StoryRequest::SayReady {
            key: key.clone(),
            is_ready: true,
            seen: now.updated,
        }),
    }
}

pub(super) fn needs_yes(first: AskFirst) -> StoryAnswer {
    StoryAnswer::NeedsAiConsent {
        question: first.text(),
        target: Box::new(first.target),
        unsaved: Vec::new(),
    }
}

fn with_warning(text: String, is_saved: bool) -> String {
    if is_saved {
        return text;
    }
    format!("{text} This couldn't be saved, so it's lost when the engine ends.")
}

fn readiness_result(readiness: &Readiness) -> &'static str {
    match readiness {
        Readiness::Ready => "ready",
        Readiness::Unclear(_) => "unclear",
        Readiness::TooBig(_) => "too big",
        Readiness::Unknown => "failed",
    }
}

/// Such as `PAY-1 is unclear, says Codex: ...`.
fn told(key: &StoryKey, record: &ReadyRecord) -> String {
    let (what, why) = match &record.answer.readiness {
        Readiness::Unknown => ("isn't checked", ""),
        Readiness::Ready => ("is ready", ""),
        Readiness::Unclear(why) => ("is unclear", why.as_str()),
        Readiness::TooBig(why) => ("is too big", why.as_str()),
    };
    let who = match &record.by {
        ReadyBy::Rules => String::new(),
        ReadyBy::Agent(name) => format!(", says {name}"),
        ReadyBy::Me => ", as you said".into(),
    };
    let mut text = format!("{key} {what}{who}");
    if why.is_empty() {
        text.push('.');
    } else {
        let _ = write!(text, ": {why}");
    }
    if !record.answer.questions.is_empty() && record.asked.is_none() {
        text.push_str(" :ready ask puts its questions into a comment.");
    }
    text
}
