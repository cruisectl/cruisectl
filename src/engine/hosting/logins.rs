//! Looks after the logins of agents: what steps have left that nobody ended.

use async_trait::async_trait;

use crate::agent::{Logins, Runner};
use crate::ai::Program;

#[async_trait]
pub trait AgentLogins: Send + Sync {
    /// Settles what is left, and says what the user should know. It can wait for a
    /// service.
    async fn settle(&self) -> Logins;
}

#[async_trait]
impl AgentLogins for Runner {
    async fn settle(&self) -> Logins {
        // These have nothing to say, since their keys are never renewed.
        for program in [Program::OpenCode, Program::Codex] {
            self.settle_logins(program).await;
        }
        self.settle_logins(Program::Claude).await
    }
}
