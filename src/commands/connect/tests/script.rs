//! Another way to talk than lines of text. It writes down all that it is given, knows an
//! answer to every question, and can leave out or cancel any of them.

use std::path::PathBuf;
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
    /// A later step by how it starts, and what happens there.
    pub then: Option<(&'static str, Instead)>,
    /// A step by how it starts, and a file that somebody deletes meanwhile.
    pub delete: Option<(&'static str, PathBuf)>,
    /// Whether the stories are issues of GitHub.
    pub wants_issues: bool,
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
        if let Some((start, file)) = &self.delete
            && what.starts_with(start)
        {
            std::fs::remove_file(file).expect("delete");
        }
        let then = self.then.filter(|(start, _)| what.starts_with(start));
        let instead = self.instead.filter(|(at, _)| *at == self.steps.len());
        self.steps.push(what);
        match then.map(|it| it.1).or(instead.map(|it| it.1)) {
            Some(Instead::Skip) => Err(SetupError::Skipped),
            Some(Instead::Cancel) => Err(SetupError::Cancelled),
            None => Ok(()),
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
            ("Repos whose issues", "shop/pay"),
            ("Your Project on GitHub", "shop/7"),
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
        let wanted = if self.wants_issues {
            ["Show issues of GitHub", "In issues on GitHub"]
        } else {
            ["Connect Jira", "In Jira"]
        };
        let known = options.iter().position(|it| wanted.contains(&&**it));
        Ok(known.unwrap_or(options.len() - 1))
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
