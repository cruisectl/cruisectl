//! The real terminal for the questions of the setup, before there is an app.

use std::collections::VecDeque;
use std::io;
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event};
use crossterm::terminal::size;
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Position;

use super::late::Late;
use super::lifecycle::Session;
use super::{HOLD, POLL, Screen, kind, screen, variable};
use crate::ui::guide::GuideWindow;
use crate::ui::theme::Theme;

/// In less, the lines of text are easier to read.
const LEAST: (u16, u16) = (40, 12);

/// Whether this terminal can show the questions on the whole screen.
pub fn can_ask() -> bool {
    can_show(variable("TERM").as_deref(), size().ok())
}

fn can_show(term: Option<&str>, size: Option<(u16, u16)>) -> bool {
    let is_known = !matches!(term, None | Some("" | "dumb"));
    is_known && size.is_some_and(|(columns, rows)| columns >= LEAST.0 && rows >= LEAST.1)
}

/// Without any time, crossterm doesn't even look.
const LEAST_PAUSE: Duration = Duration::from_millis(1);

/// Takes the terminal until this is dropped. `mouse` is whether it should send clicks.
pub fn for_questions(mouse: bool) -> io::Result<impl GuideWindow> {
    // As for the UI: dropping it would write to a terminal that may be gone.
    let screen = ManuallyDrop::new(screen()?);
    let (session, answers) = Session::start(mouse)?;
    Ok(RealWindow {
        screen,
        _session: session,
        theme: kind::theme(variable, &answers.outer.colors),
        waiting: answers.typed.into_iter().map(Event::Key).collect(),
        late: answers.late,
    })
}

struct RealWindow {
    screen: ManuallyDrop<Screen>,
    _session: Session,
    theme: Theme,
    /// What came already.
    waiting: VecDeque<Event>,
    late: Option<Late>,
}

impl GuideWindow for RealWindow {
    fn theme(&self) -> Theme {
        self.theme
    }

    fn draw(&mut self, draw: &mut dyn FnMut(&mut Frame) -> Option<Position>) -> io::Result<()> {
        let place = self.screen.backend().place();
        self.screen.draw(|frame| place.set(draw(frame)))?;
        Ok(())
    }

    fn next(&mut self, limit: Duration) -> io::Result<Option<Event>> {
        let end = Instant::now() + limit;
        loop {
            if let Some(event) = self.waiting.pop_front() {
                return Ok(Some(event));
            }
            let left = end.saturating_duration_since(Instant::now());
            let pause = match &self.late {
                None => left,
                Some(late) if late.holds_a_key() => left.min(HOLD),
                // It lets go of what it holds only once it is asked.
                Some(_) => left.min(POLL),
            };
            let is_there = event::poll(pause.max(LEAST_PAUSE))?;
            let event = is_there.then(event::read).transpose()?;
            let is_silent = event.is_none();
            self.waiting.extend(match (event, &mut self.late) {
                (event, None) => event.into_iter().collect(),
                (Some(event), Some(late)) => counting(late.take(event, Timestamp::now())),
                (None, Some(late)) => counting(late.on_silence(Timestamp::now())),
            });
            if is_silent && self.waiting.is_empty() && Instant::now() >= end {
                return Ok(None);
            }
        }
    }
}

fn counting(events: Vec<(Event, Timestamp)>) -> Vec<Event> {
    events.into_iter().map(|(event, _)| event).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_can_not_see_the_screen_gets_lines_of_text() {
        let size = Some((80, 24));
        for (term, size, wanted) in [
            (Some("xterm-256color"), size, true),
            (Some("linux"), size, true),
            (Some("xterm"), Some((40, 12)), true),
            (Some("xterm"), Some((39, 24)), false),
            (Some("xterm"), Some((80, 11)), false),
            (Some("xterm"), None, false),
            (Some("dumb"), size, false),
            (Some(""), size, false),
            (None, size, false),
        ] {
            assert_eq!(can_show(term, size), wanted, "{term:?} {size:?}");
        }
    }
}
