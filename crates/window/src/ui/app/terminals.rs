//! Opens terminals in the panes, and tells the engine about them.

use std::path::PathBuf;

use jiff::Timestamp;
use uuid::Uuid;

use super::dialogs::Dialog;
use super::messages::Messages;
use super::pane_input::NO_STORY;
use super::panes::{LIST, Outer, Panes};
use super::way::not_here_yet;
use super::{App, Effect, Engine};
use crate::domain::{ItemRef, Session, Snapshot, newest_sessions};
use crate::protocol::ToEngine;
use crate::terminal::{Colors, CursorShape};
use crate::ui::hits::Spot;
use crate::ui::layout::Shows;
use crate::ui::pane::Pane;
use crate::ui::pane::way_out::WayOut;
use crate::ui::screens::detail::Detail;
use crate::ui::screens::story_of_session;
use crate::ui::{Cmd, ScreenId};

/// `Ctrl+s` is its own key for scrolling, unless the user has changed that.
const ZELLIJ: &str = "If Zellij keeps Ctrl+s for itself, press F2.";

impl App {
    #[must_use]
    pub fn with_outer(mut self, outer: Outer) -> Self {
        self.panes.outer = outer;
        self
    }

    /// Inside of Zellij, forms say which key sends there.
    #[must_use]
    pub fn in_zellij(mut self, is_there: bool) -> Self {
        self.how_to_send = is_there.then_some(ZELLIJ);
        self
    }

    /// The key that leads out of a terminal.
    #[must_use]
    pub fn with_way_out(mut self, way_out: WayOut) -> Self {
        self.panes.way_out = way_out;
        self
    }

    /// Where shells can start: in the folder of a repo, or else at home.
    #[must_use]
    pub fn with_folders(mut self, folders: Vec<PathBuf>, home: PathBuf) -> Self {
        self.panes.folders = folders;
        self.panes.home = home;
        self
    }

    /// Whether the ends of clicks and drags are of use.
    pub fn wants_drags(&self) -> bool {
        self.panes.is_shown || self.carry.is_some()
    }

    /// Whether the pointer has something since the button went down.
    pub fn is_holding(&self) -> bool {
        self.panes.drag.is_some() || self.carry.is_some()
    }

    /// The shape of the cursor and whether it blinks, if a program has it, or if letters go
    /// into a text where they could be commands as well.
    pub fn cursor_shape(&self) -> Option<(CursorShape, bool)> {
        if let Some(Dialog::Post(posting)) = self.front.dialogs.front() {
            return posting.is_typing().then_some((CursorShape::Bar, false));
        }
        let pane = self.panes.open().filter(|_| self.is_typing());
        pane?.cursor_shape()
    }

    /// The user went to another window, or came back.
    pub fn on_focus(&mut self, has_focus: bool) {
        self.panes.is_away = !has_focus;
        if !has_focus {
            self.end_drag();
        }
    }

    /// Whether keys go to a program.
    pub(super) fn is_typing(&self) -> bool {
        self.panes.open().is_some_and(Pane::is_typing) && !self.keys_go_elsewhere()
    }

    /// Whether the help, the prompt or the question about a paste takes the keys from a
    /// program. The user has just asked for these. Other questions wait while a program
    /// gets the keys, so they don't count here, even if one is open.
    fn keys_go_elsewhere(&self) -> bool {
        self.is_covered()
            || self.prompt.is_some()
            || self
                .front
                .dialogs
                .front()
                .is_some_and(Dialog::is_about_paste)
    }

    /// The question that is on the screen. While typing, it waits.
    pub(super) fn dialog(&self) -> Option<&Dialog> {
        self.front.dialogs.front().filter(|_| !self.is_typing())
    }

    /// Whether typing leads nowhere because nobody is there any more.
    pub(super) fn is_pane_dead(&self) -> bool {
        let has_ended = self.panes.open().is_some_and(Pane::has_ended);
        has_ended || self.front.engine != Engine::Connected
    }

    pub(super) fn tell_panes(&mut self, now: Timestamp) -> Vec<Effect> {
        let copied = self.panes.to_copy.take().map(Effect::Copy);
        self.panes.settle();
        self.panes.know_panes();
        self.panes.fit();
        self.panes.check_together(&mut self.front.messages);
        let elsewhere = self.keys_go_elsewhere();
        let told = if self.front.engine == Engine::Connected {
            self.panes.tell_engine(elsewhere, now)
        } else {
            Vec::new()
        };
        let mut notices = self.panes.terminals().filter_map(Pane::take_notice);
        if let Some(notice) = notices.next() {
            self.front.messages.inform(notice);
        }
        let told = told.into_iter().map(Effect::Send);
        copied.into_iter().chain(told).collect()
    }

    /// Opens the terminal of a session in the pane with the focus.
    pub(super) fn open_pane(&mut self, session: Uuid, is_typing: bool) {
        self.go_to_agents();
        self.show_in_pane(self.shows_of(session));
        if let Some(pane) = self.panes.open_mut().filter(|_| is_typing) {
            pane.begin_typing();
        }
        self.panes.follow_typing();
    }

    pub(super) fn shows_of(&self, session: Uuid) -> Shows {
        let mut shells = self.snapshot.iter().flat_map(|s| &s.shells);
        if shells.any(|shell| shell.id == session) {
            Shows::Shell(session)
        } else {
            Shows::Session(session)
        }
    }

    /// Asks in which folder if there are several.
    pub(super) fn open_shell(&mut self) -> Vec<Effect> {
        if !self.front.finds_engine() {
            return Vec::new();
        }
        match &self.panes.folders[..] {
            [] => self.start_shell(self.panes.home.clone()),
            [folder] => self.start_shell(folder.clone()),
            _ => {
                self.ask_for_folder();
                Vec::new()
            }
        }
    }

