//! Pages of the report as text. An AI program wrote it, and the user can change it.
//!
//! It is Markdown, which is also what gets into a file or into the clipboard. On the screen,
//! a link shows its name.

use std::cell::RefCell;
use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_segmentation::UnicodeSegmentation;
use uuid::Uuid;

use super::{ReportScreen, days_of};
use crate::domain::address_beside;
use crate::domain::report::{Detail, Page, PageToTell, ReportOf, Span, ToldPage};
use crate::ui::Cmd;
use crate::ui::browser;
use crate::ui::hits::{Hits, Pane, RowId, Spot, Target};
use crate::ui::screens::detail::doc::{Doc, Link, MAX_PROSE};
use crate::ui::screens::detail::flow::{Lead, Piece, flow};
use crate::ui::screens::detail::pager::Pager;
use crate::ui::screens::words::count;
use crate::ui::text::width;
use crate::ui::theme::Theme;

#[derive(Default)]
pub struct ReportTexts {
    all: Vec<PageText>,
    /// Whether the text of the open page stands in the place of its list.
    is_shown: bool,
    /// What an AI writes now. Only the window knows whether it still does.
    asked: Option<AskedText>,
    /// The text that the user changes now.
    in_editor: Option<Uuid>,
    pager: Pager,
    /// From the last frame, since commands come without it.
    drawn: RefCell<Option<Doc>>,
}

/// One page, as the user can have several reports one after the other.
#[derive(Clone, PartialEq)]
struct PageOf {
    of: ReportOf,
    span: Span,
    detail: Detail,
}

struct AskedText {
    id: Uuid,
    at: PageOf,
    /// As it was then. What the AI says is about this.
    page: Page,
    sent: PageToTell,
}

struct PageText {
    id: Uuid,
    at: PageOf,
    /// The days of the page, for a message.
    days: String,
    sent: PageToTell,
    by: String,
    /// How many sentences are gone, since nothing on the page says so.
    left_out: usize,
    /// How many entries the AI said nothing about.
    untold: usize,
    text: String,
    /// Whether the user has changed it since it was last saved.
    is_unsaved: bool,
}

/// What `:report text` did.
pub enum TurnToText {
    Shown,
    WasShown,
    NotThere,
}

impl ReportTexts {
    fn find_mut(&mut self, id: Uuid) -> Option<&mut PageText> {
        self.all.iter_mut().find(|text| text.id == id)
    }

    pub(super) fn show_list(&mut self) {
        self.is_shown = false;
    }

    fn show(&mut self) {
        self.is_shown = true;
        self.pager = Pager::default();
        self.drawn.take();
    }
}

impl ReportScreen {
    fn page_of(&self, page: &Page) -> Option<PageOf> {
        Some(PageOf {
            of: self.of.clone()?,
            span: page.span,
            detail: self.detail,
        })
    }

    /// The text of the open page, also if its list is on the screen.
    fn text_here(&self) -> Option<&PageText> {
        let at = self.with_page(|_, page| self.page_of(page))??;
        self.texts.all.iter().find(|text| text.at == at)
    }

    fn shown_text(&self) -> Option<&PageText> {
        self.text_here().filter(|_| self.texts.is_shown)
    }

    pub fn shows_text(&self) -> bool {
        self.shown_text().is_some()
    }

    /// The one that is on the screen, by its ID, if it would get lost.
    pub fn text_at_risk(&self) -> Option<Uuid> {
        let text = self.shown_text()?;
        text.is_unsaved.then_some(text.id)
    }

    pub fn turn_to_text(&mut self) -> TurnToText {
        if self.text_here().is_none() {
            TurnToText::NotThere
        } else if self.texts.is_shown {
            TurnToText::WasShown
        } else {
            self.texts.show();
            TurnToText::Shown
        }
    }

    /// What an AI gets to know about the open page. `None` as long as there is no report.
    pub fn to_tell(&self) -> Option<PageToTell> {
        self.with_page(|seen, page| page.to_tell(self.detail, &seen.report.facts.names))
    }

    /// An AI writes the text of the open page now.
    pub fn note_asked(&mut self, id: Uuid, sent: PageToTell) {
        let page = self.with_page(|_, page| Some((self.page_of(page)?, page.clone())));
        self.texts.asked = page
            .flatten()
            .map(|(at, page)| AskedText { id, at, page, sent });
    }

    /// Whether the text on the screen is the one that this request writes anew.
    pub fn is_rewritten_by(&self, id: Uuid) -> bool {
        let asked = self.texts.asked.as_ref().filter(|asked| asked.id == id);
        let text = self.shown_text();
        asked
            .zip(text)
            .is_some_and(|(asked, text)| asked.at == text.at)
    }

