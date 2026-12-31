//! What was done on each day, by the user and by agents.
//!
//! The report is read once, and a page of it is one day or all days. What is on the screen
//! is what goes into a file or into the clipboard.

pub mod hours;
mod rows;
pub mod text;

use std::cell::{Cell, RefCell};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span as Words};
use ratatui::widgets::Paragraph;
use uuid::Uuid;

use super::list::{Entry, ListState};
use super::log::day_name;
use super::looks::Looks;
use super::table::{Column, Group, Table};
use super::words::{age, notice};
use super::{Screen, View};
use crate::domain::report::{Detail, Page, Report, ReportOf, Span, StoryLine, csv, markdown};
use crate::domain::{Action, ItemRef, Snapshot, Subject, work_time};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{Pane, RowId, Spot};
use crate::ui::saving::Format;
use crate::ui::signs::LOOK;
use crate::ui::text::{fit, width, wrap};
use hours::{EnteredHours, HoursByHand};
use rows::Row;
use text::ReportTexts;

const COMING: &str = "Putting the report together. This can take half a minute.";
/// Nobody has asked for it yet, such as without the engine.
pub const NOT_HERE: &str = "The report isn't here yet.";
const HAS_GAPS: &str = "Not everything could be read.";
const FOR_CLIENT: &str = "For a client: without agents, commit IDs and names of repos. Type \
    :report full for all of it.";
const COLUMNS: [Column; 3] = [Column::Left, Column::Title, Column::Left];
/// Without it, a spreadsheet takes the text for that of an old Windows.
const BYTE_ORDER_MARK: &str = "\u{feff}";

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(ReportScreen {
        list: ListState::new(),
        notice: None,
        of: None,
        chosen: Chosen::Newest,
        detail: Detail::All,
        hours: HoursByHand::default(),
        texts: ReportTexts::default(),
        seen: RefCell::new(None),
        today: Cell::new(Date::MIN),
    })
}

pub struct ReportScreen {
    list: ListState<RowId>,
    notice: Option<String>,
    /// `None` until the user opens it.
    of: Option<ReportOf>,
    chosen: Chosen,
    /// Stays as the user left it, or the next page could go to a client with too much.
    detail: Detail,
    pub hours: HoursByHand,
    texts: ReportTexts,
    /// From the last frame, since commands come without it.
    seen: RefCell<Option<Seen>>,
    today: Cell<Date>,
}

/// The page that the user wants to see.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Chosen {
    /// Today, for as long as the days go on.
    Newest,
    Day(Date),
    All,
}

/// To make pages takes a while, so that happens once for each report.
struct Seen {
    /// As it was read, without what the user has entered.
    report: Report,
    /// When it was asked for.
    asked: Timestamp,
    /// The version of the entered hours in the pages.
    hours: u64,
    /// All days first, and then each one, the newest first.
    pages: Vec<Page>,
    zone: TimeZone,
}

impl Seen {
    fn has_several_days(&self) -> bool {
        self.pages.len() > 2
    }

    fn index(&self, chosen: Chosen, today: Date) -> usize {
        match chosen {
            Chosen::All => 0,
            Chosen::Newest => self.newest(today),
            Chosen::Day(day) => {
                let mut pages = self.pages.iter();
                let place = pages.position(|page| page.span == Span::Day(day));
                place.unwrap_or_else(|| self.newest(today))
            }
        }
    }

    /// Today, or the last day before it. If all of them are still to come, the first one.
    fn newest(&self, today: Date) -> usize {
        let has_come = |page: &Page| matches!(page.span, Span::Day(day) if day <= today);
        let newest = self.pages.iter().position(has_come);
        newest.unwrap_or(self.pages.len().saturating_sub(1))
    }

    /// The page behind this one, on the way to earlier days. From all days, it is the newest.
    fn earlier(&self, index: usize, today: Date) -> Option<usize> {
        if index == 0 {
            return Some(self.newest(today));
        }
        Some(index + 1).filter(|index| *index < self.pages.len())
    }

    fn later(&self, index: usize) -> Option<usize> {
        let later = index.checked_sub(1)?;
        (later > 0 || self.has_several_days()).then_some(later)
    }
}

impl ReportScreen {
    pub fn of(&self) -> Option<&ReportOf> {
        self.of.as_ref()
    }

    pub fn open(&mut self, of: ReportOf, has_all: bool) {
        self.of = Some(of);
        self.chosen = if has_all { Chosen::All } else { Chosen::Newest };
        self.start_anew();
    }

