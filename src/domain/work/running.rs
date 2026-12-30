//! What is known of a step while it runs. Nothing of it is saved.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::Step;

/// A step that runs right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    pub step: Step,
    pub began: Timestamp,
    /// How long its agent may take, in seconds. `None` before that has started, and for a
    /// step without one.
    pub limit: Option<u64>,
    /// When the program of the agent last told something. It can be silent while a command
    /// runs.
    pub heard: Option<Timestamp>,
    pub agent: AgentNow,
}

/// What the program of an agent has told of its work so far. All of it is in our own words,
/// so nothing from a repo or a model can be in here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNow {
    pub act: Option<Act>,
    /// Only what this step has used up. `None` if the program doesn't tell it before the end.
    pub turns: Option<u64>,
    pub tokens: Option<u64>,
    /// How many of these came from a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<u64>,
    pub micro_dollars: Option<u64>,
}

/// The last thing that an agent was seen to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    /// Its model has the word.
    Thinks,
    /// One of both. Some programs tell of a tool only when that has ended.
    ThinksOrDoes,
    /// The program tries again later, since its service gave no answer.
    Waits,
    Does(Deed),
    /// Some programs only tell it afterwards.
    Did(Deed),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Deed {
    Read,
    Search,
    Change,
    Run,
    Other,
}

impl Deed {
    /// By the names that the programs have for their tools.
    pub fn of_tool(name: &str) -> Self {
        match name {
            "Read" | "read" | "read_file" | "read_background_output" | "view" => Self::Read,
            "Glob" | "Grep" | "glob" | "grep" | "rg" | "grep_search" | "list_directory" => {
                Self::Search
            }
            "Edit" | "Write" | "edit" | "write" | "patch" | "replace" | "write_file"
            | "apply_patch" | "create" => Self::Change,
            "Bash" | "bash" | "shell" | "run_shell_command" | "write_bash" => Self::Run,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for Act {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Thinks => "thinks",
            Self::ThinksOrDoes => "thinks or uses a tool",
            Self::Waits => "waits for its AI service",
            Self::Does(deed) => match deed {
                Deed::Read => "reads a file",
                Deed::Search => "searches the files",
                Deed::Change => "changes a file",
                Deed::Run => "runs a command",
                Deed::Other => "uses a tool",
            },
            Self::Did(deed) => match deed {
                Deed::Read => "has read a file",
                Deed::Search => "has searched the files",
                Deed::Change => "has changed a file",
                Deed::Run => "has run a command",
                Deed::Other => "has used a tool",
            },
        })
    }
}
