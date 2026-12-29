//! Draws the frame, the open screen and what lies on top of it.

use crate::ui::signs;
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

use super::dialogs::Dialog;
use super::header::{self, MUTED};
use super::hints::Hint;
use super::pane_frame::HELD;
use super::{App, Engine, Note};
use crate::cli::report_command;
use crate::domain::{BoardKind, ItemRef, StoryService, WorkItem, work_list};
use crate::ui::forms::SEND;
use crate::ui::hits::Target;
use crate::ui::key::display;
use crate::ui::pane::Pane;
use crate::ui::screens::detail::{Detail, PageEdges, PagePlaces, Tab, home};
use crate::ui::screens::{GITHUB, is_about_connection, misses};
use crate::ui::screens::{Page, View};
use crate::ui::text::{clean, fit, width, wrap};
use crate::ui::{Cmd, ScreenId};

const MIN_WIDTH: u16 = 80;
const MIN_HEIGHT: u16 = 24;
/// The command that closes the UI.
const QUIT: &str = ":q";
/// Between a message and what it offers.
const GAP: &str = "   ";
const TOO_SMALL: &str = "Please make the window at least 80x24.";
const WAITS_BEHIND: &str = "Something needs your answer. It comes once you close this.";

/// What the message line says.
struct Message {
    text: String,
    /// How many of its kind wait behind it.
    more: usize,
    style: Style,
    /// What a click on it does.
    offer: Option<Target>,
    /// What the user can do about it, behind the text.
    beside: Option<Hint>,
    /// Whether it takes more rows if one is too short for it.
    may_grow: bool,
    /// What it says instead if there is only one row, and that is too short.
    short: Option<String>,
    /// A name in the text that gives way if one row is too short.
    name: Option<String>,
}

