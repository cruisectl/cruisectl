//! The checks for `[issues]`.

use toml::de::{DeTable, DeValue};

use super::github::REPO_MESSAGE;
use super::{Checker, Value};
use crate::config::issues::{IssuesConfig, NOT_YET};
use crate::domain::{github_project, is_github_repo};

const TABLE_MESSAGE: &str = "\"issues\" must be a table, like [issues].";
const NO_REPO_MESSAGE: &str = "Write at least one repo, like repos = [\"shop/pay\"].";
const PROJECT_MESSAGE: &str = "Write the owner and the number of the Project, like shop/7. \
    Both are in its address on GitHub.";
const BOTH_MESSAGE: &str = "A profile shows one board, so it has either [jira] or [issues]. \
    Remove one of them, or move it to the settings of another profile.";

impl Checker<'_> {
    pub(super) fn issues(&mut self, document: &DeTable<'_>) -> Option<IssuesConfig> {
        let value = document.get("issues")?;
        let at = value.span().start;
        let DeValue::Table(table) = value.get_ref() else {
            self.report(at, TABLE_MESSAGE);
            return None;
        };
        if document.contains_key("jira") {
            self.report(at, BOTH_MESSAGE);
        }
        self.warnings.push(NOT_YET.into());
        self.unknown_fields(table, &["repos", "project"]);
        let project = |name: &str| github_project(name).map(|_| name.to_string());
        Some(IssuesConfig {
            repos: self.repos_with_issues(table, at),
            project: self.checked(table, "project", project, PROJECT_MESSAGE),
        })
    }

    fn repos_with_issues(&mut self, table: &DeTable<'_>, at: usize) -> Vec<String> {
        let Some(value) = table.get("repos") else {
            self.report(at, "\"repos\" is missing. Add it.");
            return Vec::new();
        };
        if is_empty_list(value) {
            self.report(value.span().start, NO_REPO_MESSAGE);
        }
        let mut repos: Vec<String> = Vec::new();
        for (name, at) in self.texts(table, "repos") {
            if !is_github_repo(&name) {
                self.report(at, REPO_MESSAGE);
            } else if !repos.iter().any(|repo| repo.eq_ignore_ascii_case(&name)) {
                // GitHub takes any case for the same repo, whose issues would come twice.
                repos.push(name);
            }
        }
        repos
    }
}

fn is_empty_list(value: &Value<'_>) -> bool {
    matches!(value.get_ref(), DeValue::Array(items) if items.is_empty())
}