    pub(super) fn start_shell(&mut self, folder: PathBuf) -> Vec<Effect> {
        self.go_to_agents();
        self.start_shell_here(folder)
    }

    /// In the pane with the focus, whatever is there.
    pub(super) fn start_shell_here(&mut self, folder: PathBuf) -> Vec<Effect> {
        self.put_in_pane(LIST);
        let (ask, size) = (self.front.next_ask(), self.panes.size());
        self.panes.start(ask);
        self.panes.follow_typing();
        self.dispatch(vec![Effect::Send(ToEngine::StartShell {
            ask,
            folder,
            size,
        })])
    }

    pub(super) fn agent(&self, id: Uuid) -> Option<&Session> {
        agent(id, self.snapshot.as_ref()?)
    }

    /// The one that works for the open story or waits for the user there.
    pub(super) fn agent_of_open_story(&self) -> Option<Uuid> {
        let ItemRef::Story(key) = self.detail.as_ref()?.scene().0 else {
            return None;
        };
        let session = newest_sessions(self.snapshot.as_ref()?).find(|x| x.story == key)?;
        (!session.state.is_over()).then_some(session.id)
    }

    /// Goes to its terminal if a pane has it, or else to its row in the list. With the focus
    /// on another agent, the user would answer the wrong one.
    pub(super) fn go_to_session(&mut self, session: Option<Uuid>) {
        let Some(session) = session else {
            return;
        };
        if let Some(pane) = self.panes.pane_with(&self.shows_of(session)) {
            return self.arrange(self.panes.tabs.focus_on(pane));
        }
        self.show_in_pane(LIST);
        let both = self.pages.get_mut(self.open).zip(self.snapshot.as_ref());
        let Some((page, snapshot)) = both else {
            return;
        };
        let spot = Spot::Session(session);
        if !page.screen.select(&spot, snapshot) {
            // The filter hides it.
            page.screen.set_filter("");
            page.screen.select(&spot, snapshot);
        }
    }

    /// The story of an agent, at a tab. `None` if there is none.
    pub(super) fn story_of(&self, session: Uuid, tab: Option<Cmd>) -> Option<Detail> {
        let snapshot = self.snapshot.as_ref()?;
        let item: ItemRef = story_of_session(self.agent(session)?, snapshot)?;
        let mut detail = Detail::open(&item, snapshot).ok()?;
        if let Some(tab) = tab {
            detail.on_cmd(tab, snapshot);
        }
        Some(detail)
    }

    /// The session that the keys are for: the open one, or the one in the list.
    pub(super) fn current_session(&self) -> Option<Uuid> {
        if let Some(pane) = self.panes.open() {
            return pane.session();
        }
        let has_list = self.detail.is_none() && !self.panes.awaits_story();
        let page = self.pages.get(self.open).filter(|_| has_list);
        page?.screen.session(self.snapshot.as_ref()?)
    }

    pub(super) fn has_list_of_sessions(&self) -> bool {
        let page = self.pages.get(self.open);
        self.detail.is_none() && page.is_some_and(|page| page.id == ScreenId::Agents)
    }

    pub(super) fn has_story(&self, session: Uuid) -> bool {
        let both = self.agent(session).zip(self.snapshot.as_ref());
        both.is_some_and(|(agent, snapshot)| story_of_session(agent, snapshot).is_some())
    }

    pub(super) fn show_story(&mut self, session: Uuid) {
        match self.story_of(session, None) {
            Some(detail) if self.panes.is_shown => self.put_story(self.panes.focused(), detail),
            Some(detail) => {
                self.leave_stories();
                self.detail = Some(detail);
            }
            None => {
                let agent = self.agent(session).zip(self.snapshot.as_ref());
                let text =
                    agent.and_then(|(agent, s)| not_here_yet(&story_of_session(agent, s)?, s));
                match text {
                    Some(text) => self.front.ask_to_wait(&text),
                    None => self.front.messages.inform(NO_STORY),
                }
            }
        }
    }
}

impl Panes {
    /// `keys_go_elsewhere` is the answer of [`App::keys_go_elsewhere`]. Each pane knows by
    /// itself whether the user is typing in it.
    fn tell_engine(&mut self, keys_go_elsewhere: bool, now: Timestamp) -> Vec<ToEngine> {
        let mut told = Vec::new();
        let in_view = self.in_view();
        let colors = &self.outer.colors;
        // Not before they are of use: an engine of another version gets nothing
        // that it may not know.
        if !in_view.is_empty()
            && !std::mem::replace(&mut self.told_colors, true)
            && *colors != Colors::default()
        {
            told.push(ToEngine::Colors(colors.clone()));
        }
        let closed = self.to_close.drain(..);
        told.extend(closed.map(|session| ToEngine::Close { session }));
        let focused = self.open().and_then(Pane::session);
        let has_focus = !self.is_away && !keys_go_elsewhere;
        for (session, _) in in_view {
            if let Some(pane) = self.of(session) {
                told.extend(pane.on_tick(has_focus && focused == Some(session), now));
            }
        }
        told
    }

    /// With the connection, the engine forgets what this client had open.
    pub(super) fn lose(&mut self, messages: &mut Messages) {
        self.told_colors = false;
        self.to_close.clear();
        self.pasted.forget();
        self.terminals().for_each(Pane::on_lost);
        self.lose_starting();
        self.end_together(messages);
    }
}

pub(super) fn agent(id: Uuid, s: &Snapshot) -> Option<&Session> {
    s.sessions.iter().find(|session| session.id == id)
}
