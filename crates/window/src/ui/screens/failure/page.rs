//! A long text with a cursor and a search, as the user last saw it.

use std::cell::RefCell;
use std::rc::Rc;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::text::Text;
use crate::ui::Cmd;
use crate::ui::hits::{Hits, RowId, Target};
use crate::ui::screens::detail::doc::Doc;
use crate::ui::screens::detail::frame::with_margin;
use crate::ui::screens::detail::pager::Pager;
use crate::ui::screens::detail::search::{Match, find, starts};
use crate::ui::text::{clean, fit, width};
use crate::ui::theme::Theme;

const GAP: &str = "   ";
const NAME: &str = "Search: ";

type Found = (String, Rc<Vec<Match>>);

/// `K` is what the rows were made from.
#[derive(Debug)]
pub struct Page<K> {
    made_from: RefCell<Option<K>>,
    pub reader: Reader,
}

/// The place in the text. Keys and clicks mean the rows that were drawn last.
#[derive(Debug, Default)]
pub struct Reader {
    pager: Pager,
    search: String,
    /// Where the search began.
    from: Option<Pager>,
    drawn: RefCell<Option<Rc<Text>>>,
    found: RefCell<Option<Found>>,
}

impl<K: PartialEq> Page<K> {
    pub fn new(pager: Pager) -> Self {
        let reader = Reader {
            pager,
            ..Reader::default()
        };
        Self {
            made_from: RefCell::default(),
            reader,
        }
    }

    /// `make` is asked for the rows only if they changed.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        with: (&Hits, Theme),
        (key, make): (K, impl FnOnce() -> Text),
    ) {
        if self.made_from.borrow().as_ref() != Some(&key) {
            self.reader.renew(make());
            self.made_from.replace(Some(key));
        }
        self.reader.draw(frame, area, with);
    }
}

impl Reader {
    fn renew(&self, text: Text) {
        self.found.take();
        self.drawn.replace(Some(Rc::new(text)));
    }

    pub fn is_searching(&self) -> bool {
        !self.search.is_empty()
    }

    /// Whether there is something to search.
    pub fn has_rows(&self) -> bool {
        self.text().is_some_and(|text| !text.doc.rows.is_empty())
    }

    /// Whether the command would scroll a text that is in view as a whole.
    pub fn has_nothing_for(&self, cmd: Cmd) -> bool {
        let text = self.text().filter(|_| self.has_rows());
        text.is_some_and(|text| self.pager.has_nothing_for(cmd, &text.doc))
    }

    /// What was drawn last, and the row with the cursor.
    pub fn at_cursor(&self) -> Option<(Rc<Text>, usize)> {
        let text = self.text()?;
        let index = self.pager.index(&text.doc);
        Some((text, index))
    }

    /// The row with the cursor, to notice when it is another one.
    pub fn row(&self) -> Option<RowId> {
        let (text, index) = self.at_cursor()?;
        text.doc.row_id(index)
    }

    fn text(&self) -> Option<Rc<Text>> {
        self.drawn.borrow().clone()
    }

    fn draw(&self, frame: &mut Frame, area: Rect, (hits, theme): (&Hits, Theme)) {
        let Some(text) = self.text() else {
            return;
        };
        let doc = &text.doc;
        if doc.rows.is_empty() {
            return;
        }
        let has_footer = doc.rows.len() > usize::from(area.height) || self.is_searching();
        let rows = Rect {
            height: area.height.saturating_sub(u16::from(has_footer)),
            ..area
        };
        let rows = with_margin(rows);
        let matches = self.matches(doc);
        let (top, bottom) = self.pager.draw(frame, rows, doc, (true, &matches));
        hits.choose(self.pager.cursor_in(rows));
        Pager::place(hits, rows, doc, (top, bottom), Target::Row);
        let Some(footer) = area.rows().next_back().filter(|_| has_footer) else {
            return;
        };
        let place = format!("{}-{bottom} of {}", top + 1, doc.rows.len());
        let room = usize::from(footer.width).saturating_sub(width(&place) + GAP.len());
        let place = Line::styled(place, theme.dim()).right_aligned();
        frame.render_widget(place, footer);
        if self.is_searching() {
            let text = self.about_search(doc, &starts(&matches), room);
            let footer = Rect {
                width: u16::try_from(room).unwrap_or(footer.width),
                ..footer
            };
            frame.render_widget(Line::styled(text, theme.dim()), footer);
        }
    }

    /// What is searched for, and which one of the matches this is.
    fn about_search(&self, doc: &Doc, rows: &[usize], room: usize) -> String {
        let at = self.pager.index(doc);
        let found = match rows.iter().position(|row| *row == at) {
            _ if rows.is_empty() && doc.is_partial => "no match in what is listed".into(),
            _ if rows.is_empty() => "no match".into(),
            Some(index) => format!("{} of {}", index + 1, rows.len()),
            None => format!("{} found", rows.len()),
        };
        let room = room.saturating_sub(width(&found) + GAP.len() + NAME.len());
        format!("{NAME}{}{GAP}{found}", fit(&clean(&self.search), room))
    }

    fn matches(&self, doc: &Doc) -> Rc<Vec<Match>> {
        if let Some((query, found)) = &*self.found.borrow()
            && *query == self.search
        {
            return found.clone();
        }
        let found = Rc::new(find(doc, &self.search));
        let kept = (self.search.clone(), found.clone());
        self.found.replace(Some(kept));
        found
    }

    /// Moves, also to another match.
    pub fn on_cmd(&mut self, cmd: Cmd) {
        let Some(text) = self.text() else {
            return;
        };
        match cmd {
            Cmd::NextMatch => self.go_on(&text.doc, true),
            Cmd::PreviousMatch => self.go_on(&text.doc, false),
            cmd => self.pager.on_cmd(cmd, &text.doc),
        }
    }

    pub fn wheel(&mut self, lines: isize) {
        if let Some(text) = self.text() {
            self.pager.wheel(&text.doc, lines);
        }
    }

    pub fn begin_search(&mut self) {
        self.from = Some(self.pager.clone());
    }

    /// Goes to the first match from where the search began. An empty text ends the search and
    /// goes back there.
    pub fn set_search(&mut self, search: &str) {
        self.search = search.into();
        self.pager = self.from.get_or_insert(self.pager.clone()).clone();
        let Some(text) = self.text().filter(|_| self.is_searching()) else {
            return;
        };
        let doc = &text.doc;
        let at = self.pager.index(doc);
        let rows = starts(&self.matches(doc));
        if let Some(row) = rows.iter().find(|row| **row >= at).or(rows.first()) {
            self.pager.jump(doc, *row);
        }
    }

    /// The cursor stays where it is.
    pub fn end_search(&mut self) {
        self.search.clear();
    }

    /// To the next match or the one before. After the last one comes the first.
    fn go_on(&mut self, doc: &Doc, is_forward: bool) {
        let rows = starts(&self.matches(doc));
        let at = self.pager.index(doc);
        let row = if is_forward {
            rows.iter().find(|row| **row > at).or(rows.first())
        } else {
            rows.iter().rfind(|row| **row < at).or(rows.last())
        };
        if let Some(row) = row {
            self.pager.jump(doc, *row);
        }
    }

    /// Puts the cursor on a row that was clicked. `false` if it isn't there any more.
    pub fn select(&mut self, row: &RowId) -> bool {
        let both = self.text().and_then(|text| {
            let index = text.doc.find(row)?;
            Some((text, index))
        });
        if let Some((text, index)) = &both {
            self.pager.go_to(&text.doc, *index);
        }
        both.is_some()
    }
}
