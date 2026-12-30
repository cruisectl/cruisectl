//! The page over the whole window that is only read, such as a log. The keys of the program work
//! there. What would be about something behind it says to close the page first, because nobody
//! sees what that is.

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Clear;

use super::possible::is_general;
use super::{App, Effect};
use crate::domain::{Content, Subject};
use crate::protocol::ToEngine;
use crate::ui::Cmd;
use crate::ui::hits::{Pane, RowId, Target};
use crate::ui::screens::View;
use crate::ui::screens::looks::Looks;
use crate::ui::screens::prompt::{Kind, Prompt};
use crate::ui::screens::top_page::{OwnCmd, TopPage, TopStep};
use crate::ui::screens::words::ALL_IN_VIEW;
use crate::ui::text::fit;

const NOTHING_TO_OPEN: &str = "There is nothing to open here.";
const NOTHING_TO_SEARCH: &str = "There is nothing to search yet.";
const SEARCH_FIRST: &str = "Search for something first.";
const UP_AND_DOWN: &str = "This page only goes up and down.";

#[derive(Debug)]
pub(super) struct OnTop {
    page: Box<dyn TopPage>,
    looks: Looks,
}

impl OnTop {
    /// What it offers now, the most useful first.
    pub fn available(&self) -> Vec<Cmd> {
        let reader = self.page.reader();
        let own = self.page.own().into_iter();
        let own = own.filter(|own| own.refusal.is_none()).map(|own| own.cmd);
        let mut cmds: Vec<Cmd> = [Cmd::Back].into_iter().chain(own).collect();
        if self.has_failed() {
            cmds.push(Cmd::Reload);
        }
        if reader.is_searching() {
            cmds.extend([Cmd::NextMatch, Cmd::PreviousMatch]);
        }
        if reader.has_rows() {
            cmds.push(Cmd::Filter);
        }
        cmds
    }

    /// What only it can do, also if that is refused now.
    pub fn own_cmds(&self) -> impl Iterator<Item = Cmd> {
        self.page.own().into_iter().map(|own| own.cmd)
    }

    fn own(&self, cmd: Cmd) -> Option<OwnCmd> {
        self.page.own().into_iter().find(|own| own.cmd == cmd)
    }

    pub fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        if let Some(own) = self.own(cmd) {
            return Some(own.name);
        }
        match cmd {
            Cmd::Back if self.page.reader().is_searching() => Some("End search"),
            Cmd::Back if self.page.has_step_back() => Some("Back"),
            Cmd::Back => Some("Close"),
            Cmd::Filter => Some("Search"),
            Cmd::Reload => Some("Reload"),
            Cmd::NextMatch => Some("Next"),
            Cmd::PreviousMatch => Some("Previous"),
            _ => None,
        }
    }

    /// What the menu says about a command that does nothing with the page.
    pub fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        if let Some(own) = self.own(cmd) {
            return own.refusal.map(|refusal| refusal.in_menu);
        }
        match cmd {
            _ if cmd.goes_through_rows()
                || cmd == Cmd::Reload
                || self.available().contains(&cmd) =>
            {
                None
            }
            Cmd::MoveLeft | Cmd::MoveRight => Some("it only goes up and down"),
            Cmd::NextMatch | Cmd::PreviousMatch => Some("search for something first"),
            Cmd::Filter => Some("there is nothing to search"),
            Cmd::Open => Some("there is nothing to open"),
            _ => Some("close this page first"),
        }
    }

    pub fn looks_at(&self) -> Subject {
        self.page.looks_at()
    }

    pub fn looks_mut(&mut self) -> &mut Looks {
        &mut self.looks
    }

    /// The engine answers only the question with this number.
    pub fn lose_question_before(&mut self, ask: u64) {
        if !self.looks.waits_for(ask) {
            self.looks.forget_question();
        }
    }

    pub fn has_failed(&self) -> bool {
        self.looks.has_failed(&[self.looks_at()])
    }

    /// The row with the cursor.
    pub fn row(&self) -> Option<RowId> {
        self.page.reader().row()
    }

    pub fn set_search(&mut self, text: &str) {
        self.page.reader_mut().set_search(text);
    }

    pub fn select(&mut self, row: &RowId) -> bool {
        self.page.reader_mut().select(row)
    }

    pub fn wheel(&mut self, lines: isize) {
        self.page.reader_mut().wheel(lines);
    }

    /// Whether the question was its own.
    fn take_look(&mut self, ask: u64, answer: Result<Box<Content>, String>) {
        if let Ok(content) = &answer {
            self.page.on_look(content);
        }
        self.looks.answer(ask, answer);
    }

    /// `whole` is all that it covers. The page has the part of it that is `inside`.
    pub fn draw(&self, frame: &mut Frame, [whole, inside]: [Rect; 2], view: &View) {
        frame.render_widget(Clear, whole);
        view.hits.add(whole, Target::Pane(Pane::Text));
        let view = View {
            looks: &self.looks,
            ..*view
        };
        let state = self.looks.state(&self.looks_at(), view.now, view.theme);
        let state = state.filter(|_| !(self.has_failed() && self.page.says_problem()));
        let Some((text, style)) = state else {
            return self.page.draw(frame, inside, &view);
        };
        let rows = [Constraint::Fill(1), Constraint::Length(1)];
        let [area, last] = Layout::vertical(rows).areas(inside);
        self.page.draw(frame, area, &view);
        let text = fit(&text, usize::from(last.width));
        frame.render_widget(Line::styled(text, style), last);
    }
}

