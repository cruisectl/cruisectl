//! How well agents get on with stories by themselves: in all repos or in one, in a month or
//! in all the time.
//!
//! The engine counts. What nobody knows is shown as unknown here, never as zero.

mod rows;

use std::cell::RefCell;
use std::ops::Range;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::list::ListState;
use super::report::when;
use super::table::{Column, Group, Table};
use super::words::notice;
use super::{Screen, View};
use crate::domain::numbers::{Figures, Filter, NumbersPage, Ran};
use crate::domain::{Action, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{NumberRow, Pane, Spot};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, width, wrap};
use rows::Row;

const COLUMNS: [Column; 3] = [Column::Left, Column::Left, Column::Title];
const NONE_IN_DEMO: &str = "The demo has no numbers about agents.";
const NOTHING: &str = "There are no numbers yet. They begin with the first story that an agent \
    builds by itself.";
const ALL_THE_TIME: &str = "All the time";

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(NumbersScreen {
        list: ListState::new(),
        notice: None,
        repo: None,
        ran: None,
        month: None,
        seen: RefCell::default(),
    })
}

struct NumbersScreen {
    list: ListState<NumberRow>,
    notice: Option<String>,
    /// `None` for all of them, as for the other two.
    repo: Option<String>,
    ran: Option<Ran>,
    month: Option<Month>,
    /// From the last frame, since commands come without it.
    seen: RefCell<Seen>,
}

#[derive(Default)]
struct Seen {
    /// `None` as long as nobody has read what the screen is about.
    page: Option<NumbersPage>,
    /// The first and the newest month that can have numbers, by their first days. They stay
    /// while the next page is read.
    months: Option<(Date, Date)>,
    zone: Option<TimeZone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Month {
    first: Date,
    period: Range<Timestamp>,
}

impl Month {
    /// `None` at the end of all time.
    fn new(first: Date, zone: &TimeZone) -> Option<Self> {
        let start = |day: Date| zone.to_timestamp(day.at(0, 0, 0, 0)).ok();
        let next = first.checked_add(1.month()).ok()?;
        Some(Self {
            first,
            period: start(first)?..start(next)?,
        })
    }
}

/// How the months lie around the one that is open.
struct Way {
    earlier: Option<Date>,
    later: Later,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Later {
    Month(Date),
    /// Behind the newest month come all of them.
    All,
    Nothing,
}

impl NumbersScreen {
    fn at(&self) -> Subject {
        Subject::Numbers(Filter {
            repo: self.repo.clone(),
            period: self.month.as_ref().map(|month| month.period.clone()),
        })
    }

    fn take(&self, view: &View) {
        let page = view.looks.numbers(&self.at());
        let mut seen = self.seen.borrow_mut();
        if seen.page.as_ref() != page {
            seen.page = page.cloned();
        }
        let first_of = |at: Timestamp| view.time_zone.to_datetime(at).date().first_of_month();
        if let Some(page) = page {
            let newest = first_of(view.now);
            let first = page.first.map(first_of);
            seen.months = first.map(|first| (first, newest));
        }
        seen.zone = Some(view.time_zone.clone());
    }

    /// `None` as long as nobody knows a time.
    fn way(&self) -> Option<Way> {
        let (first, newest) = self.seen.borrow().months?;
        let Some(month) = &self.month else {
            return Some(Way {
                earlier: Some(newest),
                later: Later::Nothing,
            });
        };
        let earlier = month.first.checked_sub(1.month()).ok();
        let later = month.first.checked_add(1.month()).ok();
        Some(Way {
            earlier: earlier.filter(|earlier| *earlier >= first),
            later: match later {
                Some(later) if later <= newest => Later::Month(later),
                _ => Later::All,
            },
        })
    }

    fn turn_to(&mut self, month: Option<Date>) {
        let zone = self.seen.borrow().zone.clone();
        let month = month.zip(zone);
        self.month = month.and_then(|(first, zone)| Month::new(first, &zone));
        self.start_anew();
    }

    /// Other numbers have other rows, so the cursor starts at the top. The filter stays.
    fn start_anew(&mut self) {
        let filter = self.list.filter().to_owned();
        self.list = ListState::new();
        self.list.set_filter(&filter);
    }

    /// Those of the page that the user has chosen.
    fn groups(&self) -> Vec<Group<Row>> {
        let seen = self.seen.borrow();
        let page = seen.page.as_ref().filter(|page| page.works > 0);
        page.map_or_else(Vec::new, |page| self.groups_of(page, &seen))
    }

