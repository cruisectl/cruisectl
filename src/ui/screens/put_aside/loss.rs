//! What a question names before one of them is deleted.

use super::rows::{GOING_BY, nobody_looked};
use crate::domain::put_aside::{AsideCommit, FirstOf, OnlyAside};
use crate::ui::screens::words::count;
use crate::ui::text::{clean, wrap_path};

/// So many of a kind. The question has to be read to its end.
const MOST: usize = 5;
/// Before each name, so that the rest of a long one doesn't look like another one.
const SIGN: &str = "- ";

/// A paragraph for each row of so many columns. What nobody looked into comes first.
pub fn what_is_only_there(only: &OnlyAside, columns: usize) -> Vec<String> {
    let mut lines = nobody_looked(only);
    if only.is_empty() {
        lines.push(format!("Nothing would be lost with it, {GOING_BY}."));
        return lines;
    }
    let title = |commit: &AsideCommit| {
        let old = if commit.is_amended {
            " (an earlier version)"
        } else {
            ""
        };
        vec![format!("{SIGN}{}{old}", clean(&commit.title))]
    };
    let name = |name: &String| wrap_path(&format!("{SIGN}{}", clean(name)), columns);
    let unknown = [
        some(&only.repos, ("other repo", "other repos"), name),
        some(
            &only.too_deep,
            ("very deep folder", "very deep folders"),
            name,
        ),
    ];
    let known = [
        some(&only.own, ("commit", "commits"), title),
        some(
            &only.agent,
            ("commit of the agent", "commits of the agent"),
            title,
        ),
        some(&only.staged, ("staged file", "staged files"), name),
    ];
    let files = only.files.iter().flat_map(|files| {
        [
            some(&files.changed, ("changed file", "changed files"), name),
            some(
                &files.new,
                ("new file or folder", "new files or folders"),
                name,
            ),
            some(
                &files.ignored,
                ("ignored file or folder", "ignored files or folders"),
                name,
            ),
        ]
    });
    let known: Vec<String> = known.into_iter().chain(files).flatten().collect();
    lines.extend(unknown.into_iter().flatten());
    if !known.is_empty() {
        lines.push(format!("Nowhere else, {GOING_BY}:"));
        lines.extend(known);
    }
    if is_cut(only) {
        lines.push("To see more names, say no and press Enter in the list.".into());
    }
    lines
}

/// How many there are, and the first of them.
pub fn some<T>(
    all: &FirstOf<T>,
    (one, many): (&str, &str),
    name: impl Fn(&T) -> Vec<String>,
) -> Vec<String> {
    if all.is_empty() {
        return Vec::new();
    }
    let shown = all.first.iter().take(MOST);
    let names = shown.flat_map(name);
    let head = format!("{}:", count(all.total, one, many));
    let mut lines: Vec<String> = [head].into_iter().chain(names).collect();
    let more = all.total.saturating_sub(all.first.len().min(MOST));
    if more > 0 {
        lines.push(format!("- and {more} more"));
    }
    lines
}

fn is_cut(only: &OnlyAside) -> bool {
    let files = only.files.iter();
    let files = files.flat_map(|files| [&files.changed, &files.new, &files.ignored]);
    let names = [&only.repos, &only.too_deep, &only.staged];
    let commits = [&only.own, &only.agent];
    names.into_iter().chain(files).any(|all| all.total > MOST)
        || commits.into_iter().any(|all| all.total > MOST)
}
