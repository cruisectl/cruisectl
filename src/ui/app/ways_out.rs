//! Moving stories to a place from a list, for whoever doesn't drag them there: cards to
//! another column, and stories of the backlog to another sprint.

use super::dialogs::Dialog;
use super::menu::Menu;
use super::{App, Effect, Engine, Note};
use crate::ui::Cmd;
use crate::ui::hits::{Plan, Target};
use crate::ui::screens::Way;

impl App {
    /// Lists where the stories can go with this command. `false` if they can go
    /// nowhere, which the screen explains.
    pub(super) fn choose_way(&mut self, cmd: Cmd) -> bool {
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
        let name = subject.name().unwrap_or_else(|| "it".into());
        let menu = Menu::new(format!("Move {name} to"), entries, subject);
        let has_ways = menu.is_some();
        self.dialogs.extend(menu.map(Dialog::Menu));
        has_ways
    }

    fn ways(&self, cmd: Cmd) -> Vec<(Way, Plan)> {
        let page = self.pages.get(self.open).filter(|_| self.detail.is_none());
        let Some((page, s)) = page.zip(self.snapshot.as_ref()) else {
            return Vec::new();
        };
        let with_plan = |way: Way| {
            let plan = Plan::new(way.action.clone(), s);
            (way, plan)
        };
        let ways = page.screen.ways(cmd, s).into_iter();
        ways.map(with_plan).collect()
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

    /// The header leaves it out, because the keys for the next column are enough for most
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
