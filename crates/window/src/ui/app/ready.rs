//! `:ready`: an AI or the user says whether a story can be started, and the open questions
//! become a comment.

use jiff::Timestamp;
use uuid::Uuid;

use super::new_story::What;
use super::ready_many::AT_WORK;
use super::{App, Effect, around};
use crate::domain::{
    AiRequest, Holds, Readiness, ReadyBy, Story, StoryKey, StoryMark, StoryRequest, is_unstarted,
};
use crate::ui::command::{Cmd, ReadyCmd};
use crate::ui::hits::Target;
use crate::ui::notices::STORY_FIRST;
use crate::ui::text::clean;

const ONE_AT_A_TIME: &str = "This works for one story at a time. Press {back} to end the \
                             selection, and go to the story.";

/// For the menu that a right click opens.
const CHECK: &str = "Check if it's ready (:ready)";
const STOP: &str = "Stop checking it (:ready)";
const YES: &str = "Call it ready (:ready yes)";
const NO: &str = "Don't call it ready any more (:ready no)";
const ASK: &str = "Ask its open questions in Jira (:ready ask)";

impl App {
    pub(super) fn run_ready(&mut self, cmd: ReadyCmd) -> Vec<Effect> {
        let is_several = self.detail.is_none() && self.subject().is_several();
        match cmd {
            ReadyCmd::Stop => self.stop_checks(),
            ReadyCmd::Sprint => self.check_sprint(),
            ReadyCmd::Check if is_several => self.check_selection(),
            _ if is_several => {
                self.inform_with_keys(ONE_AT_A_TIME);
                Vec::new()
            }
            ReadyCmd::Check => self.with_story(Self::check_story),
            ReadyCmd::Yes => self.with_story(|app, key| app.say_ready(key, true)),
            ReadyCmd::No => self.with_story(|app, key| app.say_ready(key, false)),
            ReadyCmd::Ask => self.with_story(Self::ask_questions),
        }
    }

    fn with_story(&mut self, run: impl FnOnce(&mut Self, StoryKey) -> Vec<Effect>) -> Vec<Effect> {
        match self.story_to_comment() {
            Some(key) => run(self, key),
            None => {
                self.front.messages.inform(STORY_FIRST);
                Vec::new()
            }
        }
    }

    /// The same command again stops it.
    fn check_story(&mut self, key: StoryKey) -> Vec<Effect> {
        let (ai, snapshot) = (&self.new_stories.ai, self.snapshot.as_ref());
        if let Some(id) = ai.check_under_way(&key, snapshot) {
            return self.story_part().stop_ai(id);
        }
        if ai.is_checked_with_others(&key, snapshot) {
            self.front.messages.inform(AT_WORK);
            return Vec::new();
        }
        let request = AiRequest::Check {
            id: Uuid::new_v4(),
            story: key,
            agreed: None,
        };
        let account = self.account();
        self.send_to_ai(account, request)
    }

    fn say_ready(&mut self, key: StoryKey, is_ready: bool) -> Vec<Effect> {
        let name = clean(&key.0);
        let seen = self.seen_change(&key);
        let request = StoryRequest::SayReady {
            key,
            is_ready,
            seen,
        };
        self.story_part()
            .ask_about_story(request, &name, What::Other)
    }

    /// Opens a comment with the questions. Nothing goes to Jira before the user has sent it.
    fn ask_questions(&mut self, key: StoryKey) -> Vec<Effect> {
        let mark = self.story(&key).and_then(|story| story.mark.as_deref());
        let name = clean(&key.0);
        let questions = match mark {
            None => Err(format!(
                "Nobody knows of open questions about {name}. :ready checks the story."
            )),
            Some(mark) if mark.holds != Holds::Yes => Err(format!(
                "{name} may have changed since the last check. Check it again with :ready."
            )),
            Some(mark) if mark.answer.questions.is_empty() => Err(none_open(&name, mark)),
            Some(mark) => Ok(mark.answer.questions_as_comment()),
        };
        match questions {
            Ok(text) => self.posts.write_questions(key, text, &mut around!(self)),
            Err(why) => {
                self.front.messages.inform(&why);
                Vec::new()
            }
        }
    }

    /// The last change that the user can have seen: that of the open story, or else what the
    /// board has.
    fn seen_change(&self, key: &StoryKey) -> Option<Timestamp> {
        let reading = self.detail.as_ref().and_then(|detail| detail.reading());
        let open = reading.filter(|reading| reading.key() == key);
        let whole = open.and_then(|reading| reading.details());
        match whole {
            Some(whole) => whole.updated,
            None => self.story(key).and_then(|story| story.updated),
        }
    }

    pub(super) fn story(&self, key: &StoryKey) -> Option<&Story> {
        let mut stories = self.snapshot.iter().flat_map(|s| &s.stories);
        stories.find(|story| story.key == *key)
    }

    /// What can be done about the story under the cursor. The hints have no room for it.
    pub(super) fn ready_entries(&self) -> Vec<(String, Target)> {
        if self.on_top.is_some() {
            // The page refuses them.
            return Vec::new();
        }
        let several = self.entries_for_several();
        let subject = self.subject();
        let key = self
            .story_to_comment()
            .filter(|_| !self.shows_no_item() && !subject.is_several());
        let story = key.and_then(|key| self.story(&key));
        let Some((snapshot, story)) = self.snapshot.as_ref().zip(story) else {
            return several;
        };
        let mark = story.mark.as_deref();
        let is_open = is_unstarted(snapshot, story);
        let entry = |cmd, text| (self.says(text), Target::Cmd(Cmd::Ready(cmd)));
        let is_mine = mark.is_some_and(is_users_word);
        let has_questions =
            |mark: &StoryMark| mark.holds == Holds::Yes && !mark.answer.questions.is_empty();
        let check = match self
            .new_stories
            .ai
            .check_under_way(&story.key, Some(snapshot))
        {
            Some(_) => Some(entry(ReadyCmd::Check, STOP)),
            None => (is_open || mark.is_some()).then(|| entry(ReadyCmd::Check, CHECK)),
        };
        let word = if is_mine {
            Some(entry(ReadyCmd::No, NO))
        } else {
            is_open.then(|| entry(ReadyCmd::Yes, YES))
        };
        let ask = mark.filter(|mark| has_questions(mark));
        let ask = ask.map(|_| entry(ReadyCmd::Ask, ASK));
        let one = [check, word, ask].into_iter().flatten();
        one.chain(several).collect()
    }
}

fn is_users_word(mark: &StoryMark) -> bool {
    mark.by == ReadyBy::Me && mark.answer.readiness == Readiness::Ready
}

/// The check is done, so doing it again helps nobody.
fn none_open(name: &str, mark: &StoryMark) -> String {
    let what = match mark.answer.readiness {
        Readiness::Unclear(_) => "unclear",
        Readiness::TooBig(_) => "too big",
        Readiness::Ready | Readiness::Unknown => {
            return format!("{name} is ready, so it has no open questions.");
        }
    };
    format!("{name} is {what}, but the check left no questions. The Story tab says why.")
}