    pub fn forget(&mut self) {
        self.of = None;
        self.seen.take();
    }

    pub fn show(&mut self, detail: Detail) {
        self.texts.show_list();
        self.detail = detail;
    }

    pub fn is_for_client(&self) -> bool {
        self.detail == Detail::ForClient
    }

    fn is_newest(&self) -> bool {
        // Behind it can be days to come.
        let is_last = |seen: &Seen, _: &Page| seen.index(self.chosen, self.today.get()) == 1;
        self.with_page(is_last).unwrap_or(false)
    }

    pub fn has_later(&self) -> bool {
        let later = self.with_page(|seen, _| seen.later(seen.index(self.chosen, self.today.get())));
        later.flatten().is_some()
    }

    /// The page of what the cursor is on. It comes from outside.
    pub fn link(&self) -> Option<String> {
        if self.shows_text() {
            return self.links_in_text().pop().map(|(_, address)| address);
        }
        self.at_cursor()?.link
    }

    /// What the form for hours is about: the story under the cursor, the day, and the hours
    /// in this row if the user has entered them.
    pub fn form_for_hours(&self) -> Option<(StoryLine, Option<Date>, Option<&EnteredHours>)> {
        let row = self.at_cursor()?;
        let nth = row.nth_hours;
        let key = row.story?;
        let entered = row.hours.and_then(|hours| self.hours.find(&hours, nth));
        let (story, of_page) = self.with_page(|_, page| {
            let mut stories = page.stories.iter().filter_map(|part| part.story.clone());
            let day = match page.span {
                Span::Day(day) => Some(day),
                Span::Whole { .. } => None,
            };
            Some((stories.find(|story| story.key == key)?, day))
        })??;
        Some((story, of_page.or(row.day), entered))
    }

    /// Whether the row with the cursor has a story, also one that isn't on the board.
    pub fn can_enter_hours(&self) -> bool {
        self.form_for_hours().is_some()
    }

    /// Whether the page has a story whose hours could be entered. `None` as long as there is
    /// no report.
    pub fn has_story(&self) -> Option<bool> {
        let has_one = |_: &Seen, page: &Page| page.stories.iter().any(|part| part.story.is_some());
        self.with_page(has_one)
    }

    pub fn has_day(&self, day: Date) -> bool {
        let has_it = |seen: &Seen, _: &Page| {
            let mut pages = seen.pages.iter();
            pages.any(|page| page.span == Span::Day(day))
        };
        self.with_page(has_it).unwrap_or(false)
    }

    /// The versions of those that the user has entered.
    pub fn hours_on_page(&self) -> Vec<Uuid> {
        let hours = self.with_page(|_, page| self.hours.on(page.span));
        hours.unwrap_or_default()
    }

    /// Without an ending. `None` as long as there is no report.
    pub fn name_of_file(&self) -> Option<String> {
        let days = self.with_page(|_, page| days_of(page, "-to-"))?;
        let client = match self.detail {
            Detail::All => "",
            Detail::ForClient => "-client",
        };
        let text = if self.shows_text() { "-text" } else { "" };
        Some(format!("report-{days}{client}{text}"))
    }

    /// The open page. The filter is only for finding something.
    pub fn text(&self, format: Format) -> Option<String> {
        self.with_page(|seen, page| match format {
            Format::Markdown => markdown(page, self.detail, &seen.zone),
            Format::Csv => {
                let table = csv(page, self.detail, &seen.zone);
                format!("{BYTE_ORDER_MARK}{table}")
            }
        })
    }

    fn with_page<T>(&self, tell: impl FnOnce(&Seen, &Page) -> T) -> Option<T> {
        let seen = self.seen.borrow();
        let seen = seen.as_ref()?;
        let page = seen.pages.get(seen.index(self.chosen, self.today.get()))?;
        Some(tell(seen, page))
    }

    fn groups(&self, room: usize) -> Option<Vec<Group<Row>>> {
        self.with_page(|seen, page| rows::groups(page, self.detail, &seen.zone, room))
    }

    fn update(&self) {
        let groups = self.groups(usize::MAX).unwrap_or_default();
        self.list.update(groups.iter().flat_map(|x| &x.entries));
    }

    /// None in a text, which has no list.
    fn at_cursor(&self) -> Option<Row> {
        if self.shows_text() {
            return None;
        }
        let groups = self.groups(usize::MAX)?;
        self.list.update(groups.iter().flat_map(|x| &x.entries));
        let current = self.list.current()?;
        let mut rows = groups.into_iter().flat_map(|group| group.entries);
        rows.find(|row| row.id() == current)
    }

