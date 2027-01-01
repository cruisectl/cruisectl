//! Stories that an AI program writes. The program only gives a title and a text:
//! the project, the work type and everything else come from the user, and only
//! [`Engine::create_story`] talks to Jira.
//!
//! The draft with the note is on disk before anything else happens. An AI that was
//! stopped, by whatever, never starts again by itself.

mod about_pr;
mod check;
mod check_many;
mod compare;
mod consent;
mod hints;
mod improve;
mod inquiry;
mod notes;
mod older;
mod outcome;
mod promise;
mod rejected;
mod replies;
mod repo_rules;
mod report;
mod rules;
mod rules_due;
mod same_note;
mod secrets;
mod slides;
mod split;
mod suggest;
mod take_back;
mod turn;
mod verdict;
mod which;
mod write;

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use uuid::Uuid;

use super::desk::Entries;
use super::{Account, Engine, GONE};
use crate::ai::Programs;
use crate::domain::{AiRequest, StoryAnswer};
use crate::engine::lifecycle::REJECTED;
use crate::engine::text::REPORT;
use crate::story_draft::Draft;

use self::hints::ForReviewer;
pub(in crate::engine) use self::improve::Wanted;
use self::replies::ForAuthor;
use self::repo_rules::ForRepo;
pub(in crate::engine) use self::rules::{are_all_local, stays_here};
use self::slides::WantedSlides;
use self::split::ForSplit;
pub(super) use self::suggest::Look;

// Which AI may read the issues of a repo.
pub(in crate::engine) use self::rules::{
    issues_stay_here, leave_out_titles, may_read_all, projects_beside, unknown_issues_stay_here,
    why_no_issue,
};

pub(super) const STILL_WRITES: &str = "The AI is still writing this story. Stop it first.";
const NO_FORM: &str = "The AI didn't answer as asked. Try again.";
const NO_AI: &str = "No AI can write stories here.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so nothing was sent. Ask again.";
const TOO_LATE: &str = "The AI is done with this story already, so it can't be stopped.";
/// For the log.
const OF_NO_USE: &str = "the AI said nothing of use";
const STOPPED: &str = "You stopped the AI.";
const ENDED_AT_WORK: &str = "cruisectl ended while the AI was at work.";
const ENGINE_ENDED: &str = "cruisectl ended while the AI was writing, so nothing was created.";

/// What is needed to ask an AI.
pub(super) struct AiDesk {
    programs: Arc<dyn Programs>,
    consents: PathBuf,
    /// Titles that the user doesn't want to see again.
    rejected: PathBuf,
    /// Held by whoever changes one of the files.
    files: Mutex<()>,
    /// Held while a program writes: one after the other.
    turn: Mutex<()>,
    /// Held while one looks for rules, also if the user didn't ask for that.
    rules_turn: Mutex<()>,
}

impl AiDesk {
    pub fn new(programs: Arc<dyn Programs>, consents: PathBuf) -> Self {
        Self {
            programs,
            rejected: consents.with_file_name(REJECTED),
            consents,
            files: Mutex::default(),
            turn: Mutex::default(),
            rules_turn: Mutex::default(),
        }
    }
}

