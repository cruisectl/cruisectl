//! What a user can do with a story that Jira doesn't have yet.

use jiff::Timestamp;
use uuid::Uuid;

use super::ai::writes;
use super::{Dialog, Effect, ON_ITS_WAY, StoryPart, WAITING, What};
use crate::domain::{AiRequest, StoryRequest, StoryService, Unsaved, UnsavedStage};
use crate::ui::app::menu::Menu;
use crate::ui::app::subject::Subject;
use crate::ui::hits::{StoryStep, Target};
use crate::ui::text::clean;

impl StoryPart<'_> {
    /// Goes on with a story that isn't in Jira, or says how it is. `subject` is what a menu
    /// about it is for.
    pub fn open_unsaved(&mut self, story: &Unsaved, subject: Subject) -> Vec<Effect> {
        let id = story.id;
        let text = match &story.stage {
            UnsavedStage::Writing | UnsavedStage::Refused(_) | UnsavedStage::AiStopped(_) => {
                return self.open_form(StoryRequest::Open { id }, true, story.name());
            }
            UnsavedStage::Saving => self.around.says(ON_ITS_WAY),
            UnsavedStage::Created(key) => {
                format!("{key} was created. The board has it soon.")
            }
            UnsavedStage::NotFound | UnsavedStage::AiWrites(_) => {
                self.offer_steps(story, subject);
                return Vec::new();
            }
            UnsavedStage::Unclear => {
                self.offer_steps(story, subject);
                search(story, self.around.drawn_at, self.around.service())
            }
        };
        self.around.front.messages.inform(&text);
        Vec::new()
    }

    /// Only the user may decide to send a story twice.
    fn offer_steps(&mut self, story: &Unsaved, subject: Subject) {
        let again = ("Look for it again", StoryStep::LookAgain);
        let steps = match story.stage {
            UnsavedStage::NotFound => vec![
                again,
                ("Create it anyway", StoryStep::CreateAnyway),
                ("Throw it away", StoryStep::Drop),
            ],
            UnsavedStage::AiWrites(_) => vec![("Stop it, and keep the note", StoryStep::StopAi)],
            _ => vec![again, ("Throw it away", StoryStep::Drop)],
        };
        let entry = |(text, step): (&str, _)| (text.to_string(), Target::Unsaved(story.id, step));
        let entries = steps.into_iter().map(entry).collect();
        let title = match story.stage {
            UnsavedStage::NotFound => self.around.says("Jira doesn't show this story"),
            _ => writes(story).unwrap_or_else(|| self.around.says("Jira's answer got lost")),
        };
        let menu = Menu::new(&title, entries, subject);
        self.around.front.dialogs.extend(menu.map(Dialog::Menu));
    }

    pub fn on_step(&mut self, id: Uuid, step: StoryStep) -> Vec<Effect> {
        let request = match step {
            StoryStep::LookAgain => StoryRequest::LookAgain { id },
            StoryStep::StopAi => StoryRequest::Ai(AiRequest::Stop { id }),
            StoryStep::CreateAnyway => return self.create_anyway(id, false),
            StoryStep::Drop => StoryRequest::Drop {
                id,
                seen: None,
                known: None,
                texts: Vec::new(),
            },
        };
        self.ask_about_card(id, request, What::Other)
    }

    /// `confirmed` if the user knows that the whole team sees it.
    pub(super) fn create_anyway(&mut self, id: Uuid, confirmed: bool) -> Vec<Effect> {
        let request = StoryRequest::CreateAnyway { id, confirmed };
        self.ask_about_card(id, request, What::Anyway(id))
    }

    /// The user knows what is lost. The request is the engine's own.
    pub(super) fn drop_known(&mut self, request: StoryRequest) -> Vec<Effect> {
        match request {
            StoryRequest::Drop { id, .. } => self.ask_about_card(id, request, What::Other),
            StoryRequest::SayReady { ref key, .. } => {
                let name = clean(&key.0);
                self.ask_about_story(request, &name, What::Other)
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn ask_about_card(
        &mut self,
        id: Uuid,
        request: StoryRequest,
        what: What,
    ) -> Vec<Effect> {
        let story = self.around.snapshot.iter().flat_map(|s| &s.unsaved);
        let mut name = story.filter(|story| story.id == id).map(Unsaved::name);
        let name = name.next().unwrap_or("The story").to_string();
        self.ask_about_story(request, &name, what)
    }

    /// `name` is how the user knows the story.
    pub fn ask_about_story(
        &mut self,
        request: StoryRequest,
        name: &str,
        what: What,
    ) -> Vec<Effect> {
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        self.around.front.messages.inform(WAITING);
        let account = self.around.account();
        vec![self.ask(account, request, what, name)]
    }

    /// Says once that there are more drafts than the user sees.
    pub fn tell_elsewhere(&mut self) {
        let known = self.around.snapshot.filter(|s| s.account.is_some());
        let count = known.map_or(0, |s| s.elsewhere);
        if count > self.mine.elsewhere {
            let text = match count {
                1 => "1 draft of a new story waits for another account or board.".to_string(),
                _ => format!("{count} drafts of new stories wait for another account or board."),
            };
            self.around.front.messages.inform(&text);
        }
        self.mine.elsewhere = self.mine.elsewhere.max(count);
    }

    /// The form goes once its card is on its way to Jira.
    pub fn follow_unsaved(&mut self) {
        let saving = |story: &&Unsaved| story.stage == UnsavedStage::Saving;
        let unsaved = self.around.snapshot.iter().flat_map(|s| &s.unsaved);
        let saving: Vec<Uuid> = unsaved.filter(saving).map(|story| story.id).collect();
        let sends: Vec<u64> = self
            .mine
            .asked
            .iter()
            .filter(|asked| asked.what == What::Send)
            .map(|asked| asked.ask)
            .collect();
        let is_gone = self.writing().is_some_and(|writing| {
            let is_sent = writing.waits_for.is_some_and(|ask| sends.contains(&ask));
            let id = writing.form.as_ref().map(|form| form.id);
            is_sent && id.is_some_and(|id| saving.contains(&id))
        });
        if is_gone {
            self.close_writing();
        }
    }
}

/// How long the search for an unclear story lasts.
fn search(story: &Unsaved, now: Timestamp, service: StoryService) -> String {
    let left = story.sought_until.map(|end| end.duration_since(now));
    let left = left.map_or(0, |left| left.as_secs());
    if left <= 0 {
        return service.says("cruisectl looks for this story again as soon as Jira answers.");
    }
    let time = match (left + 59) / 60 {
        1 => "1 more minute".to_string(),
        minutes => format!("{minutes} more minutes"),
    };
    format!("cruisectl is still looking for this story, for {time} at most.")
}
