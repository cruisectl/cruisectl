//! Why an agent can't start in a terminal, in words for the user.

use std::path::PathBuf;

use crate::ai::{AiError, Program};
use crate::clean::clean;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LiveError {
    /// Something is wrong with the chosen program or model.
    #[error(transparent)]
    Choice(#[from] AiError),
    /// In a terminal, a repo could start programs through it.
    #[error(
        "{} can't work in a terminal of cruisectl yet: it would start programs that a repo names. \
         Let it build the story by itself, or choose another AI program.",
        .0.name()
    )]
    OnlyByItself(Program),
    /// Our settings are what keeps it safe, and it only gets those in the sandbox.
    #[error(
        "{} only works in the sandbox of cruisectl, which needs Linux. Choose another AI program.",
        .0.name()
    )]
    NeedsSandbox(Program),
    /// It has this name.
    #[error("{0} can't work in a terminal of cruisectl yet. Choose another AI program.")]
    NotYet(String),
    #[error(
        "{} is set to use another service, in {setting}. An agent in a terminal can only use the \
         program's own one so far. Choose another AI program, or remove that setting.",
        program.name()
    )]
    OtherService { program: Program, setting: String },
    /// It would take one that nobody chose.
    #[error(
        "{} needs a model with its service in your settings, such as anthropic/claude-sonnet-5. \
         Otherwise your code could go to a service you didn't choose.",
        .0.name()
    )]
    NoModel(Program),
    /// Why agents can't use the model.
    #[error("{0}. Choose another model in your settings.")]
    Model(String),
    #[error(
        "cruisectl can't tell whether the model runs on this computer, so no agent starts with it. \
         Choose another model in your settings."
    )]
    UnknownPlace,
    #[error(
        "The folder {} can't be used for an agent: AI programs would read {odd:?} in its name in \
         another way. Rename it, or choose another folder.",
        clean(&folder.display().to_string())
    )]
    OddFolder { folder: PathBuf, odd: char },
    #[error(
        "The folder {:?} can't be used for an agent. Set it to a full path that begins with / and \
         has no .. in it.",
        clean(&folder.display().to_string())
    )]
    PartOfPath { folder: PathBuf },
    #[error(
        "The instructions and the story are too long for an agent ({size} KiB, at most {most} \
         KiB). Shorten the instructions, or the description of the story."
    )]
    LargeTask { size: usize, most: usize },
}
