//! A person at the questions of the setup: does one thing after the other, and keeps
//! every frame.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use cruisectl::config::setup::{SetupStep, StepEnd, Talk, TickOption, Ticks};
use cruisectl::ui::guide::{Guide, GuideWindow};
use cruisectl::ui::text::width;
use cruisectl::ui::theme::Theme;
use ratatui::backend::TestBackend;
use ratatui::layout::Position;
use ratatui::{Frame, Terminal};

pub const SMALL: (u16, u16) = (80, 24);
pub const ALL_STEPS: [SetupStep; 4] = [
    SetupStep::Jira,
    SetupStep::Board,
    SetupStep::Repos,
    SetupStep::GitHub,
];

#[derive(Clone, Debug)]
pub enum Act {
    Key(KeyEvent),
    Type(&'static str),
    Paste(&'static str),
    /// On the first place that shows this text.
    Click(&'static str),
    Wheel(&'static str, MouseEventKind),
    Resize(u16, u16),
}

pub fn key(code: KeyCode) -> Act {
    Act::Key(code.into())
}

pub fn ctrl(c: char) -> Act {
    Act::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

pub fn released(code: KeyCode) -> Act {
    let kind = KeyEventKind::Release;
    Act::Key(KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind))
}

pub struct Desk {
    terminal: Terminal<TestBackend>,
    theme: Theme,
    acts: VecDeque<Act>,
    typed: VecDeque<char>,
    pub frames: Vec<String>,
    /// Where the hidden cursor was in each of them.
    pub cursors: Vec<Option<Position>>,
    /// Where the terminal has its cursor, which stands where the user types.
    pub typing_at: Position,
    /// How often the terminal was taken, and whether it is taken now.
    pub opened: usize,
    pub is_open: bool,
}

impl Desk {
    pub fn text(&self) -> &str {
        self.frames.last().map_or("", String::as_str)
    }

    /// The column and row of the first place with this text.
    pub fn place_of(&self, text: &str) -> Position {
        let found = self.text().lines().zip(0..).find_map(|(line, y)| {
            let start = line.find(text)?;
            let x = u16::try_from(width(&line[..start])).expect("a column");
            Some(Position::new(x, y))
        });
        found.unwrap_or_else(|| panic!("no {text:?} in:\n{}", self.text()))
    }

    fn mouse(&self, text: &str, kind: MouseEventKind) -> Event {
        let Position { x, y } = self.place_of(text);
        Event::Mouse(MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        })
    }

    fn next(&mut self) -> Option<Event> {
        if let Some(c) = self.typed.pop_front() {
            return Some(Event::Key(KeyCode::Char(c).into()));
        }
        Some(match self.acts.pop_front()? {
            Act::Key(key) => Event::Key(key),
            Act::Type(text) => {
                self.typed = text.chars().collect();
                return self.next();
            }
            Act::Paste(text) => Event::Paste(text.into()),
            Act::Click(text) => self.mouse(text, MouseEventKind::Down(MouseButton::Left)),
            Act::Wheel(text, kind) => self.mouse(text, kind),
            Act::Resize(width, height) => {
                self.terminal.backend_mut().resize(width, height);
                Event::Resize(width, height)
            }
        })
    }
}

struct Window(Rc<RefCell<Desk>>);

impl GuideWindow for Window {
    fn theme(&self) -> Theme {
        self.0.borrow().theme
    }

    fn draw(&mut self, draw: &mut dyn FnMut(&mut Frame) -> Option<Position>) -> io::Result<()> {
        let mut desk = self.0.borrow_mut();
        let mut chosen = None;
        let drawn = desk.terminal.draw(|frame| chosen = draw(frame));
        let buffer = drawn.expect("should draw").buffer.clone();
        let rows = buffer.content().chunks(buffer.area.width.max(1).into());
        let rows = rows.map(|row| {
            let mut covered = 0;
            let cells = row.iter().filter(|cell| {
                let is_covered = covered > 0;
                covered = if is_covered {
                    covered - 1
                } else {
                    width(cell.symbol()).saturating_sub(1)
                };
                !is_covered
            });
            let row: String = cells.map(ratatui::buffer::Cell::symbol).collect();
            row.trim_end().to_string()
        });
        desk.frames.push(rows.collect::<Vec<_>>().join("\n"));
        desk.cursors.push(chosen);
        desk.typing_at = desk.terminal.backend().cursor_position();
        Ok(())
    }

    fn next(&mut self, limit: Duration) -> io::Result<Option<Event>> {
        let mut desk = self.0.borrow_mut();
        let event = desk.next();
        // Whoever only looks whether something is there goes on without it.
        let may_be_none = limit.is_zero();
        assert!(
            event.is_some() || may_be_none,
            "waits for ever:\n{}",
            desk.text()
        );
        Ok(event)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.0.borrow_mut().is_open = false;
    }
}

pub struct Person {
    pub desk: Rc<RefCell<Desk>>,
}

impl Person {
    pub fn new(size: (u16, u16), acts: impl IntoIterator<Item = Act>) -> Self {
        Self::with_theme(size, Theme::new(true), acts)
    }

    pub fn with_theme(
        (columns, rows): (u16, u16),
        theme: Theme,
        acts: impl IntoIterator<Item = Act>,
    ) -> Self {
        let terminal = Terminal::new(TestBackend::new(columns, rows)).expect("a terminal");
        let desk = Desk {
            terminal,
            theme,
            acts: acts.into_iter().collect(),
            typed: VecDeque::new(),
            frames: Vec::new(),
            cursors: Vec::new(),
            typing_at: Position::ORIGIN,
            opened: 0,
            is_open: false,
        };
        Self {
            desk: Rc::new(RefCell::new(desk)),
        }
    }

    /// Goes on with this after everything so far.
    pub fn then(&self, act: Act) {
        self.desk.borrow_mut().acts.push_back(act);
    }

    pub fn guide(&self) -> Guide<'static> {
        let desk = self.desk.clone();
        Guide::new(move || {
            let mut open = desk.borrow_mut();
            open.opened += 1;
            open.is_open = true;
            Ok(Box::new(Window(desk.clone())))
        })
    }

    /// The last frame that shows this.
    pub fn frame_with(&self, text: &str) -> String {
        let desk = self.desk.borrow();
        let found = desk.frames.iter().rfind(|frame| frame.contains(text));
        found
            .unwrap_or_else(|| panic!("never {text:?}:\n{}", desk.text()))
            .clone()
    }

    pub fn was_shown(&self, text: &str) -> bool {
        self.desk
            .borrow()
            .frames
            .iter()
            .any(|frame| frame.contains(text))
    }

    /// Whether nothing is left that the person wanted to do.
    pub fn is_done(&self) -> bool {
        let desk = self.desk.borrow();
        desk.acts.is_empty() && desk.typed.is_empty()
    }
}

pub fn option(text: &str, note: &str, is_ticked: bool) -> TickOption {
    TickOption {
        text: text.into(),
        note: note.into(),
        is_ticked,
    }
}

pub fn repos() -> Vec<TickOption> {
    vec![
        option("~/work/billing-api", "shop/billing-api", true),
        option("~/work/web-shop", "shop/web-shop", true),
        option("~/code/notes", "alex/notes", false),
    ]
}

pub fn ticks(options: &[TickOption]) -> Ticks<'_> {
    Ticks {
        question: "Which repos do you want to add?",
        options,
        noun: "repo",
        other: "Another folder",
        typed: "",
    }
}

/// Jira and the board are done, and the repos are next.
pub fn at_the_repos(guide: &mut Guide) {
    guide.plan("First start", &ALL_STEPS);
    guide.begin(SetupStep::Jira);
    guide.end(SetupStep::Jira, StepEnd::Done("connected as Alex".into()));
    guide.begin(SetupStep::Board);
    guide.end(SetupStep::Board, StepEnd::Done("PAY, Payments".into()));
    guide.begin(SetupStep::Repos);
}
