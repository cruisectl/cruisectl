//! Codex. It has no list of tools that could be empty, so each one that nobody needs is
//! switched off by its name. The others stay harmless because it sees none of the user's
//! files, asks nobody, and may change nothing.

use std::path::PathBuf;
use std::sync::Arc;

use super::about::About;
use super::codex_company::check_company;
use super::error::explain;
use super::events::{candidate, events};
use super::prompt::prompt;
use super::run::model_options;
use super::version::Version;
use super::{
    AiError, Candidate, Choice, Environment, Host, Job, Launch, Login, Output, Program, RunFile,
    Writer,
};
use crate::agent::codex::company::PARTS;

const PROGRAM: Program = Program::Codex;
pub(super) const ABOUT: About = About {
    name: "Codex",
    command: "codex",
    login_command: "codex login",
    login_for_us: None,
    is_usual: false,
    receiver: "OpenAI",
    has_providers: false,
    own: &["CODEX_HOME"],
    risky: &[
        KEY,
        "OPENAI_API_KEY",
        "CODEX_ACCESS_TOKEN",
        "OPENAI_BASE_URL",
    ],
    never: &["CODEX_"],
    logins: &[KEY],
    // It reads no address from a variable.
    elsewhere: |_, _| Vec::new(),
    usual_place: None,
    // One that is too old was already refused, so an option is gone in a newer one.
    if_outdated: "Update cruisectl, or choose another AI program.",
    version,
    writer: Some(|host, choice| Ok(Arc::new(Codex::new(host, choice)))),
};
/// The real Codex 0.180.0 was asked with these to run a command, to look at a picture, and to
/// write into the folder and outside of it. It did none of that. After a change here or in the
/// versions, ask it again.
const OPTIONS: [&str; 8] = [
    // A setting that this version doesn't know is an error, and not left out.
    "--strict-config",
    "--json",
    "--ephemeral",
    "--ignore-user-config",
    "--ignore-rules",
    "--skip-git-repo-check",
    "--no-subagents",
    "--web-search=disabled",
];
/// Never together with `--sandbox`: Codex then forgets the permissions and doesn't say so.
const SETTINGS: [&str; 7] = [
    "approval_policy=\"never\"",
    // The tool that changes files looks into them before it refuses, and a story could ask it
    // what they say. Without the second one, it still sees those of the system in there.
    "default_permissions=\"story\"",
    "permissions.story.filesystem={\":root\"=\"deny\",\"/etc\"=\"deny\"}",
    "permissions.story.network.enabled=false",
    "skills.bundled.enabled=false",
    // Otherwise a home folder in Git could add its own.
    "project_doc_max_bytes=0",
    // Without internet, it would try until our time is over.
    "features.unbounded_connection_retries=false",
];
/// What a story doesn't need either, besides the [`PARTS`] that no agent does. With an
/// account, the model could reach other services of the user through some of those.
const TOOLS: [&str; 4] = [
    // The usual model gets all its tools through this one.
    "code_mode_host",
    "shell_tool",
    // It could sleep until our time is over.
    "sleep_tool",
    "view_image",
];
/// Those that an organization demands still run, and the user reads so.
const HOOKS: &str = "hooks";
const FIRST: Version = Version(0, 180, 0);
/// A new version can have a new tool that is on by itself. That one can't see the files of the
/// user either, but nobody knows whether the next big one still keeps to our settings.
const AFTER: Version = Version(1, 0, 0);
/// Codex takes the first one that is there.
const INSTRUCTIONS: [&str; 2] = ["AGENTS.override.md", "AGENTS.md"];
/// How it says that it tries once more.
const AGAIN: &str = "Reconnecting...";
/// The only login in a variable that the user may pass on.
const KEY: &str = "CODEX_API_KEY";
const STORE: &str = "cli_auth_credentials_store";

pub(super) struct Codex {
    model: Option<String>,
    /// Then nobody has to be logged in, and Codex would still say no.
    has_key: bool,
    /// Where Codex keeps the login, as an option.
    store: Option<String>,
    /// What an organization has set for it is in here.
    company: PathBuf,
}

impl Codex {
    pub fn new(host: &Host, choice: &Choice) -> Self {
        let key = host.environment.get(KEY).is_some_and(|key| !key.is_empty());
        Self {
            model: choice.model.clone(),
            has_key: key && choice.variables.iter().any(|name| name == KEY),
            store: store(&host.environment),
            company: host.company.clone(),
        }
    }
}

/// The one setting of the user that counts here. Without it, Codex would look for the login
/// in another place than the one where it has put it.
fn store(environment: &Environment) -> Option<String> {
    let file = folder(environment).join("config.toml");
    let text = super::user_settings::read_file(PROGRAM, &file).ok()?;
    let settings: toml::Table = toml::from_str(&text).ok()?;
    let store = settings.get(STORE)?.as_str()?;
    let is_known = ["auto", "file", "keyring"].contains(&store);
    is_known.then(|| format!("--config={STORE}=\"{store}\""))
}

fn folder(environment: &Environment) -> PathBuf {
    environment.folder("CODEX_HOME", ".codex")
}

