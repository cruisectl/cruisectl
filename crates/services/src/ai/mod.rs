//! Asks an AI program that the user already has for one answer as JSON. There
//! is no conversation, and the program gets no tools.

mod about;
mod address;
mod antigravity;
mod claude;
mod codex;
mod codex_company;
mod copilot;
mod environment;
mod error;
mod events;
mod folder;
mod gaps;
mod group;
mod hints;
mod improve;
mod kept;
pub mod local;
mod local_answer;
mod open_code;
mod open_code_settings;
mod place;
mod process;
mod programs;
mod prompt;
mod report;
mod rules;
mod run;
mod services;
mod shape;
mod slides;
mod split;
mod status;
mod story;
mod suggest;
mod talk;
mod tidy;
mod user_settings;
mod version;

#[cfg(test)]
pub(crate) mod tests;

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

pub(crate) use about::UPDATE;
pub use environment::{Environment, Installed};
pub use error::AiError;
pub(crate) use events::objects_in;
pub(crate) use hints::changed_lines;
pub use hints::{BadHints, ToReviewWithHints, hints_job, read_hints};
pub use improve::{ImproveAsk, Improved, LONGEST_TO_IMPROVE, improve_job, read_improved};
pub use place::{Models, Ollama, Place};
pub use programs::Programs;
pub(crate) use prompt::start;
pub use prompt::{cut_end, length, quote, with_texts};
pub use report::{
    BadReport, MOST_TO_TELL, for_each_text, read_report, report_job, whole_texts_of_report,
};
pub use rules::{RulesJob, read_rules, rules_job};
pub use run::run;
pub(crate) use run::{is_model, model_options};
pub use services::Service;
pub use shape::{Field, Shape};
pub use slides::{
    BadSlides, MOST_SLIDES, StoryForSlide, TextsForSlides, read_slides, slides_job,
    whole_texts_of_slides,
};
pub use split::{BadSplit, SplitFacts, ToSplit, read_split, split_job};
pub use status::version_question;
pub use status::{Login, Status, status};
pub use story::{BadStory, StoryAsk, WrittenStory, read_raw, read_story, story_job};
pub use suggest::{Backlog, BadIdeas, Known, Whole, ideas_job, read_ideas};
#[cfg(test)]
pub(crate) use tidy::tests::{LEADING_ASTRAY, assert_leads_nobody_astray};
pub(crate) use tidy::tidy_line;
pub use version::Version;

use about::About;
use place::Wanted;

/// An AI program that cruisectl can ask, the default first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Claude,
    Copilot,
    OpenCode,
    Codex,
    Antigravity,
}

/// Outside of `impl`, so that already `cargo check` says if it has another length.
const ALL: [Program; 5] = {
    let mut all = [Program::Claude; 5];
    let mut last = 0;
    while let Some(next) = all[last].next() {
        last += 1;
        all[last] = next;
    }
    assert!(last + 1 == all.len(), "one is missing");
    all
};

impl Program {
    /// In the order of [`Program::next`], so that none is forgotten.
    pub const ALL: [Self; 5] = ALL;

    /// The one after it. Only the last one has none.
    const fn next(self) -> Option<Self> {
        match self {
            Self::Claude => Some(Self::Copilot),
            Self::Copilot => Some(Self::OpenCode),
            Self::OpenCode => Some(Self::Codex),
            Self::Codex => Some(Self::Antigravity),
            Self::Antigravity => None,
        }
    }

    fn about(self) -> &'static About {
        match self {
            Self::Claude => &claude::ABOUT,
            Self::Copilot => &copilot::ABOUT,
            Self::OpenCode => &open_code::ABOUT,
            Self::Codex => &codex::ABOUT,
            Self::Antigravity => &antigravity::ABOUT,
        }
    }

    /// The one that is called this in a terminal and in the settings.
    pub fn named(command: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|program| program.command() == command)
    }

    /// Those that write stories if the settings name none.
    pub fn usual() -> impl Iterator<Item = Self> {
        let all = Self::ALL.into_iter();
        all.filter(|program| program.about().is_usual)
    }

    /// Whether it can write and check stories. Others are only there for agents.
    #[cfg(test)]
    pub fn writes_stories(self) -> bool {
        self.about().writer.is_some()
    }

    pub fn name(self) -> &'static str {
        self.about().name
    }

    /// What it is called in a terminal.
    pub fn command(self) -> &'static str {
        self.about().command
    }

    pub fn login_command(self) -> &'static str {
        self.about().login_command
    }

    /// Who gets a text if nobody has set another service, in words for the user.
    pub fn receiver(self) -> &'static str {
        self.about().receiver
    }

    /// Whether the name of a model begins with the provider that gets the text.
    pub fn has_providers(self) -> bool {
        self.about().has_providers
    }
}

/// What the user chose in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub program: Program,
    /// Without one, the program uses its own default. `OpenCode` needs one, with
    /// its provider, such as `ollama/qwen3:8b`.
    pub model: Option<String>,
    pub allowed: Vec<Program>,
    /// Other services than the program's own that the user agreed to. An error
    /// about one that is missing has them in the form that belongs here.
    pub services: Vec<Service>,
    /// Names of variables that are passed on, for people who log in with a key.
    pub variables: Vec<String>,
}

/// What the program should write.
pub struct Job {
    /// Our own words. Text from anywhere else belongs into `data`.
    pub instructions: String,
    /// Anything that other people wrote. The program gets it as JSON.
    pub data: Value,
    pub shape: Shape,
}