/// The last rows of the window.
struct Bottom {
    /// Always at least one.
    rows: Vec<String>,
    style: Style,
    /// What a click on the text does.
    offer: Option<Target>,
    /// Behind the text, each with what a click on it does.
    offers: Vec<(Vec<Span<'static>>, Option<Target>)>,
    /// The keys so far, on the right.
    pending: String,
}

impl Bottom {
    fn is_empty(&self) -> bool {
        self.pending.is_empty() && self.rows.iter().all(String::is_empty)
    }
}

impl Message {
    fn new(text: String, style: Style) -> Self {
        Self {
            text,
            more: 0,
            style,
            offer: None,
            beside: None,
            may_grow: true,
            short: None,
            name: None,
        }
    }
}

fn taken(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// Behind something else.
fn with_gap(spans: &[Span]) -> usize {
    if spans.is_empty() {
        0
    } else {
        taken(spans) + GAP.len()
    }
}

/// These rows with the padding beside them.
fn across(rows: Rect) -> Rect {
    rows.outer(Margin::new(1, 0))
}

/// The text with a shorter `name`, if it doesn't fit otherwise. Whose text it is
/// matters too, so it keeps two fifths of the room.
fn with_short_name(text: &str, name: &str, room: usize) -> String {
    let rest = width(text).saturating_sub(width(name));
    let limit = room.saturating_sub(rest).max(room * 2 / 5);
    text.replacen(name, &fit(name, limit), 1)
}

/// The text in rows of `columns`, with `more` at its end. The last row has only
/// `room` for it. If it takes more than `most` rows, it is cut, and the last one
/// stays free if it has too little room to say so.
fn in_rows(text: &str, more: &str, columns: usize, room: usize, most: usize) -> Vec<String> {
    let cut = |text: &str, room: usize| fit(text, room.saturating_sub(width(more))) + more;
    if most <= 1 || width(text) + width(more) <= room {
        return vec![cut(text, room)];
    }
    let mut rows = wrap(&format!("{text}{more}"), columns);
    if rows.last().is_none_or(|last| width(last) > room) {
        rows.push(String::new());
    }
    if rows.len() > most {
        let is_free = room < columns / 2;
        rows.truncate(most - usize::from(is_free));
        let last = rows.pop().unwrap_or_default();
        rows.push(cut(
            &format!("{last} …"),
            if is_free { columns } else { room },
        ));
        rows.extend(is_free.then(String::new));
    }
    rows
}

impl App {
    /// Where the row or the card with the cursor was drawn. The hidden cursor of the
    /// terminal belongs there, for screen readers.
    pub fn chosen_place(&self) -> Option<Position> {
        self.hits.chosen().map(Rect::as_position)
    }

    pub fn draw(&self, frame: &mut Frame, now: Timestamp) {
        self.draw_all(frame, now);
        if self.theme.has_plain_signs() {
            signs::make_plain(frame.buffer_mut());
        }
    }

    fn draw_all(&self, frame: &mut Frame, now: Timestamp) {
        self.keep_last_frame();
        self.drawn_at.set(now);
        let window = frame.area();
        let too_small = window.width < MIN_WIDTH || window.height < MIN_HEIGHT;
        self.too_small.set(too_small);
        self.covered.set(Rect::ZERO);
        self.fell_back.set(self.fell_back.get() && too_small);
        if too_small {
            self.draw_too_small(frame, window);
            return;
        }
        let rows = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ]);
        let [tabs, rule, body, bottom, hints] = rows.areas(window);
        // The names of the screens bring their own padding.
        let [body, bottom, hints] = [body, bottom, hints].map(|area| area.inner(Margin::new(1, 0)));
        let work = self.snapshot.as_ref().map(work_list);
        let numbers = self.panes.names.numbers();
        let view = self.snapshot.as_ref().zip(work.as_ref());
        let view = view.map(|(snapshot, work)| View {
            snapshot,
            work,
            looks: &self.looks,
            numbers: &numbers,
            now,
            time_zone: &self.time_zone,
            theme: self.theme,
            hits: &self.hits,
        });
        let page = self.detail.as_ref().zip(view.as_ref());
        let page = page.filter(|_| self.help.is_none() && !self.panes.is_shown);
        if page.is_none() {
            self.draw_header(frame, tabs, view.as_ref());
        }
        // What a drop would do is only known once the rest is drawn.
        let is_dragging = self.is_dragging_story() || self.panes.is_dragging();
        let columns = usize::from(bottom.width);
        let message = self.first_message(is_dragging);
        let words = self.bottom(message, columns, usize::from(window.height / 2));
        let extra = u16::try_from(words.rows.len() - 1).unwrap_or(0);
        let bottom = Rect {
            y: bottom.y - extra,
            height: bottom.height + extra,
            ..bottom
        };
        if extra > 0 {
            self.covered.set(across(bottom));
        }
        let wide = Rect {
            height: rule.height + body.height,
            ..rule
        };
        let body = Rect {
            height: body.height - extra,
            ..body
        };
        let dialog = self.dialog().filter(|_| self.prompt.is_none());
        let lowered = u16::from(page.is_some());
        let content = Rect {
            y: body.y + lowered,
            height: body.height - lowered,
            ..body
        };
        if let Some((detail, view)) = page {
            self.draw_open_story(frame, [tabs, rule, content], detail, view);
            let is_form = dialog.is_some_and(|x| x.area(window, body, bottom).is_none());
            if is_form || self.on_top.is_some() {
                self.draw_over_story(frame, [wide, rule, body], view);
            }
        } else if self.has_panes_in_view() {
            // Their programs would draw everything anew in another size.
            self.draw_panes(frame, wide, view.as_ref());
        } else {
            self.draw_line(frame, rule);
            self.draw_body(frame, body, view.as_ref());
        }
        // A screen may offer other keys in a window of another size.
        self.draw_last_row(frame, hints, view.as_ref());
        let words = if is_dragging {
            let message = self.prompt.is_none().then(|| self.message());
            self.bottom(message.flatten(), columns, 1)
        } else {
            words
        };
        let is_free = words.is_empty();
        self.draw_bottom(frame, bottom, words);
        if let Some(dialog) = dialog {
            let can_move = if self.on_top.is_some() { body } else { content };
            let places = [body, can_move, bottom];
            self.draw_dialog(frame, dialog, places, (view.as_ref(), now));
            let can_send = is_free && self.hits.has(&Target::Key(SEND));
            if let Some(advice) = self.how_to_send.filter(|_| can_send) {
                frame.render_widget(advice, bottom);
            }
        }
        self.remember_frame();
    }