    /// Another page has other rows, so the cursor starts at the top. The filter stays.
    fn start_anew(&mut self) {
        self.texts.show_list();
        let filter = self.list.filter().to_string();
        self.list = ListState::new();
        self.list.set_filter(&filter);
    }

    fn go(&mut self, way: impl FnOnce(&Seen, usize) -> Option<usize>) -> bool {
        let today = self.today.get();
        let seen = self.seen.borrow();
        let next = seen.as_ref().and_then(|seen| {
            let index = way(seen, seen.index(self.chosen, today))?;
            Some(match (index, seen.pages.get(index)?.span) {
                (index, Span::Day(_)) if index == seen.newest(today) => Chosen::Newest,
                (_, Span::Whole { .. }) => Chosen::All,
                (_, Span::Day(day)) => Chosen::Day(day),
            })
        });
        drop(seen);
        let Some(next) = next else {
            return false;
        };
        self.chosen = next;
        self.start_anew();
        true
    }

    fn copy(&mut self) -> Vec<Effect> {
        let written = self.text_to_save().map(|(_, text)| text);
        let is_text = written.is_some();
        let Some(text) = written.or_else(|| self.text(Format::Markdown)) else {
            self.notice = Some(NOT_HERE.into());
            return Vec::new();
        };
        let days = self.with_page(|_, page| days_of(page, " to "));
        let client = match self.detail {
            Detail::All => "",
            Detail::ForClient => ", for a client",
        };
        let what = if is_text { "the text for " } else { "" };
        let mut said = format!(
            "Copied {what}{} as Markdown{client}.",
            days.unwrap_or_default()
        );
        if self.list.is_filtered() && !is_text {
            said += " The filter doesn't count for it.";
        }
        self.notice = Some(said);
        vec![Effect::Copy(text)]
    }

    /// Why `Enter` did nothing.
    fn why_closed(&self) -> Option<String> {
        let row = self.at_cursor()?;
        row.link?;
        let name = row.story.map(|key| key.0);
        let name = name.or_else(|| Some(row.pr?.to_string()))?;
        Some(format!(
            "{name} isn't on the board. Press {{browser}} for its page."
        ))
    }

    /// Keeps the pages for as long as the report stays the same.
    fn take(&self, report: Option<(&Report, Timestamp)>, zone: &TimeZone) {
        let mut seen = self.seen.borrow_mut();
        let Some((report, asked)) = report else {
            *seen = None;
            return;
        };
        let version = self.hours.version;
        let is_old =
            |seen: &Seen| seen.asked != asked || seen.hours != version || seen.report != *report;
        if seen.as_ref().is_none_or(is_old) {
            let made = zone.to_datetime(asked).date();
            let whole = self.hours.add_to(report, asked, zone);
            *seen = Some(Seen {
                report: report.clone(),
                asked,
                hours: version,
                pages: whole.pages(zone, made),
                zone: zone.clone(),
            });
        }
    }

    /// What stands above the list: the days, and what to know about all of it.
    fn head(
        &self,
        (seen, page): (&Seen, &Page),
        at: &Subject,
        view: &View,
        columns: usize,
    ) -> Vec<Line<'static>> {
        let theme = view.theme;
        let (name, days) = self.name(seen, page);
        let mut parts = vec![days];
        let minutes = page.minutes();
        parts.extend((minutes > 0).then(|| format!("{} of work", work_time(minutes))));
        let right = when(view.looks, at, view);
        let room = columns.saturating_sub(width(&name) + width(&right) + 4);
        let left = fit(&parts.join("   "), room);
        let gap = room.saturating_sub(width(&left)) + 2;
        let mut lines = vec![Line::from(vec![
            Words::styled(name, theme.title()),
            Words::raw("  "),
            Words::raw(left),
            Words::raw(" ".repeat(gap)),
            Words::styled(right, theme.dim()),
        ])];
        let mut say = |text: &str, style| {
            let rows = wrap(text, columns).into_iter();
            lines.extend(rows.map(|row| Line::styled(row, style)));
        };
        if self.detail == Detail::ForClient {
            say(FOR_CLIENT, theme.here());
        }
        if let Some((text, style)) = view.looks.state(at, view.now, theme) {
            say(&text, style);
        }
        if !page.gaps(self.detail).is_empty() {
            say(&format!("{LOOK} {HAS_GAPS}"), theme.warning());
        }
        for note in self.notes_on_text() {
            say(&note, theme.dim());
        }
        lines.push(Line::default());
        lines
    }

    fn name(&self, seen: &Seen, page: &Page) -> (String, String) {
        let long = |day: Date| day.strftime("%a %-d %B %Y").to_string();
        match page.span {
            Span::Whole { first, last } => {
                let count = seen.pages.len() - 1;
                let same_year = first.year() == last.year();
                let first = first.strftime(if same_year { "%-d %B" } else { "%-d %B %Y" });
                let last = last.strftime("%-d %B %Y");
                (format!("All {count} days"), format!("{first} to {last}"))
            }
            Span::Day(day) => {
                let name = day_name(day, self.today.get());
                // The name of an older day is its date, without the year.
                let is_word = !name.contains(' ');
                let year = || day.year().to_string();
                (name, if is_word { long(day) } else { year() })
            }
        }
    }
}

