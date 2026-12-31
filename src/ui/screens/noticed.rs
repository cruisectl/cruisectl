//! What agents noticed outside of their stories, until the user puts it away.
//!
//! What is alike is one row, which `Enter` opens. Below the list stands all that the agent said
//! about the one under the cursor.

mod rows;

use std::cell::{Cell, RefCell};

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::list::ListState;
use super::table::{Column, Group, Table};
use super::words::notice;
use super::{PutAway, Screen, View};
use crate::domain::noticed::{Noticed, NoticedId, NoticedPage};
use crate::domain::{Action, ItemRef, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{NoticedRow, Pane, Spot};
use crate::ui::text::{clean, wrap};
use rows::Row;

const COLUMNS: [Column; 5] = [
    Column::Sign,
    Column::Title,
    Column::Left,
    Column::Extra,
    Column::Right,
];
const NONE_IN_DEMO: &str = "The demo has no notes of agents.";
const NOTHING: &str = "Nothing is here. Agents that build a story by themselves note here what \
    they notice outside of their stories, such as a bug in other code.";
const TOO_SMALL: &str = "The window is too small for the rest.";
/// The list keeps so many rows, however long a note is.
const LEAST_ROWS: u16 = 6;

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(NoticedScreen {
        list: ListState::new(),
        notice: None,
        open: Vec::new(),
        seen: RefCell::new(None),
    })
}

struct NoticedScreen {
    list: ListState<NoticedRow>,
    notice: Option<String>,
    /// All that is in an open group, so that it stays open when one of them goes away.
    open: Vec<NoticedId>,
    /// From the last frame, since commands come without it.
    seen: RefCell<Option<Seen>>,
}

struct Seen {
    page: NoticedPage,
    /// How many rows the longest text takes at this width, so that the list doesn't jump.
    longest: Cell<Option<(usize, usize)>>,
}

impl Seen {
    fn longest(&self, columns: usize, height_of: impl Fn(NoticedRow) -> usize) -> usize {
        if let Some((_, rows)) = self.longest.get().filter(|(of, _)| *of == columns) {
            return rows;
        }
        let all = rows::all(&self.page).into_iter();
        let rows = all.map(height_of).max().unwrap_or(0);
        self.longest.set(Some((columns, rows)));
        rows
    }
}

impl NoticedScreen {
    fn take(&self, page: Option<&NoticedPage>) {
        let mut seen = self.seen.borrow_mut();
        let is_same = seen.as_ref().map(|seen| &seen.page) == page;
        if !is_same {
            *seen = page.map(|page| Seen {
                page: page.clone(),
                longest: Cell::new(None),
            });
        }
    }

    fn groups(&self) -> Vec<Group<Row>> {
        let seen = self.seen.borrow();
        seen.as_ref()
            .map_or_else(Vec::new, |seen| rows::groups(&seen.page, &self.open))
    }

    fn update(&self) {
        let groups = self.groups();
        self.list.update(groups.iter().flat_map(|x| &x.entries));
    }

    /// What `tell` finds out about the row under the cursor.
    fn at_cursor<T>(&self, tell: impl FnOnce(&NoticedPage, NoticedRow) -> Option<T>) -> Option<T> {
        self.update();
        let row = self.list.current()?;
        tell(&self.seen.borrow().as_ref()?.page, row)
    }

    /// What is in the group under the cursor, if that is more than one.
    fn several(&self) -> Option<Vec<NoticedId>> {
        self.at_cursor(|page, row| {
            let notes = rows::notes(page, row);
            (notes.len() > 1).then(|| notes.iter().map(Noticed::id).collect())
        })
    }

    fn is_open(&self, group: &[NoticedId]) -> bool {
        group.first().is_some_and(|one| self.open.contains(one))
    }

    fn turn(&mut self, group: Vec<NoticedId>) {
        if self.is_open(&group) {
            self.open.retain(|open| !group.contains(open));
        } else {
            self.open.extend(group);
        }
    }

    /// Why `Enter` did nothing.
    fn why_closed(&self) -> Option<String> {
        self.at_cursor(|page, row| {
            let story = &rows::notes(page, row).first()?.from.story;
            let name = clean(&story.0);
            Some(match story.own_task() {
                Some(_) => format!("The agent worked on no story here, but on {name}."),
                None => format!("{name} isn't on the board."),
            })
        })
    }
}