    /// An open story alone in the window, with its title in the place of the names of the
    /// screens. Its tabs stand above the line, if there is a row for them.
    fn draw_open_story(&self, frame: &mut Frame, rows: [Rect; 3], detail: &Detail, view: &View) {
        let [title, below, text] = rows;
        let line = Rect {
            y: text.y - 1,
            ..below
        };
        self.draw_line(frame, line);
        let tabs = Rect {
            height: line.y - below.y,
            ..below
        };
        let inner = |row: Rect| row.inner(Margin::new(1, 0));
        let places = PagePlaces {
            title: inner(title),
            tabs: inner(tabs),
            text,
        };
        let around = self.around_page(detail, view);
        detail.draw_parts(frame, &places, view, (self.page_keys(true), &around));
    }

    /// The tabs can't be used below a form or a page, so it gets the same place as over a list. The
    /// text behind it keeps its height, or it would be somewhere else afterwards.
    fn draw_over_story(&self, frame: &mut Frame, [wide, rule, body]: [Rect; 3], view: &View) {
        frame.render_widget(Clear, wide);
        self.draw_line(frame, rule);
        if let Some(top) = &self.on_top {
            self.hits.add(wide, Target::Nothing);
            top.draw(frame, [across(body), body], view);
        }
    }

    /// `content` is what can move up, so that the dialog doesn't cover what it is about.
    fn draw_dialog(
        &self,
        frame: &mut Frame,
        dialog: &Dialog,
        [body, content, bottom]: [Rect; 3],
        (view, now): (Option<&View>, Timestamp),
    ) {
        let window = frame.area();
        let behind = self.dialogs.iter().skip(1);
        behind.clone().for_each(Dialog::step_back);
        let waiting = behind.filter(|dialog| dialog.is_question()).count();
        // Only its own keys work, so nothing else can be clicked either.
        self.hits.add(window, Target::Nothing);
        self.hide_cursor(frame);
        let body = dialog.area(window, body, bottom).map_or(body, |area| {
            self.make_room(frame, content, area);
            area
        });
        self.hits.forget_chosen();
        match (dialog, view) {
            (Dialog::Form(form), Some(view)) => form.draw(frame, body, view),
            _ => dialog.draw(frame, body, self.theme, now, waiting, &self.hits),
        }
    }

    /// Takes the sign of the cursor away, because the keys go to something else.
    pub(super) fn hide_cursor(&self, frame: &mut Frame) {
        let place = self.hits.chosen().map(Rect::as_position);
        if let Some(cell) = place.and_then(|place| frame.buffer_mut().cell_mut(place))
            && cell.symbol() == signs::CURSOR
        {
            cell.set_symbol(" ");
        }
    }

    /// Moves what the cursor is on above the `area` that will cover it. The screen itself
    /// doesn't scroll, so it is as it was afterwards.
    fn make_room(&self, frame: &mut Frame, body: Rect, area: Rect) {
        let Some(chosen) = self.hits.chosen() else {
            return;
        };
        // The panes beside it would move too.
        if self.has_panes_in_view() && self.panes.count() > 1 {
            return;
        }
        let hidden = chosen.bottom().saturating_sub(area.y);
        let most = chosen.y.saturating_sub(body.y);
        let by = hidden.min(most);
        if by == 0 {
            return;
        }
        let buffer = frame.buffer_mut();
        for y in body.y..area.y {
            for x in across(body).columns().map(|column| column.x) {
                buffer[(x, y)] = buffer[(x, y + by)].clone();
            }
        }
    }

    fn draw_line(&self, frame: &mut Frame, row: Rect) {
        let line = "─".repeat(usize::from(row.width));
        frame.render_widget(Line::styled(line, self.theme.line()), row);
    }

