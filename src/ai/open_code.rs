//! `OpenCode`, whose versions 1 and 2 have other options and settings.

use std::ffi::OsString;
use std::sync::Arc;

use serde_json::Value;

use super::about::{About, IsSet, UPDATE};
use super::error::explain;
use super::events::{candidate, events};
use super::open_code_settings::{AGENT, of_version_1, of_version_2};
use super::place::{Form, Server, UNREAD, Wanted, wanted};
use super::prompt::prompt;
use super::services::Service;
use super::user_settings::{Provider, with_one_model};
use super::version::Version;
use super::{
    AiError, Candidate, Choice, Environment, Host, Job, Launch, Login, Output, Program, RunFile,
    Writer,
};
use super::{services, user_settings};

const PROGRAM: Program = Program::OpenCode;
pub(super) const ABOUT: About = About {
    name: "OpenCode",
    command: "opencode",
    login_command: "opencode auth login",
    login_for_us: None,
    is_usual: true,
    receiver: "the provider of its model",
    has_providers: true,
    own: &[],
    risky: &[
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "OPENROUTER_API_KEY",
        "GEMINI_API_KEY",
        "GOOGLE_GENERATIVE_AI_API_KEY",
        "MISTRAL_API_KEY",
        "GROQ_API_KEY",
        "XAI_API_KEY",
        "DEEPSEEK_API_KEY",
        "GITHUB_TOKEN",
        "AWS_ACCESS_KEY_ID",
        "OPENCODE_API_KEY",
        "OPENCODE_CONFIG",
        "OPENCODE_CONFIG_DIR",
        "OPENCODE_CONFIG_CONTENT",
        "OPENCODE_PERMISSION",
    ],
    never: &["OPENCODE_"],
    logins: &["OPENCODE_API_KEY"],
    elsewhere,
    usual_place: None,
    if_outdated: UPDATE,
    version,
    writer: Some(|host, choice| Ok(Arc::new(OpenCode::new(host, choice)?))),
};
const FALLBACK: &str = "Falling back to default agent";
/// Version 1 finds no settings of the user in there. The login is not in this
/// folder.
///
/// It gets a package for plugins from npm, more than 100 MB in newer versions, for each folder
/// with settings that it can write to. It has no setting against that.
const NO_SETTINGS_OF_1: (&str, &str, RunFile) = (
    "XDG_CONFIG_HOME",
    "config",
    RunFile::ClosedFolder("opencode"),
);
/// Otherwise `~/.opencode` would be another such folder. Only `OpenCode` itself reads this
/// variable, so what else needs the user's home still finds it.
const NO_HOME_OF_1: (&str, &str, RunFile) = ("OPENCODE_TEST_HOME", "home", RunFile::EmptyFolder);
/// The same for version 2.
const NO_SETTINGS_OF_2: (&str, &str, RunFile) =
    ("OPENCODE_CONFIG_DIR", "settings", RunFile::EmptyFolder);
/// Without it, `OpenCode` asks a server for a new list of the models of all services at almost
/// every start.
const NO_NEW_LIST: &str = "OPENCODE_DISABLE_MODELS_FETCH";
/// The first that waits for its own output. Those before it end when the model is done, often
/// without having printed its answer, and call that a success.
const FIRST_OF_1: Version = Version(1, 17, 0);
/// Before it, `websearch.use` was not a policy, and so ignored. `tool.use` and
/// `mcp.use` are older.
const FIRST_OF_2: Version = Version(2, 2, 6);

/// Linux takes at most 128 KiB for one variable.
const MOST: usize = 120 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Release {
    One,
    Two,
}

/// Refuses versions that nobody has looked at, since safeguards may be missing.
pub(super) fn release(output: &Output) -> Result<Release, AiError> {
    let version = Version::find(&output.text);
    let refuse = |advice| AiError::WrongVersion {
        program: PROGRAM,
        version: version.map(|version| version.to_string()),
        advice,
    };
    match version {
        Some(version @ Version(1, ..)) if version >= FIRST_OF_1 => Ok(Release::One),
        Some(version @ Version(2, ..)) if version >= FIRST_OF_2 => Ok(Release::Two),
        Some(Version(1, ..)) => Err(refuse("Update it to 1.17.0 or newer and try again.")),
        Some(Version(2, ..)) => Err(refuse("Update it to 2.2.6 or newer and try again.")),
        _ => Err(refuse("cruisectl knows OpenCode 1 and 2.")),
    }
}

pub(super) struct OpenCode {
    /// Always named, or a text could go to another service by accident.
    model: String,
    provider: String,
    choice: Choice,
    environment: Environment,
}

