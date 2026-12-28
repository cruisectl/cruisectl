//! The questions of the setup on the whole screen, one at a time below its steps.
//!
//! It has the terminal only from the first question until [`Talk::leave`]. A token that
//! is typed here goes to the setup and nowhere else, and the screen shows how long it is.

mod frame;
mod hidden;
mod progress;
mod question;
mod room;
mod said;

use std::cell::Cell;
use std::io;
use std::mem::take;
use std::pin::Pin;
use std::time::Duration;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::Frame;
use ratatui::layout::Position;
use tokio::runtime::Runtime;
use tokio::time::timeout;
use zeroize::Zeroizing;

use super::hits::{Hits, Pane, Target};
use super::screens::prompt::input::Input;
use super::text::clean;
use super::theme::Theme;
use crate::config::setup::{
    AboutQuestion, LeftTalk, SetupError, SetupStep, StepEnd, Talk, TickOption, Ticked, Ticks, Wait,
};
use crate::secrets::Secret;
use frame::{GuideBelow, GuideView};
use hidden::HiddenField;
use progress::SetupProgress;
use question::{GuideAnswer, GuideQuestion, GuideThen, OneOf, SKIP, Several};
use said::GuideSayings;

/// How often to look for keys while something else goes on.
const LOOK: Duration = Duration::from_millis(50);
/// Nothing on the screen changes by itself while a question waits.
const LONG: Duration = Duration::from_secs(60);
/// How many rows the wheel scrolls at once.
const WHEEL: usize = 3;

/// The terminal, as long as the questions have it.
pub trait GuideWindow {
    fn theme(&self) -> Theme;

    /// `draw` returns where the hidden cursor belongs, for screen readers.
    fn draw(&mut self, draw: &mut dyn FnMut(&mut Frame) -> Option<Position>) -> io::Result<()>;

    /// What the user did, or `None` if nothing came within the limit.
    fn next(&mut self, limit: Duration) -> io::Result<Option<Event>>;
}

type Window<'a> = Box<dyn GuideWindow + 'a>;

pub struct Guide<'a> {
    open: Box<dyn FnMut() -> io::Result<Window<'a>> + 'a>,
    window: Option<Window<'a>>,
    progress: SetupProgress,
    said: GuideSayings,
    /// What helps with the next question.
    about: AboutQuestion,
    /// What the last frame showed.
    hits: Hits,
    page: Cell<usize>,
}

impl<'a> Guide<'a> {
    /// `open` takes the terminal, and dropping the window gives it back.
    pub fn new(open: impl FnMut() -> io::Result<Window<'a>> + 'a) -> Self {
        Self {
            open: Box::new(open),
            window: None,
            progress: SetupProgress::default(),
            said: GuideSayings::new(),
            about: AboutQuestion::default(),
            hits: Hits::default(),
            page: Cell::default(),
        }
    }

    fn draw(&mut self, below: GuideBelow) -> io::Result<()> {
        let window = match &mut self.window {
            Some(window) => window,
            closed => closed.insert((self.open)()?),
        };
        let view = GuideView {
            progress: &self.progress,
            said: &self.said,
            below,
            theme: window.theme(),
            hits: &self.hits,
            page: &self.page,
        };
        window.draw(&mut |frame| view.draw(frame))
    }

    fn next(&mut self, limit: Duration) -> io::Result<Option<Event>> {
        self.window
            .as_mut()
            .map_or(Ok(None), |window| window.next(limit))
    }