    /// Gives back the days that it is about, and whether they are on the screen. `None` if
    /// the report was forgotten meanwhile.
    pub fn on_told(&mut self, id: Uuid, told: ToldPage) -> Option<(String, bool)> {
        let asked = self.texts.asked.take_if(|asked| asked.id == id)?;
        let days = days_of(&asked.page, " to ");
        self.texts.all.retain(|text| text.at != asked.at);
        self.texts.all.push(PageText {
            id,
            at: asked.at,
            days: days.clone(),
            text: told.markdown(&asked.page, &asked.sent),
            untold: told.untold(&asked.sent),
            left_out: told.left_out,
            by: told.by,
            sent: asked.sent,
            is_unsaved: false,
        });
        let is_here = self.text_here().is_some_and(|text| text.id == id);
        if is_here {
            self.texts.show();
        }
        Some((days, is_here))
    }

    /// Whether the user loses a text of their own with it.
    pub fn forget_texts(&mut self) -> bool {
        let is_lost = self.unsaved_text().is_some() || self.texts.in_editor.is_some();
        self.texts = ReportTexts::default();
        is_lost
    }

    /// The days of a text that the user has changed and that is in no file.
    pub fn unsaved_text(&self) -> Option<&str> {
        let mut all = self.texts.all.iter();
        let text = all.find(|text| text.is_unsaved)?;
        Some(&text.days)
    }

    /// For the user's editor.
    pub fn edit_text(&mut self) -> Option<String> {
        let (id, text) = self.shown_text().map(|text| (text.id, text.text.clone()))?;
        self.texts.in_editor = Some(id);
        Some(text)
    }

    /// Without a text, the editor failed. `None` if no report was in it. Else it says whether
    /// the text counts: an empty one doesn't.
    pub fn on_text_edited(&mut self, text: Option<&str>) -> Option<bool> {
        let id = self.texts.in_editor.take()?;
        let known = self.texts.find_mut(id)?;
        let Some(text) = text else {
            return Some(true);
        };
        if text.trim().is_empty() {
            return Some(false);
        }
        let text = format!("{}\n", text.trim_end());
        if known.text != text {
            known.text = text;
            known.is_unsaved = true;
        }
        Some(true)
    }

    /// The text on the screen with its ID, as it gets into a file.
    pub fn text_to_save(&self) -> Option<(Uuid, String)> {
        let text = self.shown_text()?;
        Some((text.id, text.text.clone()))
    }

    /// The user can have changed it once more since then.
    pub fn note_text_saved(&mut self, id: Uuid, saved: &str) {
        if let Some(text) = self.texts.find_mut(id)
            && text.text == saved
        {
            text.is_unsaved = false;
        }
    }

    /// The pages that the row with the cursor names, each once.
    pub fn links_in_text(&self) -> Vec<(String, String)> {
        let drawn = self.texts.drawn.borrow();
        let row = drawn.as_ref().and_then(|doc| {
            let row = doc.rows.get(self.texts.pager.index(doc))?;
            let text: String = row.line.spans.iter().map(|span| &*span.content).collect();
            Some((text, &row.links))
        });
        let mut links: Vec<(String, String)> = Vec::new();
        for (columns, link) in row.iter().flat_map(|(_, links)| *links) {
            if let Link::Web(address) = link
                && links.iter().all(|(_, known)| known != address)
            {
                let text = row.as_ref().map_or("", |(text, _)| text);
                links.push((cut(text, columns), address.clone()));
            }
        }
        links
    }

    pub(super) fn on_cmd_in_text(&mut self, cmd: Cmd) -> bool {
        if cmd == Cmd::Back {
            self.texts.show_list();
            return true;
        }
        let is_move = matches!(
            cmd,
            Cmd::MoveDown | Cmd::MoveUp | Cmd::HalfDown | Cmd::HalfUp | Cmd::Top | Cmd::Bottom
        );
        if is_move && let Some(doc) = self.texts.drawn.get_mut() {
            self.texts.pager.on_cmd(cmd, doc);
        }
        is_move
    }

    pub(super) fn select_in_text(&mut self, id: &RowId) -> bool {
        let Some(doc) = self.texts.drawn.get_mut() else {
            return false;
        };
        let row = doc.find(id);
        if let Some(row) = row {
            self.texts.pager.go_to(doc, row);
        }
        row.is_some()
    }

    pub(super) fn wheel_in_text(&mut self, lines: isize) {
        if let Some(doc) = self.texts.drawn.get_mut() {
            self.texts.pager.wheel(doc, lines);
        }
    }

