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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::agent::tests::with_login;

    /// Such as after a crash. Nobody knows when the next agent of that program starts.
    #[tokio::test]
    async fn no_key_of_an_agent_that_is_gone_stays() {
        let data = tempfile::tempdir().expect("a folder");
        let runner = with_login(data.path(), Vec::new());
        let left = ["opencode", "codex"].map(|program| {
            let homes = data.path().join("agent-homes").join(program);
            homes.join("steps/left")
        });
        for folder in &left {
            fs::create_dir_all(folder).expect("create");
            fs::write(folder.join("auth.json"), "a key").expect("write");
        }

        runner.settle().await;

        for folder in left {
            assert!(!folder.exists(), "{}", folder.display());
        }
    }
}
