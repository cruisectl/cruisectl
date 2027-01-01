//! What the steps of the setup say and ask, and one way to do it: as lines of text. The
//! other way, on the whole screen, is in `crates/window/src/ui/guide.rs`.

use std::io::{self, BufRead, Write};
use std::pin::{Pin, pin};
use std::thread;

use tokio::runtime::{Builder, Runtime};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use super::SetupError;
use crate::clean::clean_lines;
use crate::secrets::Secret;

/// The steps know nothing else, so there is one setup, however it looks.
///
/// Paths and names may hold anything, so each way to talk cleans all that it shows. The error
/// of a question can be [`SetupError::Skipped`]: then the setup goes on without the step
/// that the question belongs to.
///
/// What has a body here is for a way to talk with more room than a line. Lines of text
/// leave it out.
pub trait Talk {
    /// Whether it has the whole screen, and so room for questions that lines of text don't
    /// ask.
    fn has_screen(&self) -> bool {
        false
    }

    /// Which steps follow, below this title.
    fn plan(&mut self, _title: &'static str, _steps: &[SetupStep]) {}

    /// The next questions belong to this step.
    fn begin(&mut self, _step: SetupStep) {}

    fn end(&mut self, _step: SetupStep, _end: StepEnd) {}

    /// Belongs to the next question only.
    fn explain(&mut self, _about: AboutQuestion) {}

    /// Gives the terminal back.
    fn leave(&mut self) -> LeftTalk {
        LeftTalk::default()
    }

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

    /// The same with more about each one, and with a way to name another one.
    fn tick_or_name(&mut self, ticks: &Ticks) -> Result<Ticked, SetupError> {
        let texts: Vec<_> = ticks.options.iter().map(|it| it.text.clone()).collect();
        let are_ticked = ticks.options.iter().all(|it| it.is_ticked);
        Ok(Ticked {
            places: self.tick(ticks.question, &texts, are_ticked)?,
            named: None,
        })
    }

    /// Does the work while the user waits. After an error it isn't finished.
    fn run(
        &mut self,
        runtime: &Runtime,
        wait: Wait,
        work: Pin<&mut dyn Future<Output = ()>>,
    ) -> Result<(), SetupError>;
}

/// What is left when nothing more is asked.
#[derive(Debug, Default)]
pub struct LeftTalk {
    /// What was said and may not have been seen, so that it can be written elsewhere.
    pub unseen: Vec<String>,
    /// Whether the user wanted to stop after the last answer.
    pub is_stopped: bool,
}

/// The steps in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStep {
    Jira,
    Board,
    Repos,
    GitHub,
    Issues,
    Agents,
    Work,
}

impl SetupStep {
    pub fn name(self) -> &'static str {
        match self {
            Self::Jira => "Jira",
            Self::Board => "Board",
            Self::Repos => "Repos",
            Self::GitHub => "GitHub",
            Self::Issues => "Issues",
            Self::Agents => "Agents",
            Self::Work => "Your work",
        }
    }
}

/// How a step ended, with a few words about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepEnd {
    Done(String),
    /// Something works, but not all of it.
    Partly(String),
    /// The user went on without it.
    LeftOut(String),
}

impl StepEnd {
    pub fn skipped() -> Self {
        Self::LeftOut("skipped".into())
    }

    /// It comes after a step that the user has left out.
    pub fn needs(what: &str) -> Self {
        Self::LeftOut(format!("needs {what}"))
    }
}

/// What helps with a question where there is room for it.
#[derive(Clone, Debug, Default)]
pub struct AboutQuestion {
    /// Other words for it, if its own name a key that only lines of text need.
    pub question: Option<String>,
    /// What it means for the user, in a line.
    pub meaning: String,
    /// What the user typed before, to correct it. Never what could be a token.
    pub typed: String,
    /// The place of the answer that has the arrow at first, in a list for one answer.
    pub first: usize,
    /// Whether no answer is one too.
    pub can_be_empty: bool,
    /// What it means to leave the question, if that isn't the whole step.
    pub skip: Option<&'static str>,
}

impl AboutQuestion {
    pub fn meaning(text: impl Into<String>) -> Self {
        Self {
            meaning: text.into(),
            ..Self::default()
        }
    }
}

/// A question for any number of these.
#[derive(Debug)]
pub struct Ticks<'a> {
    pub question: &'a str,
    pub options: &'a [TickOption],
    /// What one of them is called, such as "repo".
    pub noun: &'static str,
    /// Leads to a field for one that isn't in the list, such as "Another folder".
    pub other: &'static str,
    /// What was typed there before, to correct it.
    pub typed: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickOption {
    pub text: String,
    /// Stands beside it.
    pub note: String,
    pub is_ticked: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Ticked {
    /// Their places in the list.
    pub places: Vec<usize>,
    /// What the user typed instead of going on. Look for it and ask again.
    pub named: Option<String>,
}

/// What the user waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Keyring,
    JiraLogin,
    JiraBoards,
    GitHubLogin,
    GitHubRepo,
    Folders,
    /// Whoever leaves this wait is asked again which repos to add.
    OtherFolder,
}

impl Wait {
    pub fn text(self) -> &'static str {
        match self {
            Self::Keyring => "Asking your keyring...",
            Self::Folders | Self::OtherFolder => "Looking for repos...",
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

/// The same for work that blocks its thread, such as a look at a slow disk. If the user
/// stops waiting, it goes on by itself, but can ask whether somebody still wants it.
pub fn wait_for_thread<T: Send + 'static>(
    talk: &mut dyn Talk,
    wait: Wait,
    work: impl FnOnce(&dyn Fn() -> bool) -> T + Send + 'static,
) -> Result<T, SetupError> {
    let (sender, result) = oneshot::channel();
    thread::Builder::new().spawn(move || {
        let done = work(&|| !sender.is_closed());
        // Nobody listens any more if the user went on.
        let _ = sender.send(done);
    })?;
    let runtime = Builder::new_current_thread().enable_time().build()?;
    let done = wait_for(talk, &runtime, wait, result)?;
    done.map_err(|_| io::Error::other("a part of it ended by itself").into())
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
