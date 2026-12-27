//! What the steps of the setup say and ask, and one way to do it: as lines of text.

use std::io::{self, BufRead, Write};
use std::pin::{Pin, pin};

use tokio::runtime::Runtime;
use zeroize::Zeroizing;

use super::SetupError;
use crate::clean::clean_lines;
use crate::secrets::Secret;

/// The steps know nothing else, so there is one setup, however it looks.
///
/// Paths and names may hold anything, so each way to talk cleans all that it shows. The error
/// of a question can be [`SetupError::Skipped`]: then the setup goes on without the step
/// that the question belongs to.
pub trait Talk {
    fn say(&mut self, text: &str) -> io::Result<()>;

    /// Asks for a line of text. An empty answer stands for `before`, if there is one.
    fn ask(&mut self, question: &str, before: Option<&str>) -> Result<String, SetupError>;

    /// Asks for what nobody may see. `None` if nothing was typed.
    fn secret(&mut self, question: &str) -> Result<Option<Secret>, SetupError>;

    /// Asks for a yes or no, where most say yes.
    fn agree(&mut self, question: &str) -> Result<bool, SetupError>;

    /// Asks for one of these, such as "your board". Returns its place in the list.
    fn choose(&mut self, what: &str, options: &[String]) -> Result<usize, SetupError>;

    /// Asks for any number of these, of which at first all are ticked or none. Returns
    /// their places in the list.
    fn tick(
        &mut self,
        question: &str,
        options: &[String],
        are_ticked: bool,
    ) -> Result<Vec<usize>, SetupError>;

    /// Does the work while the user waits. After an error it isn't finished.
    fn run(
        &mut self,
        runtime: &Runtime,
        wait: Wait,
        work: Pin<&mut dyn Future<Output = ()>>,
    ) -> Result<(), SetupError>;
}

/// What the user waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    JiraLogin,
    JiraBoards,
    GitHubLogin,
    GitHubRepo,
}

impl Wait {
    pub fn text(self) -> &'static str {
        match self {
            Self::JiraLogin | Self::JiraBoards => "Asking Jira...",
            Self::GitHubLogin | Self::GitHubRepo => "Asking GitHub...",
        }
    }
}

/// Does the work while the user waits, and returns what came out of it.
pub fn wait_for<T>(
    talk: &mut dyn Talk,
    runtime: &Runtime,
    wait: Wait,
    work: impl Future<Output = T>,
) -> Result<T, SetupError> {
    let mut result = None;
    {
        let work = pin!(async { result = Some(work.await) });
        talk.run(runtime, wait, work)?;
    }
    result.ok_or(SetupError::Cancelled)
}

/// Questions and answers as lines of text. None of them can be skipped by itself: Enter
/// does that where it is offered, and the end of the input ends the setup.
pub struct Lines<'a> {
    pub input: &'a mut dyn BufRead,
    pub output: &'a mut dyn Write,
    /// Reads a line from the terminal without showing it.
    pub hidden: &'a dyn Fn() -> io::Result<String>,
}

impl Lines<'_> {
    fn show(&mut self, text: &str) -> io::Result<()> {
        write!(self.output, "{}", clean_lines(text))?;
        self.output.flush()
    }

    /// `None` at the end of the input.
    fn answer(&mut self, question: &str) -> io::Result<Option<String>> {
        self.show(question)?;
        let mut answer = String::new();
        let read = self.input.read_line(&mut answer)?;
        Ok((read > 0).then(|| answer.trim().to_string()))
    }
}

impl Talk for Lines<'_> {
    fn say(&mut self, text: &str) -> io::Result<()> {
        writeln!(self.output, "{}", clean_lines(text))
    }

    fn ask(&mut self, question: &str, before: Option<&str>) -> Result<String, SetupError> {
        let question = match before {
            Some(before) => format!("{question} (Enter for {before}): "),
            None => format!("{question}: "),
        };
        let Some(answer) = self.answer(&question)? else {
            // The question has no line end yet.
            writeln!(self.output)?;
            return Err(SetupError::Cancelled);
        };
        Ok(match before {
            Some(before) if answer.is_empty() => before.to_string(),
            _ => answer,
        })
    }

    fn secret(&mut self, question: &str) -> Result<Option<Secret>, SetupError> {
        self.show(&format!("{question} (it is not shown): "))?;
        let typed = Zeroizing::new((self.hidden)()?);
        let typed = typed.trim();
        Ok((!typed.is_empty()).then(|| Secret::new(typed)))
    }

    /// The end of the input is no yes.
    fn agree(&mut self, question: &str) -> Result<bool, SetupError> {
        let answer = self.answer(&format!("{question} [Y/n] "))?;
        Ok(answer.is_some_and(|it| ["", "y", "yes"].contains(&&*it.to_lowercase())))
    }

    fn choose(&mut self, what: &str, options: &[String]) -> Result<usize, SetupError> {
        for (at, option) in options.iter().enumerate() {
            self.say(&format!("{}. {option}", at + 1))?;
        }
        loop {
            let answer = self.ask(&format!("Number of {what}"), None)?;
            let number = answer.parse::<usize>().ok();
            let at = number.and_then(|number| number.checked_sub(1));
            match at.filter(|at| *at < options.len()) {
                Some(at) => return Ok(at),
                None => self.say(&format!("Type a number from 1 to {}.", options.len()))?,
            }
        }
    }

    /// Lines have no ticks, so it stays as it is at first.
    fn tick(
        &mut self,
        _question: &str,
        options: &[String],
        are_ticked: bool,
    ) -> Result<Vec<usize>, SetupError> {
        let count = if are_ticked { options.len() } else { 0 };
        Ok((0..count).collect())
    }

    fn run(
        &mut self,
        runtime: &Runtime,
        wait: Wait,
        work: Pin<&mut dyn Future<Output = ()>>,
    ) -> Result<(), SetupError> {
        // The others follow right after an answer or another wait.
        if matches!(wait, Wait::JiraLogin | Wait::GitHubLogin) {
            // It only informs, so a failure does not matter.
            let _ = self.say(wait.text());
        }
        runtime.block_on(work);
        Ok(())
    }
}
