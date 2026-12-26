//! `:ready` for the selected stories and `:ready sprint`. Only stories that nobody has
//! started are checked, and never a whole backlog.

use super::new_story::What;
use super::{App, Effect};
use crate::domain::{AiRequest, Snapshot, Sprint, Story, StoryKey, StoryRequest, is_unstarted};
use crate::ui::command::{Cmd, ReadyCmd};
use crate::ui::hits::Target;
use crate::ui::text::clean;

pub(super) const AT_WORK: &str =
    "Several stories are being checked already. :ready stop ends that.";
const ALL_STARTED: &str =
    "All selected stories have started already, so there is nothing to check.";
const NO_SPRINT: &str = "Go to a story of the sprint first, or select stories with v and type \
                         :ready.";

/// For the menu that a right click opens.
const CHECK_THEM: &str = "Check if they are ready (:ready)";
const CHECK_SPRINT: &str = "Check the whole sprint (:ready sprint)";
const STOP_ALL: &str = "Stop all checks (:ready stop)";

impl App {
    pub(super) fn check_selection(&mut self) -> Vec<Effect> {
        let selected = self.subject().into_selected();
        let open = self.open_ones(&selected);
        if open.is_empty() {
            self.messages.inform(ALL_STARTED);
            return Vec::new();
        }
        let left_out = selected.len() - open.len();
        let about = (left_out > 0).then(|| {
            let has = if left_out == 1 { "has" } else { "have" };
            format!(
                "{left_out} of the {} selected stories {has} started already, so only the others \
                 count here.",
                selected.len()
            )
        });
        self.check_unless_busy(open, about)
    }

    /// The sprint of the story under the cursor, or else the only one that is active.
    pub(super) fn check_sprint(&mut self) -> Vec<Effect> {
        let Some((snapshot, sprint)) = self.snapshot.as_ref().zip(self.sprint_here()) else {
            self.messages.inform(NO_SPRINT);
            return Vec::new();
        };
        let name = clean(&sprint.name);
        let open = open_in(snapshot, sprint.id);
        if open.is_empty() {
            let text = format!("Nothing is left to check in {name}: no story waits for its start.");
            self.messages.inform(&text);
            return Vec::new();
        }
        let waiting = match open.len() {
            1 => "1 story".to_string(),
            many => format!("{many} stories"),
        };
        let about = format!("{name} has {waiting} that nobody has started.");
        self.check_unless_busy(open, Some(about))
    }

    /// Ends the checks of every window.
    pub(super) fn stop_checks(&mut self) -> Vec<Effect> {
        let stop = StoryRequest::Ai(AiRequest::StopChecks);
        self.ask_about_story(stop, "The checks", What::Other)
    }

    /// For the menu of a right click.
    pub(super) fn entries_for_several(&self) -> Vec<(String, Target)> {
        let entry = |cmd, text: &str| (text.to_string(), Target::Cmd(Cmd::Ready(cmd)));
        if self.checks_many() {
            return vec![entry(ReadyCmd::Stop, STOP_ALL)];
        }
        if self.shows_no_item() {
            return Vec::new();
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

    fn sprint_here(&self) -> Option<&Sprint> {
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

    fn check_unless_busy(&mut self, stories: Vec<StoryKey>, about: Option<String>) -> Vec<Effect> {
        if self.checks_many() {
            self.messages.inform(AT_WORK);
            return Vec::new();
        }
        self.check_many(stories, about)
    }
}

fn sprint_of<'a>(snapshot: &'a Snapshot, story: &Story) -> Option<&'a Sprint> {
    let mut sprints = snapshot.sprints.iter();
    sprints.find(|sprint| Some(sprint.id) == story.sprint)
}

/// Without sub-tasks: the check of their story sees them.
fn open_in(snapshot: &Snapshot, sprint: u64) -> Vec<StoryKey> {
    let is_open = |story: &&Story| {
        story.sprint == Some(sprint) && story.sub_task_of.is_none() && is_unstarted(snapshot, story)
    };
    let mut open: Vec<&Story> = snapshot.stories.iter().filter(is_open).collect();
    open.sort_by_key(|story| (story.rank, &story.key));
    open.into_iter().map(|story| story.key.clone()).collect()
}