impl Engine {
    /// It can take some seconds until a program has said who gets the texts. Whoever is logged in
    /// by then may not know them, so this comes last before they are sent.
    fn check_same_login(&self, account: &Account) -> Result<(), &'static str> {
        let is_same = self.lock().whose.account == *account;
        is_same.then_some(()).ok_or(OTHER_LOGIN)
    }

    pub(super) async fn ask_ai(
        &self,
        account: &Account,
        request: AiRequest,
    ) -> Result<StoryAnswer, String> {
        match request {
            AiRequest::Write {
                notes,
                is_other_way,
                agreed,
            } => {
                self.write_stories(account, notes, is_other_way, agreed.as_ref())
                    .await
            }
            AiRequest::Suggest { id, epic, agreed } => {
                self.suggest(account, id, epic, agreed.as_ref()).await
            }
            AiRequest::Check { id, story, agreed } => {
                self.check_story(account, id, &story, agreed.as_ref()).await
            }
            AiRequest::CountChecks { id, of } => self.count_checks(account, id, of).await,
            AiRequest::CheckMany {
                id,
                stories,
                agreed,
            } => self.check_stories(account, id, stories, &agreed).await,
            AiRequest::StopChecks => Ok(self.stop_checks()),
            AiRequest::Hints {
                id,
                pr,
                head,
                agreed,
            } => {
                let wanted = ForReviewer { pr, head };
                Box::pin(self.ask_about_code(account, id, &wanted, agreed.as_ref())).await
            }
            AiRequest::Split {
                id,
                pr,
                head,
                agreed,
                gives_up,
            } => {
                let wanted = ForSplit { pr, head, gives_up };
                Box::pin(self.ask_about_code(account, id, &wanted, agreed.as_ref())).await
            }
            AiRequest::Replies { id, pr, agreed } => {
                let wanted = ForAuthor { pr };
                Box::pin(self.ask_about_code(account, id, &wanted, agreed.as_ref())).await
            }
            AiRequest::Rules { id, repo, agreed } => {
                let wanted = ForRepo::new(repo);
                Box::pin(self.ask_about_code(account, id, &wanted, agreed.as_ref())).await
            }
            AiRequest::DeclineRule { repo, rule } => {
                self.decide_about_rule(&repo, &rule, true)?;
                Ok(StoryAnswer::Done(String::new()))
            }
            AiRequest::TakeBackRule { repo, rule } => {
                self.decide_about_rule(&repo, &rule, false)?;
                Ok(StoryAnswer::Done(String::new()))
            }
            AiRequest::Report { id, page, agreed } => {
                Box::pin(self.tell_report(account, id, &page, agreed.as_ref())).await
            }
            AiRequest::Slides {
                id,
                goal,
                stories,
                agreed,
            } => {
                let wanted = WantedSlides { goal, stories };
                Box::pin(self.write_slides(account, id, wanted, agreed.as_ref())).await
            }
            AiRequest::PutAway(wish) => self.put_away(&wish),
            AiRequest::PutReplyAway(wish) => self.put_reply_away(&wish),
            AiRequest::ChangeSplit(change) => self.change_split(*change),
            // It becomes a change, and those know which window it belongs to.
            AiRequest::Improve { .. } => Err(REPORT.into()),
            AiRequest::Reject { title } => self.reject(account, &title, true).await,
            AiRequest::Restore { title } => self.reject(account, &title, false).await,
            AiRequest::Stop { id } => self.stop_ai(account, id),
            AiRequest::TakeBack { id, confirmed } => self.take_back(account, id, confirmed).await,
        }
    }

    /// `is_unwanted` is whether the title may not come back.
    async fn reject(
        &self,
        account: &Account,
        title: &str,
        is_unwanted: bool,
    ) -> Result<StoryAnswer, String> {
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        // Held from the start, or taking back could overtake what it is about.
        let _turn = ai.files.lock().await;
        let form = self.form(account, None, None).await;
        let project = form.map_err(|error| error.to_string())?.project;
        ai.reject(account, &project, title, is_unwanted).await?;
        Ok(StoryAnswer::Done(String::new()))
    }

    /// The answer to the request that started it says what became of the note.
    fn stop_ai(&self, account: &Account, id: Uuid) -> Result<StoryAnswer, String> {
        let mut state = self.lock();
        if let Some(look) = state.new_stories.looks.iter().find(|look| look.id == id) {
            look.cancel.cancel();
            return Ok(StoryAnswer::Done(String::new()));
        }
        let entry = state.new_stories.find(id, account.as_ref()).ok_or(GONE)?;
        let run = entry.ai.as_mut().ok_or(TOO_LATE)?;
        run.stopped = run.stopped.or(Some(STOPPED));
        run.cancel.cancel();
        Ok(StoryAnswer::Done(String::new()))
    }
}

/// Work that needs the computer for a moment.
async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    spawn_blocking(work).await.map_err(|_| REPORT.into())
}

impl Entries {
    /// For what was cancelled.
    fn why_stopped(&self) -> &'static str {
        if self.is_closing {
            ENDED_AT_WORK
        } else {
            STOPPED
        }
    }

    /// Stops every AI, and lets none start any more.
    pub fn end_ai(&mut self) {
        self.is_closing = true;
        for look in &self.looks {
            look.cancel.cancel();
        }
        for run in self.open.iter_mut().filter_map(|entry| entry.ai.as_mut()) {
            run.stopped = run.stopped.or(Some(ENGINE_ENDED));
            run.cancel.cancel();
        }
    }
}

/// A draft from the disk. No AI writes it any more.
pub(super) fn after_a_crash(draft: Draft) -> Draft {
    match &draft.ai {
        Some(ai) if ai.is_writing => draft.left_by_ai(Some(ENGINE_ENDED.into())),
        _ => draft,
    }
}

/// What the user should know when they open the draft.
pub(super) fn notes(draft: &Draft) -> Vec<String> {
    let Some((ai, why)) = draft.ai.as_ref().zip(draft.ai_reason()) else {
        return Vec::new();
    };
    // The doubt says the same.
    let why = (draft.doubt.as_deref() != Some(why)).then(|| why.to_string());
    let is_there = draft.text.contains(&ai.note);
    let note = (!is_there).then(|| format!("Your note was: {}", ai.note));
    why.into_iter().chain(note).collect()
}
