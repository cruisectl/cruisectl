//! Stories that an AI program writes: `:ai`, the question before a text goes to
//! the program, and the way back.

use uuid::Uuid;

use super::answers::NAME;
use super::answers::StoryNews;
use super::{App, Effect, StoryNext, StoryPart, What, Yes};
use crate::domain::{
    AiIdeas, AiNote, AiRequest, AiStory, AiTarget, ItemRef, JiraAccount, ManyStories, Snapshot,
    StoryAnswer, StoryKey, StoryRequest, Subject, Unsaved, UnsavedStage,
};
use crate::ui::app::dialogs::Dialog;
use crate::ui::app::ideas::{Ideas, Wish};
use crate::ui::app::questions::Question;
use crate::ui::command::{AiCommand, Cmd};
use crate::ui::hits::Target;
use crate::ui::text::{clean, fit};

const STARTS: &str = "Your note goes to the AI. The story stands in :backlog as soon as it writes.";
const NOTHING_WENT: &str = "Nothing was sent.";
const NOTE_IS_THERE: &str = "Nothing was sent. Your note is a draft in :backlog.";
const NOTES_ARE_THERE: &str = "Nothing was sent. Your notes are drafts in :backlog.";
const LOOKS: &str = "The AI looks for stories that are missing. Type :ai again to stop it.";
const CHECKS: &str = "The story is being checked. Type :ready on it again to stop that.";
const READS: &str = "The stories are being read, to see which ones need a check.";
const CHECKS_MANY: &str =
    "The stories are being checked, one after the other. :ready stop ends that.";
const WRITES: &str = "The AI writes the text of this page. Type :report text again to stop it.";
const LOST_IMPROVED: &str = "The engine stopped while an AI rewrote a story. Press {command} and then Up to \
                             ask again.";
const LOST_ANSWERS: &str =
    "The engine stopped while an AI prepared answers. Type :answers to start again.";
const LOST_HINTS: &str = "The engine stopped while an AI was looking. Type :hints to start again.";
const LOST_SPLIT: &str = "The engine stopped while an AI was looking. Type :split to start again.";
const LOST_RULES: &str = "The engine stopped while an AI looked for rules. Ask it again in :rules.";
const LOST_CHECK: &str =
    "The engine stopped while a story was checked. Type :ready to start again.";
const LOST_CHECKS: &str = "The engine stopped during the checks. Type the same again for the rest.";
const LOST: &str = "The engine stopped while an AI was writing. Your note is a draft in :backlog, \
                    unless Jira has the story already.";
const LOST_NOTE: &str = "The engine stopped before your note was saved. Press {command} and then Up to get it \
                         back.";
const LOST_PICKS: &str = "The engine stopped before these picks were saved. They are still here.";
const KEPT_PICKS: &str = "Some picks couldn't be saved. They are still in the box.";
const LOST_REPORT: &str = "The engine stopped while an AI wrote the text of a report. Type \
                           :report text to start again.";
const WRITES_SLIDES: &str = "The AI writes the slides. Type :demo text again to stop it.";
const LOST_SLIDES: &str = "The engine stopped while an AI wrote the slides. Type :demo text to \
                           start again.";
const LOST_LOOK: &str =
    "The engine stopped while an AI looked for stories. Type :ai to start again.";

/// What this window knows about stories by an AI.
#[derive(Debug, Default)]
pub(in crate::ui::app) struct AiStories {
    /// What was asked for and has no answer yet.
    asked: Vec<Request>,
    /// What waits until the user agrees that the texts go to a program.
    waiting: Vec<Request>,
    /// Those that were made since the last change, which `u` takes back, the last
    /// one first.
    made: Vec<AiStory>,
}

#[derive(Debug, Clone)]
pub(super) struct Request {
    /// The number of the question to the engine.
    ask: u64,
    /// Whose stories they are. They never go to another account.
    pub account: Option<JiraAccount>,
    wanted: AiRequest,
}