impl OpenCode {
    pub fn new(host: &Host, choice: &Choice) -> Result<Self, AiError> {
        let model = choice.model.clone().ok_or(AiError::NoModel(PROGRAM))?;
        let provider = match model.split_once('/') {
            Some((provider, name)) if !name.is_empty() => provider.to_string(),
            _ => return Err(AiError::BadModel(model)),
        };
        Ok(Self {
            model,
            provider,
            choice: choice.clone(),
            environment: host.environment.clone(),
        })
    }

    /// What the user and an organization have set for the provider.
    fn found(&self, answers: &[Output]) -> Result<Found, AiError> {
        let version = answers.first().ok_or(AiError::Unusable(PROGRAM))?;
        let release = release(version)?;
        let chosen = (self.provider.as_str(), self.model_name());
        let provider = user_settings::provider(&self.environment, chosen, release)?;
        let said = match release {
            Release::One => Some(vec![resolved(answers.get(1))?]),
            Release::Two => answers.get(1).and_then(sources),
        };
        Ok(Found {
            release,
            provider,
            said,
        })
    }

    fn model_name(&self) -> &str {
        self.model.split_once('/').map_or("", |(_, model)| model)
    }

    /// The settings for a run. Those of the user are not seen by `OpenCode`, so
    /// it gets the chosen provider from us. Nothing of it is in an argument.
    /// Fails if the user hasn't agreed to an address in it.
    fn settings(&self, answers: &[Output]) -> Result<(Release, Provider), AiError> {
        let found = self.found(answers)?;
        let all = found.settings(&self.provider);
        services::check(
            &self.addresses(all.iter().map(|(_, one)| *one))?,
            &self.choice,
        )?;
        let ours = match found.release {
            Release::One => {
                let said = found.said.iter().flatten();
                let servers: Vec<_> = said.flat_map(servers).collect();
                of_version_1(&self.model, &self.provider, &servers)
            }
            Release::Two => of_version_2(&self.provider),
        };
        let form = all.first().map_or(Form::One, |(form, _)| *form);
        let wanted = self.wanted_in(&found)?;
        let Found {
            release,
            mut provider,
            ..
        } = found;
        if let Some(Wanted {
            model,
            server: Server::Here(port),
        }) = wanted
        {
            provider.describe_ollama((&self.provider, &model), port, form);
        }
        if let Value::Object(ours) = ours {
            provider.settings.extend(ours);
        }
        if Value::from(provider.settings.clone()).to_string().len() > MOST {
            let provider = self.provider.clone();
            return Err(AiError::LargeSettings { provider });
        }
        Ok((release, provider))
    }

    /// For questions, which don't need to know the user's provider.
    fn without_provider(&self, release: Release) -> Value {
        match release {
            Release::One => of_version_1(&self.model, &self.provider, &[]),
            Release::Two => of_version_2(&self.provider),
        }
    }

    fn addresses<'a>(&self, all: impl Iterator<Item = &'a Value>) -> Result<Vec<Service>, AiError> {
        let place = format!("provider.{}", self.provider);
        let mut found = Vec::new();
        for provider in all {
            found.extend(services::in_settings(PROGRAM, &place, provider)?);
        }
        found.dedup();
        Ok(found)
    }

    fn wanted_in(&self, found: &Found) -> Result<Option<Wanted>, AiError> {
        let model = self.model_name();
        let settings = found.settings(&self.provider).into_iter();
        // The other models don't get the text.
        let settings: Vec<_> = settings
            .map(|(form, one)| (form, with_one_model(one, model)))
            .collect();
        let addresses = self.addresses(settings.iter().map(|(_, one)| one))?;
        let addresses = addresses.into_iter();
        let addresses: Vec<_> = addresses.filter_map(|one| one.address).collect();
        let wanted = wanted((&self.provider, model), &settings, &addresses);
        Ok(wanted.map(|wanted| Wanted {
            server: match found.said {
                Some(_) => wanted.server,
                None => Server::Unclear(UNREAD),
            },
            ..wanted
        }))
    }

    fn arguments(&self, release: Release) -> Vec<String> {
        let own = match release {
            // Without plugins from outside.
            Release::One => "--pure",
            // Otherwise a server that already runs is used, with its settings.
            Release::Two => "--standalone",
        };
        vec![
            "run".into(),
            own.into(),
            "--format=json".into(),
            // Without one, a model would get the text to find a title.
            "--title=cruisectl".into(),
            format!("--agent={AGENT}"),
            format!("--model={}", self.model),
        ]
    }
}