/// Whether it means the same as without the page.
pub(super) fn goes_past(cmd: Cmd) -> bool {
    let is_its = matches!(cmd, Cmd::Back | Cmd::Filter | Cmd::Ready(_));
    !is_its && (is_general(cmd) || matches!(cmd, Cmd::Menu | Cmd::LeaveTyping))
}

impl App {
    pub(in crate::ui) fn show_on_top(&mut self, page: Box<dyn TopPage>) {
        self.help = None;
        // Else a step forward would open something behind the page.
        self.way.end_way_forward();
        self.on_top = Some(OnTop {
            page,
            looks: Looks::default(),
        });
    }

    /// Before something else opens.
    pub(super) fn uncover(&mut self) {
        self.help = None;
        self.on_top = None;
    }

    /// Leads from a log to the page before it, and else away from the page. `false` without one.
    pub(super) fn close_on_top(&mut self) -> bool {
        match &mut self.on_top {
            Some(top) if top.page.has_step_back() => top.page.step_back(),
            Some(_) => self.on_top = None,
            None => return false,
        }
        true
    }

    /// Whether the open screen or story is out of sight.
    pub(super) fn is_covered(&self) -> bool {
        self.help.is_some() || self.on_top.is_some()
    }

    pub(super) fn has_keys_for_page(&self) -> bool {
        self.on_top.is_some() && self.help.is_none()
    }

    /// The page, if the keys are for it.
    pub(super) fn page_on_top_mut(&mut self) -> Option<&mut OnTop> {
        self.on_top.as_mut().filter(|_| self.help.is_none())
    }

    /// `None` if there is no page, or if the command is for something else.
    pub(super) fn run_on_top(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let top = self.page_on_top_mut().filter(|_| !goes_past(cmd))?;
        if let Some(own) = top.own(cmd) {
            let Some(refusal) = own.refusal else {
                return Some(self.run_own(cmd));
            };
            self.front.messages.inform(refusal.says);
            return Some(Vec::new());
        }
        let reader = top.page.reader_mut();
        match cmd {
            Cmd::Back if reader.is_searching() => reader.end_search(),
            Cmd::Back => {
                self.close_on_top();
            }
            Cmd::Filter if reader.has_rows() => {
                reader.begin_search();
                self.prompt = Some(Prompt::new(Kind::Filter, &self.typed_filters));
            }
            Cmd::Filter => self.front.messages.inform(NOTHING_TO_SEARCH),
            Cmd::NextMatch | Cmd::PreviousMatch if !reader.is_searching() => {
                self.front.messages.inform(SEARCH_FIRST);
            }
            Cmd::Reload => return Some(self.look_again()),
            Cmd::Open => self.front.messages.inform(NOTHING_TO_OPEN),
            Cmd::NextMatch | Cmd::PreviousMatch => reader.on_cmd(cmd),
            Cmd::MoveLeft | Cmd::MoveRight => self.front.messages.inform(UP_AND_DOWN),
            cmd if reader.has_nothing_for(cmd) => self.front.messages.inform(ALL_IN_VIEW),
            cmd if cmd.goes_through_rows() => reader.on_cmd(cmd),
            cmd => self.say_what_to_close(cmd),
        }
        Some(Vec::new())
    }

    fn run_own(&mut self, cmd: Cmd) -> Vec<Effect> {
        match self.on_top.as_mut().map(|top| top.page.on_own(cmd)) {
            Some(TopStep::EndMerge(wish)) => self.merges.want(*wish, &mut self.front),
            Some(TopStep::Stay) | None => Vec::new(),
        }
    }

    fn say_what_to_close(&mut self, cmd: Cmd) {
        let text = match self.keys_for(cmd) {
            Some(keys) => format!("Close this page first, then press {keys}."),
            None => "Close this page first, then try again.".into(),
        };
        self.front.messages.inform(&text);
    }

    /// The same as for what a form shows.
    pub(super) fn ask_for_page_on_top(&mut self, now: Timestamp) -> Option<Effect> {
        let ask = self.front.last_ask + 1;
        let top = self.on_top.as_mut()?;
        let wanted = [top.looks_at()];
        let at = top.looks.due(&wanted, now)?;
        top.looks.ask(ask, at.clone(), &wanted, now);
        self.front.last_ask = ask;
        self.lose_other_looks(ask);
        Some(Effect::Send(ToEngine::Look { ask, at }))
    }

    /// Gives the answer back if it isn't for the page.
    pub(super) fn take_look_on_top(
        &mut self,
        ask: u64,
        answer: Result<Box<Content>, String>,
    ) -> Option<Result<Box<Content>, String>> {
        let Some(top) = self.on_top.as_mut().filter(|top| top.looks.waits_for(ask)) else {
            return Some(answer);
        };
        top.take_look(ask, answer);
        None
    }
}
