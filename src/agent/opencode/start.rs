//! Starts `OpenCode` for a step, after some questions to it.

use std::sync::PoisonError;

use async_trait::async_trait;
use serde_json::Value;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::command::{command, environment, session_of, settings};
use super::company::COMPANY;
use super::home::{self, StepHome};
use super::local::{Local, Source};
use super::session::{self, Session, Total};
use super::{Count, OpenCode, Service};
use crate::agent::agents::{Agent, Care, Counted, Running, Step, finished, running};
use crate::agent::company::Company;
use crate::agent::follow::Followed;
use crate::agent::home::{Folders, HomeError};
use crate::agent::keeper::Finished;
use crate::agent::live::{LiveError, LiveJob, unusable};
use crate::agent::question::Answer;
use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::verdict::Verdict;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::ai::{self, AiError, Version};
use crate::domain::Price;
use crate::domain::work::{Conversation, WorkId};
use crate::pty::{AgentHome, Piped};

const PROGRAM: ai::Program = ai::Program::OpenCode;
/// The oldest one whose options were looked at.
const FIRST_OF_2: Version = Version(2, 2, 6);
const AFTER_2: Version = Version(3, 0, 0);

/// What a step needs until its end, or an agent in a terminal.
pub(super) struct OpenStep {
    step: StepHome,
    /// To ask about the conversation, with all variables that `OpenCode` needs.
    asked: AgentHome,
    session: String,
    before: Total,
    source: Source,
}

impl OpenStep {
    pub(super) fn new(
        step: StepHome,
        source: Source,
        asked: AgentHome,
        conversation: Conversation,
    ) -> Self {
        Self {
            step,
            asked,
            session: session_of(conversation),
            before: Total::default(),
            source,
        }
    }

    /// See [`StepHome::close`].
    fn close(self) -> bool {
        self.step.close()
    }
}

#[async_trait]
impl Care for OpenStep {
    /// The key stays as it is.
    async fn watch(&mut self, over: &CancellationToken) {
        over.cancelled().await;
    }

    async fn verdict(&mut self) -> Verdict {
        Verdict::Ours
    }

    fn local(&self) -> Option<&Local> {
        match &self.source {
            Source::Online(_) => None,
            Source::Local(local) => Some(local),
        }
    }

    async fn finish(self: Box<Self>) -> Finished {
        let closing = spawn_blocking(move || self.close());
        finished(closing.await.unwrap_or(false))
    }
}

pub(super) struct OpenCodeAgent;

#[async_trait]
impl Agent for OpenCodeAgent {
    fn company(&self) -> &'static Company {
        &COMPANY
    }

    fn login_command(&self, folder: &str) -> String {
        home::login_command(folder)
    }

    fn renews_login(&self) -> bool {
        false
    }

    fn needs(&self, folders: &Folders, model: Option<&str>) -> Option<String> {
        match service_of(model).ok()? {
            Service::Online(service) if !home::finds_key(folders, service.name) => Some(format!(
                "OpenCode needs an API key for {}. An account there doesn't work.",
                service.name
            )),
            _ => None,
        }
    }

    fn price(&self, model: Option<&str>) -> Price {
        match service_of(model) {
            Ok(Service::Local(_)) => Price::Told,
            _ => Price::TellsSome,
        }
    }

    fn receiver(&self, model: Option<&str>) -> Option<&'static str> {
        match service_of(model) {
            Ok(Service::Online(service)) => Some(service.receiver),
            Ok(Service::Local(_)) | Err(_) => None,
        }
    }

    fn check_model(&self, model: Option<&str>) -> Result<(), LiveError> {
        service_of(model).map(drop)
    }

    /// It is asked about its conversation before each step that goes on with one.
    fn is_conversation_gone(&self, _: &Folders, _: &WorkId, _: Uuid) -> bool {
        false
    }

    async fn open(
        &self,
        runner: &Runner,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal> {
        let service = service_of(job.choice.model.as_deref()).map_err(|error| unusable(&error))?;
        let conversation = job.conversation;
        // It is the only conversation of this home, so its name says it all.
        let work = WorkId(conversation.id);
        let opened = runner.open_code_in_terminal(&work, place, conversation, &service);
        let (home, step) = opened.await?;
        Ok((home, Box::new(step)))
    }

    async fn asks_the_user(
        &self,
        runner: &Runner,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        runner.open_code_asks(home, place).await
    }

    fn step(&self, job: &StepJob, _: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Ok(Box::new(OpenCode::new(job)?))
    }
}