/// Where macOS keeps the profiles of an organization, for all users, and in a folder of each
/// user for this one. Other systems have no such folder.
pub const PROFILES: &str = "/Library/Managed Preferences";

/// Where and how long programs run.
pub struct Host {
    pub environment: Environment,
    /// A folder of this user only, for nothing else. Each run gets a folder of
    /// its own in it, and the login for Copilot stays there.
    pub folder: PathBuf,
    /// Where the programs look for what an organization has set on this computer.
    pub company: PathBuf,
    /// The same for profiles of macOS: [`PROFILES`].
    pub profiles: PathBuf,
    pub limits: Limits,
    /// Says whether a model of Ollama runs on this computer.
    pub models: Arc<dyn Models>,
}

/// The most time that one answer of a service takes, with everything before it.
pub const LONGEST_ANSWER: Duration = Duration::from_secs(3 * 60);
/// The same for a model on this computer. Without a graphics card, it can think about a
/// story for many minutes.
pub const LONGEST_HERE: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// For everything until the answer is there, with the second try.
    pub answer: Duration,
    /// The same if the model runs on this computer.
    pub here: Duration,
    /// For each question about the program itself, such as its version.
    pub status: Duration,
    /// Between SIGINT and SIGTERM.
    pub interrupt: Duration,
    /// Between SIGTERM and SIGKILL.
    pub terminate: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            answer: LONGEST_ANSWER,
            here: LONGEST_HERE,
            status: Duration::from_secs(10),
            interrupt: Duration::from_secs(5),
            terminate: Duration::from_secs(2),
        }
    }
}

/// The text is confidential, so `Debug` leaves it out.
#[derive(Clone, PartialEq)]
pub enum Answer {
    /// Has the shape that the job asked for.
    Checked(Value),
    /// Had another shape twice. The user may still find it useful.
    Raw(String),
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Checked(_) => "Checked(***)",
            Self::Raw(_) => "Raw(***)",
        })
    }
}

#[derive(Debug)]
pub struct Reply {
    pub answer: Answer,
    /// Variables with another login or fewer safeguards that are set, but that
    /// the program did not get.
    pub left_out: Vec<&'static str>,
}

/// How to start a program once. It holds the prompt, so it has no `Debug`.
#[derive(Default)]
struct Launch {
    arguments: Vec<String>,
    /// In addition to those of the user that the program may see.
    variables: Vec<(&'static str, OsString)>,
    /// Variables that name something in the folder of the run.
    run_files: Vec<(&'static str, &'static str, RunFile)>,
    /// What the files `key-1`, `key-2` and so on hold, beside the folder where
    /// the program starts.
    keys: Vec<String>,
    input: String,
    /// Files in which the program keeps what it was told. They are removed
    /// before and after.
    traces: Vec<PathBuf>,
    /// Held during the run, so that it doesn't remove the traces of another.
    lock: Option<PathBuf>,
}

/// What is in the folder of a run before the program starts.
enum RunFile {
    /// Nothing yet.
    New,
    EmptyFolder,
    /// A folder with only this one in it, which can't be written to.
    ClosedFolder(&'static str),
    /// A file that only this user can read.
    Text(String),
}

impl Launch {
    /// A question about the program itself.
    fn question<const N: usize>(arguments: [&str; N]) -> Self {
        Self {
            arguments: arguments.map(String::from).to_vec(),
            ..Self::default()
        }
    }
}

/// What a program said. It has no `Debug` for the same reason.
struct Output {
    is_success: bool,
    code: Option<i32>,
    text: String,
    errors: String,
}

/// An answer that nobody has checked yet.
struct Candidate {
    /// Everything that could be meant, the best guess last.
    values: Vec<Value>,
    /// All of it, for a draft.
    text: String,
}

/// How to talk to one of the programs.
trait Writer: Send + Sync {
    /// Asks for the version, which is always the first question.
    fn version(&self) -> Launch;

    /// What else has to be asked before the run, one after the other, knowing
    /// the answers so far. The version comes first.
    fn question(&self, answers: &[Output]) -> Result<Option<Launch>, AiError> {
        let _ = answers;
        Ok(None)
    }

    /// Other services in files of the user that are known before any question.
    fn services(&self) -> Result<Vec<Service>, AiError> {
        Ok(Vec::new())
    }

    /// The model that gets the text, if only Ollama knows where it runs.
    fn wanted(&self, answers: &[Output]) -> Result<Option<Wanted>, AiError> {
        let _ = answers;
        Ok(None)
    }

    /// `problem` says what was wrong with the answer before.
    fn command(
        &self,
        job: &Job,
        answers: &[Output],
        problem: Option<&str>,
    ) -> Result<Launch, AiError>;

    /// What the output means. This can take a moment, so it may not be called
    /// where others wait.
    fn read(&self, output: &Output) -> Result<Candidate, AiError>;

    /// Finds what would stop a run, knowing all answers.
    fn check(&self, answers: &[Output]) -> Result<(), AiError> {
        let _ = answers;
        Ok(())
    }

    /// Asks if the user is logged in, if the program can say so.
    fn login(&self, answers: &[Output]) -> Option<Launch>;

    fn read_login(&self, output: &Output) -> Login;

    /// What the user should know about this program.
    fn notes(&self, host: &Host) -> Vec<String>;
}
