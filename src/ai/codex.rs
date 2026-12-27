//! Codex. It has no list of tools that could be empty, so each one that could read or change
//! something is switched off by its name.

use super::error::explain;
use super::events::{candidate, events};
use super::prompt::prompt;
use super::version::Version;
use super::{AiError, Candidate, Host, Job, Launch, Login, Output, Program, RunFile, Writer};

const PROGRAM: Program = Program::Codex;
/// The real Codex 0.180.0 was asked with these to run a command, to look at a picture, and to
/// write into the folder and outside of it. It did none of that. After a change here or in the
/// versions, ask it again.
const OPTIONS: [&str; 20] = [
    // A setting that this version doesn't know is an error, and not left out.
    "--strict-config",
    "--json",
    "--ephemeral",
    "--ignore-user-config",
    "--ignore-rules",
    "--skip-git-repo-check",
    "--no-subagents",
    // The tool that changes files stays, but refuses each change, since nobody is asked.
    "--sandbox=read-only",
    "--web-search=disabled",
    "--config=approval_policy=\"never\"",
    "--config=features.shell_tool=false",
    "--config=features.view_image=false",
    "--config=features.image_generation=false",
    // With an account, the model could reach other services of the user through these, and
    // read what Codex remembers of other work.
    "--config=features.apps=false",
    "--config=features.memories=false",
    "--config=features.plugins=false",
    "--config=features.remote_plugin=false",
    // Such as those of the user. What a company demands still runs.
    "--config=features.hooks=false",
    "--config=skills.bundled.enabled=false",
    // Otherwise a home folder in Git could add its own.
    "--config=project_doc_max_bytes=0",
];
const FIRST: Version = Version(0, 180, 0);
/// Nobody has looked at the tools of these.
const AFTER: Version = Version(1, 0, 0);
/// Codex takes the first one that is there.
const INSTRUCTIONS: [&str; 2] = ["AGENTS.override.md", "AGENTS.md"];
/// How it says that it tries once more.
const AGAIN: &str = "Reconnecting...";

pub(super) struct Codex {
    pub model: Option<String>,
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

/// Without a folder of ours.
pub(super) fn version() -> Launch {
    Launch {
        run_files: Vec::new(),
        ..launch(["--version"])
    }
}

fn check_version(version: Option<&Output>) -> Result<(), AiError> {
    let version = version.and_then(|version| Version::find(&version.text));
    if version.is_some_and(|version| version >= FIRST && version < AFTER) {
        return Ok(());
    }
    Err(AiError::WrongVersion {
        program: PROGRAM,
        version: version.map(|version| version.to_string()),
        advice: "Stories need Codex 0.180.0 or newer, but not 1.0 yet.",
    })
}

impl Writer for Codex {
    fn version(&self) -> Launch {
        launch(["--version"])
    }

    fn question(&self, answers: &[Output]) -> Result<Option<Launch>, AiError> {
        check_version(answers.first()).map(|()| None)
    }

    /// The shape is in the prompt: `OpenAI` takes only schemas in which no field is optional.
    fn command(&self, job: &Job, _: &[Output], problem: Option<&str>) -> Result<Launch, AiError> {
        let mut launch = launch(["exec"]);
        let options = OPTIONS.into_iter().map(String::from);
        launch.arguments.extend(options);
        let model = self.model.as_ref().map(|model| format!("--model={model}"));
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
        Some(launch(["login", "status"]))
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
        let folder = host.environment.folder("CODEX_HOME", ".codex");
        let mut notes = vec![
            format!(
                "cruisectl doesn't use your settings in {}.",
                folder.join("config.toml").display()
            ),
            "Hooks and servers that your organization demands still run, and can see your text."
                .into(),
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