struct Found {
    release: Release,
    provider: Provider,
    /// What `OpenCode` says itself. What an organization adds comes from here. Version 1 has
    /// put all of it together, and version 2 has one for each place. That one is only asked
    /// about a model of Ollama, and `None` if it gave no clear answer.
    said: Option<Vec<Value>>,
}

impl Found {
    /// All settings of the provider, each from another place and with the form it has there.
    fn settings(&self, provider: &str) -> Vec<(Form, &Value)> {
        let ours = Form::ALL.map(|form| {
            let settings = self.provider.settings.get(form.place())?;
            Some((form, settings.get(provider)?))
        });
        let said = self.said.iter().flatten();
        let more = said.flat_map(|said| {
            Form::ALL.map(|form| Some((form, said.get(form.place())?.get(provider)?)))
        });
        ours.into_iter().chain(more).flatten().collect()
    }
}

/// Each provider has a variable of its own for this.
fn elsewhere(_: IsSet<'_>, choice: &Choice) -> Vec<String> {
    let model = choice.model.as_deref().unwrap_or_default();
    let provider = model.split('/').next().unwrap_or_default();
    let name = provider.to_uppercase().replace(['-', '.'], "_");
    vec![format!("{name}_BASE_URL")]
}

/// Without options, since nobody knows yet which ones it has.
fn version() -> Launch {
    let mut launch = Launch::question(["--version"]);
    launch.variables = alone();
    launch
}

impl Writer for OpenCode {
    fn version(&self) -> Launch {
        let mut launch = version();
        launch
            .run_files
            .extend([NO_SETTINGS_OF_1, NO_SETTINGS_OF_2]);
        launch
    }

    fn question(&self, answers: &[Output]) -> Result<Option<Launch>, AiError> {
        let [version] = answers else {
            return Ok(None);
        };
        let release = release(version)?;
        if release == Release::Two {
            // For all others, the user reads that cruisectl can't know it.
            let is_asked = self.wanted(answers)?.is_some();
            return Ok(is_asked.then(|| Launch {
                arguments: ["debug", "config", "--standalone"]
                    .map(String::from)
                    .to_vec(),
                ..launch(release, &self.without_provider(release))
            }));
        }
        user_settings::refuse_tool_files(&self.environment)?;
        user_settings::refuse_home_settings(&self.environment)?;
        Ok(Some(Launch {
            arguments: ["--pure", "debug", "config"].map(String::from).to_vec(),
            ..launch(release, &self.without_provider(release))
        }))
    }

    fn command(
        &self,
        job: &Job,
        answers: &[Output],
        problem: Option<&str>,
    ) -> Result<Launch, AiError> {
        let (release, provider) = self.settings(answers)?;
        let mut launch = Launch {
            arguments: self.arguments(release),
            input: prompt(job, true, problem),
            keys: provider.keys,
            ..launch(release, &provider.settings.into())
        };
        let wanted = self.wanted(answers)?;
        if wanted.is_some_and(|wanted| wanted.is_here()) {
            launch.variables.extend(self.environment.no_proxy_here());
        } else {
            // It might not know a new model of a service otherwise.
            launch.variables.retain(|(name, _)| *name != NO_NEW_LIST);
        }
        Ok(launch)
    }

    fn wanted(&self, answers: &[Output]) -> Result<Option<Wanted>, AiError> {
        self.wanted_in(&self.found(answers)?)
    }

    fn read(&self, output: &Output) -> Result<Candidate, AiError> {
        let mut texts = Vec::new();
        let mut errors = output.errors.clone();
        let mut is_error = !output.is_success;
        for event in events(&output.text) {
            match event["type"].as_str() {
                Some("text") => texts.extend(event["part"]["text"].as_str().map(String::from)),
                Some("error") => {
                    is_error = true;
                    let error = &event["error"];
                    let parts = [&error["name"], &error["message"], &error["data"]["message"]];
                    let words = parts.into_iter().filter_map(Value::as_str);
                    errors.extend(words.flat_map(|word| ["\n", word]));
                }
                _ => {}
            }
        }
        // It only warns if it can't use our agent, and then has tools. A model
        // may write these words, but only inside of an event.
        let lines = output.errors.lines().chain(output.text.lines());
        let mut lines = lines.filter(|line| !line.starts_with('{'));
        if lines.any(|line| line.contains(FALLBACK)) {
            return Err(AiError::WrongVersion {
                program: PROGRAM,
                version: None,
                advice: "It didn't use the agent without tools. Update it and try again.",
            });
        }
        if is_error {
            return Err(explain(PROGRAM, &errors, output.code));
        }
        Ok(candidate(&texts))
    }