/// All that is switched off by its name.
pub(super) fn switched_off() -> impl Iterator<Item = &'static str> {
    PARTS.into_iter().chain(TOOLS)
}

fn settings() -> impl Iterator<Item = String> {
    let off = switched_off().map(|name| format!("features.{name}=false"));
    let all = SETTINGS.into_iter().map(String::from).chain(off);
    all.map(|setting| format!("--config={setting}"))
}

fn launch<const N: usize>(arguments: [&str; N]) -> Launch {
    Launch {
        // Its own notes would look like the reason of an error.
        variables: vec![("RUST_LOG", "off".into())],
        // Otherwise it makes databases in the folder of the user.
        run_files: vec![("CODEX_SQLITE_HOME", "databases", RunFile::EmptyFolder)],
        ..Launch::question(arguments)
    }
}

fn version() -> Launch {
    launch(["--version"])
}

fn check_version(version: &Output) -> Result<(), AiError> {
    let version = Version::find(&version.text);
    if version.is_some_and(|version| version >= FIRST && version < AFTER) {
        return Ok(());
    }
    Err(AiError::WrongVersion {
        program: PROGRAM,
        version: version.map(|version| version.to_string()),
        advice: "Stories need Codex 0.180.0 or newer, but not 1.0 yet.",
    })
}

/// An organization can switch tools on again, also from its account at `OpenAI`, and then our
/// options count for nothing. What Codex doesn't name counts as on.
fn check_tools(features: &Output) -> Result<(), AiError> {
    if !features.is_success {
        return Err(explain(PROGRAM, &features.errors, features.code));
    }
    let is_off = |name: &str| {
        let mut lines = features.text.lines().map(str::split_whitespace);
        lines.any(|mut words| words.next() == Some(name) && words.last() == Some("false"))
    };
    let mut names = switched_off().filter(|name| *name != HOOKS);
    match names.find(|name| !is_off(name)) {
        Some(tool) => Err(AiError::ToolOn {
            program: PROGRAM,
            tool,
        }),
        None => Ok(()),
    }
}

impl Writer for Codex {
    fn version(&self) -> Launch {
        version()
    }

    fn question(&self, answers: &[Output]) -> Result<Option<Launch>, AiError> {
        match answers {
            [version] => {
                check_version(version)?;
                check_company(&self.company)?;
                let mut launch = launch(["features", "list"]);
                launch.arguments.extend(settings());
                Ok(Some(launch))
            }
            [_, features, ..] => check_tools(features).map(|()| None),
            [] => Err(AiError::Unusable(PROGRAM)),
        }
    }

    /// The shape is in the prompt: `OpenAI` takes only schemas in which no field is optional.
    fn command(&self, job: &Job, _: &[Output], problem: Option<&str>) -> Result<Launch, AiError> {
        let mut launch = launch(["exec"]);
        let options = OPTIONS.into_iter().map(String::from);
        launch.arguments.extend(options.chain(settings()));
        launch.arguments.extend(self.store.clone());
        let model = model_options(self.model.as_deref(), "--effort");
        launch.arguments.extend(model);
        // The prompt comes from the standard input.
        launch.arguments.push("-".into());
        launch.input = prompt(job, true, problem);
        Ok(launch)
    }

    fn read(&self, output: &Output) -> Result<Candidate, AiError> {
        let mut texts = Vec::new();
        let mut errors = output.errors.clone();
        let mut is_error = !output.is_success;
        for event in events(&output.text) {
            let item = &event["item"];
            let message = match event["type"].as_str() {
                Some("item.completed") if item["type"] == "agent_message" => {
                    texts.extend(item["text"].as_str().map(String::from));
                    continue;
                }
                Some("turn.failed") => {
                    is_error = true;
                    event["error"]["message"].as_str()
                }
                Some("error") => event["message"].as_str(),
                _ => continue,
            };
            let message = message.unwrap_or_default();
            if !message.starts_with(AGAIN) {
                errors.extend(["\n", message]);
            }
        }
        if is_error {
            return Err(explain(PROGRAM, &errors, output.code));
        }
        Ok(candidate(&texts))
    }

    fn login(&self, _: &[Output]) -> Option<Launch> {
        let mut launch = launch(["login", "status"]);
        launch.arguments.extend(self.store.clone());
        (!self.has_key).then_some(launch)
    }

    /// Its text can hold a part of a key, so only the code counts.
    fn read_login(&self, output: &Output) -> Login {
        match output.code {
            Some(0) => Login::Yes,
            Some(1) => Login::No,
            _ => Login::Unknown,
        }
    }

    fn notes(&self, host: &Host) -> Vec<String> {
        let folder = folder(&host.environment);
        let mut notes = vec![
            format!(
                "cruisectl doesn't use your settings in {}.",
                folder.join("config.toml").display()
            ),
            "Hooks that your organization demands still run, and can see your text.".into(),
        ];
        let mut files = INSTRUCTIONS.iter().map(|name| folder.join(name));
        if let Some(file) = files.find(|file| file.is_file()) {
            notes.push(format!(
                "Codex also reads your own instructions in {}, and its service gets them.",
                file.display()
            ));
        }
        notes
    }
}
