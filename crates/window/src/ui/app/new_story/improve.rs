//! `:improve`: an AI rewrites the story that the user looks at. Its change is shown, and
//! only a yes sends it to Jira, on the same way as a change of the user.

use uuid::Uuid;

use super::ai::Request;
use super::{App, Dialog, Effect, Engine, Question, StoryPart, Writing, Yes};
use crate::domain::{AiRequest, JiraAccount, StoryKey, StoryPage};
use crate::ui::command::Cmd;
use crate::ui::hits::Target;
use crate::ui::notices::{CLOSE_FIRST, STORY_FIRST};
use crate::ui::screens::prompt::{Kind, Prompt};

const ONE_AT_A_TIME: &str = "Only one story at a time can be improved. Press {back} to end the \
                             selection, and go to the story.";
const ANOTHER: &str = "so nothing was sent. Go to the story, and press {command} and then Up for \
                       your note.";
const KEPT: &str = "Not saved in Jira. The change is kept: edit the story to go on with it or to \
                    throw it away.";

const NO_ENGINE: &str = "The engine isn't running, so nothing was saved in Jira. The change is \
                         kept: restart the engine, and then edit the story.";

/// For the menu that a right click opens.
const IMPROVE: &str = "Let an AI improve it (:improve)";
const STOP: &str = "Stop improving it (:improve)";

impl App {
    /// The same command again stops it. Without a note, the story only becomes clearer.
    /// `meant` is the story that the user began to type about: the AI costs money, and
    /// the note is about no other one.
    pub(in crate::ui::app) fn improve_story(
        &mut self,
        note: String,
        meant: Option<&StoryKey>,
    ) -> Vec<Effect> {
        let Some(key) = self.story_to_improve() else {
            return Vec::new();
        };
        if meant != Some(&key) {
            let why = match meant {
                Some(meant) => format!("{meant} isn't under the cursor any more"),
                None => "There was no story under the cursor before".into(),
            };
            self.inform_with_keys(&format!("{why}, {ANOTHER}"));
            return Vec::new();
        }
        if let Some(id) = self.rewrite_under_way(&key) {
            return self.story_part().stop_ai(id);
        }
        let request = AiRequest::Improve {
            id: Uuid::new_v4(),
            story: key,
            note: Some(note).filter(|note| !note.is_empty()),
            agreed: None,
        };
        let account = self.account();
        self.send_to_ai(account, request)
    }

    /// From the menu: the user can say what should be different.
    pub(in crate::ui::app) fn ask_what_to_improve(&mut self) -> Vec<Effect> {
        let Some(key) = self.story_to_improve() else {
            return Vec::new();
        };
        if let Some(id) = self.rewrite_under_way(&key) {
            return self.story_part().stop_ai(id);
        }
        let mut prompt = Prompt::new(Kind::Command, &self.typed_commands);
        prompt.fill_in("improve ");
        prompt.is_clicked = true;
        prompt.story = Some(key);
        self.prompt = Some(prompt);
        Vec::new()
    }

    fn story_to_improve(&mut self) -> Option<StoryKey> {
        if self.says_gap(Cmd::Improve) {
            return None;
        }
        let why = if self.shows_no_item() {
            CLOSE_FIRST
        } else if self.detail.is_none() && self.subject().is_several() {
            ONE_AT_A_TIME
        } else if self.fell_back.get() {
            return None;
        } else {
            match self.story_to_comment() {
                Some(key) => return Some(key),
                None => STORY_FIRST,
            }
        };
        self.inform_with_keys(why);
        None
    }

    fn rewrite_under_way(&self, key: &StoryKey) -> Option<Uuid> {
        let ai = &self.new_stories.ai;
        ai.under_way(self.snapshot.as_ref(), |wanted| match wanted {
            AiRequest::Improve { id, story, .. } if story == key => Some(*id),
            _ => None,
        })
    }

    /// The hints have no room for it.
    pub(in crate::ui::app) fn improve_entry(&self) -> Option<(String, Target)> {
        let is_for_none = self.shows_no_item() || self.gap(Cmd::Improve).is_some();
        if is_for_none || self.detail.is_none() && self.subject().is_several() {
            return None;
        }
        let key = self.story_to_comment()?;
        let text = match self.rewrite_under_way(&key) {
            Some(_) => STOP,
            None => IMPROVE,
        };
        Some((text.into(), Target::Cmd(Cmd::Improve)))
    }
}

impl StoryPart<'_> {
    pub(super) fn on_improved(
        &mut self,
        ai: Option<Request>,
        question: &str,
        page: Box<StoryPage>,
    ) {
        self.around.front.messages.forget_news();
        let account = ai.and_then(|one| one.account);
        let yes = Yes::SaveImproved(account, page);
        let question = Question::story(question, yes).after_no(KEPT);
        self.around.front.ask_later(question);
    }

    /// The form shows what becomes of it, and asks if somebody else changed the same.
    pub(super) fn save_improved(
        &mut self,
        account: Option<JiraAccount>,
        page: Box<StoryPage>,
    ) -> Vec<Effect> {
        if self.around.front.engine != Engine::Connected {
            self.around.front.messages.fail(NO_ENGINE);
            return Vec::new();
        }
        let key = page.edit.as_ref().map(|edit| edit.key.clone());
        let writing = Writing::new(account, key, self.around.front.last_ask, true);
        self.around
            .front
            .dialogs
            .push_front(Dialog::Story(Box::new(writing)));
        self.show_page(*page);
        if let Some(writing) = self.writing() {
            // It has its page already.
            writing.waits_for = None;
        }
        self.send_story(true)
    }
}