    /// The way back from the open story, and what else needs the user.
    fn around_page(&self, detail: &Detail, view: &View) -> PageEdges {
        let stories = self.way.stories.iter().rev();
        let mut before = stories.filter(|story| story.is_there(view.snapshot));
        let page = self.pages.get(self.open);
        let screen = || {
            let page = page?;
            Some((self.name_of_page(page), Target::BackTo(None)))
        };
        let story = before.next().map(|story| {
            let name = detail.name_of_before(story, view.snapshot);
            (name, Target::BackTo(Some(story.place().0)))
        });
        let way_back = story.or_else(screen);
        let is_other = |need: &&WorkItem| !detail.is_about(&home(&need.item, view.snapshot));
        let others = view.work.needs_you.iter().filter(is_other).count();
        header::around_page(view, way_back, others)
    }

    fn name_of_page(&self, page: &Page) -> String {
        let name = match page.id {
            // Then it lists all stories in order.
            ScreenId::Backlog if self.board() == BoardKind::Columns => "Stories",
            _ => page.name,
        };
        name.into()
    }

    /// The names of the screens and the sprint.
    fn draw_header(&self, frame: &mut Frame, area: Rect, view: Option<&View>) {
        let taken = self.draw_tabs(frame, area, view);
        let Some(view) = view else {
            return;
        };
        // One column stays free on both sides.
        let room = usize::from(area.width).saturating_sub(taken + 2);
        let (right, is_muted) = header::right_side(view, room);
        let area = area.inner(Margin::new(1, 0));
        if is_muted {
            let columns = |columns| u16::try_from(columns).unwrap_or(area.width);
            let word = Rect {
                x: area.right().saturating_sub(columns(right.width())),
                width: columns(MUTED.len()),
                ..area
            };
            self.hits.add(word, Target::Unmute);
        }
        frame.render_widget(right.right_aligned(), area);
    }

    /// The keys that work now, and the age of the data or what an AI is doing.
    fn draw_last_row(&self, frame: &mut Frame, area: Rect, view: Option<&View>) {
        let room = usize::from(area.width);
        let hints = self.hints();
        let work = self.ai_at_work().filter(|_| view.is_some());
        let age = view.map(header::age);
        let (work, age, has_to_stay) = match (work, age) {
            // Nobody may take old data for new, so that counts more if there is no room for
            // both.
            (Some(work), Some(age)) if age.is_late => {
                let both = width(&work) + GAP.len() + width(&age.text);
                let has_room = hints.least_columns() + both <= room;
                (has_room.then_some(work), Some(age), true)
            }
            (Some(work), _) => (Some(work), None, true),
            (None, age) => {
                let is_late = age.as_ref().is_some_and(|age| age.is_late);
                (None, age, is_late)
            }
        };
        let mut spans: Vec<Span> = Vec::new();
        spans.extend(work.map(|work| Span::styled(work, self.theme.dim())));
        if let Some(age) = age {
            if !spans.is_empty() {
                spans.push(Span::raw(GAP));
            }
            let style = if age.is_late {
                self.theme.warning()
            } else {
                self.theme.dim()
            };
            spans.push(Span::styled(age.text, style));
        }
        let kept = if has_to_stay { taken(&spans) } else { 0 };
        let used = self.draw_hints(frame, area, hints, kept);
        let used = if used == 0 { 0 } else { used + GAP.len() };
        let left = room.saturating_sub(used);
        if let [only] = &mut spans[..]
            && has_to_stay
        {
            only.content = fit(&only.content, left).into();
        }
        if taken(&spans) <= left {
            frame.render_widget(Line::from(spans).right_aligned(), area);
        }
    }

    fn draw_too_small(&self, frame: &mut Frame, window: Rect) {
        let hint = Paragraph::new(TOO_SMALL).wrap(Wrap { trim: true });
        frame.render_widget(hint, window);
        let Some(last_row) = window.rows().next_back() else {
            return;
        };
        let note = self.note.map(|note| self.note_text(note));
        if let Some(prompt) = &self.unseen.prompt {
            frame.render_widget(Clear, last_row);
            prompt.draw(frame, last_row, self.theme, note.as_deref(), None);
        } else if let Some(note) = note {
            frame.render_widget(Clear, last_row);
            frame.render_widget(fit(&note, usize::from(last_row.width)), last_row);
        }
    }

