//! All the starts of a program that belong together.

use std::ffi::OsString;
use std::fs::File;
use std::path::PathBuf;

use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use super::environment::may_pass;
use super::place::{Place, look};
use super::process::{End, Start, start, turn_of};
use super::services::{check, in_environment};
use super::{AiError, Choice, Host, Launch, Output, Program, Writer};

pub(super) struct Talk<'a> {
    host: &'a Host,
    program: Program,
    file: PathBuf,
    /// Those of the user that the program gets.
    variables: Vec<(OsString, OsString)>,
    began: Instant,
    end: End<'a>,
}

impl<'a> Talk<'a> {
    pub fn new(
        host: &'a Host,
        program: Program,
        cancel: &'a CancellationToken,
    ) -> Result<Self, AiError> {
        let file = host.environment.find(program.command());
        let began = Instant::now();
        Ok(Self {
            host,
            program,
            file: file.ok_or(AiError::NotInstalled(program))?,
            variables: host.environment.passed(program, &[]),
            began,
            end: End {
                cancel,
                deadline: began + host.limits.answer,
            },
        })
    }

    pub fn program(&self) -> Program {
        self.program
    }

    /// From now on, the program also gets what the user agreed to.
    pub fn pass(&mut self, names: &[String]) {
        self.variables = self.host.environment.passed(self.program, names);
    }

    /// Only a model that surely runs on this computer may take longer than a service.
    pub fn wait_for(&mut self, place: Option<&Place>) {
        let limits = &self.host.limits;
        let most = match place {
            Some(Place::Here { .. }) => limits.here,
            _ => limits.answer,
        };
        self.end.deadline = self.began + most;
    }

    /// A question about the program itself, which has less time.
    pub async fn ask(&self, launch: &Launch) -> Result<Output, AiError> {
        let deadline = Instant::now() + self.host.limits.status;
        let deadline = deadline.min(self.end.deadline);
        self.start_until(launch, None, deadline).await
    }

    /// If another answer of the same program has to be done first, the wait takes nothing of the
    /// time for this one.
    pub async fn start(&mut self, launch: &Launch) -> Result<Output, AiError> {
        let begun = Instant::now();
        let limits = &self.host.limits;
        // The other one can take all of its time, and then it is stopped.
        let most = limits.answer + limits.interrupt + limits.terminate;
        let end = End {
            deadline: begun + most,
            ..self.end
        };
        let turn = turn_of(self.program, launch, end).await?;
        let waited = begun.elapsed();
        self.began += waited;
        self.end.deadline += waited;
        self.start_until(launch, turn, self.end.deadline).await
    }

    /// Waits for something that is no start of the program, but no longer than for one.
    pub async fn wait<T>(&self, what: impl Future<Output = T>) -> Result<T, AiError> {
        tokio::select! {
            biased;
            () = self.end.cancel.cancelled() => Err(AiError::Cancelled),
            result = what => Ok(result),
            () = sleep_until(self.end.deadline) => Err(AiError::TooSlow(self.program)),
        }
    }

    async fn start_until(
        &self,
        launch: &Launch,
        turn: Option<File>,
        deadline: Instant,
    ) -> Result<Output, AiError> {
        let what = Start {
            host: self.host,
            program: self.program,
            file: &self.file,
            variables: &self.variables,
        };
        start(
            what,
            launch,
            turn,
            End {
                deadline,
                ..self.end
            },
        )
        .await
    }
}

/// Where the model runs that gets the text, if only Ollama knows. The user has to have
/// agreed to that place, so [`agreed_place`] comes next.
pub(super) async fn place(
    talk: &Talk<'_>,
    writer: &dyn Writer,
    answers: &[Output],
) -> Result<Option<Place>, AiError> {
    Ok(match writer.wanted(answers)? {
        Some(wanted) => Some(talk.wait(look(talk.host.models.as_ref(), wanted)).await?),
        None => None,
    })
}

pub(super) fn agreed_place(place: Option<&Place>, choice: &Choice) -> Result<(), AiError> {
    let service = place.and_then(Place::service);
    check(service.as_slice(), choice)
}

/// The names of all variables that the user agreed to pass on. Fails if there
/// is another service that the user hasn't agreed to.
pub(super) fn agreed(
    host: &Host,
    choice: &Choice,
    writer: &dyn Writer,
) -> Result<Vec<String>, AiError> {
    if let Some(name) = choice.variables.iter().find(|name| !may_pass(name)) {
        return Err(AiError::BadVariable(name.clone()));
    }
    let named = in_environment(&host.environment, choice)?;
    let all = [named.clone(), writer.services()?].concat();
    check(&all, choice)?;
    let services = named.into_iter().map(|service| service.setting);
    Ok(services.chain(choice.variables.iter().cloned()).collect())
}
