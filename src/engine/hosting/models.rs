//! Which local models suit this computer.

use std::sync::Arc;

use super::Host;
use crate::ai::{Environment, LlmfitError, suited_models};
use crate::domain::local_models::{ANY_MODEL, SuitedModels};
use crate::engine::Engine;

const NOT_HERE: &str = "cruisectl can't look for models here.";

#[async_trait::async_trait]
pub(super) trait FindsModels: Send + Sync {
    async fn find(&self) -> Result<SuitedModels, LlmfitError>;
}

/// Asks the llmfit of the user, and GitHub for the list of models.
pub(super) struct WithLlmfit(pub Environment);

#[async_trait::async_trait]
impl FindsModels for WithLlmfit {
    async fn find(&self) -> Result<SuitedModels, LlmfitError> {
        suited_models(&self.0).await
    }
}

impl Host {
    #[must_use]
    pub(super) fn with_models(self, models: Arc<dyn FindsModels>) -> Self {
        Self {
            models: Some(models),
            ..self
        }
    }
}

impl Engine {
    /// Each look takes some seconds, so a window asks only once by itself.
    pub(in crate::engine) async fn local_models(&self) -> Result<SuitedModels, String> {
        let host = self.host().ok_or(NOT_HERE)?;
        let models = host.models.as_ref().ok_or(NOT_HERE)?;
        let found = models.find().await;
        found.map_err(|error| format!("{} {ANY_MODEL}", error.in_full()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::domain::samples::suited_models;
    use crate::domain::{Content, Subject};
    use crate::engine::hosting::live::tests::stage::Stage;

    struct Made(Mutex<Option<Result<SuitedModels, LlmfitError>>>);

    #[async_trait::async_trait]
    impl FindsModels for Made {
        async fn find(&self) -> Result<SuitedModels, LlmfitError> {
            self.0.lock().expect("no panic").take().expect("one look")
        }
    }

    async fn look(found: Result<SuitedModels, LlmfitError>) -> Result<Box<Content>, String> {
        let stage = Stage::without_agents().await;
        let made = Arc::new(Made(Mutex::new(Some(found))));
        stage.engine.set_host(stage.host().with_models(made));
        let content = stage.engine.look_at(Subject::LocalModels).await;
        stage.stop().await;
        content
    }

    #[tokio::test]
    async fn the_window_gets_what_was_found_on_this_computer() {
        let [models, ..] = suited_models();

        let content = look(Ok(models.clone())).await.expect("a list");

        assert_eq!(*content, Content::LocalModels(Box::new(models)));
    }

    #[tokio::test]
    async fn without_llmfit_the_window_hears_how_to_get_it_and_how_to_go_on() {
        let missing = look(Err(LlmfitError::NotInstalled)).await;
        let slow = look(Err(LlmfitError::TooSlow)).await;

        assert_eq!(
            missing.expect_err("no llmfit"),
            "llmfit isn't installed. cruisectl asks it which models suit this computer. \
             How to install it: https://github.com/AlexsJones/llmfit \
             You can also name any model of Ollama in your settings: \
             agents = [\"opencode: ollama/<model>\"]"
        );
        let slow = slow.expect_err("too slow");
        assert!(slow.starts_with("llmfit took too long"), "{slow}");
        assert!(slow.contains("You can also name any model"), "{slow}");
    }

    /// It has no llmfit, and nobody asks GitHub.
    #[tokio::test]
    async fn in_the_demo_the_models_are_made_up() {
        let stage = Stage::without_agents().await;

        let content = stage.engine.look_at(Subject::LocalModels).await;

        let content = content.map(|content| matches!(*content, Content::LocalModels(_)));
        assert_eq!(content, Ok(true));
        stage.stop().await;
    }
}
