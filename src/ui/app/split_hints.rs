//! The keys for panes that work now.

use super::App;
use super::hints::Hint;
use super::panes::Panes;
use super::possible::is_for_no_item;
use crate::ui::hits::Target;
use crate::ui::key::{Key, display};
use crate::ui::layout::{Arrangement, Direction, Flow};
use crate::ui::pane::Pane;
use crate::ui::{Cmd, PaneCmd};

const GO: [Cmd; 7] = [
    Cmd::PaneLeft,
    Cmd::PaneDown,
    Cmd::PaneUp,
    Cmd::PaneRight,
    Cmd::Pane(PaneCmd::Next),
    Cmd::Pane(PaneCmd::Previous),
    Cmd::Pane(PaneCmd::Last),
];
const MOVES: [PaneCmd; 5] = [
    PaneCmd::Move(Direction::Left),
    PaneCmd::Move(Direction::Down),
    PaneCmd::Move(Direction::Up),
    PaneCmd::Move(Direction::Right),
    PaneCmd::Swap,
];
const SIZES: [PaneCmd; 5] = [
    PaneCmd::Shrink(Flow::Row),
    PaneCmd::Grow(Flow::Row),
    PaneCmd::Grow(Flow::Column),
    PaneCmd::Shrink(Flow::Column),
    PaneCmd::Equal,
];
const READY_MADE: [PaneCmd; 4] = [
    PaneCmd::Arrange(Arrangement::Columns),
    PaneCmd::Arrange(Arrangement::Rows),
    PaneCmd::Arrange(Arrangement::Grid),
    PaneCmd::Arrange(Arrangement::Large),
];

fn one(cmd: PaneCmd) -> Vec<Cmd> {
    vec![Cmd::Pane(cmd)]
}

fn many(cmds: &[PaneCmd]) -> Vec<Cmd> {
    cmds.iter().copied().map(Cmd::Pane).collect()
}

impl App {
    /// Behind the other hints of the screen.
    pub(super) fn split_hints(&self) -> Vec<Hint> {
        if !self.panes.is_shown {
            return Vec::new();
        }
        let hints = self.panes.pane_commands().into_iter();
        // This one asks, and the others do so too if nothing is chosen.
        let new = Cmd::Pane(PaneCmd::New);
        let hints = hints.filter(|(cmds, ..)| cmds.len() == 1 && cmds[0] != new);
        let hints = hints.filter_map(|(cmds, what)| {
            let cmd = cmds[0];
            Some(Hint::new(self.keys_for(cmd)?, what, Target::Cmd(cmd)))
        });
        hints.collect()
    }

    /// After the first key of a sequence: what can follow it.
    pub(super) fn following_hints(&self) -> Option<Vec<Hint>> {
        if self.pending.is_empty() {
            return None;
        }
        let for_panes = if self.panes.is_shown {
            self.panes.pane_commands()
        } else {
            Vec::new()
        };
        let known: Vec<_> = for_panes.into_iter().chain(self.places_to_go()).collect();
        let others = self.others_that_follow(&known);
        let hints = known.into_iter().filter_map(|(cmds, what)| {
            let keys: Vec<_> = cmds.iter().filter_map(|cmd| self.rest_of(*cmd)).collect();
            let target = match cmds[..] {
                [cmd] => Some(Target::Cmd(cmd)),
                _ => None,
            };
            let keys = keys.concat();
            (!keys.is_empty()).then_some(Hint { keys, what, target })
        });
        let hints: Vec<_> = hints.chain(others).collect();
        (!hints.is_empty()).then_some(hints)
    }

