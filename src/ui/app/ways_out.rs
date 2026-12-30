//! Moving stories to a place from a list, for whoever doesn't drag them there: cards to
//! another column, also where one reads the story, and stories of the backlog to another
//! sprint.

use super::dialogs::Dialog;
use super::menu::Menu;
use super::{App, Effect, Engine, Note};
use crate::domain::{ItemRef, StoryKey};
use crate::ui::hits::{Plan, Target};
use crate::ui::screens::detail::home;
use crate::ui::screens::{Way, ways_of};
use crate::ui::text::clean;
use crate::ui::{Cmd, ScreenId};

/// Lists of stories, or of what belongs to one. The board knows its own cards.
const LISTS: [ScreenId; 2] = [ScreenId::Work, ScreenId::Backlog];
const NO_STORY: &str = "This belongs to no story, so there is nothing to move.";
const ONE_AT_A_TIME: &str = "Only one story at a time can go to a column. Press {back} to end the \
                             selection first.";
/// For the keys that lead to the next column on the board.
const OTHER_KEY: &str = "Use {status} to move the story.";

impl App {
    /// Lists where the stories can go with this command. `false` if they can go
    /// nowhere, which the screen explains, or if it is for something else.
    pub(super) fn choose_way(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::ToSprint | Cmd::Status => {}
            Cmd::CardLeft | Cmd::CardRight => return self.name_other_key(),
            _ => return false,
        }
        if let Some(why) = self.why_it_stays(cmd) {
            self.messages.inform(&why);
            return true;
        }
        let story = self.story_to_move(cmd);
        let ways = self.ways(cmd);
        if !ways.is_empty() && self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return true;
        }
        let entry = |(way, plan): (Way, _)| {
            let target = Target::Way(cmd, way.name, Box::new(plan));
            (way.label, target)
        };
        let entries = ways.into_iter().map(entry).collect();
        let subject = self.subject();
        // In My work, the cursor can be on its pull request or on the work of an agent.
        let name = story.map(|key| clean(&key.0)).or_else(|| subject.name());
        let name = name.unwrap_or_else(|| "it".into());
        let menu = Menu::new(format!("Move {name} to"), entries, subject);
        let has_ways = menu.is_some();
        self.dialogs.extend(menu.map(Dialog::Menu));
        has_ways
    }

    /// `false` if no story can be moved here, or if these keys work.
    fn name_other_key(&mut self) -> bool {
        let has_story = self.story_to_move(Cmd::Status).is_some();
        if has_story {
            let text = self.with_keys(OTHER_KEY.into());
            let offer = self.offer_in(OTHER_KEY);
            self.messages.inform_with(&text, offer);
        }
        has_story
    }

    /// `None` if a story can go to another column, or if the open screen has none.
    fn why_it_stays(&self, cmd: Cmd) -> Option<String> {
        if cmd != Cmd::Status || !self.has_stories() {
            return None;
        }
        if self.is_for_several() {
            return Some(self.with_keys(ONE_AT_A_TIME.into()));
        }
        match self.story_to_move(cmd) {
            Some(key) => ways_of(&key, self.snapshot.as_ref()?).err(),
            None => self.form_place().item.map(|_| NO_STORY.into()),
        }
    }

    /// Whether a page or a list is open where a story can be moved, apart from the board.
    pub(super) fn has_stories(&self) -> bool {
        let is_open = self.detail.is_some() || LISTS.into_iter().any(|id| self.is_on(id));
        is_open && !self.shows_no_item()
    }

    /// The story that the user reads, or the one of the item under the cursor in a list. Other
    /// screens know themselves what can be moved there.
    pub(super) fn story_to_move(&self, cmd: Cmd) -> Option<StoryKey> {
        if cmd != Cmd::Status || !self.has_stories() {
            return None;
        }
        if self.detail.is_none() {
            // A selected story is meant wherever the cursor is, as for the sprints.
            match &self.subject().into_selected()[..] {
                [] => {}
                [key] => return Some(key.clone()),
                _ => return None,
            }
        }
        let item = self.form_place().item?;
        match home(&item, self.snapshot.as_ref()?) {
            ItemRef::Story(key) => Some(key),
            _ => None,
        }
    }

    fn ways(&self, cmd: Cmd) -> Vec<(Way, Plan)> {
        let Some(s) = &self.snapshot else {
            return Vec::new();
        };
        let with_plan = |way: Way| {
            let plan = Plan::new(way.action.clone(), s);
            (way, plan)
        };
        let page = self.pages.get(self.open).filter(|_| self.detail.is_none());
        let ways = match self.story_to_move(cmd) {
            Some(key) => ways_of(&key, s).unwrap_or_default(),
            None => page.map_or(Vec::new(), |page| page.screen.ways(cmd, s)),
        };
        ways.into_iter().map(with_plan).collect()
    }

    /// The same as a drop on the name of the place. The name counts too, because it is
    /// what the user chose.
    pub(super) fn go_way(&mut self, cmd: Cmd, name: &str, plan: &Plan) -> Vec<Effect> {
        let is_same = |(way, now): &(Way, Plan)| way.name == name && now == plan;
        if !self.ways(cmd).iter().any(is_same) {
            self.say_changed();
            return Vec::new();
        }
        let page = self.pages.get(self.open);
        let drags = page.and_then(|page| page.screen.drags());
        if let Some((drags, s)) = drags.zip(self.snapshot.as_ref()) {
            drags.on_drop(&plan.action, s);
        }
        self.dispatch(vec![Effect::act(plan.action.clone())])
    }

    /// Adds the key to what a page or a list offers, if the story can go somewhere. The board
    /// leaves it out, because there the keys for the next column are enough for most cards.
    pub(super) fn offer_move(&self, available: &mut Vec<Cmd>) {
        let story = self.story_to_move(Cmd::Status).zip(self.snapshot.as_ref());
        if story.is_none_or(|(key, s)| ways_of(&key, s).is_err()) {
            return;
        }
        // A narrow window leaves out the last ones first.
        let next = if self.detail.is_some() {
            Cmd::Filter
        } else {
            Cmd::LogTime
        };
        let at = available.iter().position(|cmd| *cmd == next);
        available.insert(at.unwrap_or(available.len()), Cmd::Status);
    }

    /// For the menus, which have room for the whole name.
    pub(super) fn column_entry(&self) -> Option<(String, Target)> {
        const WHAT: &str = "Move to a column";
        let has_ways = !self.shows_no_item() && !self.ways(Cmd::Status).is_empty();
        has_ways.then(|| {
            let keys = self.keys_for(Cmd::Status);
            let label = keys.map_or_else(|| WHAT.into(), |keys| format!("{WHAT} ({keys})"));
            (label, Target::Cmd(Cmd::Status))
        })
    }
}
