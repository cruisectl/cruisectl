//! Another way to talk than lines of text. It writes down all that it is given, knows an
//! answer to every question, and can leave out or cancel any of them.

use std::pin::Pin;

use super::*;
use crate::config::setup::Talk;

/// What the user does at one of the steps instead of giving an answer.
#[derive(Clone, Copy, Debug)]
pub enum Instead {
    Skip,
    Cancel,
}

#[derive(Default)]
pub struct Script {
    /// The place of a step, and what happens there.
    pub instead: Option<(usize, Instead)>,
    /// Cancels the first step that starts like this.
    pub cancel_at: Option<&'static str>,
    /// Stays without a tick, although it has one at first.
    pub unticked: Option<&'static str>,
    /// Every question, and everything that was waited for.
    pub steps: Vec<String>,
    pub said: Vec<String>,
}

impl Script {
    pub fn with(instead: Option<(usize, Instead)>) -> Self {
        Self {
            instead,
            ..Self::default()
        }
    }

    /// Everything that was handed over to be shown.
    pub fn shown(&self) -> String {
        [&*self.steps, &*self.said].concat().join("\n")
    }

    fn step(&mut self, what: String) -> Result<(), SetupError> {
        let is_end = self.cancel_at.is_some_and(|start| what.starts_with(start));
        self.steps.push(what);
        if is_end {
            return Err(SetupError::Cancelled);
        }
        match self.instead {
            Some((at, instead)) if at + 1 == self.steps.len() => Err(match instead {
                Instead::Skip => SetupError::Skipped,
                Instead::Cancel => SetupError::Cancelled,
            }),
            _ => Ok(()),
        }
    }
}

impl Talk for Script {
    fn say(&mut self, text: &str) -> io::Result<()> {
        self.said.push(text.to_string());
        Ok(())
    }

    fn ask(&mut self, question: &str, _before: Option<&str>) -> Result<String, SetupError> {
        self.step(question.to_string())?;
        let answers = [
            ("Your Jira site", "example.atlassian.net"),
            ("Your Jira email", "alex@example.com"),
            ("Key of your Jira project", "PAY"),
            ("Folder to search", "~/work"),
            ("Jira projects for", "PAY"),
        ];
        let known = answers
            .iter()
            .find(|(start, _)| question.starts_with(start));
        Ok(known.expect("a known question").1.to_string())
    }

    fn secret(&mut self, question: &str) -> Result<Option<Secret>, SetupError> {
        self.step(question.to_string())?;
        Ok(Some(Secret::new("typed-token")))
    }

    fn agree(&mut self, question: &str) -> Result<bool, SetupError> {
        self.step(question.to_string())?;
        Ok(true)
    }

    fn choose(&mut self, what: &str, options: &[String]) -> Result<usize, SetupError> {
        self.step(format!("{what}: {}", options.join(", ")))?;
        Ok(options.len() - 1)
    }

    fn tick(
        &mut self,
        question: &str,
        options: &[String],
        are_ticked: bool,
    ) -> Result<Vec<usize>, SetupError> {
        self.step(format!("{question}: {}", options.join(", ")))?;
        let stays = |at: &usize| are_ticked && Some(&*options[*at]) != self.unticked;
        Ok((0..options.len()).filter(stays).collect())
    }

    fn run(
        &mut self,
        runtime: &Runtime,
        wait: Wait,
        work: Pin<&mut dyn Future<Output = ()>>,
    ) -> Result<(), SetupError> {
        self.step(format!("{wait:?}"))?;
        runtime.block_on(work);
        Ok(())
    }
}
