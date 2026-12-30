//! New panes. Each opens what the user has chosen in the list, or else asks. Nothing opens
//! twice: what is open already gets the focus instead.

use std::path::PathBuf;

use uuid::Uuid;

use super::dialogs::Dialog;
use super::menu::Menu;
use super::panes::LIST;
use super::split::TOO_MANY;
use super::{App, Effect, Engine, Note};
use crate::ui::hits::{NewPane, PaneStart, Target};
use crate::ui::layout::Flow;
use crate::ui::screens::needs_user;
use crate::ui::text::clean;

const OPEN_ALREADY: &str = "This is open already, so you are there now.";

impl App {
    /// For the key.
    pub(super) fn open_chosen(&mut self, at: NewPane) -> Vec<Effect> {
        let has_list = self.is_list(self.panes.focused());
        let chosen = self.current_session().filter(|_| has_list);
        if let Some(session) = chosen {
            return self.open_new_pane(at, PaneStart::Session(session));
        }
        self.ask_for_new_pane(at);
        Vec::new()
    }

    pub(super) fn ask_for_new_pane(&mut self, at: NewPane) {
        let title = match at {
            NewPane::Beside(Flow::Row) => "What opens on the right?",
            NewPane::Beside(Flow::Column) => "What opens below?",
            NewPane::Tab => "What opens in the new tab?",
        };
        let starts = self.pane_starts().into_iter();
        let entries = starts.map(|(label, what)| (label, Target::NewPane(at, what)));
        let menu = Menu::new(title, entries.collect(), self.subject());
        self.dialogs.extend(menu.map(Dialog::Menu));
    }

    /// What isn't open yet, with those first that need the user.
    fn pane_starts(&self) -> Vec<(String, PaneStart)> {
        let mut sessions = self.sessions_to_open();
        sessions.sort_by_key(|(_, needs_user)| !needs_user);
        let sessions = sessions.into_iter();
        let sessions = sessions.map(|(id, _)| (self.panes.name_of(id), PaneStart::Session(id)));
        let shell = |folder: &PathBuf| {
            let label = format!("New shell in {}", clean(&folder.to_string_lossy()));
            (label, PaneStart::Shell(folder.clone()))
        };
        let home = PaneStart::Shell(self.panes.home.clone());
        let home = ("New shell in your home folder".into(), home);
        let has_list = self.panes.pane_with(&LIST).is_some();
        let list = (!has_list).then(|| ("The list of sessions".into(), PaneStart::List));
        let shells = self.panes.folders.iter().map(shell).chain([home]);
        sessions.chain(shells).chain(list).collect()
    }

    /// Those that run in no pane, and whether they need the user.
    fn sessions_to_open(&self) -> Vec<(Uuid, bool)> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let agents = snapshot.sessions.iter().map(|x| (x.id, &x.state));
        let shells = snapshot.shells.iter().map(|x| (x.id, &x.state));
        agents
            .chain(shells)
            .filter(|(id, state)| !state.is_over() && self.panes.panes_of(*id).is_empty())
            .map(|(id, state)| (id, needs_user(state)))
            .collect()
    }

    pub(super) fn open_new_pane(&mut self, at: NewPane, what: PaneStart) -> Vec<Effect> {
        let (shows, folder) = match what {
            PaneStart::List => (LIST, None),
            PaneStart::Session(id) => (self.shows_of(id), None),
            // Until it has started, its pane counts as one with the list.
            PaneStart::Shell(folder) => (LIST, Some(folder)),
        };
        if folder.is_some() && self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        let open = self.panes.pane_with(&shows).filter(|_| folder.is_none());
        if let Some(pane) = open {
            self.way.end_way_forward();
            self.arrange(self.panes.tabs.focus_on(pane));
            self.messages.inform(OPEN_ALREADY);
            return Vec::new();
        }
        let has_list = self.is_list(self.panes.focused());
        let tabs = &self.panes.tabs;
        let tabs = match at {
            NewPane::Tab => tabs.open("", shows),
            // The list stays where it is, with the newest at the other end.
            NewPane::Beside(flow) if has_list => tabs.split_behind(flow, shows),
            NewPane::Beside(flow) => tabs.split(flow, shows),
        };
        let Some(tabs) = tabs else {
            self.messages.inform(TOO_MANY);
            return Vec::new();
        };
        self.way.end_way_forward();
        let was_split = self.panes.visible().len() > 1;
        self.arrange(tabs);
        self.panes.say_if_hidden(was_split, &mut self.messages);
        folder.map_or_else(Vec::new, |folder| self.start_shell_here(folder))
    }
}
