//! The checks for what the user wants to hear of.

use toml::de::{DeTable, DeValue};

use super::Checker;
use crate::config::Notifications;

const MESSAGE: &str = "\"notifications\" must be true or false, or a table like [notifications].";

impl Checker<'_> {
    pub(super) fn notifications(&mut self, document: &DeTable<'_>) -> Notifications {
        let usual = Notifications::default();
        let Some(value) = document.get("notifications") else {
            return usual;
        };
        let table = match value.get_ref() {
            DeValue::Boolean(is_wanted) => return Notifications::all(*is_wanted),
            DeValue::Table(table) => table,
            _ => {
                self.report(value.span().start, MESSAGE);
                return usual;
            }
        };
        self.unknown_fields(
            table,
            &[
                "needs_me",
                "finished",
                "failed",
                "reviews",
                "comments",
                "pipelines",
                "sounds",
            ],
        );
        Notifications {
            needs_me: self.flag(table, "needs_me", usual.needs_me),
            finished: self.flag(table, "finished", usual.finished),
            failed: self.flag(table, "failed", usual.failed),
            reviews: self.flag(table, "reviews", usual.reviews),
            comments: self.flag(table, "comments", usual.comments),
            pipelines: self.flag(table, "pipelines", usual.pipelines),
        }
    }
}