impl Request {
    /// Where the user sees what it says about a pull request or a repo.
    pub fn shown_at(&self) -> Option<Subject> {
        match &self.wanted {
            AiRequest::Hints { pr, .. } => Some(Subject::Hints(pr.clone())),
            AiRequest::Split { pr, .. } => Some(Subject::Split(pr.clone())),
            AiRequest::Replies { pr, .. } => Some(Subject::Replies(pr.clone())),
            AiRequest::Rules { repo, .. } => Some(Subject::Rules(repo.clone())),
            _ => None,
        }
    }

    /// The text of a report that an AI writes, by its ID.
    fn report(&self) -> Option<Uuid> {
        match self.wanted {
            AiRequest::Report { id, .. } => Some(id),
            _ => None,
        }
    }

    /// Whether it is about stories of Jira. Nothing of it is a draft, so nothing on this
    /// computer gets lost without an answer.
    pub fn is_about_story(&self) -> bool {
        matches!(
            self.wanted,
            AiRequest::Check { .. }
                | AiRequest::CountChecks { .. }
                | AiRequest::CheckMany { .. }
                | AiRequest::Improve { .. }
                | AiRequest::Hints { .. }
                | AiRequest::Replies { .. }
                | AiRequest::Split { .. }
                | AiRequest::Rules { .. }
                | AiRequest::DeclineRule { .. }
                | AiRequest::TakeBackRule { .. }
                | AiRequest::Report { .. }
                | AiRequest::Slides { .. }
        )
    }
}

impl AiStories {
    /// The search for missing stories that has no answer yet, which `:ai` would stop.
    pub fn look_at_work(&self) -> Option<Uuid> {
        self.asked.iter().find_map(|one| match one.wanted {
            AiRequest::Suggest { id, .. } => Some(id),
            _ => None,
        })
    }

    /// The check of this story that has no answer yet.
    pub fn check_under_way(&self, key: &StoryKey, snapshot: Option<&Snapshot>) -> Option<Uuid> {
        self.under_way(snapshot, |wanted| match wanted {
            AiRequest::Check { id, story, .. } if story == key => Some(*id),
            _ => None,
        })
    }

    /// Whether this window waits for the checks of several stories with this one.
    pub fn is_checked_with_others(&self, key: &StoryKey, snapshot: Option<&Snapshot>) -> bool {
        let account = snapshot.and_then(|s| s.account.as_ref());
        let mut stories = snapshot.iter().flat_map(|s| &s.stories);
        let sprint = stories.find(|story| story.key == *key);
        let sprint = sprint.and_then(|story| story.sprint);
        let asked = self.asked.iter();
        let mut asked = asked.filter(|one| one.account.as_ref() == account);
        asked.any(|one| match &one.wanted {
            AiRequest::CountChecks {
                of: ManyStories::Selected(stories),
                ..
            }
            | AiRequest::CheckMany { stories, .. } => stories.contains(key),
            AiRequest::CountChecks {
                of: ManyStories::Sprint(id),
                ..
            } => Some(*id) == sprint,
            _ => false,
        })
    }

    /// Whether several stories are read or checked for this window, or checked for any.
    pub fn checks_many(&self, snapshot: Option<&Snapshot>) -> bool {
        let mut asked = self.asked.iter();
        let is_list = |request: &AiRequest| {
            let is_counted = matches!(request, AiRequest::CountChecks { .. });
            is_counted || matches!(request, AiRequest::CheckMany { .. })
        };
        let is_here = asked.any(|one| is_list(&one.wanted));
        is_here || snapshot.iter().any(|s| s.checks.is_some())
    }

    /// The first request of this account that `find` knows and that has no answer yet.
    pub fn under_way(
        &self,
        snapshot: Option<&Snapshot>,
        find: impl Fn(&AiRequest) -> Option<Uuid>,
    ) -> Option<Uuid> {
        let account = snapshot.and_then(|s| s.account.as_ref());
        let asked = self.asked.iter();
        let mut mine = asked.filter(|one| one.account.as_ref() == account);
        mine.find_map(|one| find(&one.wanted))
    }

