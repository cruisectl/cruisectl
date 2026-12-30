//! What all steps look like: a title, what there is to say, and the keys.

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Text};

use crate::domain::Subject;
use crate::ui::app::hints::{Hint, place};
use crate::ui::forms::fields::SendRow;
use crate::ui::hits::{Pane, Target};
use crate::ui::screens::View;
use crate::ui::text::{fit, width, wrap, wrap_quoted};

/// So many rows a text of others can take. What the user fills in needs the room.
const MOST_ROWS: usize = 4;

/// So many rows the part for the step needs, if nothing is known about it.
pub const LEAST_INSIDE: u16 = 4;
/// The title, a gap, the problem and the keys.
const AROUND: u16 = 4;

/// So much of the last row the app needs for its key.
const FOR_KEY: usize = 20;

pub struct Page<'a> {
    pub title: &'a str,
    pub about: &'a [String],
    /// So many rows the part for the step has at least. The texts above it give way.
    pub least_inside: u16,
    /// Why it doesn't go on.
    pub problem: Option<&'a str>,
    /// The row that sends it, if it can be sent and has one.
    pub send: Option<SendRow>,
    pub hints: &'a [Hint],
}

pub fn hint(keys: &str, what: &'static str, code: KeyCode) -> Hint {
    Hint::new(keys, what, Target::key(code))
}

/// The rows of these texts on a page.
fn rows_of(about: &[String], area: Rect) -> Vec<String> {
    let rows = about.iter();
    rows.flat_map(|text| cut(text, usize::from(area.width)))
        .collect()
}

/// The texts of a page, with as many reasons in a list as there is room for above so many rows
/// for the step and the one that sends it. `about` gets the most that a list may show.
pub fn that_fit(
    area: Rect,
    below: u16,
    most: usize,
    about: impl Fn(usize) -> Vec<String>,
) -> Vec<String> {
    let mut all = (0..=most).rev().map(&about);
    let room = usize::from(area.height.saturating_sub(AROUND + below));
    let fits = |about: &Vec<String>| rows_of(about, area).len() <= room;
    all.find(fits).unwrap_or_else(|| about(0))
}

/// These rows, or as many as fit, with a sign that some are missing.
pub fn at_most(mut rows: Vec<String>, most: usize, columns: usize) -> Vec<String> {
    if rows.len() > most {
        rows.truncate(most);
        if let Some(last) = rows.last_mut() {
            let text = last.trim_end_matches('\u{2026}');
            *last = fit(&format!("{text}\u{2026}"), columns);
        }
    }
    rows
}

impl Page<'_> {
    fn about(&self, area: Rect) -> Vec<String> {
        let used = AROUND + u16::from(self.send.is_some()) + self.least_inside;
        let room = usize::from(area.height.saturating_sub(used));
        at_most(rows_of(self.about, area), room, usize::from(area.width))
    }

    /// The title, the texts, a gap, the part for the step itself, the problem, the row that
    /// sends it and the keys.
    fn parts(&self, area: Rect) -> [Rect; 7] {
        let row = Constraint::Length(1);
        let about_rows = u16::try_from(self.about(area).len()).unwrap_or(u16::MAX);
        let rows = [
            row,
            Constraint::Length(about_rows),
            row,
            Constraint::Fill(1),
            row,
            Constraint::Length(u16::from(self.send.is_some())),
            row,
        ];
        Layout::vertical(rows).areas(area)
    }

    /// The part between the texts and the keys, for whoever needs it before the keys.
    pub fn inside(&self, area: Rect) -> Rect {
        self.parts(area)[3]
    }

    /// Returns the part between the texts and the keys.
    pub fn draw(&self, frame: &mut Frame, area: Rect, view: &View) -> Rect {
        view.hits.add(area, Target::Pane(Pane::Dialog));
        let columns = usize::from(area.width);
        let [title, text, _, inside, problem, send, keys] = self.parts(area);
        let about = self.about(area).into_iter();
        let about: Vec<Line> = about
            .map(|row| Line::styled(row, view.theme.dim()))
            .collect();
        frame.render_widget(
            Line::styled(fit(self.title, columns), view.theme.title()),
            title,
        );
        frame.render_widget(Text::from(about), text);
        if let Some(why) = self.problem {
            frame.render_widget(
                Line::styled(fit(why, columns), view.theme.warning()),
                problem,
            );
        }
        if view.is_on_its_way {
            return inside;
        }
        if let Some(row) = self.send {
            row.draw(frame, send, view.theme, view.hits);
        }
        let line: Line = self
            .hints
            .iter()
            .flat_map(|hint| hint.draw(view.theme))
            .collect();
        frame.render_widget(line, keys);
        place(view.hits, keys, self.hints);
        inside
    }
}

/// Why GitHub's answer isn't here, if that is too long for the last row, where the
/// app says it.
pub fn draw_long_trouble(frame: &mut Frame, inside: Rect, at: &Subject, view: &View) {
    let state = view.looks.state(at, view.now, view.theme);
    let columns = usize::from(inside.width);
    let too_long = |(text, _): &(String, _)| width(text) + FOR_KEY > columns;
    let Some((text, style)) = state.filter(too_long) else {
        return;
    };
    let rows = wrap(&text, columns).into_iter();
    let rows = rows.map(|row| Line::styled(row, style));
    // Below what the user fills in.
    for (line, row) in rows.zip(inside.rows().skip(2)) {
        frame.render_widget(line, row);
    }
}

/// The rows of a text, with a sign at the end if there are more.
fn cut(text: &str, columns: usize) -> Vec<String> {
    at_most(wrap_quoted(text, columns), MOST_ROWS, columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_leave_the_step_its_rows() {
        let area = Rect::new(0, 0, 78, 20);
        let page = |about: &[String], least_inside| {
            let page = Page {
                title: "",
                about,
                least_inside,
                problem: None,
                send: None,
                hints: &[],
            };
            (page.inside(area).height, page.about(area))
        };
        let (inside, shown) = page(&vec!["Why".into(); 30], 7);
        assert_eq!((inside, shown.len()), (7, 9));
        assert_eq!(shown.last().map(|row| &**row), Some("Why\u{2026}"));

        let (inside, shown) = page(&vec!["Why".into(); 3], 7);
        assert_eq!((inside, shown), (13, vec!["Why".into(); 3]));
    }
}