    fn draw_body(&self, frame: &mut Frame, area: Rect, view: Option<&View>) {
        if let Some(help) = &self.help {
            return help.draw(frame, area, self.theme, &self.hits);
        }
        if let Some((top, view)) = self.on_top.as_ref().zip(view) {
            return top.draw(frame, [across(area), area], view);
        }
        self.draw_page(frame, area, view);
    }

    /// The open screen, without what lies on top of it.
    pub(super) fn draw_page(&self, frame: &mut Frame, area: Rect, view: Option<&View>) {
        match (view, self.pages.get(self.open)) {
            (Some(view), Some(page)) => page.screen.draw(frame, area, view),
            _ if self.can_restart() => {}
            _ => frame.render_widget("Loading...", area),
        }
    }

    /// The names of the screens, with how much needs the user there. Returns their width.
    fn draw_tabs(&self, frame: &mut Frame, area: Rect, view: Option<&View>) -> usize {
        let tab = |(index, page): (usize, &Page)| {
            let name = self.name_of_page(page);
            let is_open = index == self.open;
            let style = if is_open {
                self.theme.tab()
            } else {
                Style::new()
            };
            let count = view.and_then(|view| header::count(page.id, view));
            let count = count.map_or_else(String::new, |count| format!(" {count}"));
            let count_style = match page.id {
                ScreenId::Work => style.patch(self.theme.warning().bold()),
                _ => style,
            };
            let [before, after] = if is_open { ["[", "]"] } else { [" ", " "] };
            vec![
                Span::styled(format!("{before}{name}"), style),
                Span::styled(count, count_style),
                Span::styled(after, style),
            ]
        };
        let works = self.snapshot.as_ref().and_then(|s| s.works.as_ref());
        let has_works = works.is_some_and(|works| !works.is_empty());
        // Most of the time, nobody has to know that these exist.
        let is_shown = |(index, page): &(usize, &Page)| match page.id {
            _ if *index == self.open => true,
            ScreenId::Queue => has_works,
            ScreenId::Report
            | ScreenId::Slides
            | ScreenId::Noticed
            | ScreenId::PutAside
            | ScreenId::Repos => false,
            _ => true,
        };
        let pages = || self.pages.iter().enumerate().filter(is_shown);
        let names: Vec<Vec<Span>> = pages().map(tab).collect();
        let shows = pages().map(|(_, page)| Cmd::Show(page.id));
        let widths = names.iter().map(|name| taken(name));
        let parts = widths.zip(shows.map(|cmd| Some(Target::Cmd(cmd))));
        self.hits.add_row(area, parts);
        let line: Line = names.into_iter().flatten().collect();
        let taken = line.width();
        frame.render_widget(line, area);
        taken
    }

    /// The message and the keys so far. `area` has a row for each part of it.
    fn draw_bottom(&self, frame: &mut Frame, area: Rect, bottom: Bottom) {
        if let Some(prompt) = &self.prompt {
            let note = self.note.map(|note| self.note_text(note));
            return prompt.draw(frame, area, self.theme, note.as_deref(), Some(&self.hits));
        }
        let Bottom {
            rows,
            style,
            offer,
            offers,
            pending,
        } = bottom;
        if rows.len() > 1 {
            // Panes don't make room for it.
            let whole = across(area);
            frame.render_widget(Clear, whole);
            self.hits.add(whole, Target::Nothing);
        }
        for (text, row) in rows.iter().zip(area.rows()) {
            self.hits.add_row(row, [(width(text), offer.clone())]);
            frame.render_widget(Span::styled(text.as_str(), style), row);
        }
        let Some(last) = area.rows().next_back() else {
            return;
        };
        let mut used = rows.last().map_or(0, |text| width(text));
        for (spans, target) in offers {
            used += if used == 0 { 0 } else { GAP.len() };
            let taken = taken(&spans);
            self.hits.add_row(last, [(used, None), (taken, target)]);
            let from = u16::try_from(used).unwrap_or(u16::MAX);
            let place = Rect {
                x: last.x.saturating_add(from),
                width: last.width.saturating_sub(from),
                ..last
            };
            frame.render_widget(Line::from(spans), place);
            used += taken;
        }
        let pending = Line::from(Span::styled(pending, self.theme.key()));
        frame.render_widget(pending.right_aligned(), last);
    }

