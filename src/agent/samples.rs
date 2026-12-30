//! A job and its end, for tests.

use std::time::Duration;

use serde_json::json;
use uuid::Uuid;

use super::{AgentEnd, AgentPlace, PriceOf, Rights, StepJob, StepLimits};
use crate::ai::{Choice, Program};
use crate::domain::work::{Conversation, Spent, StepEnd, Yield};
use crate::git::{AgentGit, LeftBehind};

pub(crate) const CONVERSATION: Uuid = Uuid::from_u128(0x4a11);

pub(crate) fn job() -> StepJob {
    StepJob {
        choice: Choice {
            program: Program::Claude,
            model: None,
            allowed: vec![Program::Claude],
            services: Vec::new(),
            variables: Vec::new(),
        },
        conversation: Conversation {
            id: CONVERSATION,
            is_started: false,
        },
        rights: Rights::Write,
        instructions: "Build this story.".into(),
        data: json!({"story": "PAY-1"}),
        shape: None,
        limits: StepLimits {
            time: Duration::from_secs(3600),
            quiet: Duration::from_secs(600),
            turns: 200,
            dollars: None,
        },
        beside: Vec::new(),
    }
}

/// Where the recorded steps of the programs worked.
pub(crate) fn place() -> AgentPlace {
    let git = AgentGit {
        folder: "/work".into(),
        git: "/git".into(),
        submodules: Vec::new(),
        reads: Vec::new(),
        left_behind: LeftBehind::default(),
    };
    AgentPlace::new(&git, "/temp".into())
}

/// A run of an agent that ended in this way, without a word.
pub(crate) fn ended(end: StepEnd) -> AgentEnd {
    AgentEnd {
        spent: Spent::default(),
        price_of: PriceOf::Conversation,
        ..AgentEnd::only(end)
    }
}

pub(crate) fn done() -> AgentEnd {
    ended(StepEnd::Done(Yield::Nothing))
}