    fn groups_of(&self, page: &NumbersPage, seen: &Seen) -> Vec<Group<Row>> {
        let newest = seen.months.map(|(_, newest)| newest);
        let month = self.month.as_ref().map(|month| rows::InMonth {
            is_over: newest.is_some_and(|newest| month.first < newest),
        });
        let nothing = Figures::default();
        let Some(ran) = &self.ran else {
            let mut groups = rows::figures(&page.numbers.all, month);
            groups.extend(rows::agents(&page.numbers.by_agent));
            groups.extend(rows::repos(&page.by_repo));
            return groups;
        };
        let mut agents = page.numbers.by_agent.iter();
        let figures = agents.find(|(other, _)| other == ran);
        rows::figures(figures.map_or(&nothing, |(_, figures)| figures), month)
    }

    fn update(&self) {
        let groups = self.groups();
        self.list.update(groups.iter().flat_map(|x| &x.entries));
    }

    fn current(&self) -> Option<NumberRow> {
        self.update();
        self.list.current()
    }

    /// Shows only what the row is about. `false` if it is a figure or a reason.
    fn open(&mut self) -> bool {
        match self.current() {
            Some(NumberRow::Agent(ran)) => self.ran = Some(ran),
            Some(NumberRow::Repo(repo)) => self.repo = Some(repo),
            _ => return false,
        }
        // Nearly nothing there would match the filter that led to this row.
        self.list = ListState::new();
        true
    }

    /// `false` if the page is about all of them already.
    fn close(&mut self) -> bool {
        let was_open = self.ran.take().is_some() || self.repo.take().is_some();
        if was_open {
            self.start_anew();
        }
        was_open
    }