    /// What the last rows say, in `columns` and in at most `most` rows. More than
    /// one is only for a message that would be cut otherwise.
    fn bottom(&self, message: Option<Message>, columns: usize, most: usize) -> Bottom {
        let count = self.count.map(|count| count.to_string());
        let is_holding = self.panes.open().is_some_and(Pane::is_holding);
        let held = if is_holding { HELD } else { "" };
        let pending = count.unwrap_or_default() + &display(&self.pending) + held;
        let room = columns.saturating_sub(width(&pending) + 1);
        let Some(message) = message else {
            return Bottom {
                rows: vec![String::new()],
                style: Style::new(),
                offer: None,
                offers: Vec::new(),
                pending,
            };
        };
        let most = if message.may_grow { most } else { 1 };
        let Message { text, more, .. } = message;
        let says = text.clone();
        let text = match (&message.name, message.short) {
            (Some(name), _) => with_short_name(&text, name, room),
            (None, Some(short)) if most == 1 && width(&text) > room => short,
            (None, _) => text,
        };
        let more = match more {
            0 => String::new(),
            more => format!(" ({more} more)"),
        };
        let wanted = width(&text) + width(&more);
        let (hint, of_hint) = match message.beside {
            Some(hint) => (self.draw_beside(&hint), hint.target),
            None => (Vec::new(), None),
        };
        let beside = with_gap(&hint);
        let undo = |columns| match &message.offer {
            Some(Target::Undo(undo)) => self.draw_undo(undo, &says, columns),
            _ => Vec::new(),
        };
        // Beside a hint the text says the same, so that counts more.
        let least = (room / 2).saturating_sub(taken(&hint));
        let mut undone = undo(room.saturating_sub(wanted + GAP.len() + beside).max(least));
        let mut left = room.saturating_sub(beside + with_gap(&undone));
        if most > 1 && wanted > left {
            // The offers have a row for themselves then, if they need that.
            undone = undo(room.saturating_sub(beside));
            left = room.saturating_sub(beside + with_gap(&undone));
        }
        let (of_text, of_undo) = if undone.is_empty() {
            (message.offer, None)
        } else {
            (None, message.offer)
        };
        let mut offers = vec![(hint, of_hint), (undone, of_undo)];
        offers.retain(|(spans, _)| !spans.is_empty());
        Bottom {
            rows: in_rows(&text, &more, columns, left, most),
            style: message.style,
            offer: of_text,
            offers,
            pending,
        }
    }

    /// The message for before the rest is drawn. Asking for it counts as showing it, so there
    /// is none while the line is needed for something else.
    fn first_message(&self, is_dragging: bool) -> Option<Message> {
        if is_dragging || self.prompt.is_some() {
            self.messages.engine.is_covered();
            self.messages.tip.is_covered();
            return None;
        }
        let message = self.message();
        if message.is_some() {
            self.messages.tip.is_covered();
            return message;
        }
        self.first_tip().map(|tip| Message {
            beside: Some(tip.hint),
            ..Message::new(tip.text.into(), Style::new())
        })
    }

