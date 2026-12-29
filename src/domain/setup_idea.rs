//! What a repo says about its own setup, so that the user doesn't have to look it up. Whoever
//! may write to the repo writes it, so it only runs after a yes to exactly this command.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Sha;
use super::repo_check::RepoGuides;

/// In characters. The user has to see all of a command before they agree to it.
const LONGEST: usize = 200;

/// Files that name exact versions, with the command that installs them. Only those whose
/// packages end up in the folder: the home folder of a setup is gone after it.
const LOCK_FILES: [(&str, &str); 8] = [
    ("package-lock.json", "npm ci"),
    ("npm-shrinkwrap.json", "npm ci"),
    ("pnpm-lock.yaml", "pnpm install --frozen-lockfile"),
    ("yarn.lock", "yarn install --frozen-lockfile"),
    ("bun.lock", "bun install --frozen-lockfile"),
    ("bun.lockb", "bun install --frozen-lockfile"),
    ("uv.lock", "uv sync --locked"),
    ("composer.lock", "composer install"),
];

/// Others whose packages somebody has to install before the tests. The right command for them
/// depends on more than this file. Cargo, Go and others load what they need by themselves.
const OTHER_LOCK_FILES: [&str; 4] = ["Gemfile.lock", "Pipfile.lock", "pdm.lock", "poetry.lock"];

/// Newer versions of Yarn have this file. They keep the packages in the home folder.
const NEWER_YARN: &str = ".yarnrc.yml";

/// The start of variables that only those who build the container fill in.
const OF_CONTAINERS: [&str; 5] = [
    "${containerEnv:",
    "${containerWorkspaceFolder",
    "${devcontainerId",
    "${localEnv:",
    "${localWorkspaceFolder",
];

/// A setup as a file of the repo has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedSetup {
    /// Its path in the repo.
    pub file: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupIdea {
    Command(SuggestedSetup),
    /// The file has one that can't be suggested.
    Unfit {
        file: String,
        /// Goes on after the name of the file.
        why: String,
    },
    /// Nobody could look whether there is one. Why, for the user.
    Unread(String),
}

/// What the user says to a suggestion. Without an answer, it comes again the next time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupAnswer {
    /// It goes into the settings, as the user saw it.
    Use {
        setup: SuggestedSetup,
        /// What they saw in the settings before.
        instead_of: Option<String>,
    },
    /// Nothing is suggested for this repo any more.
    Never,
}

/// What the root of a repo has on its default branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoRoot {
    /// The names of all files in the root.
    pub files: Vec<String>,
    /// The settings for a container to work in.
    pub devcontainer: Option<DevContainer>,
    pub guides: RepoGuides,
    /// `None` if nobody has pushed anything yet.
    pub head: Option<RepoHead>,
}

/// The default branch of a repo, whatever its name is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoHead {
    pub branch: String,
    pub commit: Sha,
}

impl RepoRoot {
    /// The files that tell of packages which somebody has to install first.
    pub fn lock_files(&self) -> Vec<String> {
        let known = LOCK_FILES.iter().map(|(file, _)| *file);
        let known: Vec<&str> = known.chain(OTHER_LOCK_FILES).collect();
        let files = self.files.iter();
        let files = files.filter(|file| known.contains(&file.as_str()));
        files.cloned().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevContainer {
    /// In the repo.
    pub path: String,
    /// `None` if it can't be read as a text.
    pub text: Option<String>,
}

impl SuggestedSetup {
    /// Whether the user sees every character of it as it is. Beyond ASCII, there are too many
    /// that are blank or look like another one, and a shell doesn't take them for the other.
    pub fn can_be_shown(&self) -> bool {
        let command = &self.command;
        !command.trim().is_empty()
            && command.chars().count() <= LONGEST
            && command.chars().all(|c| c == ' ' || c.is_ascii_graphic())
    }
}

impl SetupIdea {
    /// What people have written for this comes before what a lock file lets guess.
    pub fn of(root: &RepoRoot) -> Option<Self> {
        let container = root.devcontainer.as_ref();
        container.and_then(of_container).or_else(|| of_lock(root))
    }
}

fn of_container(container: &DevContainer) -> Option<SetupIdea> {
    let unfit = |why: &str| {
        Some(SetupIdea::Unfit {
            file: container.path.clone(),
            why: why.into(),
        })
    };
    let text = container.text.as_deref();
    let settings = text.and_then(|text| serde_json::from_str::<Value>(&plain_json(text)).ok());
    let Some(Value::Object(settings)) = settings else {
        return unfit("can't be read");
    };
    let command = match settings.get("postCreateCommand") {
        None | Some(Value::Null) => return None,
        Some(Value::String(command)) => command.trim().to_string(),
        Some(Value::Array(words)) => match words.iter().map(Value::as_str).collect() {
            Some(words) => in_shell(words),
            None => return unfit("has a setup that can't be read"),
        },
        Some(Value::Object(_)) => return unfit("has several commands as its setup"),
        Some(_) => return unfit("has a setup that can't be read"),
    };
    if command.is_empty() {
        return None;
    }
    if OF_CONTAINERS.iter().any(|name| command.contains(name)) {
        return unfit("has a setup that only works in its container");
    }
    let setup = SuggestedSetup {
        file: container.path.clone(),
        command,
    };
    if setup.can_be_shown() {
        Some(SetupIdea::Command(setup))
    } else if setup.command.chars().count() > LONGEST {
        unfit(&format!("has a setup with more than {LONGEST} characters"))
    } else if setup.command.contains(['\n', '\r']) {
        unfit("has a setup with several lines")
    } else {
        unfit("has a setup with more than visible ASCII characters and spaces")
    }
}

/// None if several tools have one: nobody can say then what the tests need.
fn of_lock(root: &RepoRoot) -> Option<SetupIdea> {
    let has = |name: &str| root.files.iter().any(|file| file == name);
    let mut found = LOCK_FILES.iter().filter(|(file, _)| has(file));
    let (file, command) = found.next()?;
    let is_newer_yarn = *file == "yarn.lock" && has(NEWER_YARN);
    if is_newer_yarn || found.any(|(_, other)| other != command) {
        return None;
    }
    Some(SetupIdea::Command(SuggestedSetup {
        file: (*file).into(),
        command: (*command).into(),
    }))
}

/// The words as one command of a shell, so that each stays a word of its own.
fn in_shell(words: Vec<&str>) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_-./:=@%+,".contains(c);
    let quoted = words.into_iter().map(|word| {
        if !word.is_empty() && word.chars().all(is_plain) {
            word.to_string()
        } else {
            format!("'{}'", word.replace('\'', r"'\''"))
        }
    });
    quoted.collect::<Vec<_>>().join(" ")
}

/// The settings of containers may have comments, and a comma after the last entry.
fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Where a comma stands that nothing but space has followed yet.
    let mut comma = None;
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    while let Some(c) = rest.chars().next() {
        let length = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.find("*/").map_or(rest.len(), |end| end + 4)
        } else {
            let length = if c == '"' { string(rest) } else { c.len_utf8() };
            if matches!(c, ']' | '}')
                && let Some(at) = comma
            {
                out.remove(at);
            }
            if !c.is_whitespace() {
                comma = (c == ',').then_some(out.len());
            }
            out.push_str(&rest[..length]);
            length
        };
        rest = &rest[length..];
    }
    out
}

/// How long the string at the start of the text is, with its quotes.
fn string(text: &str) -> usize {
    let mut is_escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests;
