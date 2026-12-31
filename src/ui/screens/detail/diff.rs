//! The changed lines of a file, with their numbers before and after.

use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::{About, Doc, GAP, code, removed};
use super::hints::Hints;
use super::said::{self, Said};
use crate::domain::{
    ChangeBody, ChangeKind, FileChange, Hunk, LineRemark, Row, RowKind, with_names,
};
use crate::ui::screens::words::EMPTY_FILE;
use crate::ui::text::width;

/// The least columns of a line number, so that most files look alike.
const NUMBER: usize = 4;
const INDENT: &str = "    ";

/// Where the user finds what isn't shown here.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReadFrom {
    GitHub,
    Folder,
}

/// What stands below the lines that it is about.
pub struct Below<'a> {
    pub from: ReadFrom,
    /// The user's own.
    pub notes: &'a [LineRemark],
    pub hints: Option<Hints<'a>>,
    /// Whether only the new changes are here.
    pub is_new: bool,
    pub said: Said<'a>,
    pub reader: said::Reader<'a>,
}

/// Draws the file with this place in the list.
pub fn draw(doc: &mut Doc, index: usize, file: &FileChange, below: &Below) {
    let hunks = match &file.body {
        ChangeBody::Rows(hunks) if !hunks.is_empty() => hunks,
        body if below.from == ReadFrom::Folder => return doc.prose_note(why_no_lines_there(body)),
        body => return doc.prose_note(why_no_lines(file.kind, body)),
    };
    let columns = number_columns(hunks.iter().flat_map(|hunk| &hunk.lines));
    for (at, hunk) in hunks.iter().enumerate() {
        draw_start(doc, hunk, columns);
        let mut was_change = false;
        for (line, row) in hunk.lines.iter().enumerate() {
            draw_row(doc, row, columns);
            let is_change = matches!(row.kind, RowKind::Added | RowKind::Removed);
            let about = About::Line {
                file: index,
                hunk: at,
                line,
            };
            if let Some(drawn) = doc.rows.last_mut() {
                drawn.starts_change = is_change && !was_change;
                drawn.about = is_code(row).then_some(about);
            }
            let first = doc.rows.len();
            below.said.draw_below(doc, at, line, below.reader);
            if let Some(hints) = below.hints {
                hints.draw_below(doc, &file.path, row, below.is_new);
            }
            let notes = below.notes.iter();
            for note in notes.filter(|note| note.ends_at(&file.path, row)) {
                draw_note(doc, &yours(note), note);
            }
            for drawn in &mut doc.rows[first..] {
                drawn.about = Some(about);
            }
            was_change = is_change;
        }
    }
}

/// It stands below the last of its lines, so it names them if there are more.
fn yours(note: &LineRemark) -> String {
    match note.from {
        Some(from) => format!("Your note on lines {from}-{}: ", note.line),
        None => "Your note: ".into(),
    }
}

/// That lines are left out above this part, and in what it is. The numbers of its lines say
/// where it is.
fn draw_start(doc: &mut Doc, hunk: &Hunk, columns: usize) {
    let whole = hunk.named.as_ref().unwrap_or(&hunk.header);
    let place = whole.strip_prefix("@@ ");
    let Some((_, inside)) = place.and_then(|place| place.split_once(" @@")) else {
        return doc.note(&code(whole));
    };
    let inside = code(inside.trim());
    let first = hunk.lines.first().and_then(|row| row.new.or(row.old));
    if inside.is_empty() && first == Some(1) {
        return;
    }
    let left_out = format!("{:>1$}", "…", 2 * columns + 1);
    let gap = if inside.is_empty() { "" } else { GAP };
    doc.note(&format!("{left_out}{gap}{inside}"));
}