    /// The most important message. It counts as seen.
    fn message(&self) -> Option<Message> {
        let urgent = self.urgent_message();
        if urgent.is_some() {
            self.messages.engine.is_covered();
            return urgent;
        }
        // Without an engine the news are old, and the advice how to send needs the line.
        let has_advice = self.how_to_send.is_some() && self.dialog().is_some_and(Dialog::is_form);
        let has_room = self.engine == Engine::Connected && !has_advice;
        if let Some(shown) = self.messages.show(self.drawn_at.get(), has_room) {
            let style = if shown.failed {
                self.theme.danger()
            } else {
                Style::new()
            };
            let text = match shown.offer {
                Some(Target::News(about)) => self.with_way(shown.text, about),
                _ => shown.text.into(),
            };
            return Some(Message {
                more: shown.more,
                offer: shown
                    .offer
                    .filter(|offer| self.still_offers(offer))
                    .cloned(),
                beside: shown
                    .agent_for
                    .filter(|story| self.can_start_agent(story))
                    .and_then(|_| self.agent_hint()),
                may_grow: shown.is_ours,
                name: shown.name.map(Into::into),
                ..Message::new(text, style)
            });
        }
        self.standing_message()
    }

    /// What can't wait for what is said about actions.
    fn urgent_message(&self) -> Option<Message> {
        if let Some(landing) = self.landing() {
            return Some(Message::new(landing.text, self.theme.key()));
        }
        if self.is_typing() && !self.dialogs.is_empty() {
            let keys = self.panes.way_out.shown();
            let text = format!("Something needs your answer. Press {keys} to see it.");
            let offer = Some(Target::Cmd(Cmd::LeaveTyping));
            let message = Message::new(text, self.theme.warning());
            return Some(Message { offer, ..message });
        }
        if let Some(note) = self.note {
            let (style, offer) = match note {
                Note::HowToQuit | Note::QuitAgain => (Style::new(), Some(Target::Typed(QUIT))),
                Note::NoEngine => (self.theme.danger(), self.offer_restart()),
            };
            let message = Message::new(self.note_text(note), style);
            return Some(Message { offer, ..message });
        }
        None
    }

    /// What is so until something changes: how the engine and the services are.
    fn standing_message(&self) -> Option<Message> {
        let first = if self.is_typing() {
            "Esc and then "
        } else {
            ""
        };
        let engine = match self.engine {
            Engine::Stopped | Engine::BrokeOff => {
                let key = self.restart_key();
                let short = format!("The engine stopped. Press {first}{key} to restart it.");
                let text = if self.engine == Engine::BrokeOff {
                    format!("{short} To report it: {}", report_command(&self.flags))
                } else {
                    short.clone()
                };
                Some(Message {
                    may_grow: !self.has_panes_in_view(),
                    // Half a command is of no use.
                    short: Some(short),
                    ..Message::new(text, self.theme.danger())
                })
            }
            Engine::Starting => {
                let text = "Waiting for the engine...".into();
                Some(Message::new(text, Style::new()))
            }
            Engine::Late => Some(Message::new(self.late(first), self.theme.danger())),
            // The question about it says the same.
            Engine::OtherVersion if self.dialogs.is_empty() => {
                Some(Message::new(self.other_version(), self.theme.danger()))
            }
            Engine::OtherVersion | Engine::Connected => None,
        };
        if let Some(message) = engine {
            let offer = self.offer_restart();
            return Some(Message { offer, ..message });
        }
        if self.has_question_behind() {
            return Some(Message::new(WAITS_BEHIND.into(), self.theme.warning()));
        }
        let problems = self.problems();
        let first = Message::new(clean(problems.first()?), self.theme.warning());
        Some(Message {
            more: problems.len() - 1,
            // It can stay for long, and would hide what a program shows.
            may_grow: !self.has_panes_in_view(),
            ..first
        })
    }

    /// Whether a question waits until something else is closed. A question in front says so
    /// itself. How to send a form matters more, because nothing else tells that.
    fn has_question_behind(&self) -> bool {
        let front = self.dialog().filter(|dialog| !dialog.is_question());
        let has_advice = self.how_to_send.is_some() && front.is_some_and(Dialog::is_form);
        front.is_some() && !has_advice && self.dialogs.iter().any(Dialog::is_question)
    }

    fn has_panes_in_view(&self) -> bool {
        self.panes.is_shown && !self.is_covered()
    }

