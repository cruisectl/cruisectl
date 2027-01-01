//! The checks for what the user wants to hear of.

use toml::de::{DeTable, DeValue};

use super::Checker;
use crate::config::{Notifications, Quiet};

const MESSAGE: &str = "\"notifications\" must be true or false, or a table like [notifications].";

const QUIET_MESSAGE: &str = "\"quiet\" must be a time of the day from when to when, like \
    \"22:00-07:00\".";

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
                "quiet",
            ],
        );
        Notifications {
            needs_me: self.flag(table, "needs_me", usual.needs_me),
            finished: self.flag(table, "finished", usual.finished),
            failed: self.flag(table, "failed", usual.failed),
            reviews: self.flag(table, "reviews", usual.reviews),
            comments: self.flag(table, "comments", usual.comments),
            pipelines: self.flag(table, "pipelines", usual.pipelines),
            quiet: self.quiet(table),
        }
    }

    fn quiet(&mut self, table: &DeTable<'_>) -> Option<Quiet> {
        let value = table.get("quiet")?;
        let quiet = value.get_ref().as_str().and_then(Quiet::parse);
        if quiet.is_none() {
            self.report(value.span().start, QUIET_MESSAGE);
        }
        quiet
    }
}
