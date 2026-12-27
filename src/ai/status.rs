//! Which programs are there, without asking them for an answer.

use std::ffi::OsString;

use tokio_util::sync::CancellationToken;

use super::place::Place;
use super::run::writer;
use super::talk::{Talk, agreed, place};
use super::version::Version;
use super::{AiError, Choice, Environment, Host, Launch, Program, claude, copilot, open_code};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    Yes,
    No,
    /// The program has no way to ask, or needs no login for a local model.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub program: Program,
    pub version: Option<String>,
    pub login: Login,
    /// What to run in a terminal to log in.
    pub login_command: String,
    /// Why the program can't be used, apart from the login.
    pub problem: Option<AiError>,
    /// What the user should know before a text goes to this program: what
    /// stays on the computer, and which settings are not used.
    pub notes: Vec<String>,
    /// Where the model runs, if it is one of Ollama. The user has to agree to that too, and
    /// `problem` doesn't say so: it is only known once everything else is.
    pub place: Option<Place>,
}

/// Asks the program itself, in the same way as for an answer, and reads no
/// file with a login.
pub async fn status(host: &Host, choice: &Choice) -> Status {
    let program = choice.program;
    let mut status = Status {
        program,
        version: None,
        login: Login::Unknown,
        login_command: match program {
            Program::Copilot => copilot::login_command(host),
            _ => program.login_command().into(),
        },
        problem: None,
        notes: Vec::new(),
        place: None,
    };
    if let Err(problem) = ask(host, choice, &mut status).await {
        status.problem = Some(problem);
    }
    status
}

/// How to ask for the version without a [`Host`], since that needs a folder: the
/// arguments, and all variables that the program may see. They are the same as
/// elsewhere, so it looks for no update and writes no log.
pub(crate) fn version_question(
    program: Program,
    environment: &Environment,
) -> (Vec<String>, Vec<(OsString, OsString)>) {
    let launch = match program {
        Program::Claude => claude::version(),
        Program::Copilot => copilot::version(),
        Program::OpenCode => open_code::version(),
        Program::Codex => Launch::question(["--version"]),
    };
    let mut variables = environment.passed(program, &[]);
    let ours = launch.variables.into_iter();
    variables.extend(ours.map(|(name, value)| (name.into(), value)));
    (launch.arguments, variables)
}

const PROXY: &str = "Your proxy can read what goes to an address with http://.";

/// What is true for every program.
fn general_notes(host: &Host) -> Vec<String> {
    let mut notes = vec![
        "If you logged in to a server of your own, your text goes there.".into(),
        "cruisectl can't show an address that your organization sets.".into(),
    ];
    if host.environment.has_proxy() {
        notes.push(PROXY.into());
    }
    notes
}

/// Fills in what it finds until something doesn't work.
async fn ask(host: &Host, choice: &Choice, status: &mut Status) -> Result<(), AiError> {
    let writer = writer(host, choice);
    // It would be no help to hear first that the program is missing.
    if let Err(error @ AiError::NotYet(_)) = writer {
        return Err(error);
    }
    let cancel = CancellationToken::new();
    let mut talk = Talk::new(host, choice.program, &cancel)?;
    // A wrong setting is no reason to hide the version.
    let question = match &writer {
        Ok(writer) => writer.version(),
        Err(_) => Launch::question(["--version"]),
    };
    let version = talk.ask(&question).await?;
    status.version = Version::find(&version.text).map(|version| version.to_string());
    let writer = writer?;
    status.notes = writer.notes(host);
    status.notes.extend(general_notes(host));
    talk.pass(&agreed(host, choice, writer.as_ref())?);
    let mut answers = vec![version];
    while let Some(question) = writer.question(&answers)? {
        answers.push(talk.ask(&question).await?);
    }
    if let Some(question) = writer.login(&answers) {
        status.login = writer.read_login(&talk.ask(&question).await?);
    }
    // Finds everything that would stop an answer, but sends nothing.
    writer.check(&answers)?;
    status.place = place(&talk, writer.as_ref(), &answers).await?;
    if matches!(
        status.place,
        Some(Place::Here { .. } | Place::Elsewhere { .. })
    ) {
        // No proxy gets what goes to an Ollama on this computer, see `no_proxy_here`.
        status.notes.retain(|note| note != PROXY);
    }
    Ok(())
}
