//! What an agent gets to do in one step.

use std::time::Duration;

use serde_json::Value;

use crate::ai::Choice;
use crate::domain::work::Conversation;

/// It holds confidential text, so it has no `Debug`.
#[derive(Clone)]
pub struct StepJob {
    pub choice: Choice,
    pub conversation: Conversation,
    pub rights: Rights,
    /// Our own words. Text from anywhere else belongs into `data`.
    pub instructions: String,
    /// Anything that comes from stories, comments, logs or a repo. The agent
    /// gets it as JSON.
    pub data: Value,
    /// The JSON Schema of the answer, if there has to be one. It becomes an
    /// argument, which other programs can see, so all of it must be fixed in
    /// our code.
    pub shape: Option<Value>,
    pub limits: StepLimits,
    /// The projects and repos of other stories whose titles are in `data`. The settings can
    /// take them back until the agent begins.
    pub beside: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rights {
    /// Can look at files, but not change them. Claude Code and `OpenCode` get no way to run
    /// a command either. Codex and Antigravity CLI have no other way to find a file, so they can
    /// run all that is in the sandbox, also programs of the repo, and send something to their
    /// service.
    Read,
    /// Runs programs, such as an app that it tries out, but gets no tool to change files,
    /// and can't commit. Codex and Antigravity CLI always have such a tool, so their step ends if
    /// they use it on the files of the work. A program can still write to them, as a build does, so this needs a
    /// place that is a copy, see [`AgentPlace::is_copy`].
    ///
    /// [`AgentPlace::is_copy`]: super::AgentPlace::is_copy
    Try,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepLimits {
    pub time: Duration,
    /// How long nothing may move.
    pub quiet: Duration,
    pub turns: u32,
    /// As the program estimates it. The last answer can cost more than is left.
    pub dollars: Option<f64>,
}
