//! What was said on this computer about comments, for the works.

use std::collections::HashMap;

use async_trait::async_trait;

use crate::domain::{OwnAnswer, PrId, RemarkId, Talk};
use crate::engine::Engine;
use crate::engine::core::WeakEngine;
use crate::engine::works::{AnswerChange, Answers, Failure};

pub(in crate::engine) struct Here(WeakEngine);

impl Here {
    pub fn new(engine: &Engine) -> Self {
        Self(engine.weak())
    }

    fn engine(&self) -> Result<Engine, Failure> {
        self.0
            .upgrade()
            .ok_or_else(|| failure("The engine is stopping"))
    }
}

#[async_trait]
impl Answers for Here {
    async fn of(&self, pr: &PrId) -> Result<HashMap<RemarkId, OwnAnswer>, Failure> {
        self.engine()?.saved_answers(pr).await.ok_or_else(not_saved)
    }

    fn login(&self) -> Option<u64> {
        let engine = self.engine().ok()?;
        Some(*engine.github_logins().borrow())
    }

    fn heard(&self, login: u64, pr: &PrId, talk: &Talk) {
        if let Ok(engine) = self.engine() {
            engine.keep_comments(login, pr, talk);
        }
    }

    async fn change(&self, pr: &PrId, changes: Vec<AnswerChange>) -> Result<(), Failure> {
        let is_saved = self.engine()?.change_answers(pr, changes).await;
        is_saved.then_some(()).ok_or_else(not_saved)
    }
}

fn not_saved() -> Failure {
    failure("The answer to a comment can't be saved")
}

fn failure(why: &str) -> Failure {
    Failure {
        why: why.into(),
        again: true,
    }
}
