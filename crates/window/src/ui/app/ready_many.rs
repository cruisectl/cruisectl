//! `:ready` for the selected stories and `:ready sprint`. Only stories that nobody has
//! started are checked, and never a whole backlog.

use uuid::Uuid;

use super::new_story::What;
use super::{App, Effect};
use crate::domain::{
    AiRequest, ManyStories, Snapshot, Sprint, Story, StoryKey, StoryRequest, is_unstarted,
};
use crate::ui::command::{Cmd, ReadyCmd};
use crate::ui::hits::Target;

pub(super) const AT_WORK: &str =
    "Several stories are being checked already. :ready stop ends that.";
const NO_SPRINT: &str = "Go to a story of the sprint first, or select stories with {select} and type \
                         :ready.";

/// For the menu that a right click opens.
const CHECK_THEM: &str = "Check if they are ready (:ready)";
const CHECK_SPRINT: &str = "Check the whole sprint (:ready sprint)";
const STOP_ALL: &str = "Stop all checks (:ready stop)";

impl App {
    /// The engine leaves out what has started already.
    pub(super) fn check_selection(&mut self) -> Vec<Effect> {
        let selected = self.subject().into_selected();
        self.check_unless_busy(ManyStories::Selected(selected))
    }

    /// The sprint of the story under the cursor, or else the only one that is active.
    pub(super) fn check_sprint(&mut self) -> Vec<Effect> {
        let Some(id) = self.sprint_here().map(|sprint| sprint.id) else {
            self.inform_with_keys(NO_SPRINT);
            return Vec::new();
        };
        self.check_unless_busy(ManyStories::Sprint(id))
    }

    /// Ends the checks of every window.
    pub(super) fn stop_checks(&mut self) -> Vec<Effect> {
        let stop = StoryRequest::Ai(AiRequest::StopChecks);
        self.story_part()
            .ask_about_story(stop, "The checks", What::Other)
    }

    /// For the menu of a right click.
    pub(super) fn entries_for_several(&self) -> Vec<(String, Target)> {
        let entry = |cmd, text: &str| (text.to_string(), Target::Cmd(Cmd::Ready(cmd)));
        if self.new_stories.ai.checks_many(self.snapshot.as_ref()) {
            return vec![entry(ReadyCmd::Stop, STOP_ALL)];
        }
        let subject = self.subject();
        if self.detail.is_none() && subject.is_several() {
            let open = self.open_ones(&subject.into_selected());
            let entry = (!open.is_empty()).then(|| entry(ReadyCmd::Check, CHECK_THEM));
            return entry.into_iter().collect();
        }
        let here = self.story_to_comment();
        let story = here.and_then(|key| self.story(&key));
        let is_waiting = |story: &Story| {
            let mut snapshot = self.snapshot.iter();
            snapshot.any(|s| sprint_of(s, story).is_some() && is_unstarted(s, story))
        };
        let entry = story
            .filter(|story| is_waiting(story))
            .map(|_| entry(ReadyCmd::Sprint, CHECK_SPRINT));
        entry.into_iter().collect()
    }

    /// Those of them that nobody has started, in their order.
    fn open_ones(&self, keys: &[StoryKey]) -> Vec<StoryKey> {
        let is_open = |key: &&StoryKey| {
            let story = self.snapshot.as_ref().zip(self.story(key));
            story.is_some_and(|(snapshot, story)| is_unstarted(snapshot, story))
        };
        keys.iter().filter(is_open).cloned().collect()
    }

    pub(super) fn sprint_here(&self) -> Option<&Sprint> {
        let snapshot = self.snapshot.as_ref()?;
        let here = self.story_to_comment();
        let story = here.and_then(|key| self.story(&key));
        if let Some(sprint) = story.and_then(|story| sprint_of(snapshot, story)) {
            return Some(sprint);
        }
        let mut active = snapshot.sprints.iter().filter(|sprint| sprint.active);
        let only = active.next();
        only.filter(|_| active.next().is_none())
    }

    fn check_unless_busy(&mut self, of: ManyStories) -> Vec<Effect> {
        if self.new_stories.ai.checks_many(self.snapshot.as_ref()) {
            self.front.messages.inform(AT_WORK);
            return Vec::new();
        }
        // The engine asks before it starts, and names the number of checks.
        let id = Uuid::new_v4();
        let account = self.account();
        self.send_to_ai(account, AiRequest::CountChecks { id, of })
    }
}

fn sprint_of<'a>(snapshot: &'a Snapshot, story: &Story) -> Option<&'a Sprint> {
    let mut sprints = snapshot.sprints.iter();
    sprints.find(|sprint| Some(sprint.id) == story.sprint)
}
