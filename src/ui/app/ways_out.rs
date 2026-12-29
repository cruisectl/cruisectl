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

impl App {
    /// Lists where the stories can go with this command. `false` if they can go
    /// nowhere, which the screen explains.
    pub(super) fn choose_way(&mut self, cmd: Cmd) -> bool {
        let story = self.story_to_move(cmd);
        if let Some((key, s)) = story.as_ref().zip(self.snapshot.as_ref())
            && let Err(why) = ways_of(key, s)
        {
            self.messages.inform(&why);
            return true;
        }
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

    /// The story that the user reads, or the one of the item under the cursor in My work.
    /// Other lists know themselves what can be moved there.
    pub(super) fn story_to_move(&self, cmd: Cmd) -> Option<StoryKey> {
        let is_read = self.detail.is_some() || self.is_on(ScreenId::Work);
        if cmd != Cmd::Status || !is_read || self.shows_no_item() {
            return None;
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

    /// The hints leave it out, because the keys for the next column are enough for most
    /// cards.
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