    /// What an AI does right now, for the last line: its card may be out
    /// of sight.
    pub fn at_work(&self, snapshot: Option<&Snapshot>) -> Option<String> {
        if let Some(checks) = snapshot.and_then(|s| s.checks) {
            let now = (checks.done + 1).min(checks.all);
            return Some(format!("Checking story {now} of {}", checks.all));
        }
        if self.look_at_work().is_some() {
            return Some("AI looks for stories".into());
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Check { .. })) {
            return Some("Checking a story".into());
        }
        let mut asked = self.asked.iter();
        let list = asked.find_map(|one| match one.wanted {
            AiRequest::CountChecks { .. } => Some("Reading stories"),
            AiRequest::CheckMany { .. } => Some("Checking stories"),
            _ => None,
        });
        if list.is_some() {
            return list.map(Into::into);
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Improve { .. })) {
            return Some("AI rewrites a story".into());
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Hints { .. })) {
            return Some("AI looks at a pull request".into());
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Split { .. })) {
            return Some("AI looks at how to split".into());
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Replies { .. })) {
            return Some("AI prepares answers".into());
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Rules { .. })) {
            return Some("AI looks for rules".into());
        }
        if self.asked.iter().any(|one| one.report().is_some()) {
            return Some("AI writes a report".into());
        }
        let mut asked = self.asked.iter();
        if asked.any(|one| matches!(one.wanted, AiRequest::Slides { .. })) {
            return Some("AI writes slides".into());
        }
        let mut unsaved = snapshot.iter().flat_map(|s| &s.unsaved);
        let is_writing = unsaved.any(|story| matches!(story.stage, UnsavedStage::AiWrites(_)));
        is_writing.then(|| "AI is writing".into())
    }

    pub(super) fn take(&mut self, ask: u64) -> Option<Request> {
        let at = self.asked.iter().position(|one| one.ask == ask)?;
        Some(self.asked.remove(at))
    }

    /// This one is gone, or it stays for good, or the user wants to keep it. The
    /// next `u` is about what was done before it.
    pub fn settle_made(&mut self, id: Uuid) {
        self.made.retain(|story| story.id != id);
    }

    /// Whether `u` is about a story that an AI has made.
    pub fn has_made(&self) -> bool {
        !self.made.is_empty()
    }

    /// The one that `u` takes back.
    pub fn last_made(&self) -> Option<&StoryKey> {
        self.made.last().map(|story| &story.key)
    }

    /// Something else was done since, so `u` is about that.
    pub fn forget_made(&mut self) {
        self.made.clear();
    }

    /// Waits until the engine says what became of it.
    fn take_waiting(&mut self, ask: u64) -> Option<Request> {
        let at = self.waiting.iter().position(|one| one.ask == ask)?;
        Some(self.waiting.remove(at))
    }
}

impl App {
    /// For `:ai`. Without a note: what is missing beside the story under the cursor?
    pub(in crate::ui::app) fn ask_ai(&mut self, command: AiCommand) -> Vec<Effect> {
        if self.says_gap(Cmd::AskAi) {
            return Vec::new();
        }
        let request = if !command.note.is_empty() {
            let note = AiNote {
                id: Uuid::new_v4(),
                text: command.note,
                epic: None,
            };
            AiRequest::Write {
                notes: vec![note],
                is_other_way: command.is_other_way,
                agreed: None,
            }
        } else if let Some(id) = self.new_stories.ai.look_at_work() {
            return self.story_part().stop_ai(id);
        } else {
            AiRequest::Suggest {
                id: Uuid::new_v4(),
                epic: self.epic_here(),
                agreed: None,
            }
        };
        let account = self.account();
        self.send_to_ai(account, request)
    }

    pub(in crate::ui::app) fn send_to_ai(
        &mut self,
        account: Option<JiraAccount>,
        request: AiRequest,
    ) -> Vec<Effect> {
        if !self.front.finds_engine() {
            return Vec::new();
        }
        self.inform_with_keys(&what_it_does(&request));
        vec![self.story_part().ask_the_ai(account, request)]
    }

    /// The epic of the story that the user looks at.
    fn epic_here(&self) -> Option<StoryKey> {
        let snapshot = self.snapshot.as_ref()?;
        let ItemRef::Story(key) = self.subject().into_current()? else {
            return None;
        };
        let mut stories = snapshot.stories.iter();
        stories.find(|story| story.key == key)?.epic.clone()
    }

