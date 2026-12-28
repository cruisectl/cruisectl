//! One question of the setup, and what the user has answered so far.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent};

use super::hidden::HiddenField;
use crate::config::setup::{TickOption, Ticks};
use crate::ui::screens::prompt::input::Input;
use crate::ui::text::clean;

/// What a click on the way on names. The answers are named by their numbers.
pub(super) const GO_ON: &str = "go on";
/// What it means to leave most questions.
pub(super) const SKIP: &str = "Skip this step";
/// What it means to leave what belongs to a list.
pub(super) const BACK: &str = "Back to the list";
const YES: usize = 0;
const NO: usize = 1;

/// What follows from a key or a click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GuideThen {
    Stay,
    GoOn,
    Skip,
}

pub(super) struct GuideQuestion {
    pub text: String,
    pub meaning: String,
    pub can_be_empty: bool,
    pub skip: &'static str,
    pub answer: GuideAnswer,
    /// The first answer that is shown. Only the drawing knows how many have room, and it
    /// stays where it is as long as possible: else a second click would hit another one.
    pub first: Cell<usize>,
}

pub(super) enum GuideAnswer {
    Line(Input),
    Hidden(HiddenField),
    One(OneOf),
    Several(Several),
}

pub(super) struct OneOf {
    pub options: Vec<String>,
    pub at: usize,
    is_yes_or_no: bool,
}

pub(super) struct Several {
    pub options: Vec<TickOption>,
    pub noun: &'static str,
    /// The row behind the options. Empty if there is none.
    pub other: &'static str,
    pub field: Input,
    /// Whether the keys go to the field.
    pub is_typing: bool,
    pub at: usize,
}

/// What a key means where nothing is typed: `j` and `k` move, as in every list of cruisectl.
fn in_a_list(key: KeyEvent) -> KeyCode {
    match key.code {
        KeyCode::Char('j') if key.modifiers.is_empty() => KeyCode::Down,
        KeyCode::Char('k') if key.modifiers.is_empty() => KeyCode::Up,
        code => code,
    }
}

impl OneOf {
    pub fn new(options: &[String]) -> Self {
        Self {
            options: options.to_vec(),
            at: 0,
            is_yes_or_no: false,
        }
    }

    pub fn yes_or_no() -> Self {
        Self {
            is_yes_or_no: true,
            ..Self::new(&["Yes".into(), "No".into()])
        }
    }

    pub fn is_yes(&self) -> bool {
        self.at == YES
    }

    fn on_key(&mut self, key: KeyEvent) -> GuideThen {
        match in_a_list(key) {
            KeyCode::Up => self.at = self.at.saturating_sub(1),
            KeyCode::Down => self.at = (self.at + 1).min(self.options.len().saturating_sub(1)),
            KeyCode::Char('y' | 'Y') if self.is_yes_or_no => self.at = YES,
            KeyCode::Char('n' | 'N') if self.is_yes_or_no => self.at = NO,
            KeyCode::Enter => return GuideThen::GoOn,
            KeyCode::Esc => return GuideThen::Skip,
            _ => {}
        }
        GuideThen::Stay
    }
}

impl Several {
    pub fn new(ticks: &Ticks) -> Self {
        let mut field = Input::default();
        field.set(clean(ticks.typed));
        let is_typing = !ticks.typed.is_empty();
        Self {
            options: ticks.options.to_vec(),
            noun: ticks.noun,
            other: ticks.other,
            field,
            is_typing,
            at: if is_typing { ticks.options.len() } else { 0 },
        }
    }

    pub fn rows(&self) -> usize {
        self.options.len() + usize::from(!self.other.is_empty())
    }

    pub fn is_at_other(&self) -> bool {
        self.at >= self.options.len() && !self.other.is_empty()
    }

    pub fn ticked(&self) -> Vec<usize> {
        let all = self.options.iter().enumerate();
        let ticked = all.filter(|(_, option)| option.is_ticked);
        ticked.map(|(at, _)| at).collect()
    }

    /// What was typed for another one. It counts wherever the cursor is by now.
    pub fn named(&self) -> Option<String> {
        let typed = self.field.text().trim();
        (!typed.is_empty()).then(|| typed.into())
    }

    fn on_key(&mut self, key: KeyEvent) -> GuideThen {
        if self.is_typing {
            match key.code {
                KeyCode::Esc => {
                    self.field.set(String::new());
                    self.is_typing = false;
                }
                KeyCode::Up => {
                    self.is_typing = false;
                    self.at = self.at.saturating_sub(1);
                }
                KeyCode::Enter if self.named().is_none() => self.is_typing = false,
                KeyCode::Enter => return GuideThen::GoOn,
                _ => self.field.on_key(key),
            }
            return GuideThen::Stay;
        }
        match in_a_list(key) {
            KeyCode::Up => self.at = self.at.saturating_sub(1),
            KeyCode::Down => self.at = (self.at + 1).min(self.rows().saturating_sub(1)),
            KeyCode::Enter | KeyCode::Char(' ') if self.is_at_other() => self.is_typing = true,
            KeyCode::Char(' ') => self.tick(),
            KeyCode::Enter => return GuideThen::GoOn,
            KeyCode::Esc => return GuideThen::Skip,
            _ => {}
        }
        GuideThen::Stay
    }

    fn tick(&mut self) {
        if let Some(option) = self.options.get_mut(self.at) {
            option.is_ticked = !option.is_ticked;
        }
    }

    fn on_row(&mut self, at: usize) {
        self.at = at;
        self.is_typing = self.is_at_other();
        self.tick();
    }
}

impl GuideQuestion {
    pub fn on_key(&mut self, key: KeyEvent) -> GuideThen {
        match &mut self.answer {
            GuideAnswer::One(one) => return one.on_key(key),
            GuideAnswer::Several(several) => return several.on_key(key),
            _ if key.code == KeyCode::Enter => return GuideThen::GoOn,
            _ if key.code == KeyCode::Esc => return GuideThen::Skip,
            GuideAnswer::Line(input) => input.on_key(key),
            GuideAnswer::Hidden(field) => field.on_key(key),
        }
        GuideThen::Stay
    }

    /// `id` names the way on or an answer.
    pub fn on_choice(&mut self, id: &str) -> GuideThen {
        if id == GO_ON {
            return GuideThen::GoOn;
        }
        let Ok(at) = id.parse() else {
            return GuideThen::Stay;
        };
        match &mut self.answer {
            GuideAnswer::One(one) => one.at = at,
            GuideAnswer::Several(several) => several.on_row(at),
            GuideAnswer::Line(_) | GuideAnswer::Hidden(_) => {}
        }
        GuideThen::Stay
    }

    pub fn on_paste(&mut self, text: &str) {
        match &mut self.answer {
            GuideAnswer::Hidden(field) => field.on_paste(text),
            answer => {
                if let Some(input) = answer.input() {
                    input.insert(text);
                }
            }
        }
    }

    /// A click into the text of a field.
    pub fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        if let Some(input) = self.answer.input() {
            input.point(text, limit, column);
        }
    }
}

impl GuideAnswer {
    /// The field that has the keys, if others may see what is in it.
    fn input(&mut self) -> Option<&mut Input> {
        match self {
            Self::Line(input) => Some(input),
            Self::Several(several) if several.is_typing => Some(&mut several.field),
            _ => None,
        }
    }
}
