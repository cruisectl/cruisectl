//! One answer: the questions before it, the run, the check and a second try.

use std::sync::Arc;

use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::prompt::{draft, judge};
use super::talk::{Talk, agreed, agreed_place, place};
use super::{AiError, Answer, Choice, Host, Job, Program, Reply, Writer};
use crate::domain::split_level;

/// Asks the chosen program, and never another one.
pub async fn run(
    host: &Host,
    choice: &Choice,
    job: &Job,
    cancel: &CancellationToken,
) -> Result<Reply, AiError> {
    let program = choice.program;
    let writer = writer(host, choice)?;
    let mut talk = Talk::new(host, program, cancel)?;
    let names = agreed(host, choice, writer.as_ref())?;
    talk.pass(&names);
    let left_out = host.environment.left_out(program, &names);
    match answer(&writer, &mut talk, choice, job).await {
        Ok(answer) => Ok(Reply { answer, left_out }),
        Err(AiError::NotLoggedIn { .. }) => Err(not_logged_in(host, program, left_out)),
        Err(error) => Err(error),
    }
}

fn not_logged_in(host: &Host, program: Program, left_out: Vec<&'static str>) -> AiError {
    match program.about().login_for_us {
        Some(command) => AiError::LogInOnce {
            program,
            command: command(host),
            left_out,
        },
        None => AiError::NotLoggedIn { program, left_out },
    }
}

async fn answer(
    writer: &Arc<dyn Writer>,
    talk: &mut Talk<'_>,
    choice: &Choice,
    job: &Job,
) -> Result<Answer, AiError> {
    let mut answers = vec![talk.ask(&writer.version()).await?];
    while let Some(question) = writer.question(&answers)? {
        answers.push(talk.ask(&question).await?);
    }
    let mut problem = None;
    let mut text = None;
    for _ in 0..2 {
        let launch = writer.command(job, &answers, problem.as_deref())?;
        // Another model can have got the same name since the user agreed.
        let place = place(talk, writer.as_ref(), &answers).await?;
        if agreed_place(place.as_ref(), choice).is_err() {
            let model = choice.model.clone().unwrap_or_default();
            return Err(AiError::Moved { model });
        }
        talk.wait_for(place.as_ref());
        let output = talk.start(&launch).await?;
        let (writer, shape) = (Arc::clone(writer), job.shape.clone());
        // A long or hostile answer takes a moment, and the engine goes on.
        let reading = spawn_blocking(move || {
            let candidate = writer.read(&output)?;
            Ok((judge(&candidate, &shape), draft(&candidate.text)))
        });
        let read = reading
            .await
            .map_err(|_| AiError::Unusable(talk.program()))?;
        let (result, words) = read?;
        match result {
            Ok(value) => return Ok(Answer::Checked(value)),
            Err(reason) => problem = Some(reason),
        }
        text = words.or(text);
    }
    text.map(Answer::Raw)
        .ok_or_else(|| AiError::Unusable(talk.program()))
}

pub(super) fn writer(host: &Host, choice: &Choice) -> Result<Arc<dyn Writer>, AiError> {
    if !choice.allowed.contains(&choice.program) {
        return Err(AiError::NotAllowed(choice.program));
    }
    if let Some(name) = choice.model.as_ref().filter(|name| !is_model(name)) {
        return Err(AiError::BadModel(name.clone()));
    }
    let writer = choice.program.about().writer;
    writer.ok_or(AiError::NoWriter(choice.program))?(host, choice)
}

/// The name becomes a part of an argument and of a configuration.
pub(crate) fn is_model(name: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || "._:/@#+-[]".contains(c);
    name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.chars().all(is_allowed)
}

/// The model of the settings as options of a program, whose option for how hard it thinks is
/// `level`. Each is one argument, so that no name can become an option.
pub(crate) fn model_options(model: Option<&str>, level: &str) -> impl Iterator<Item = String> {
    let (name, wanted) = model.map(split_level).unzip();
    let name = name.map(|name| format!("--model={name}"));
    let wanted = wanted.flatten().map(|wanted| format!("{level}={wanted}"));
    name.into_iter().chain(wanted)
}