    fn check(&self, answers: &[Output]) -> Result<(), AiError> {
        self.settings(answers).map(|_| ())
    }

    fn login(&self, answers: &[Output]) -> Option<Launch> {
        let release = release(answers.first()?).ok()?;
        let arguments: &[&str] = match release {
            Release::One => &["--pure", "auth", "list"],
            // Without `--standalone`, a server would start and stay.
            Release::Two => &["auth", "list", "--format=json", "--standalone"],
        };
        Some(Launch {
            arguments: arguments.iter().map(ToString::to_string).collect(),
            ..launch(release, &self.without_provider(release))
        })
    }

    /// Without a login, a local model may still work.
    fn read_login(&self, output: &Output) -> Login {
        let logins = serde_json::from_str::<Value>(&output.text).ok();
        let has_login = match logins.as_ref().and_then(Value::as_array) {
            Some(logins) => !logins.is_empty(),
            None => has_credentials(&output.text) || has_credentials(&output.errors),
        };
        if output.is_success && has_login {
            Login::Yes
        } else {
            Login::Unknown
        }
    }

    fn notes(&self, host: &Host) -> Vec<String> {
        let data = host.environment.folder("XDG_DATA_HOME", ".local/share");
        vec![
            format!(
                "OpenCode 2 keeps what was said, with your text, in {}. OpenCode 1 keeps nothing \
                 there but its login and its logs.",
                data.join("opencode").display()
            ),
            "Settings and policies of your organization win over those of cruisectl.".into(),
        ]
    }
}

/// The last line is such as `2 credentials`.
fn has_credentials(text: &str) -> bool {
    let words: Vec<_> = text.split_whitespace().collect();
    let is_some =
        |pair: &[&str]| pair[1] == "credentials" && pair[0].parse().is_ok_and(|n: u32| n > 0);
    words.windows(2).any(is_some)
}

/// Everything but the arguments that every start has.
fn launch(release: Release, settings: &Value) -> Launch {
    let mut launch = Launch {
        variables: alone(),
        ..Launch::default()
    };
    let settings = settings.to_string().into();
    launch.variables.push(("OPENCODE_CONFIG_CONTENT", settings));
    match release {
        // Its sessions go with the folder of the run. The login is not in it.
        Release::One => launch.run_files.extend([
            ("OPENCODE_DB", "opencode.db", RunFile::New),
            NO_SETTINGS_OF_1,
            NO_HOME_OF_1,
        ]),
        Release::Two => launch.run_files.push(NO_SETTINGS_OF_2),
    }
    launch
}

/// Leaves out what folders and Claude Code add, and doesn't ask a server for anything.
fn alone() -> Vec<(&'static str, OsString)> {
    let names = [
        "OPENCODE_DISABLE_PROJECT_CONFIG",
        "OPENCODE_DISABLE_CLAUDE_CODE",
        "OPENCODE_DISABLE_AUTOUPDATE",
        NO_NEW_LIST,
    ];
    names.map(|name| (name, "1".into())).to_vec()
}

/// All settings that version 1 would use, with the secrets replaced.
fn resolved(output: Option<&Output>) -> Result<Value, AiError> {
    let unknown = AiError::WrongVersion {
        program: PROGRAM,
        version: None,
        advice: "It doesn't say which MCP servers it would start, so it got nothing. Update it \
                 and try again.",
    };
    let Some(output) = output else {
        return Err(unknown);
    };
    if !output.is_success {
        return Err(explain(PROGRAM, &output.errors, output.code));
    }
    let settings: Value = serde_json::from_str(output.text.trim()).unwrap_or_default();
    settings.is_object().then_some(settings).ok_or(unknown)
}

/// The settings that version 2 would use from each place, with the secrets replaced. `None`
/// if any of it isn't clear.
fn sources(output: &Output) -> Option<Vec<Value>> {
    let all: Vec<Value> = serde_json::from_str(output.text.trim()).ok()?;
    let all = all.iter().filter(|one| one["type"] != "directory");
    let settings = all.map(|one| one.get("info").filter(|info| info.is_object()).cloned());
    settings
        .collect::<Option<_>>()
        .filter(|_| output.is_success)
}

fn servers(settings: &Value) -> Vec<String> {
    let servers = settings["mcp"].as_object();
    servers
        .map(|all| all.keys().cloned().collect())
        .unwrap_or_default()
}
