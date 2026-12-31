//! Making text safe to draw, and making it fit.
//!
//! Everything that comes from outside goes through [`clean()`] before it is
//! drawn. Widths are terminal columns, and characters are never cut in half.

use ratatui::style::Style;
use ratatui::text::Line;
use unicode_segmentation::UnicodeSegmentation;

pub use crate::clean::clean;
use crate::columns::start;
pub use crate::columns::{fit, width};
use crate::domain::{BAR, CHANGED};

/// [`clean()`] for a text beside marks of ours in one line: without anything that
/// looks like the rules between them.
pub fn plain(text: &str) -> String {
    let is_rule = |c| {
        matches!(c, '\u{2012}'..='\u{2015}' | '\u{2212}' | '\u{23af}'..='\u{23bd}'
            | '\u{2500}'..='\u{257f}' | '\u{25ac}' | '\u{2e3a}' | '\u{2e3b}')
    };
    clean(text).replace(is_rule, "-")
}

/// The text in exactly `columns` columns, cut or filled up with spaces.
pub fn pad(text: &str, columns: usize) -> String {
    let fitted = fit(text, columns);
    let missing = columns.saturating_sub(width(&fitted));
    fitted + &" ".repeat(missing)
}

/// As in a sentence, such as `a, b and c`.
pub fn listed(names: &[String]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

/// The text broken between words into lines of at most `limit` columns.
pub fn wrap(text: &str, limit: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if limit == 0 {
        return lines;
    }
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if width(line) + 1 + width(word) <= limit => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.extend(pieces(word, limit)),
        }
    }
    lines
}

/// The same as [`wrap`], as lines that all look like this.
pub fn wrapped(text: &str, columns: usize, style: Style) -> Vec<Line<'static>> {
    let rows = wrap(text, columns).into_iter();
    rows.map(|row| Line::styled(row, style)).collect()
}

/// The same as [`wrap`], but all rows begin as far in as the text does, up to a third of the
/// width. So the parts of a list can be told apart.
fn wrap_indented(text: &str, limit: usize) -> Vec<String> {
    let indent = text.len() - text.trim_start_matches(' ').len();
    let indent = " ".repeat(indent.min(limit / 3));
    let rows = wrap(text, limit.saturating_sub(indent.len()));
    rows.into_iter()
        .map(|row| format!("{indent}{row}"))
        .collect()
}

/// A line of a file in rows of at most `limit` columns. All of its spaces stay.
pub fn chop(line: &str, limit: usize) -> Vec<String> {
    if limit == 0 {
        return Vec::new();
    }
    pieces(line, limit)
}

/// A path in rows of at most `limit` columns. A row ends behind a folder if it can.
pub fn wrap_path(path: &str, limit: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut left = path;
    while let Some(piece) = chop(left, limit).first().filter(|x| !x.is_empty()) {
        let folder = piece.rfind('/').filter(|_| piece.len() < left.len());
        let (row, rest) = left.split_at(folder.map_or(piece.len(), |at| at + 1));
        rows.push(row.to_owned());
        left = rest;
    }
    rows
}

/// At most so many rows, with a mark if there are more.
pub fn cut_rows(mut rows: Vec<String>, most: usize, columns: usize) -> Vec<String> {
    if rows.len() > most {
        rows.truncate(most);
        if let Some(last) = rows.last_mut() {
            *last = fit(last, columns.saturating_sub(2)) + " …";
        }
    }
    rows
}

/// The same as [`wrap`] for a line that may be of a text behind a bar. Each row has it then.
pub fn wrap_quoted(line: &str, limit: usize) -> Vec<String> {
    let Some(text) = line.strip_prefix(BAR) else {
        return wrap(line, limit);
    };
    behind_bar(wrap(text, limit.saturating_sub(width(BAR))))
}

/// The same for a line of a list, whose rows keep how far in they begin.
pub fn wrap_quoted_list(line: &str, limit: usize) -> Vec<String> {
    let text = line.strip_prefix(BAR).unwrap_or(line);
    behind_bar(wrap_indented(text, limit.saturating_sub(width(BAR))))
}

fn behind_bar(rows: Vec<String>) -> Vec<String> {
    if rows.is_empty() {
        return vec![BAR.into()];
    }
    rows.into_iter().map(|row| format!("{BAR}{row}")).collect()
}

/// A line of an edit in rows, or `None` if it is none. Each row has the sign, or it could
/// pass for a line of its own. No space is left out but the one where a row ends.
pub fn wrap_changed(line: &str, limit: usize) -> Option<Vec<String>> {
    let after = line.strip_prefix(CHANGED)?;
    let sign = CHANGED.len()
        + after
            .char_indices()
            .nth(2)
            .map_or(after.len(), |(at, _)| at);
    let (sign, mut rest) = line.split_at(sign);
    let limit = limit.saturating_sub(width(sign)).max(1);
    let mut rows = Vec::new();
    while width(rest) > limit {
        let piece = start(rest, limit);
        // Not at the spaces that the line starts with.
        let is_end = |at: &usize| !rest[..*at].ends_with(' ') && *at > 0;
        let most = piece.len() + usize::from(rest[piece.len()..].starts_with(' '));
        let mut ends = rest[..most].match_indices(' ').map(|(at, _)| at);
        if let Some(end) = ends.rfind(is_end) {
            rows.push(rest[..end].to_string());
            rest = &rest[end + 1..];
        } else if piece.is_empty() {
            // A single character can be wider than the row.
            let first = rest.graphemes(true).next().map_or(rest.len(), str::len);
            rows.push(fit(&rest[..first], limit));
            rest = &rest[first..];
        } else {
            rows.push(piece.to_string());
            rest = &rest[piece.len()..];
        }
    }
    if !rest.is_empty() || rows.is_empty() {
        rows.push(rest.to_string());
    }
    Some(rows.into_iter().map(|row| format!("{sign}{row}")).collect())
}

/// A word in pieces that fit.
fn pieces(word: &str, limit: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = word;
    while let Some(first) = rest.graphemes(true).next() {
        let piece = start(rest, limit);
        // A single character can be wider than the line.
        let (shown, taken) = if piece.is_empty() {
            (fit(first, limit), first.len())
        } else {
            (piece.to_string(), piece.len())
        };
        pieces.push(shown);
        rest = &rest[taken..];
    }
    pieces
}

#[cfg(test)]
mod tests;