/// What the user wrote, with a lead before its first line.
pub fn draw_note(doc: &mut Doc, lead: &str, note: &LineRemark) {
    let style = doc.theme.warning();
    let first = doc.rows.len();
    for (at, line) in note.body.trim().lines().enumerate() {
        let lead = match at {
            0 => lead.to_string(),
            _ => " ".repeat(width(lead)),
        };
        doc.wrapped(Span::styled(format!("{INDENT}{lead}"), style), line, style);
    }
    for row in &mut doc.rows[first..] {
        row.note = Some(note.id);
    }
}

/// Whether it is a line of the file and not a note about it.
fn is_code(row: &Row) -> bool {
    !matches!(row.kind, RowKind::NoNewline | RowKind::Cut)
}

/// Never that there is no change, since GitHub says that there is one.
fn why_no_lines(kind: ChangeKind, body: &ChangeBody) -> &'static str {
    match body {
        ChangeBody::Rows(_) => EMPTY_FILE,
        ChangeBody::OnlyRenamed if kind == ChangeKind::Copied => {
            "It is a copy, and no line of text is different."
        }
        ChangeBody::OnlyRenamed => "The name changed, but no line of text.",
        ChangeBody::TooLarge => {
            "No preview. The change is too large. Open the pull request in the browser to see it."
        }
        ChangeBody::Binary => {
            "No preview. The file is binary. Open the pull request in the browser to see it."
        }
        // It had no other rights before, or has none any more.
        ChangeBody::NoPatch if matches!(kind, ChangeKind::Added | ChangeKind::Removed) => {
            "No preview. The file is binary or too large. \
             Open the pull request in the browser to see it."
        }
        ChangeBody::NoPatch => {
            "No preview. The file is binary or too large, or only its rights changed. \
             Open the pull request in the browser to see it."
        }
        ChangeBody::Unreadable => {
            "No preview. The answer of GitHub can't be read. \
             Open the pull request in the browser to see it."
        }
    }
}

/// The same for a file of a work folder.
fn why_no_lines_there(body: &ChangeBody) -> &'static str {
    match body {
        ChangeBody::Rows(_) => EMPTY_FILE,
        ChangeBody::OnlyRenamed => "The name changed, but no line of text.",
        ChangeBody::TooLarge => {
            "No preview. The change is too large. Look at it in the work folder."
        }
        ChangeBody::Binary => "No preview. The file is binary. Look at it in the work folder.",
        ChangeBody::NoPatch => {
            "No line of text is different. Something else is, such as the rights of the file."
        }
        ChangeBody::Unreadable => {
            "No preview. The change can't be read. Look at it in the work folder."
        }
    }
}

/// So that all lines of a file start in the same column.
pub fn number_columns<'a>(rows: impl IntoIterator<Item = &'a Row>) -> usize {
    let rows = rows.into_iter();
    let highest = rows.filter_map(|row| row.old.max(row.new)).max();
    highest
        .map_or(0, |number| number.to_string().len())
        .max(NUMBER)
}

pub fn draw_row(doc: &mut Doc, row: &Row, columns: usize) {
    let (sign, style) = match row.kind {
        RowKind::Added => ('+', doc.theme.good()),
        RowKind::Removed => ('-', removed(doc.theme)),
        RowKind::Same => (' ', Style::new()),
        RowKind::NoNewline | RowKind::Cut => {
            let indent = " ".repeat(2 * (columns + 1));
            doc.note(&format!("{indent}{}", code(&row.text)));
            return;
        }
    };
    let number = |number: Option<u32>| {
        let number = number.map(|number| number.to_string());
        format!("{:>columns$} ", number.unwrap_or_default())
    };
    let numbers = doc.dim(number(row.old) + &number(row.new));
    let mut spans = vec![numbers, Span::styled(format!("{sign} "), style)];
    let line = code(row.to_judge());
    if row.named.is_some() {
        let parts = with_names(&line).into_iter();
        let warning = doc.theme.warning();
        spans.extend(parts.map(|(part, is_name)| {
            Span::styled(part.to_owned(), if is_name { warning } else { style })
        }));
    } else {
        spans.push(Span::styled(line, style));
    }
    doc.line(spans);
}
