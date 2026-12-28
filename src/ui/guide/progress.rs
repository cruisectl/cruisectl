//! The steps of the setup, and what came out of those that are over.

use ratatui::text::{Line, Span};

use crate::config::setup::{SetupStep, StepEnd};
use crate::ui::signs;
use crate::ui::text::{clean, fit, pad, width};
use crate::ui::theme::{Theme, Tone};

/// Between the name of a step and what is said about it.
const GAP: usize = 3;
/// The sign with the spaces around it.
const BEFORE: usize = 5;

enum State {
    Later,
    Open,
    Over(StepEnd),
}

#[derive(Default)]
pub(super) struct Progress {
    pub title: &'static str,
    steps: Vec<(SetupStep, State)>,
}

impl Progress {
    pub fn new(title: &'static str, steps: &[SetupStep]) -> Self {
        let steps = steps.iter().map(|step| (*step, State::Later)).collect();
        Self { title, steps }
    }

    pub fn begin(&mut self, step: SetupStep) {
        self.set(step, State::Open);
    }

    pub fn end(&mut self, step: SetupStep, end: StepEnd) {
        self.set(step, State::Over(end));
    }

    fn set(&mut self, step: SetupStep, state: State) {
        if let Some((_, old)) = self.steps.iter_mut().find(|(other, _)| *other == step) {
            *old = state;
        }
    }

    pub fn count(&self) -> usize {
        self.steps.len()
    }

    /// Such as "step 3 of 6". Empty before the first one.
    pub fn place(&self) -> String {
        let open = |(_, state): &(SetupStep, State)| matches!(state, State::Open);
        match self.steps.iter().position(open) {
            Some(at) => format!("step {} of {}", at + 1, self.count()),
            None => String::new(),
        }
    }

    fn done(&self) -> usize {
        let is_done =
            |(_, state): &&(SetupStep, State)| matches!(state, State::Over(StepEnd::Done(_)));
        self.steps.iter().filter(is_done).count()
    }

    pub fn has_done(&self) -> bool {
        self.done() > 0
    }

    pub fn in_one_line(&self) -> Line<'static> {
        Line::raw(format!(" {} of {} done", self.done(), self.count()))
    }

    /// `is_waiting` is whether the program is at work and not the user.
    pub fn lines(&self, is_waiting: bool, columns: usize, theme: Theme) -> Vec<Line<'static>> {
        let names = self.steps.iter().map(|(step, _)| width(step.name()));
        let names = names.max().unwrap_or(0) + GAP;
        let room = columns.saturating_sub(BEFORE + names + 1);
        let line = |(step, state): &(SetupStep, State)| {
            let (sign, tone, said) = match state {
                State::Later => (signs::WAITS, Tone::Quiet, "later"),
                State::Open if is_waiting => (signs::AT_WORK, Tone::Busy, "at work"),
                State::Open => (signs::ASKS, Tone::Ask, "you choose now"),
                State::Over(StepEnd::Done(said)) => (signs::DONE, Tone::Good, &**said),
                State::Over(StepEnd::Partly(said)) => (signs::LOOK, Tone::Ask, &**said),
                State::Over(StepEnd::LeftOut(said)) => (signs::OVER, Tone::Quiet, &**said),
            };
            Line::from(vec![
                Span::raw("   "),
                Span::styled(sign, theme.sign(tone)),
                Span::raw(format!(" {}", pad(step.name(), names))),
                Span::styled(fit(&clean(said), room), theme.word(tone)),
            ])
        };
        self.steps.iter().map(line).collect()
    }
}
