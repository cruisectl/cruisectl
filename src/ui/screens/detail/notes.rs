//! What became of the notes that the user had on lines, as the agent says.

use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::{Doc, GAP};
use super::shorten::Long;
use super::words::count;
use crate::domain::work::{NoteEnd, SeenNote, WorkPage};
use crate::ui::signs;
use crate::ui::text::clean;
use crate::ui::theme::Tone;

/// For texts that belong to the row above.
const INDENT: usize = 2;

pub fn draw(doc: &mut Doc, page: &WorkPage) {
    doc.gap();
    doc.heading("Your notes on lines", "");
    if page.earlier_notes > 0 {
        doc.note(&count(page.earlier_notes, "earlier note", "earlier notes"));
    }
    for note in &page.notes {
        draw_note(doc, note);
    }
}

fn draw_note(doc: &mut Doc, note: &SeenNote) {
    let (sign, tone, state) = match &note.end {
        NoteEnd::Open => (signs::WAITS, Tone::Quiet, "not done yet".into()),
        NoteEnd::Refused(_) => (signs::LOOK, Tone::Ask, "not done".into()),
        NoteEnd::Left(_) => (signs::OVER, Tone::Quiet, "left as it is".into()),
        // It can still be done: the user can have gone on because they saw to it themselves.
        NoteEnd::Dropped => (signs::OVER, Tone::Quiet, "not counted as done".into()),
        // The files have changed, but whether that is what the note wants, nobody has checked.
        NoteEnd::Changed { commit, .. } => {
            let place = match commit {
                Some(commit) => format!("changed in {}", clean(commit)),
                None => "changed, not committed yet".into(),
            };
            (signs::UNSURE, Tone::Quiet, place)
        }
    };
    let theme = doc.theme;
    let sign = Span::styled(format!("{sign} "), theme.sign(tone));
    let place = Long::path(Span::raw(clean(&note.place)));
    let state = Span::styled(format!("{GAP}{state}"), theme.word(tone));
    doc.line_with(vec![sign], place, vec![state]);
    doc.quoted(INDENT, &note.text);
    let (start, words) = match &note.end {
        NoteEnd::Refused(Some(why)) | NoteEnd::Left(Some(why)) => (WHY_NOT, Some(why)),
        NoteEnd::Refused(None) | NoteEnd::Left(None) => (SAID_NOTHING, None),
        NoteEnd::Changed {
            words: Some(words), ..
        } => (HAS_DONE, Some(words)),
        NoteEnd::Changed { words: None, .. } | NoteEnd::Open | NoteEnd::Dropped => return,
    };
    doc.wrapped(Span::raw(" ".repeat(INDENT)), start, Style::new());
    if let Some(words) = words {
        doc.quoted(INDENT, words);
    }
}

const WHY_NOT: &str = "The agent says why it did nothing:";
const SAID_NOTHING: &str = "The agent gave no clear answer about it.";
const HAS_DONE: &str = "The agent says that it has done this:";