    /// `made` is how many stories there are now that the key could take back.
    pub(super) fn on_ai_ended(&mut self, text: &str, is_ok: bool, made: usize) {
        let undo = self.keys_for(Cmd::Undo).filter(|_| made > 0);
        let offer = undo.as_ref().map(|_| Target::Cmd(Cmd::Undo));
        let back = undo.map(|key| format!(" {key} takes it back."));
        let back = match made {
            0 | 1 => back.unwrap_or_default(),
            _ => back.map_or_else(String::new, |back| {
                back.replace("it back", "the last one back")
            }),
        };
        let text = format!("{text}{back}");
        if is_ok {
            self.front.messages.inform_with(&text, offer);
        } else {
            self.front.messages.fail_with(&text, offer);
        }
    }
}

impl StoryPart<'_> {
    fn ask_the_ai(&mut self, account: Option<JiraAccount>, request: AiRequest) -> Effect {
        let story = StoryRequest::Ai(request.clone());
        let effect = self.ask(account.clone(), story, What::Ai, "The story");
        self.mine.ai.asked.push(Request {
            ask: self.around.front.last_ask,
            account,
            wanted: request,
        });
        effect
    }

    /// No AI hears of it, so nothing says that one works.
    pub fn ask_about_said(&mut self, at: Subject, request: AiRequest, name: &str) -> Vec<Effect> {
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        let account = self.around.account();
        vec![self.ask(account, StoryRequest::Ai(request), What::Said(at), name)]
    }

    pub fn stop_ai(&mut self, id: Uuid) -> Vec<Effect> {
        let stop = StoryRequest::Ai(AiRequest::Stop { id });
        self.ask_about_card(id, stop, What::Other)
    }

    fn on_checks_question(
        &mut self,
        asked: Option<Request>,
        question: &str,
        target: AiTarget,
        stories: Vec<StoryKey>,
    ) {
        let Some(mut asked) = asked else {
            return;
        };
        let AiRequest::CountChecks { id, .. } = asked.wanted else {
            return;
        };
        asked.wanted = AiRequest::CheckMany {
            id,
            stories,
            agreed: target.clone(),
        };
        self.on_ai_consent(Some(asked), question, target, &[]);
    }

    /// What only an AI has to do with.
    pub(super) fn on_ai_answer(
        &mut self,
        asked: Option<Request>,
        answer: StoryAnswer,
    ) -> Option<StoryNews> {
        match answer {
            StoryAnswer::NeedsAiConsent {
                question,
                target,
                unsaved,
            } => self.on_ai_consent(asked, &question, *target, &unsaved),
            StoryAnswer::NeedsChecks {
                question,
                target,
                stories,
            } => self.on_checks_question(asked, &question, *target, stories),
            StoryAnswer::Improved { question, page } => self.on_improved(asked, &question, page),
            StoryAnswer::Ideas(ideas) => self.on_ideas(asked.and_then(|one| one.account), ideas),
            StoryAnswer::Told(told) => {
                return Some(StoryNews::Told(asked.and_then(|one| one.report()), told));
            }
            StoryAnswer::Slides(written) => return Some(StoryNews::Slides(written)),
            StoryAnswer::AiEnded(result) => {
                self.around.front.messages.forget_news();
                if let Some(asked) = asked {
                    self.settle_request(&asked, &result.unsaved);
                }
                let made = result.made.len();
                self.mine.ai.made.extend(result.made);
                let (text, is_ok) = (result.text, result.is_ok);
                return Some(StoryNews::AiEnded { text, is_ok, made });
            }
            _ => {}
        }
        None
    }

    fn on_ideas(&mut self, account: Option<JiraAccount>, ideas: AiIdeas) {
        self.around.front.messages.forget_news();
        let ideas = Ideas::new(account, ideas);
        self.around
            .front
            .dialogs
            .extend(ideas.map(|ideas| Dialog::Ideas(Box::new(ideas))));
    }

    fn ideas_with(&mut self, request: &AiRequest) -> Option<&mut Ideas> {
        let ids = notes_of(request);
        self.around
            .front
            .dialogs
            .iter_mut()
            .find_map(|dialog| match dialog {
                Dialog::Ideas(ideas) if ideas.has_sent(&ids) => Some(&mut **ideas),
                _ => None,
            })
    }

    /// These are drafts now, so they leave the box. The box goes with the last one
    /// that was picked.
    fn settle_ideas(&mut self, ids: &[Uuid]) {
        self.around.front.dialogs.retain_mut(|dialog| match dialog {
            Dialog::Ideas(ideas) if ideas.has_sent(ids) => !ideas.settle(ids),
            _ => true,
        });
    }

    /// The box with the suggestions stays until the picked ones are on disk.
    pub fn close_saved_ideas(&mut self) {
        let unsaved = self.around.snapshot.iter().flat_map(|s| &s.unsaved);
        let saved = unsaved.filter(|story| story.is_on_disk);
        let ids: Vec<Uuid> = saved.map(|story| story.id).collect();
        self.settle_ideas(&ids);
    }

    pub fn on_ideas_wish(&mut self, wish: Wish) -> StoryNext {
        let Some(Dialog::Ideas(ideas)) = self.around.front.dialogs.front() else {
            return StoryNext::nothing();
        };
        let account = ideas.account.clone();
        if wish != Wish::Nothing && wish != Wish::Close && !self.around.front.finds_engine() {
            return StoryNext::nothing();
        }
        StoryNext::Do(match wish {
            Wish::Write(notes) => {
                if let Some(Dialog::Ideas(ideas)) = self.around.front.dialogs.front_mut() {
                    ideas.send(&notes);
                }
                let request = AiRequest::Write {
                    notes,
                    is_other_way: false,
                    agreed: None,
                };
                return StoryNext::AskAi(account, Box::new(request));
            }
            Wish::Reject => {
                let Some(title) = self.change_ideas(Ideas::reject) else {
                    return StoryNext::nothing();
                };
                let short = fit(&title, NAME);
                let text = format!("“{short}” won't be suggested again. u brings it back.");
                self.around.front.messages.inform(&text);
                let request = StoryRequest::Ai(AiRequest::Reject { title });
                vec![self.ask(account, request, What::Idea, "The suggestion")]
            }
            Wish::Restore => {
                let Some(title) = self.change_ideas(Ideas::restore) else {
                    return StoryNext::nothing();
                };
                self.around.front.messages.forget_news();
                let request = StoryRequest::Ai(AiRequest::Restore { title });
                vec![self.ask(account, request, What::Idea, "The suggestion")]
            }
            Wish::Close => {
                // Without the box, `u` means something else.
                if let Some(Dialog::Ideas(ideas)) = self.around.front.dialogs.pop_front()
                    && ideas.can_restore()
                {
                    self.around.front.messages.forget_news();
                }
                Vec::new()
            }
            Wish::Nothing => Vec::new(),
        })
    }

    fn change_ideas(&mut self, change: fn(&mut Ideas) -> Option<String>) -> Option<String> {
        match self.around.front.dialogs.front_mut() {
            Some(Dialog::Ideas(ideas)) => change(ideas),
            _ => None,
        }
    }

    /// What the engine didn't take can be picked again.
    pub(super) fn on_ai_failed(&mut self, asked: Option<&Request>) {
        if let Some(ideas) = asked.and_then(|asked| self.ideas_with(&asked.wanted)) {
            ideas.reopen();
        }
    }

    fn on_ai_consent(
        &mut self,
        asked: Option<Request>,
        question: &str,
        target: AiTarget,
        unsaved: &[Uuid],
    ) {
        let Some(mut asked) = asked else {
            return;
        };
        let ask = asked.ask;
        self.around.front.messages.forget_news();
        let kept_picks = self.settle_request(&asked, unsaved);
        asked.wanted = without(asked.wanted, unsaved);
        let yes = match asked.wanted {
            AiRequest::CheckMany { .. } => Yes::CheckStories(ask),
            _ => Yes::LetAi(ask),
        };
        let ids = notes_of(&asked.wanted);
        if kept_picks {
            self.around.front.messages.fail(KEPT_PICKS);
        }
        self.mine.ai.waiting.push(Request {
            wanted: with_consent(asked.wanted, target),
            ..asked
        });
        let mut question = Question::story(question, yes);
        question.after_no = Some(match ids.len() {
            0 => NOTHING_WENT,
            1 => NOTE_IS_THERE,
            _ => NOTES_ARE_THERE,
        });
        // The picks that weren't saved are in the box, which waited for this.
        self.around.front.ask_before(question, |dialog| {
            kept_picks && matches!(dialog, Dialog::Ideas(_))
        });
    }

    /// All notes of this request are drafts, except for `unsaved`. Returns whether
    /// some are still in the box.
    fn settle_request(&mut self, asked: &Request, unsaved: &[Uuid]) -> bool {
        let mut ids = notes_of(&asked.wanted);
        ids.retain(|id| !unsaved.contains(id));
        self.settle_ideas(&ids);
        let ideas = self.ideas_with(&asked.wanted);
        ideas.map(Ideas::reopen).is_some()
    }

    pub(super) fn on_ai_allowed(&mut self, ask: u64) -> StoryNext {
        let waiting = self.mine.ai.take_waiting(ask);
        waiting.map_or_else(StoryNext::nothing, |one| {
            StoryNext::AskAi(one.account, Box::new(one.wanted))
        })
    }

    /// The user hasn't agreed yet that it goes to a program, and now the page is that of
    /// somebody else.
    pub fn drop_waiting_reports(&mut self) {
        let waiting = &mut self.mine.ai.waiting;
        let reports = waiting.extract_if(.., |one| one.report().is_some());
        let asks: Vec<u64> = reports.map(|one| one.ask).collect();
        self.around
            .front
            .dialogs
            .retain(|dialog| !asks.iter().any(|ask| dialog.lets_ai(*ask)));
    }

    /// `None` if the last thing that the user did isn't a story by an AI.
    pub fn take_back_story(&mut self) -> Option<Vec<Effect>> {
        let id = self.mine.ai.made.last()?.id;
        Some(self.ask_back(id, false))
    }

    /// `confirmed` if the user knows that the story is deleted.
    pub(super) fn ask_back(&mut self, id: Uuid, confirmed: bool) -> Vec<Effect> {
        let request = AiRequest::TakeBack { id, confirmed };
        self.ask_about_card(id, StoryRequest::Ai(request), What::Back(id))
    }

    /// Gives back what to say about it, which can name an action as `{action}`.
    pub(super) fn lose_ai(&mut self) -> Vec<&'static str> {
        let lost = std::mem::take(&mut self.mine.ai);
        let mut texts = Vec::new();
        for asked in &lost.asked {
            texts.push(self.what_is_lost(&asked.wanted));
            self.on_ai_failed(Some(asked));
        }
        texts
    }

    /// Only what the engine has shown is known to be on disk.
    fn what_is_lost(&mut self, request: &AiRequest) -> &'static str {
        let ids = notes_of(request);
        let mut unsaved = self.around.snapshot.iter().flat_map(|s| &s.unsaved);
        let is_saved = unsaved.any(|story| story.is_on_disk && ids.contains(&story.id));
        if matches!(request, AiRequest::Check { .. }) {
            LOST_CHECK
        } else if matches!(
            request,
            AiRequest::CountChecks { .. } | AiRequest::CheckMany { .. }
        ) {
            LOST_CHECKS
        } else if matches!(request, AiRequest::Improve { .. }) {
            LOST_IMPROVED
        } else if matches!(request, AiRequest::Hints { .. }) {
            LOST_HINTS
        } else if matches!(request, AiRequest::Split { .. }) {
            LOST_SPLIT
        } else if matches!(request, AiRequest::Replies { .. }) {
            LOST_ANSWERS
        } else if matches!(request, AiRequest::Rules { .. }) {
            LOST_RULES
        } else if matches!(request, AiRequest::Report { .. }) {
            LOST_REPORT
        } else if matches!(request, AiRequest::Slides { .. }) {
            LOST_SLIDES
        } else if ids.is_empty() {
            LOST_LOOK
        } else if self.ideas_with(request).is_some() {
            LOST_PICKS
        } else if is_saved {
            LOST
        } else {
            LOST_NOTE
        }
    }
}