impl Screen for NoticedScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let columns = usize::from(area.width);
        let say = |text: &str, style| -> Vec<Line<'static>> {
            let rows = wrap(text, columns).into_iter();
            rows.map(|row| Line::styled(row, style)).collect()
        };
        let page = view.looks.noticed();
        self.take(page);
        if view.snapshot.demo && page.is_none() {
            let lines = say(NONE_IN_DEMO, view.theme.dim());
            return frame.render_widget(Paragraph::new(lines), area);
        }
        let state = view.looks.state(&Subject::Noticed, view.now, view.theme);
        let state = state.map_or_else(Vec::new, |(text, style)| say(&text, style));
        let seen = self.seen.borrow();
        let Some(seen) = &*seen else {
            return frame.render_widget(Paragraph::new(state), area);
        };
        let groups = rows::groups(&seen.page, &self.open);
        self.list.update(groups.iter().flat_map(|x| &x.entries));
        if groups.is_empty() {
            let lines = [state, say(NOTHING, view.theme.dim())].concat();
            return frame.render_widget(Paragraph::new(lines), area);
        }
        // With an empty row above it.
        let height = |row| rows::height(&seen.page, row, view, columns);
        let foot = seen.longest(columns, height) + 1;
        let head = u16::try_from(state.len()).unwrap_or(u16::MAX);
        let most = area.height.saturating_sub(head).saturating_sub(LEAST_ROWS);
        let foot = u16::try_from(foot).unwrap_or(u16::MAX).min(most);
        let parts = [
            Constraint::Length(head),
            Constraint::Fill(1),
            Constraint::Length(foot),
        ];
        let [top, list, below] = Layout::vertical(parts).areas(area);
        frame.render_widget(Paragraph::new(state), top);
        let table = Table {
            list: &self.list,
            groups: &groups,
            columns: &COLUMNS,
            empty: None,
            wraps: false,
        };
        table.draw(frame, list, view, |row| row.cells(view.now, view.theme));
        let Some(row) = self.list.current() else {
            return;
        };
        let mut lines = rows::text(&seen.page, row, view, columns);
        let room = usize::from(below.height).saturating_sub(1);
        if lines.len() > room {
            lines.truncate(room.saturating_sub(1));
            lines.extend(say(TOO_SMALL, view.theme.warning()));
        }
        lines.insert(0, Line::default());
        frame.render_widget(Paragraph::new(lines), below);
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        if cmd == Cmd::Open {
            if let Some(group) = self.several() {
                self.turn(group);
            } else {
                let why = self.why_closed();
                self.notice = why.or_else(|| notice(cmd, self.list.is_filtered()));
            }
        } else if !self.list.on_cmd(cmd) {
            self.notice = notice(cmd, self.list.is_filtered());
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

    fn available(&self, snapshot: &Snapshot) -> Vec<Cmd> {
        let opens = self.several().is_some() || self.current(snapshot).is_some();
        let open = opens.then_some(Cmd::Open);
        let away = self.put_away().map(|_| Cmd::Stop);
        let story = (!self.noticed().is_empty()).then_some(Cmd::NewStory);
        let own = [open, story, away].into_iter().flatten();
        own.chain(self.list.hints()).collect()
    }

    fn set_filter(&mut self, filter: &str) {
        self.list.set_filter(filter);
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        matches!(spot, Spot::Noticed(row) if self.list.go_to(row))
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        self.list.turn_wheel(lines);
    }

    /// The story in which an agent noticed it, if the board has it.
    fn current(&self, snapshot: &Snapshot) -> Option<ItemRef> {
        if self.several().is_some() {
            return None;
        }
        self.at_cursor(|page, row| {
            let from = &rows::notes(page, row).first()?.from;
            let is_here = from.site == rows::site_of(snapshot);
            let mut stories = snapshot.stories.iter().filter(|_| is_here);
            let story = stories.find(|story| story.key == from.story)?;
            Some(ItemRef::Story(story.key.clone()))
        })
    }

    fn looks_at(&self, snapshot: &Snapshot) -> Vec<Subject> {
        if snapshot.demo {
            return Vec::new();
        }
        vec![Subject::Noticed]
    }

    fn put_away(&self) -> Option<PutAway> {
        self.at_cursor(rows::put_away)
    }

    fn noticed(&self) -> Vec<NoticedId> {
        let ids = |page: &NoticedPage, row| {
            let notes = rows::notes(page, row).iter();
            Some(notes.map(Noticed::id).collect())
        };
        self.at_cursor(ids).unwrap_or_default()
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        match cmd {
            Cmd::NewStory => Some("Make a story"),
            Cmd::Stop => Some("Put away"),
            Cmd::Open => Some(match self.several() {
                Some(group) if self.is_open(&group) => "Show one",
                Some(_) => "Show all",
                None => "Open story",
            }),
            _ => None,
        }
    }

    fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        (cmd == Cmd::Stop).then_some("there is nothing to put away")
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