    /// Asks until the user goes on, and returns the question with the answer in it.
    fn answer(&mut self, text: &str, answer: GuideAnswer) -> Result<GuideAnswer, SetupError> {
        let about = take(&mut self.about);
        let mut question = GuideQuestion {
            text: about.question.unwrap_or_else(|| text.into()),
            meaning: about.meaning,
            can_be_empty: about.can_be_empty,
            skip: about.skip.unwrap_or(SKIP),
            answer,
            first: Cell::new(0),
        };
        let then = loop {
            self.draw(GuideBelow::Question(&question))?;
            let Some(event) = self.next(LONG)? else {
                continue;
            };
            match self.on_event(event, Some(&mut question))? {
                GuideThen::Stay => {}
                then => break then,
            }
        };
        self.said.on_answer();
        // The keyring and the disk can take a moment, and nobody can answer meanwhile.
        self.draw(GuideBelow::Busy)?;
        match then {
            GuideThen::Skip => Err(SetupError::Skipped),
            GuideThen::Stay | GuideThen::GoOn => Ok(question.answer),
        }
    }

    /// `question` is what the keys are for, if there is one. The error is that the user
    /// wants to stop.
    fn on_event(
        &mut self,
        event: Event,
        question: Option<&mut GuideQuestion>,
    ) -> Result<GuideThen, SetupError> {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => self.on_key(key, question),
            Event::Mouse(event) => self.on_mouse(event, question),
            Event::Paste(text) => {
                // It can be the token.
                let text = Zeroizing::new(text);
                if let Some(question) = question {
                    question.on_paste(&text);
                }
                Ok(GuideThen::Stay)
            }
            _ => Ok(GuideThen::Stay),
        }
    }

    fn on_key(
        &mut self,
        key: KeyEvent,
        question: Option<&mut GuideQuestion>,
    ) -> Result<GuideThen, SetupError> {
        let is_ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c' | 'C') if is_ctrl => return Err(SetupError::Cancelled),
            KeyCode::PageDown => self.said.scroll(self.page.get()),
            KeyCode::PageUp => self.said.scroll_back(self.page.get()),
            code => {
                return Ok(match question {
                    Some(question) => question.on_key(key),
                    None if code == KeyCode::Esc => GuideThen::Skip,
                    None => GuideThen::Stay,
                });
            }
        }
        Ok(GuideThen::Stay)
    }

    fn on_mouse(
        &mut self,
        event: MouseEvent,
        question: Option<&mut GuideQuestion>,
    ) -> Result<GuideThen, SetupError> {
        let place = Position::new(event.column, event.row);
        let is_down = event.kind == MouseEventKind::ScrollDown;
        if is_down || event.kind == MouseEventKind::ScrollUp {
            if self.hits.pane_at(place) == Some(Pane::Text) {
                // Else a row could go by unseen.
                let rows = WHEEL.min(self.page.get());
                if is_down {
                    self.said.scroll(rows);
                } else {
                    self.said.scroll_back(rows);
                }
                return Ok(GuideThen::Stay);
            }
            let code = if is_down { KeyCode::Down } else { KeyCode::Up };
            return self.on_key(code.into(), question);
        }
        if event.kind != MouseEventKind::Down(MouseButton::Left) {
            return Ok(GuideThen::Stay);
        }
        let Some(hit) = self.hits.at(place) else {
            return Ok(GuideThen::Stay);
        };
        match (hit.target, question) {
            (Target::Key(key), question) => return self.on_key(key, question),
            (Target::Choice(id), Some(question)) => return Ok(question.on_choice(&id)),
            (Target::Input { text, limit }, Some(question)) => {
                question.on_point(&text, limit, usize::from(place.x - hit.area.x));
            }
            _ => {}
        }
        Ok(GuideThen::Stay)
    }
}

