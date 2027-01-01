//! Asks a program about itself before it gets any work.

use std::ffi::OsString;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::follow::{Cut, follow};
use super::refusal::Refusal;
use super::watch::Limit;
use super::{AgentPlace, Runner};
use crate::ai::Program;
use crate::pty::{Access, AgentHome, Network, Tail};

/// It answers at once, unless the computer has a lot to do.
const PATIENCE: Duration = Duration::from_secs(60);
/// How much of an answer is kept, in bytes. What `OpenCode` says about its agents has their
/// prompts, which are 20 KiB together.
const MOST_ANSWER: usize = 512 * 1024;

/// What the program said to a question.
pub(super) struct Answer {
    pub text: String,
    /// `None` if a signal ended it.
    pub code: Option<i32>,
}

impl Answer {
    pub fn is_good(&self) -> bool {
        self.code == Some(0)
    }

    /// One that it gave before it failed could be half of it.
    pub fn whole(self) -> Result<String, Refusal> {
        let is_there = self.is_good() && !self.text.trim().is_empty();
        is_there.then_some(self.text).ok_or(Refusal::Silent)
    }
}

impl Runner {
    /// In the sandbox and without a network.
    pub(super) async fn ask_program(
        &self,
        program: Program,
        question: &[&str],
        place: &AgentPlace,
        home: Option<AgentHome>,
        stop: &CancellationToken,
    ) -> Result<Answer, Refusal> {
        let limits = place.limits(home, Access::Read, Network::default());
        let arguments = question.iter().map(OsString::from).collect();
        let launch = self.launch(program.command(), arguments, place, limits);
        let piped = self.start(move || Ok((launch, Vec::new()))).await?;
        let mut watch = self.watch(place, PATIENCE, None);
        let mut text = Tail::new(MOST_ANSWER);
        let followed = follow(&piped, &mut watch, stop, |piece, _| {
            text.add(piece);
            true
        });
        let followed = followed.await;
        match followed.cut {
            Some(Cut::Stopped) => Err(Refusal::Stopped),
            Some(Cut::Limit(Limit::Room)) => Err(Refusal::NoRoom),
            Some(Cut::Limit(Limit::Time | Limit::Quiet)) => Err(Refusal::Silent),
            None => Ok(Answer {
                text: text.text(),
                code: followed.code,
            }),
        }
    }
}
