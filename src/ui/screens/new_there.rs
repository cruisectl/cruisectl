//! What a deployment would bring to its environment, for whoever decides about it.

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::words::{age, count};
use crate::domain::{Deployment, NewCommit, NewThere, Sha, Shipped, in_quotes};
use crate::ui::text::{clean, fit, width, wrap};
use crate::ui::theme::Theme;

const GAP: &str = "  ";
/// So many letters of a commit are enough to tell it from others.
const SHORT: usize = 7;
/// An author gets no more of a row.
const MOST_OF_AUTHOR: usize = 20;

/// Nothing if nobody asked GitHub for it.
pub fn lines(its: &Deployment, now: Timestamp, columns: usize, theme: Theme) -> Vec<Line<'static>> {
    let name = in_quotes(&its.name);
    let said = |text: String, style: Style| {
        let rows = wrap(&text, columns.max(1)).into_iter();
        rows.map(move |row| Line::styled(row, style))
    };
    match &its.new_there {
        None => Vec::new(),
        Some(NewThere::First) => {
            let text = format!("GitHub names no earlier deployment to {name} that worked.");
            said(text, theme.dim()).collect()
        }
        Some(NewThere::Unknown(why)) => {
            let text = format!("! What would be new in {name} isn't known. {}", clean(why));
            said(text, theme.warning()).collect()
        }
        Some(NewThere::Since(new)) => {
            let (title, warning) = about(new, &name, now);
            let title = said(title, theme.title());
            let warning = warning.into_iter();
            let warning = warning.flat_map(|text| said(text, theme.warning()));
            let commits = new.commits.iter();
            let commits = commits.map(|commit| line(commit, columns, theme));
            let left_out = new.ahead.saturating_sub(new.commits.len());
            let more = count(left_out, "older commit", "older commits");
            let more = Line::styled(format!("{GAP}and {more}"), theme.dim());
            let more = (left_out > 0).then_some(more);
            title.chain(warning).chain(commits).chain(more).collect()
        }
    }
}

/// How the commit differs from what is there, and what speaks against it.
fn about(new: &Shipped, name: &str, now: Timestamp) -> (String, Option<String>) {
    let deployed = match age(now, new.at).as_str() {
        "now" => "deployed just now".into(),
        age => format!("deployed {age} ago"),
    };
    let from = short(&new.from);
    let has = |who: &str| format!("{who} has {from} now, {deployed}.");
    let gone = count(new.behind, "commit", "commits");
    match (new.ahead, new.behind) {
        (0, 0) => (format!("{name} already has this commit, {deployed}."), None),
        (0, _) => {
            let old = format!("! This is older than what {name} has now. {gone} would be gone.");
            (has(name), Some(old))
        }
        (ahead, behind) => {
            let commits = count(ahead, "commit", "commits");
            let are = if behind == 1 { "is" } else { "are" };
            let lost = format!("! {gone} that {are} there now would be gone.");
            let title = format!("New in {name}: {commits}. {}", has("It"));
            (title, (behind > 0).then_some(lost))
        }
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
