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

enum StepState {
    Later,
    Open,
    Over(StepEnd),
}

#[derive(Default)]
pub(super) struct SetupProgress {
    pub title: &'static str,
    steps: Vec<(SetupStep, StepState)>,
}

impl SetupProgress {
    pub fn new(title: &'static str, steps: &[SetupStep]) -> Self {
        let steps = steps.iter().map(|step| (*step, StepState::Later)).collect();
        Self { title, steps }
    }

    pub fn begin(&mut self, step: SetupStep) {
        self.set(step, StepState::Open);
    }

    pub fn end(&mut self, step: SetupStep, end: StepEnd) {
        self.set(step, StepState::Over(end));
    }

    fn set(&mut self, step: SetupStep, state: StepState) {
        if let Some((_, old)) = self.steps.iter_mut().find(|(other, _)| *other == step) {
            *old = state;
        }
    }

    pub fn count(&self) -> usize {
        self.steps.len()
    }

    /// Such as "step 3 of 6". Empty before the first one.
    pub fn place(&self) -> String {
        let open = |(_, state): &(SetupStep, StepState)| matches!(state, StepState::Open);
        match self.steps.iter().position(open) {
            Some(at) => format!("step {} of {}", at + 1, self.count()),
            None => String::new(),
        }
    }

    fn done(&self) -> usize {
        let is_done = |(_, state): &&(SetupStep, StepState)| {
            matches!(state, StepState::Over(StepEnd::Done(_)))
        };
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
        let line = |(step, state): &(SetupStep, StepState)| {
            let (sign, tone, said) = match state {
                StepState::Later => (signs::WAITS, Tone::Quiet, "later"),
                StepState::Open if is_waiting => (signs::AT_WORK, Tone::Busy, "at work"),
                StepState::Open => (signs::ASKS, Tone::Ask, "you choose now"),
                StepState::Over(StepEnd::Done(said)) => (signs::DONE, Tone::Good, &**said),
                StepState::Over(StepEnd::Partly(said)) => (signs::LOOK, Tone::Ask, &**said),
                StepState::Over(StepEnd::LeftOut(said)) => (signs::OVER, Tone::Quiet, &**said),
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