/// What the user reads once an AI has been asked. It can name an action as `{action}`.
fn what_it_does(request: &AiRequest) -> String {
    match request {
        AiRequest::Suggest { .. } => LOOKS.into(),
        AiRequest::Check { .. } => CHECKS.into(),
        AiRequest::CountChecks { .. } => READS.into(),
        AiRequest::CheckMany { .. } => CHECKS_MANY.into(),
        AiRequest::Improve { story, .. } => format!(
            "The AI rewrites {story}. You see the change before Jira gets it. Type :improve on \
             it again to stop."
        ),
        AiRequest::Hints { pr, .. } => format!(
            "The AI looks at #{}. Only you see its hints. :hints again stops it.",
            pr.number
        ),
        AiRequest::Split { pr, .. } => format!(
            "The AI looks at how to split #{}. Only you see what it says. :split again stops it.",
            pr.number
        ),
        AiRequest::Replies { pr, .. } => format!(
            "The AI prepares answers to the comments in #{}. Only you see them. :answers again \
             stops it.",
            pr.number
        ),
        AiRequest::Rules { repo, .. } => format!(
            "The AI looks for rules in the comments of {}. Press {{rerun}} there to stop it.",
            clean(repo)
        ),
        AiRequest::Report { .. } => WRITES.into(),
        AiRequest::Slides { .. } => WRITES_SLIDES.into(),
        _ => STARTS.into(),
    }
}

