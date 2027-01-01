//! Claude Code.

use std::fs;
use std::sync::Arc;

use serde_json::Value;

use super::about::{About, IsSet, UPDATE};
use super::error::explain;
use super::events::candidate;
use super::prompt::{RULES, prompt};
use super::run::model_options;
use super::{AiError, Candidate, Choice, Host, Job, Launch, Login, Output, Program, Writer};

pub(super) const ABOUT: About = About {
    name: "Claude Code",
    command: "claude",
    login_command: "claude auth login",
    login_for_us: None,
    is_usual: true,
    receiver: "Anthropic, or the service you logged in to",
    has_providers: false,
    own: &["CLAUDE_CONFIG_DIR"],
    risky: &[
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_MODEL",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
    ],
    never: &["CLAUDE_"],
    logins: &[
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_SKIP_",
        "CLAUDE_CODE_USE_",
    ],
    elsewhere,
    usual_place: None,
    if_outdated: UPDATE,
    version,
    writer: Some(|_, choice| {
        let model = choice.model.clone();
        Ok(Arc::new(Claude { model }))
    }),
};

/// Each of these sends Claude Code to another service.
const SERVICES: [&str; 9] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_UNIX_SOCKET",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_GATEWAY",
    "CLAUDE_CODE_USE_MANTLE",
    "CLAUDE_CODE_USE_VERTEX",
];
/// These only count together with one of the switches above.
const ADDRESSES: [&str; 6] = [
    "ANTHROPIC_AWS_BASE_URL",
    "ANTHROPIC_BEDROCK_BASE_URL",
    "ANTHROPIC_BEDROCK_MANTLE_BASE_URL",
    "ANTHROPIC_FOUNDRY_BASE_URL",
    "ANTHROPIC_GOOGLE_CLOUD_BASE_URL",
    "ANTHROPIC_VERTEX_BASE_URL",
];

/// Leaves out everything that the user or a folder adds, but keeps the login.
/// `--bare` would leave out more, but only takes an API key.
const WITHOUT_EXTRAS: [&str; 7] = [
    "--safe-mode",
    "--restricted",
    "--tools",
    "",
    "--strict-mcp-config",
    "--permission-prompts",
    "none",
];
const OPTIONS: [&str; 5] = [
    "--no-chrome",
    "--disable-slash-commands",
    "--no-session-persistence",
    "--output-format",
    "json",
];

pub(super) struct Claude {
    pub model: Option<String>,
}

impl Claude {
    fn launch<const N: usize>(arguments: [&str; N]) -> Launch {
        Launch {
            variables: vec![("DISABLE_AUTOUPDATER", "1".into())],
            ..Launch::question(arguments)
        }
    }

    /// With everything left out as in a real run.
    fn question<const N: usize>(words: [&str; N]) -> Launch {
        let mut launch = Self::launch([]);
        let arguments = WITHOUT_EXTRAS.into_iter().chain(words);
        launch.arguments = arguments.map(String::from).collect();
        launch
    }
}

fn elsewhere(is_set: IsSet<'_>, _: &Choice) -> Vec<String> {
    let mut found: Vec<_> = SERVICES.into_iter().filter(|name| is_set(name)).collect();
    if found.iter().any(|name| name.contains("_USE_")) {
        found.extend(ADDRESSES);
    }
    found.into_iter().map(String::from).collect()
}

/// The names under which these settings name another service. Nothing else of them is kept.
fn in_settings(settings: &Value) -> Vec<&'static str> {
    let is_set = |name: &&str| settings["env"].get(name).is_some();
    SERVICES.into_iter().filter(is_set).collect()
}

/// It is the same without any folder of ours.
pub(super) fn version() -> Launch {
    Claude::question(["--version"])
}

impl Writer for Claude {
    fn version(&self) -> Launch {
        version()
    }

    fn command(&self, job: &Job, _: &[Output], problem: Option<&str>) -> Result<Launch, AiError> {
        let schema = job.shape.schema().to_string();
        let model = model_options(self.model.as_deref(), "--effort");
        let ours = ["--json-schema", &schema, "--system-prompt", RULES];
        let arguments = [&["-p"], WITHOUT_EXTRAS.as_slice(), &OPTIONS, &ours].concat();
        Ok(Launch {
            arguments: arguments
                .into_iter()
                .map(String::from)
                .chain(model)
                .collect(),
            input: prompt(job, false, problem),
            ..Self::launch([])
        })
    }

    /// A failed login can come with exit code 0 and `"subtype": "success"`.
    fn read(&self, output: &Output) -> Result<Candidate, AiError> {
        // Its own tries for the schema were in vain. That is an answer beside
        // it, whatever the exit code says.
        const GAVE_UP: &str = "error_max_structured_output_retries";
        let result: Value = serde_json::from_str(output.text.trim()).unwrap_or_default();
        let text = result["result"].as_str().unwrap_or_default();
        let is_error = result["is_error"].as_bool();
        if result["subtype"] == GAVE_UP {
            return Ok(candidate(&[text.into()]));
        }
        if !output.is_success || is_error == Some(true) {
            let said = format!("{text}\n{}", output.errors);
            return Err(explain(Program::Claude, &said, output.code));
        }
        if is_error.is_none() {
            return Err(AiError::Unusable(Program::Claude));
        }
        let mut candidate = candidate(&[text.into()]);
        let structured = result.get("structured_output").cloned();
        candidate.values.extend(structured);
        Ok(candidate)
    }

    fn login(&self, _: &[Output]) -> Option<Launch> {
        Some(Self::question(["auth", "status"]))
    }

    fn read_login(&self, output: &Output) -> Login {
        match output.code {
            Some(0) => Login::Yes,
            Some(1) => Login::No,
            _ => Login::Unknown,
        }
    }

    /// Only the names of settings are read, never what is in them.
    fn notes(&self, host: &Host) -> Vec<String> {
        let folder = host.environment.folder("CLAUDE_CONFIG_DIR", ".claude");
        let file = folder.join("settings.json");
        let mut notes = vec![format!(
            "cruisectl doesn't use your settings in {}.",
            file.display()
        )];
        let settings = fs::read_to_string(&file).unwrap_or_default();
        let settings: Value = serde_json::from_str(&settings).unwrap_or_default();
        let names = in_settings(&settings);
        if !names.is_empty() {
            notes.push(format!(
                "They name another service in {}. Your text would not go there, but to the \
                 service of your login.",
                names.join(", ")
            ));
        }
        notes
    }
}