    /// The names stand nowhere else, so they are never cut. When it was read goes first, and
    /// then they get rows of their own.
    fn head(&self, view: &View, columns: usize) -> Vec<Line<'static>> {
        let month = self.month.as_ref();
        let name = month.map_or_else(
            || ALL_THE_TIME.into(),
            |month| month.first.strftime("%B %Y").to_string(),
        );
        let repo = self.repo.as_deref().map(clean);
        let repo = repo.unwrap_or_else(|| "all repos".into());
        let ran = self.ran.as_ref().map(rows::name_of);
        let parts: Vec<String> = [repo].into_iter().chain(ran).collect();
        let whose = parts.join("   ");
        let read = when(view.looks, &self.at(), view);
        let room = columns.saturating_sub(width(&name) + 2);
        let has_place = width(&whose) <= room;
        let has_both = width(&whose) + 2 + width(&read) <= room;
        let left = if has_place { whose.as_str() } else { "" };
        let right = if has_both || !has_place {
            read
        } else {
            String::new()
        };
        let gap = room.saturating_sub(width(left) + width(&right));
        let first = Line::from(vec![
            Span::styled(name, view.theme.title()),
            Span::raw("  "),
            Span::raw(left.to_owned()),
            Span::raw(" ".repeat(gap)),
            Span::styled(right, view.theme.dim()),
        ]);
        let own_rows = if has_place {
            Vec::new()
        } else {
            wrap(&whose, columns)
        };
        [first]
            .into_iter()
            .chain(own_rows.into_iter().map(Line::raw))
            .collect()
    }
}

impl Screen for NumbersScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let columns = usize::from(area.width);
        let theme = view.theme;
        let say = |text: &str, style| -> Vec<Line<'static>> {
            let rows = wrap(text, columns).into_iter();
            rows.map(|row| Line::styled(row, style)).collect()
        };
        self.take(view);
        if view.snapshot.demo && self.seen.borrow().page.is_none() {
            let lines = say(NONE_IN_DEMO, theme.dim());
            return frame.render_widget(Paragraph::new(lines), area);
        }
        let mut head = self.head(view, columns);
        if let Some((text, style)) = view.looks.state(&self.at(), view.now, theme) {
            head.extend(say(&text, style));
        }
        let groups = self.groups();
        if let Some(page) = &self.seen.borrow().page {
            for problem in &page.problems {
                head.extend(say(&format!("{LOOK} {}", clean(problem)), theme.warning()));
            }
            if page.works == 0 && page.problems.is_empty() {
                head.extend(say(NOTHING, theme.dim()));
            }
        }
        head.push(Line::default());
        // The list keeps some room, however much there is to say.
        let height = u16::try_from(head.len()).unwrap_or(u16::MAX);
        let height = if groups.is_empty() {
            area.height
        } else {
            height.min(area.height / 2)
        };
        let parts = [Constraint::Length(height), Constraint::Fill(1)];
        let [top, list] = Layout::vertical(parts).areas(area);
        frame.render_widget(Paragraph::new(head), top);
        let table = Table {
            list: &self.list,
            groups: &groups,
            columns: &COLUMNS,
            empty: Some(""),
            // What a figure means, or all that is to compare, has its only place here.
            wraps: true,
        };
        table.draw(frame, list, view, |row| row.cells(theme));
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = None;
        let way = self.way();
        match (cmd, way) {
            (Cmd::MoveLeft | Cmd::MoveRight | Cmd::OnlyNew, None) => {
                self.notice = Some("No month has numbers yet.".into());
            }
            (Cmd::MoveLeft, Some(Way { earlier, .. })) => match earlier {
                Some(earlier) => self.turn_to(Some(earlier)),
                None => self.notice = Some("This is the first month.".into()),
            },
            (Cmd::MoveRight, Some(Way { later, .. })) => match later {
                Later::Month(later) => self.turn_to(Some(later)),
                Later::All => self.turn_to(None),
                Later::Nothing => self.notice = Some("There is nothing later.".into()),
            },
            (Cmd::OnlyNew, Some(Way { earlier, .. })) => {
                self.turn_to(earlier.filter(|_| self.month.is_none()));
            }
            (Cmd::Open, _) if self.open() => {}
            _ if self.list.on_cmd(cmd) => {}
            (Cmd::Back, _) if self.close() => {}
            _ => self.notice = notice(cmd, self.list.is_filtered()),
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
        let filter = self.list.name_of_back();
        let agent = || self.ran.as_ref().map(|_| "All agents");
        let repo = || self.repo.as_ref().map(|_| "All repos");
        filter.or_else(agent).or_else(repo)
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        let row = self.current();
        let opens = matches!(row, Some(NumberRow::Agent(_) | NumberRow::Repo(_)));
        let open = opens.then_some(Cmd::Open);
        let way = self.way();
        let earlier = way.as_ref().and_then(|way| way.earlier);
        let later = way.map_or(Later::Nothing, |way| way.later);
        // Next to all the time, `d` does the same as one of the others.
        let turns = matches!(later, Later::Month(_));
        let is_open = self.ran.is_some() || self.repo.is_some();
        let list = self.list.hints();
        let closes = is_open && !list.contains(&Cmd::Back);
        let own = [
            open,
            closes.then_some(Cmd::Back),
            earlier.map(|_| Cmd::MoveLeft),
            (later != Later::Nothing).then_some(Cmd::MoveRight),
            turns.then_some(Cmd::OnlyNew),
        ];
        own.into_iter().flatten().chain(list).collect()
    }

    fn set_filter(&mut self, filter: &str) {
        self.list.set_filter(filter);
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        matches!(spot, Spot::Number(row) if self.list.go_to(row))
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        self.list.turn_wheel(lines);
    }

    fn looks_at(&self, snapshot: &Snapshot) -> Vec<Subject> {
        if snapshot.demo {
            return Vec::new();
        }
        vec![self.at()]
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        let is_all = self.month.is_none();
        let is_newest = || self.way().is_some_and(|way| way.later == Later::All);
        Some(match cmd {
            Cmd::Open => match self.current()? {
                NumberRow::Agent(_) => "Only this agent",
                NumberRow::Repo(_) => "Only this repo",
                NumberRow::Figure(_) | NumberRow::Reason(_) => return None,
            },
            Cmd::MoveLeft | Cmd::OnlyNew if is_all => "This month",
            Cmd::MoveLeft => "Earlier month",
            Cmd::MoveRight if !is_newest() => "Later month",
            Cmd::MoveRight | Cmd::OnlyNew => ALL_THE_TIME,
            _ => return None,
        })
    }

    /// It has a reason against the key for all the time only if no month has numbers.
    fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        let way = self.way();
        let has_months =
            way.is_some_and(|way| way.earlier.is_some() || way.later != Later::Nothing);
        Some(match cmd {
            Cmd::MoveLeft | Cmd::MoveRight | Cmd::OnlyNew if !has_months => {
                "no month has numbers yet"
            }
            Cmd::MoveLeft => "this is the first month",
            Cmd::MoveRight => "there is nothing later",
            _ => return None,
        })
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