impl Screen for ReportScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        self.today.set(view.time_zone.to_datetime(view.now).date());
        let Some(of) = &self.of else {
            return;
        };
        let at = Subject::Report(of.clone());
        let read = view.looks.read_at(&at);
        self.take(view.looks.report(&at).zip(read), view.time_zone);
        let columns = usize::from(area.width);
        let head = self.with_page(|seen, page| self.head((seen, page), &at, view, columns));
        let Some(head) = head else {
            let failed = view.looks.has_failed(std::slice::from_ref(&at));
            let state = view.looks.state(&at, view.now, view.theme);
            let is_coming = view.looks.awaited() == Some(&at);
            let text = if is_coming { COMING } else { NOT_HERE };
            let (text, style) = state
                .filter(|_| failed)
                .unwrap_or((text.into(), view.theme.dim()));
            let rows = wrap(&text, columns).into_iter();
            let lines: Vec<Line> = rows.map(|row| Line::styled(row, style)).collect();
            frame.render_widget(Paragraph::new(lines), area);
            return;
        };
        let height = u16::try_from(head.len()).unwrap_or(u16::MAX);
        // The list keeps some room, however long a reason is.
        let height = height.min(area.height / 2);
        let [top, area] =
            Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
        frame.render_widget(Paragraph::new(head), top);
        if self.shows_text() {
            return self.draw_text(frame, area, (view.hits, view.theme));
        }
        let nothing = self.with_page(|_, page| page.nothing(self.detail));
        let table = Table {
            list: &self.list,
            groups: &self.groups(columns).unwrap_or_default(),
            columns: &COLUMNS,
            empty: nothing,
            // Here a reason or a long title has its only place.
            wraps: true,
        };
        table.draw(frame, area, view, |row| row.cells(view.theme));
    }

    fn name_of_back(&self) -> Option<&'static str> {
        if self.shows_text() {
            return Some("Back to the list");
        }
        self.list.name_of_back()
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        match cmd {
            Cmd::MoveLeft => {
                let today = self.today.get();
                if !self.go(|seen, index| seen.earlier(index, today)) {
                    self.notice = Some("This is the first day.".into());
                }
            }
            Cmd::MoveRight => {
                if !self.go(Seen::later) {
                    self.notice = Some("There is nothing later.".into());
                }
            }
            Cmd::OnlyNew => {
                let today = self.today.get();
                let has_turned = self.go(|seen, index| {
                    let other = if index == 0 { seen.newest(today) } else { 0 };
                    seen.has_several_days().then_some(other)
                });
                if !has_turned {
                    self.notice = Some("This is the only day.".into());
                }
            }
            Cmd::Copy => return self.copy(),
            _ if self.shows_text() => {
                if !self.on_cmd_in_text(cmd) {
                    self.notice = notice(cmd, false);
                }
            }
            _ if self.list.on_cmd(cmd) => {}
            Cmd::Open => {
                let why = self.why_closed();
                self.notice = why.or_else(|| notice(cmd, self.list.is_filtered()));
            }
            _ => self.notice = notice(cmd, self.list.is_filtered()),
        }
        Vec::new()
    }

    fn plan(&self, _: Cmd, _: &Snapshot) -> Option<Action> {
        None
    }

    fn has_match(&self, _: &Snapshot) -> bool {
        self.update();
        !self.shows_text() && self.list.has_match()
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        self.update();
        let days = self.with_page(|seen, _| {
            let index = seen.index(self.chosen, self.today.get());
            let earlier = seen.earlier(index, self.today.get()).map(|_| Cmd::MoveLeft);
            // From the newest day, the key for all days says it better.
            let later = seen.later(index).filter(|later| *later > 0);
            let later = later.map(|_| Cmd::MoveRight);
            let all = seen.has_several_days().then_some(Cmd::OnlyNew);
            let days = [earlier, later, all].into_iter().flatten();
            days.chain([Cmd::Copy]).collect::<Vec<_>>()
        });
        let link = self.link().map(|_| Cmd::Browser);
        let again = self.of.as_ref().map(|_| Cmd::Reload);
        let days = days.into_iter().flatten();
        let list = (!self.shows_text()).then(|| self.list.hints());
        let text = self.shows_text().then_some([Cmd::Back, Cmd::Edit]);
        let text = text.into_iter().flatten();
        text.chain(days)
            .chain(list.into_iter().flatten())
            .chain(link)
            .chain(again)
            .collect()
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        let Spot::Done(id) = spot else {
            return false;
        };
        if self.shows_text() {
            return self.select_in_text(id);
        }
        self.list.go_to(id)
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        if self.shows_text() {
            self.wheel_in_text(lines);
        } else {
            self.list.turn_wheel(lines);
        }
    }

    /// It is for the list, so that comes back.
    fn set_filter(&mut self, filter: &str) {
        self.texts.show_list();
        self.list.set_filter(filter);
    }

    /// Its story, or else its pull request, if the board has it.
    fn current(&self, snapshot: &Snapshot) -> Option<ItemRef> {
        let row = self.at_cursor()?;
        let mut stories = snapshot.stories.iter();
        let story = row
            .story
            .filter(|key| stories.any(|story| story.key == *key));
        let mut prs = snapshot.prs.iter();
        let pr = row.pr.filter(|id| prs.any(|pr| pr.id == *id));
        story.map(ItemRef::Story).or(pr.map(ItemRef::Pr))
    }

    fn looks_at(&self, _: &Snapshot) -> Vec<Subject> {
        self.of.clone().map(Subject::Report).into_iter().collect()
    }

    fn report(&self) -> Option<&ReportScreen> {
        Some(self)
    }

    fn report_mut(&mut self) -> Option<&mut ReportScreen> {
        Some(self)
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        match cmd {
            Cmd::Edit if self.shows_text() => return Some("Edit the text"),
            Cmd::Copy if self.shows_text() => return Some("Copy the text"),
            Cmd::Reload if self.shows_text() => return Some("Write it anew"),
            _ => {}
        }
        let is_all = self.with_page(|_, page| matches!(page.span, Span::Whole { .. }));
        let is_all = is_all.unwrap_or(false);
        Some(match cmd {
            Cmd::MoveLeft if is_all => "To the newest day",
            Cmd::MoveLeft => "Earlier day",
            // Behind the newest day come all of them.
            Cmd::MoveRight if self.is_newest() => "On to all days",
            Cmd::MoveRight => "Later day",
            Cmd::OnlyNew if is_all => "Only one day",
            Cmd::OnlyNew => "All days",
            Cmd::Copy => "Copy the page",
            Cmd::Reload => "Read it again",
            Cmd::LogTime => "Enter hours",
            _ => return None,
        })
    }

    fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        let is_here = self.name_of_file().is_some();
        Some(match cmd {
            Cmd::Report(_) | Cmd::Copy => "the report isn't here yet",
            Cmd::MoveLeft | Cmd::MoveRight | Cmd::OnlyNew if !is_here => {
                "the report isn't here yet"
            }
            Cmd::MoveLeft => "this is the first day",
            Cmd::MoveRight => "there is nothing later",
            Cmd::OnlyNew => "this is the only day",
            Cmd::Browser => "this row has no page",
            _ => return None,
        })
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}

/// When it was read, or that it comes anew.
pub(super) fn when(looks: &Looks, at: &Subject, view: &View) -> String {
    if looks.awaited() == Some(at) {
        return "reading it again...".into();
    }
    let read = looks.read_at(at);
    read.map_or(String::new(), |read| match age(view.now, read).as_str() {
        "now" => "read just now".into(),
        age => format!("read {age} ago"),
    })
}

/// The days of a page as a file would name them.
fn days_of(page: &Page, between: &str) -> String {
    match page.span {
        Span::Whole { first, last } => format!("{first}{between}{last}"),
        Span::Day(day) => day.to_string(),
    }
}
