//! What a deployment would bring to its environment, for whoever decides about it.

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::words::{age, count};
use crate::domain::{Deployment, NewCommit, NewThere, Sha, Shipped, Unsure, in_quotes};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, fit, width, wrap};
use crate::ui::theme::Theme;

const GAP: &str = "  ";
/// So many letters of a commit are enough to tell it from others.
const SHORT: usize = 7;
/// An author gets no more of a row.
const MOST_OF_AUTHOR: usize = 20;
/// The whole name of the environment stands elsewhere.
const MOST_OF_NAME: usize = 40;

/// What a deployment would change, with what matters most first.
#[derive(Debug, Default)]
pub struct Text {
    /// What it is compared with, and what speaks against it.
    pub about: Vec<Line<'static>>,
    pub commits: Vec<Line<'static>>,
}

/// Nothing if nobody asked GitHub for it.
pub fn text(its: &Deployment, now: Timestamp, columns: usize, theme: Theme) -> Text {
    let name = in_quotes(&fit(&clean(&its.name), MOST_OF_NAME));
    let said = |text: String, style: Style| {
        let rows = wrap(&text, columns.max(1)).into_iter();
        rows.map(move |row| Line::styled(row, style))
    };
    let only = |text, style| Text {
        about: said(text, style).collect(),
        commits: Vec::new(),
    };
    match &its.new_there {
        None => Text::default(),
        Some(NewThere::First) => {
            let text = format!("GitHub names no earlier deployment to {name} that worked.");
            only(text, theme.dim())
        }
        Some(NewThere::Unknown(why)) => {
            let text = format!(
                "{LOOK} What would be new in {name} isn't known. {}",
                clean(why)
            );
            only(text, theme.warning())
        }
        Some(NewThere::Since(new)) => {
            let title = said(title(new, &name, now), theme.title());
            let warnings = [lost(new, &name), new.doubt.map(doubt)];
            let warnings = warnings.into_iter().flatten();
            let warnings = warnings.flat_map(|text| said(text, theme.warning()));
            let commits = new.commits.iter();
            let commits = commits.map(|commit| line(commit, columns, theme));
            let left_out = new.ahead.saturating_sub(new.commits.len());
            let more = count(left_out, "older commit", "older commits");
            let more = Line::styled(format!("{GAP}and {more}"), theme.dim());
            let more = (left_out > 0).then_some(more);
            Text {
                about: title.chain(warnings).collect(),
                commits: commits.chain(more).collect(),
            }
        }
    }
}

/// How the commit differs from the one that went out last.
fn title(new: &Shipped, name: &str, now: Timestamp) -> String {
    let deployed = match age(now, new.at).as_str() {
        "now" => "deployed just now".into(),
        age => format!("deployed {age} ago"),
    };
    let from = short(&new.from);
    let is_sure = new.doubt.is_none();
    match (new.ahead, new.behind) {
        (0, 0) if is_sure => format!("{name} already has this commit, {deployed}."),
        (0, 0) => format!("{name} got this commit already, {deployed}."),
        (0, _) if is_sure => format!("{name} has {from} now, {deployed}."),
        (0, _) => format!("{name} got {from} last, {deployed}."),
        (ahead, _) => {
            let commits = count(ahead, "commit", "commits");
            let there = if is_sure {
                format!("It has {from} now")
            } else {
                format!("It got {from} last")
            };
            format!("New in {name}: {commits}. {there}, {deployed}.")
        }
    }
}

/// What would be gone.
fn lost(new: &Shipped, name: &str) -> Option<String> {
    let gone = count(new.behind, "commit", "commits");
    let is_sure = new.doubt.is_none();
    match (new.ahead, new.behind) {
        (_, 0) => None,
        (0, _) if is_sure => Some(format!(
            "{LOOK} This is older than what {name} has now. {gone} would be gone."
        )),
        (0, _) => Some(format!(
            "{LOOK} This is older than what {name} got last. {gone} would be gone."
        )),
        (_, 1) if is_sure => Some(format!("{LOOK} {gone} that is there now would be gone.")),
        _ if is_sure => Some(format!("{LOOK} {gone} that are there now would be gone.")),
        _ => Some(format!("{LOOK} {gone} that it got before would be gone.")),
    }
}

fn doubt(why: Unsure) -> String {
    match why {
        Unsure::Running => format!("{LOOK} Another deployment there is still running."),
        Unsure::Failed => {
            format!("{LOOK} A later deployment there failed. Look on GitHub how far it got.")
        }
        Unsure::Ended => {
            format!(
                "{LOOK} GitHub calls that deployment inactive. Look there if another one took its place."
            )
        }
        Unsure::Unread(count) => format!(
            "{LOOK} Only the newest {count} deployments were read. An older one can have gone out later."
        ),
    }
}

/// The title gives way, so that nobody can push the author out with it.
fn line(commit: &NewCommit, columns: usize, theme: Theme) -> Line<'static> {
    let author = commit.author.as_deref().map(clean);
    let author = author.map(|author| format!("{GAP}{}", fit(&author, MOST_OF_AUTHOR)));
    let author = author.unwrap_or_default();
    let sha = format!("{GAP}{}{GAP}", short(&commit.sha));
    let title = clean(&commit.title);
    let title = title.trim();
    let title = if title.is_empty() {
        "no message"
    } else {
        title
    };
    let room = columns.saturating_sub(width(&sha) + width(&author));
    Line::from(vec![
        Span::styled(sha, theme.dim()),
        Span::raw(fit(title, room)),
        Span::styled(author, theme.dim()),
    ])
}

fn short(commit: &Sha) -> String {
    clean(&commit.0).chars().take(SHORT).collect()
}