/// Only the model says it.
fn service_of(model: Option<&str>) -> Result<Service, LiveError> {
    let model = model.ok_or(LiveError::NoModel(PROGRAM))?;
    Service::of(model).map_err(LiveError::Model)
}

#[async_trait]
impl Step for OpenCode {
    async fn start(
        self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        let started = runner.start_open_code(work, place, job, &self, stop).await;
        started.map(|(piped, step)| (piped, running(*self, step)))
    }
}

#[async_trait]
impl Counted<OpenStep> for OpenCode {
    async fn count_with(
        &mut self,
        step: &mut OpenStep,
        runner: &Runner,
        place: &AgentPlace,
        followed: &Followed,
        stop: &CancellationToken,
    ) {
        let is_open = followed.cut.is_some() || followed.is_left;
        let count = match runner.total_of(step, place, stop).await {
            Some(total) if is_open => Count::AtLeast(total),
            Some(total) => Count::All(total),
            None => Count::Unknown,
        };
        self.count(count);
    }
}

impl Runner {
    async fn start_open_code(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        program: &OpenCode,
        stop: &CancellationToken,
    ) -> Result<(Piped, OpenStep), Refusal> {
        self.check_open_code(place, stop).await?;
        let source = self.wait_for_source(&program.service, stop).await?;
        let opened = self.open_code_home(work, job.conversation, &source).await;
        let (home, step) = opened?;
        let asked = for_questions(&home, program, &source);
        let mut step = OpenStep::new(step, source, asked, job.conversation);
        match self
            .start_with(home, &mut step, place, job, program, stop)
            .await
        {
            Ok(piped) => Ok((piped, step)),
            Err(refusal) => {
                // Whether there is another key by now doesn't matter here.
                let _ = spawn_blocking(move || step.close()).await;
                Err(refusal)
            }
        }
    }

    /// Before anything else, since the way to log in is another one for other versions.
    pub(super) async fn check_open_code(
        &self,
        place: &AgentPlace,
        stop: &CancellationToken,
    ) -> Result<(), Refusal> {
        let version = self.ask(&["--version"], place, None, stop).await?;
        check_version(&version.whole()?).map_err(Refusal::Version)
    }

    pub(super) async fn open_code_home(
        &self,
        work: &WorkId,
        conversation: Conversation,
        source: &Source,
    ) -> Result<(AgentHome, StepHome), Refusal> {
        let service = match source {
            Source::Online(service) => Some(service.name),
            Source::Local(_) => None,
        };
        let data_dir = self.data_dir.clone();
        let (work, company) = (*work, self.company_folder(PROGRAM));
        let opening = move || home::open(&data_dir, &work, conversation, service, company);
        let opened = spawn_blocking(opening).await.map_err(crashed)?;
        let (home, step, values) = opened.map_err(Refusal::Home)?;
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.add(values);
        Ok((home, step))
    }

    async fn start_with(
        &self,
        home: AgentHome,
        step: &mut OpenStep,
        place: &AgentPlace,
        job: &StepJob,
        program: &OpenCode,
        stop: &CancellationToken,
    ) -> Result<Piped, Refusal> {
        if job.conversation.is_started {
            self.check_conversation(step, place, stop).await?;
        }
        let call = command(program, &step.source, job, &home.folder);
        self.start_in(home, place, job, call).await
    }