/// The drafts that this is about.
fn notes_of(request: &AiRequest) -> Vec<Uuid> {
    match request {
        AiRequest::Write { notes, .. } => notes.iter().map(|note| note.id).collect(),
        _ => Vec::new(),
    }
}

/// The same without these notes.
fn without(request: AiRequest, unsaved: &[Uuid]) -> AiRequest {
    match request {
        AiRequest::Write {
            mut notes,
            is_other_way,
            agreed,
        } => {
            notes.retain(|note| !unsaved.contains(&note.id));
            AiRequest::Write {
                notes,
                is_other_way,
                agreed,
            }
        }
        other => other,
    }
}

fn with_consent(request: AiRequest, target: AiTarget) -> AiRequest {
    match request {
        AiRequest::Write {
            notes,
            is_other_way,
            ..
        } => AiRequest::Write {
            notes,
            is_other_way,
            agreed: Some(target),
        },
        AiRequest::Suggest { id, epic, .. } => AiRequest::Suggest {
            id,
            epic,
            agreed: Some(target),
        },
        AiRequest::Check { id, story, .. } => AiRequest::Check {
            id,
            story,
            agreed: Some(target),
        },
        AiRequest::Improve {
            id, story, note, ..
        } => AiRequest::Improve {
            id,
            story,
            note,
            agreed: Some(target),
        },
        AiRequest::Replies { id, pr, .. } => AiRequest::Replies {
            id,
            pr,
            agreed: Some(target),
        },
        AiRequest::Split {
            id,
            pr,
            head,
            gives_up,
            ..
        } => AiRequest::Split {
            id,
            pr,
            head,
            agreed: Some(target),
            gives_up,
        },
        AiRequest::Report { id, page, .. } => AiRequest::Report {
            id,
            page,
            agreed: Some(target),
        },
        AiRequest::Slides {
            id, goal, stories, ..
        } => AiRequest::Slides {
            id,
            goal,
            stories,
            agreed: Some(target),
        },
        AiRequest::Hints { id, pr, head, .. } => AiRequest::Hints {
            id,
            pr,
            head,
            agreed: Some(target),
        },
        AiRequest::Rules { id, repo, .. } => AiRequest::Rules {
            id,
            repo,
            agreed: Some(target),
        },
        none @ (AiRequest::CountChecks { .. }
        | AiRequest::CheckMany { .. }
        | AiRequest::StopChecks
        | AiRequest::DeclineRule { .. }
        | AiRequest::TakeBackRule { .. }
        | AiRequest::PutAway(_)
        | AiRequest::PutReplyAway(_)
        | AiRequest::ChangeSplit(_)
        | AiRequest::Reject { .. }
        | AiRequest::Restore { .. }
        | AiRequest::Stop { .. }
        | AiRequest::TakeBack { .. }) => none,
    }
}

/// What the box with the steps says about a story that an AI writes.
pub(super) fn writes(story: &Unsaved) -> Option<String> {
    match &story.stage {
        UnsavedStage::AiWrites(program) => Some(format!("{program} writes this story")),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