    /// What to know about the text before it goes to somebody.
    pub(super) fn notes_on_text(&self) -> Vec<String> {
        let Some(text) = self.shown_text() else {
            return Vec::new();
        };
        let mut notes = vec![format!(
            "{} wrote this. Read it before you give it to somebody.",
            text.by
        )];
        if text.left_out > 0 {
            let what = match text.left_out {
                1 => "1 sentence was left out, because no entry says so.".into(),
                count => format!("{count} sentences were left out, because no entry says so."),
            };
            notes.push(what);
        }
        if text.untold > 0 {
            let entries = count(text.untold, "entry", "entries");
            let verb = if text.untold == 1 { "isn't" } else { "aren't" };
            notes.push(format!("{entries} of the list {verb} in it."));
        }
        if self.to_tell().is_some_and(|now| now != text.sent) {
            notes.push("The list has changed since then.".into());
        }
        notes
    }

    pub(super) fn draw_text(&self, frame: &mut Frame, area: Rect, (hits, theme): (&Hits, Theme)) {
        let Some(text) = self.shown_text() else {
            return;
        };
        // The cursor has the first column.
        let mut doc = Doc::new(usize::from(area.width).saturating_sub(1), theme);
        write(&mut doc, &text.text);
        let texts = &self.texts;
        let (top, bottom) = texts.pager.draw(frame, area, &doc, (true, &[]));
        hits.add(area, Target::Pane(Pane::List));
        hits.choose(texts.pager.cursor_in(area));
        Pager::place(hits, area, &doc, (top, bottom), |row, _| {
            Target::Spot(Spot::Done(row))
        });
        texts.drawn.replace(Some(doc));
    }
}

/// These columns of a row.
fn cut(text: &str, columns: &Range<usize>) -> String {
    let mut at = 0;
    let mut cut = String::new();
    for letter in text.graphemes(true) {
        if columns.contains(&at) {
            cut.push_str(letter);
        }
        at += width(letter);
    }
    cut
}

/// Only what a report has: headings, paragraphs and links. Anything else stays as it is.
fn write(doc: &mut Doc, markdown: &str) {
    let mut paragraph: Vec<Piece> = Vec::new();
    for line in markdown.lines() {
        let marks = line.bytes().take_while(|byte| *byte == b'#').count();
        let heading = line[marks..].strip_prefix(' ');
        let heading = heading.filter(|_| (1..=6).contains(&marks));
        if line.trim().is_empty() || heading.is_some() {
            end(doc, &mut paragraph);
        }
        if let Some(heading) = heading {
            paragraph = pieces(heading, doc.theme.title(), doc.theme);
            end(doc, &mut paragraph);
        } else if !line.trim().is_empty() {
            if !paragraph.is_empty() {
                paragraph.push(Piece::new("\n", Style::new()));
            }
            paragraph.extend(pieces(line, Style::new(), doc.theme));
        }
    }
    end(doc, &mut paragraph);
}

fn end(doc: &mut Doc, paragraph: &mut Vec<Piece>) {
    if !paragraph.is_empty() {
        doc.gap();
        let limit = doc.width.min(MAX_PROSE);
        flow(doc, &Lead::default(), paragraph, limit);
        paragraph.clear();
    }
}

fn pieces(line: &str, style: Style, theme: Theme) -> Vec<Piece> {
    let mut all = Vec::new();
    let mut before = String::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        if first == '['
            && let Some((name, address, behind)) = link(&rest[1..])
        {
            all.push(Piece::new(std::mem::take(&mut before), style));
            // Pages of other sites aren't opened, and a name can promise anything.
            let beside = address_beside(&name, &address);
            let beside = beside.filter(|_| browser::page_on_github(&address).is_none());
            all.push(Piece {
                link: Some(Link::Web(address)),
                ..Piece::new(name, style.underlined())
            });
            all.extend(beside.map(|address| Piece::new(format!(" ({address})"), theme.dim())));
            rest = behind;
            continue;
        }
        let (shown, length) = char_at(rest, first);
        before.push(shown);
        rest = &rest[length..];
    }
    all.push(Piece::new(before, style));
    all.retain(|piece| !piece.text.is_empty());
    all
}

/// The name, the address and what stands behind it. `text` starts behind the first bracket.
fn link(text: &str) -> Option<(String, String, &str)> {
    let mut name = String::new();
    let mut rest = text;
    loop {
        let first = rest.chars().next()?;
        if first == ']' {
            break;
        }
        let (shown, length) = char_at(rest, first);
        name.push(shown);
        rest = &rest[length..];
    }
    let (address, behind) = rest.strip_prefix("](")?.split_once(')')?;
    let is_address = !name.is_empty() && !address.is_empty();
    let is_address = is_address && !address.contains(char::is_whitespace);
    is_address.then(|| (name, address.into(), behind))
}

/// The first character, or the one that a backslash before it takes the meaning from. Also
/// how many bytes that are.
fn char_at(text: &str, first: char) -> (char, usize) {
    let second = text.chars().nth(1);
    match second.filter(|second| first == '\\' && second.is_ascii_punctuation()) {
        Some(second) => (second, 2),
        None => (first, first.len_utf8()),
    }
}