impl Talk for Guide<'_> {
    fn has_screen(&self) -> bool {
        true
    }

    fn plan(&mut self, title: &'static str, steps: &[SetupStep]) {
        self.progress = SetupProgress::new(title, steps);
    }

    fn begin(&mut self, step: SetupStep) {
        self.progress.begin(step);
    }

    fn end(&mut self, step: SetupStep, end: StepEnd) {
        if end == StepEnd::skipped() {
            // What was said for its questions would confuse at the next ones.
            self.said.on_try();
        }
        self.progress.end(step, end);
    }

    fn explain(&mut self, about: AboutQuestion) {
        self.about = about;
    }

    fn leave(&mut self) -> LeftTalk {
        let mut is_stopped = false;
        // While something is saved nobody looks for keys. If the terminal is gone, there
        // are none.
        while let Ok(Some(event)) = self.next(Duration::ZERO) {
            is_stopped |= self.on_event(event, None).is_err();
        }
        self.window = None;
        LeftTalk {
            unseen: self.said.take_unseen(),
            is_stopped,
        }
    }

    fn say(&mut self, text: &str) -> io::Result<()> {
        self.said.say(text);
        Ok(())
    }

    fn ask(&mut self, question: &str, before: Option<&str>) -> Result<String, SetupError> {
        let mut input = Input::default();
        // Every other text gets in through its own keys, which clean it.
        // What was typed last is newer than the answer of the last try.
        let typed = Some(&*self.about.typed).filter(|typed| !typed.is_empty());
        input.set(clean(typed.or(before).unwrap_or_default()));
        match self.answer(question, GuideAnswer::Line(input))? {
            GuideAnswer::Line(input) => Ok(input.text().trim().into()),
            _ => Err(SetupError::Cancelled),
        }
    }

    fn secret(&mut self, question: &str) -> Result<Option<Secret>, SetupError> {
        match self.answer(question, GuideAnswer::Hidden(HiddenField::new()))? {
            GuideAnswer::Hidden(field) => Ok(field.secret()),
            _ => Err(SetupError::Cancelled),
        }
    }

    fn agree(&mut self, question: &str) -> Result<bool, SetupError> {
        match self.answer(question, GuideAnswer::One(OneOf::yes_or_no()))? {
            GuideAnswer::One(one) => Ok(one.is_yes()),
            _ => Err(SetupError::Cancelled),
        }
    }

    fn choose(&mut self, what: &str, options: &[String]) -> Result<usize, SetupError> {
        let question = format!("Choose {what}");
        let mut one = OneOf::new(options);
        one.at = self.about.first.min(options.len().saturating_sub(1));
        match self.answer(&question, GuideAnswer::One(one))? {
            GuideAnswer::One(one) => Ok(one.at),
            _ => Err(SetupError::Cancelled),
        }
    }

    fn tick(
        &mut self,
        question: &str,
        options: &[String],
        are_ticked: bool,
    ) -> Result<Vec<usize>, SetupError> {
        let option = |text: &String| TickOption {
            text: text.clone(),
            note: String::new(),
            is_ticked: are_ticked,
        };
        let options: Vec<_> = options.iter().map(option).collect();
        let ticks = Ticks {
            question,
            options: &options,
            noun: "",
            other: "",
            typed: "",
        };
        Ok(self.tick_or_name(&ticks)?.places)
    }

    fn tick_or_name(&mut self, ticks: &Ticks) -> Result<Ticked, SetupError> {
        let several = GuideAnswer::Several(Several::new(ticks));
        match self.answer(ticks.question, several)? {
            GuideAnswer::Several(several) => Ok(Ticked {
                places: several.ticked(),
                named: several.named(),
            }),
            _ => Err(SetupError::Cancelled),
        }
    }

    fn run(
        &mut self,
        runtime: &Runtime,
        wait: Wait,
        mut work: Pin<&mut dyn Future<Output = ()>>,
    ) -> Result<(), SetupError> {
        // The others only prepare the next question, or look at one repo after the other.
        if matches!(wait, Wait::JiraLogin | Wait::JiraBoards | Wait::GitHubLogin) {
            self.said.on_try();
        }
        loop {
            self.draw(GuideBelow::Waiting(wait))?;
            let step = async { timeout(LOOK, work.as_mut()).await };
            if runtime.block_on(step).is_ok() {
                return Ok(());
            }
            while let Some(event) = self.next(Duration::ZERO)? {
                if self.on_event(event, None)? == GuideThen::Skip {
                    return Err(SetupError::Skipped);
                }
            }
        }
    }
}