    /// The user can give any action a key that begins like this.
    fn others_that_follow(&self, known: &[(Vec<Cmd>, &'static str)]) -> Vec<Hint> {
        let is_known = |cmd: Cmd| known.iter().any(|(cmds, _)| cmds.contains(&cmd));
        // What is chosen behind the help is out of sight.
        let is_meant = |cmd: Cmd| !self.is_covered() || is_for_no_item(cmd);
        let offers = self.offers();
        let cmds = self.keymap.bindings().iter().map(|x| x.action.cmd);
        let cmds = cmds.filter(|cmd| !is_known(*cmd) && is_meant(*cmd));
        let hints = cmds.filter_map(|cmd| {
            let keys = self.rest_of(cmd)?;
            let is_possible = self.why_not(cmd, &offers).is_none();
            let hint = self.key_hints(&[cmd]).pop().filter(|_| is_possible)?;
            Some(Hint { keys, ..hint })
        });
        hints.collect()
    }

    fn places_to_go(&self) -> Vec<(Vec<Cmd>, &'static str)> {
        let screens = self.pages.iter();
        let screens = screens.map(|page| (vec![Cmd::Show(page.id)], page.name));
        let has_story = !self.is_covered() && self.available_here().contains(&Cmd::Story);
        let story = has_story.then(|| (vec![Cmd::Story], "Story"));
        let news = self.has_news_to_open();
        let news = news.then(|| (vec![Cmd::OpenNews], "News"));
        let has_tabs = !self.has_keys_for_page();
        let tabs = has_tabs.then(|| (vec![Cmd::NextTab, Cmd::PreviousTab], "Tabs"));
        let top = (vec![Cmd::Top], "Top");
        // All screens have to fit into 80 columns.
        let need = (vec![Cmd::NextNeed], "Next");
        let all = [need].into_iter().chain(screens);
        all.chain(story)
            .chain(news)
            .chain(tabs)
            .chain([top])
            .collect()
    }

    /// The keys that are left of a sequence that has begun.
    fn rest_of(&self, cmd: Cmd) -> Option<String> {
        let mut bindings = self.keymap.bindings().iter();
        let binding = bindings.find(|binding| binding.action.cmd == cmd)?;
        let mut rests = binding.keys.iter();
        let rest = rests.find_map(|keys: &Vec<Key>| keys.strip_prefix(&self.pending[..]))?;
        (!rest.is_empty()).then(|| display(rest))
    }
}

impl Panes {
    /// Those that have an effect now, the most useful first. Those with several
    /// commands are for `following_hints` only.
    pub(super) fn pane_commands(&self) -> Vec<(Vec<Cmd>, &'static str)> {
        let has_others = self.count() > 1;
        let has_tabs = self.tabs.list().len() > 1;
        let has_program = self.open().is_some_and(|x| !x.has_ended());
        let is_chosen = self.open().and_then(Pane::session);
        let is_chosen = is_chosen.is_some_and(|id| self.together.has(id));
        let is_on = self.together.is_on();
        let has_sizes = has_others && !self.is_one_at_a_time();
        let choose = if is_chosen { "Don't choose" } else { "Choose" };
        let together = if is_on {
            "Stop typing together"
        } else {
            "Type together"
        };
        let all = [
            (one(PaneCmd::Split(Flow::Row)), "Beside", true),
            (one(PaneCmd::Split(Flow::Column)), "Below", true),
            (one(PaneCmd::Close), "Close", !self.is_alone()),
            (GO.to_vec(), "Go to", has_others),
            (many(&MOVES), "Move", has_others),
            (many(&SIZES), "Size", has_sizes),
            (many(&READY_MADE), "Arrange", has_others),
            (one(PaneCmd::Zoom), "Full screen", has_sizes),
            (one(PaneCmd::NewTab), "New tab", true),
            (one(PaneCmd::NextTab), "Next tab", has_tabs),
            (one(PaneCmd::ToNewTab), "To a new tab", has_others),
            (one(PaneCmd::Choose), choose, has_program),
            (
                one(PaneCmd::TypeTogether),
                together,
                is_on || self.together.is_ready(),
            ),
            (one(PaneCmd::Only), "Only this", has_others),
            (one(PaneCmd::New), "New", true),
        ];
        let works = all.into_iter().filter(|(.., works)| *works);
        works.map(|(cmds, what, _)| (cmds, what)).collect()
    }
}
