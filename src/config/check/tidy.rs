//! The checks for how often agents tidy up, and what they look for.

use toml::de::DeTable;

use super::Checker;
use crate::domain::tidy_up::{TidyEvery, TidyTopic, TidyTopics, TidyUps};

const EVERY_MESSAGE: &str = "\"tidy\" must be \"daily\", \"weekly\", \"monthly\" or \"off\".";
const EMPTY_MESSAGE: &str =
    "\"tidy_topics\" has no topic. Add one, or remove the line for the usual ones.";

impl Checker<'_> {
    /// `None` if nobody tidies up.
    pub(super) fn tidy_ups(&mut self, repo: &DeTable<'_>) -> Option<TidyUps> {
        // Also without the other setting, so that a mistake shows before it is switched on.
        let topics = self.tidy_topics(repo);
        let every = self.tidy_every(repo)?;
        Some(TidyUps {
            every,
            topics: topics.unwrap_or_default(),
        })
    }

    fn tidy_every(&mut self, repo: &DeTable<'_>) -> Option<TidyEvery> {
        let Some(value) = repo.get("tidy") else {
            self.lonely_topics(repo);
            return None;
        };
        match value.get_ref().as_str() {
            Some("off") => None,
            Some("daily") => Some(TidyEvery::Daily),
            Some("weekly") => Some(TidyEvery::Weekly),
            Some("monthly") => Some(TidyEvery::Monthly),
            _ => {
                self.report(value.span().start, EVERY_MESSAGE);
                None
            }
        }
    }

    /// Not a mistake, since it harms nothing. The warning names no line: cruisectl puts lines into
    /// the file, and then checks that nothing else of the settings has changed.
    fn lonely_topics(&mut self, repo: &DeTable<'_>) {
        if repo.get("tidy_topics").is_some() {
            let written = self.as_written(repo, "path").unwrap_or_default();
            self.warnings.push(format!(
                "\"tidy_topics\" of the repo \"{written}\" does nothing without \"tidy\". \
                 Add tidy = \"weekly\", or tidy = \"off\" to keep the topics for later."
            ));
        }
    }

    /// `None` without the setting or with a mistake in it.
    fn tidy_topics(&mut self, repo: &DeTable<'_>) -> Option<TidyTopics> {
        let value = repo.get("tidy_topics")?;
        if value.get_ref().as_array().is_some_and(|all| all.is_empty()) {
            self.report(value.span().start, EMPTY_MESSAGE);
            return None;
        }
        let texts = self.texts(repo, "tidy_topics");
        for (text, at) in &texts {
            if let Err(message) = TidyTopic::of(text) {
                self.report(*at, message);
            }
        }
        let texts: Vec<_> = texts.iter().map(|(text, _)| text.as_str()).collect();
        TidyTopics::of(&texts).ok()
    }
}