    /// Looks as the offer to undo beside it.
    fn draw_beside(&self, hint: &Hint) -> Vec<Span<'static>> {
        vec![
            Span::styled(format!("{} ", hint.keys), self.theme.key()),
            Span::raw(hint.what),
        ]
    }

    fn agent_hint(&self) -> Option<Hint> {
        let key = self.keys_for(Cmd::StartAgent)?;
        let target = Target::Cmd(Cmd::StartAgent);
        Some(Hint::new(key, "Start an agent", target))
    }

    /// The engine may know of a newer change by now, or that this one is gone.
    fn still_offers(&self, offer: &Target) -> bool {
        match offer {
            Target::Undo(undo) => self.shown_undo() == Some(undo),
            _ => true,
        }
    }

    fn offer_restart(&self) -> Option<Target> {
        self.can_restart().then_some(Target::Restart)
    }

    /// The pauses and the problems of the engine, except those that the screen
    /// speaks of.
    fn problems(&self) -> Vec<String> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        if !snapshot.has_trouble() {
            return Vec::new();
        }
        let is_covered = self.is_covered() || self.detail.is_some();
        let page = self.pages.get(self.open).filter(|_| !is_covered);
        let is_said = page.is_some_and(|page| page.screen.says_not_connected(snapshot));
        let is_github = self.shows_github();
        // Where a service has no place, nobody misses it.
        let is_needless = |problem: &str| {
            (is_said && is_about_connection(problem)) || (!is_github && misses(problem, GITHUB))
        };
        let problems = snapshot.problems.iter();
        let problems = problems.filter(|problem| !is_needless(problem));
        self.pauses().into_iter().chain(problems.cloned()).collect()
    }

    /// Whether pull requests, reviews or runs belong to what is open, or stories of GitHub.
    fn shows_github(&self) -> bool {
        if self.service() == StoryService::GitHub {
            return true;
        }
        let Some(detail) = &self.detail else {
            let page = self.pages.get(self.open);
            return page.is_some_and(|page| page.id == ScreenId::Pipelines);
        };
        match detail.scene() {
            (ItemRef::Pr(_) | ItemRef::Run(_), _) => true,
            (ItemRef::Work(_), _) => false,
            (ItemRef::Story(_), tab) => matches!(tab, Tab::Changes | Tab::Review | Tab::Checks),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_takes_more_rows_only_if_it_would_be_cut() {
        let rows = |text, more, room, most| in_rows(text, more, 10, room, most);
        assert_eq!(rows("one two", "", 10, 5), ["one two"]);
        assert_eq!(rows("one  two", " (1)", 12, 5), ["one  two (1)"]);
        assert_eq!(
            rows("one two three", " (1)", 10, 5),
            ["one two", "three (1)"]
        );
        // Without room for its end beside something else, that has a row for itself.
        assert_eq!(rows("one two three", "", 5, 5), ["one two", "three"]);
        assert_eq!(rows("one two three", "", 4, 5), ["one two", "three", ""]);
        // There is a row even for nothing but spaces.
        assert_eq!(rows("           ", "", 10, 5), [""]);
        // A word that is wider than the window loses nothing either.
        assert_eq!(rows("abcdefghijklm", "", 10, 5), ["abcdefghij", "klm"]);
    }

    #[test]
    fn a_text_that_is_cut_says_so() {
        assert_eq!(in_rows("one two three", " (1)", 10, 10, 1), ["one t… (1)"]);
        let text = "one two three four five six";
        assert_eq!(in_rows(text, "", 10, 10, 2), ["one two", "three fou…"]);
        // Half a row is enough for that, and with less the last one stays free.
        assert_eq!(in_rows(text, "", 10, 5, 2), ["one two", "thre…"]);
        assert_eq!(in_rows(text, "", 10, 4, 2), ["one two …", ""]);
    }

    #[test]
    fn a_name_is_only_cut_as_far_as_that_is_needed() {
        let long = "a name of some length";
        let text = format!("From {long} 2.");
        assert_eq!(with_short_name(&text, long, 29), text);
        assert_eq!(
            with_short_name(&text, long, 28),
            "From a name of some leng… 2."
        );
        // If that isn't enough, the end is cut as well.
        assert_eq!(with_short_name(&text, long, 10), "From a n… 2.");
    }
}