    /// A login or rights in the conversation would win over ours. Only an agent can have
    /// put them there. Then somebody else would get all that is sent now, or an agent
    /// that may only read could write.
    async fn check_conversation(
        &self,
        step: &mut OpenStep,
        place: &AgentPlace,
        stop: &CancellationToken,
    ) -> Result<(), Refusal> {
        let question = ["auth", "list", "--standalone", "--format=json"];
        let asked = Some(step.asked.clone());
        let logins = self.ask(&question, place, asked, stop).await?.whole()?;
        let logins = serde_json::from_str::<Vec<Value>>(logins.trim());
        if !logins.map_err(|_| Refusal::Silent)?.is_empty() {
            return Err(Refusal::Home(HomeError::Lost));
        }
        match self.look_at(step, place, stop).await? {
            Session::Known {
                total,
                has_rights: false,
            } => {
                step.before = total;
                Ok(())
            }
            Session::Known { .. } | Session::Missing => Err(Refusal::Home(HomeError::Lost)),
        }
    }

    /// What the step has used up, also for summaries. `None` if that isn't sure.
    async fn total_of(
        &self,
        step: &OpenStep,
        place: &AgentPlace,
        stop: &CancellationToken,
    ) -> Option<Total> {
        // Whoever stops a step doesn't want to wait for this.
        if stop.is_cancelled() {
            return None;
        }
        match self.look_at(step, place, stop).await {
            Ok(Session::Known { total, .. }) => total.since(step.before),
            Ok(Session::Missing) | Err(_) => None,
        }
    }

    async fn look_at(
        &self,
        step: &OpenStep,
        place: &AgentPlace,
        stop: &CancellationToken,
    ) -> Result<Session, Refusal> {
        let id = format!("sessionID={}", step.session);
        let question = ["api", "session.get", "--param", &id, "--standalone"];
        let asked = Some(step.asked.clone());
        let answer = self.ask(&question, place, asked, stop).await?;
        match session::read(&answer.text, &step.session) {
            // It says that with an error.
            Some(Session::Missing) => Ok(Session::Missing),
            Some(known) if answer.is_good() => Ok(known),
            _ => Err(Refusal::Silent),
        }
    }

    /// See [`Runner::ask_program`].
    pub(super) async fn ask(
        &self,
        question: &[&str],
        place: &AgentPlace,
        home: Option<AgentHome>,
        stop: &CancellationToken,
    ) -> Result<Answer, Refusal> {
        let asked = self.ask_program(PROGRAM, question, place, home, stop);
        asked.await
    }
}

/// The same home as for the step, with all that `OpenCode` has to know about it.
fn for_questions(home: &AgentHome, program: &OpenCode, source: &Source) -> AgentHome {
    let mut asked = home.clone();
    for (name, value) in environment(&home.folder, &settings(program, source, &home.folder)) {
        let value = value.to_string_lossy().into_owned();
        asked.variables.push((name.into(), value));
    }
    asked
}

/// Refuses versions that nobody has looked at, since they may not keep to our settings.
fn check_version(text: &str) -> Result<(), AiError> {
    let version = Version::find(text);
    if version.is_some_and(|version| version >= FIRST_OF_2 && version < AFTER_2) {
        return Ok(());
    }
    Err(AiError::WrongVersion {
        program: PROGRAM,
        version: version.map(|version| version.to_string()),
        advice: "Agents need OpenCode 2, from 2.2.6 on.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_that_we_know_are_used() {
        for good in ["2.2.6", "opencode v2.6.7\n", "2.99.0"] {
            assert_eq!(check_version(good), Ok(()), "{good}");
        }
        for bad in ["1.19.6", "2.2.5", "3.0.0", "local", ""] {
            let error = check_version(bad).expect_err(bad).to_string();
            assert!(error.contains("OpenCode 2, from 2.2.6 on"), "{error}");
        }
    }
}
