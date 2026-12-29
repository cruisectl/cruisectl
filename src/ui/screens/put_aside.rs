//! Work folders and commits of agents that were put aside, so that no work gets lost.
//!
//! Below the list stands what is known about the one under the cursor. Only that one is looked
//! into, since it is work for Git.

mod loss;
pub mod page;
mod rows;

use std::cell::RefCell;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

pub use loss::{some, what_is_only_there};
pub use rows::name;

use super::list::ListState;
use super::table::{Column, Table};
use super::words::notice;
use super::{Screen, View};
use crate::domain::put_aside::{AsideEntry, AsideList};
use crate::domain::{Action, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{AsideRow, Pane, Spot};
use crate::ui::text::wrap;

const COLUMNS: [Column; 7] = [
    Column::Sign,
    Column::Name,
    Column::Title,
    Column::Extra,
    Column::Reason,
    Column::Extra,
    Column::Right,
];
const NOTHING: &str = "Nothing is put aside. When cruisectl replaces a work folder or what an \
    agent has committed, the old one is listed here, so that no work gets lost.";
const NONE_IN_DEMO: &str = "The demo puts nothing aside.";
const NOT_THIS: &str = "Nobody could read this, so cruisectl can't put it back or delete it.";
/// Also while nobody knows yet whether there is any.
const NONE_CHOSEN: &str = "No saved work is chosen here.";
const TOO_SMALL: &str = "The window is too small for the rest.";
/// The list keeps so many rows, however much there is to say.
const LEAST_ROWS: u16 = 6;

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(PutAsideScreen {
        list: ListState::new(),
        notice: None,
        seen: RefCell::default(),
    })
}

struct PutAsideScreen {
    list: ListState<AsideRow>,
    notice: Option<String>,
    /// From the last frame, since commands come without it.
    seen: RefCell<AsideList>,
}

impl PutAsideScreen {
    fn update(&self) {
        let groups = rows::groups(&self.seen.borrow());
        self.list
            .update(groups.iter().flat_map(|group| &group.entries));
    }
}

impl Screen for PutAsideScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let columns = usize::from(area.width);
        let say = |text: &str, style: Style| -> Vec<Line<'static>> {
            let rows = wrap(text, columns).into_iter();
            rows.map(|row| Line::styled(row, style)).collect()
        };
        let list = view.looks.put_aside();
        if view.snapshot.demo && list.is_none() {
            let lines = say(NONE_IN_DEMO, view.theme.dim());
            return frame.render_widget(Paragraph::new(lines), area);
        }
        let state = view.looks.state(&Subject::PutAside, view.now, view.theme);
        let mut state = state.map_or_else(Vec::new, |(text, style)| say(&text, style));
        let Some(list) = list else {
            return frame.render_widget(Paragraph::new(state), area);
        };
        if *self.seen.borrow() != *list {
            self.seen.replace(list.clone());
        }
        let groups = rows::groups(list);
        if groups.is_empty() {
            state.extend(say(NOTHING, view.theme.dim()));
            return frame.render_widget(Paragraph::new(state), area);
        }
        let head = u16::try_from(state.len()).unwrap_or(u16::MAX);
        let most = area.height.saturating_sub(head).saturating_sub(LEAST_ROWS);
        self.update();
        let text = || {
            let row = self.list.current();
            let text = row.map(|row| rows::text(list, &row, view, columns));
            text.unwrap_or_default()
        };
        // With an empty row above it. Only a text that needs more moves the list.
        let foot = rows::height(list, view, columns).max(text().len()) + 1;
        let foot = u16::try_from(foot).unwrap_or(u16::MAX).min(most);
        let parts = [
            Constraint::Length(head),
            Constraint::Fill(1),
            Constraint::Length(foot),
        ];
        let [top, middle, below] = Layout::vertical(parts).areas(area);
        frame.render_widget(Paragraph::new(state), top);
        let table = Table {
            list: &self.list,
            groups: &groups,
            columns: &COLUMNS,
            empty: None,
            wraps: false,
        };
        table.draw(frame, middle, view, |row| row.cells(view));
        // The wheel can have moved the cursor along with the table.
        let texts = text();
        let room = usize::from(below.height).saturating_sub(1);
        let mut lines = if texts.len() > room {
            let mut lines = texts.most_important(room.saturating_sub(1));
            lines.extend(say(TOO_SMALL, view.theme.warning()));
            lines
        } else {
            texts.in_order()
        };
        lines.insert(0, Line::default());
        frame.render_widget(Paragraph::new(lines), below);
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        if !self.list.on_cmd(cmd) {
            let is_unread = self.list.current().is_some() && self.put_aside().is_none();
            self.notice = match cmd {
                Cmd::Rerun | Cmd::Stop if is_unread => Some(NOT_THIS.into()),
                Cmd::Rerun | Cmd::Stop => Some(NONE_CHOSEN.into()),
                _ => notice(cmd, self.list.is_filtered()),
            };
        }
        Vec::new()
    }

    fn plan(&self, _: Cmd, _: &Snapshot) -> Option<Action> {
        None
    }

    fn has_match(&self, _: &Snapshot) -> bool {
        self.update();
        self.list.has_match()
    }

    fn name_of_back(&self) -> Option<&'static str> {
        self.list.name_of_back()
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        let own = self.put_aside().map(|_| [Cmd::Open, Cmd::Rerun, Cmd::Stop]);
        own.into_iter().flatten().chain(self.list.hints()).collect()
    }

    fn set_filter(&mut self, filter: &str) {
        self.list.set_filter(filter);
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        matches!(spot, Spot::Aside(row) if self.list.go_to(row))
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        self.list.turn_wheel(lines);
    }

    fn looks_at(&self, snapshot: &Snapshot) -> Vec<Subject> {
        if snapshot.demo {
            return Vec::new();
        }
        let only = match self.list.current() {
            Some(AsideRow::One(id)) => Some(Subject::OnlyAside(id)),
            Some(AsideRow::Unread(..)) | None => None,
        };
        [Subject::PutAside].into_iter().chain(only).collect()
    }

    fn put_aside(&self) -> Option<AsideEntry> {
        self.update();
        let Some(AsideRow::One(id)) = self.list.current() else {
            return None;
        };
        let list = self.seen.borrow();
        list.entries.iter().find(|entry| entry.id == id).cloned()
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        match cmd {
            Cmd::Rerun => Some("Put back"),
            Cmd::Stop => Some("Delete"),
            _ => None,
        }
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
