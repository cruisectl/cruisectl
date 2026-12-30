//! How the form for a comment looks.

use crate::ui::signs::CURSOR;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::{PostSheet, SPENT, STARTED, TEXT};
use crate::domain::{PostKind, plain};
use crate::ui::app::{Hint, place};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::screens::new_story::draw_frame;
use crate::ui::screens::prompt::input::Input;
use crate::ui::text::{clean, fit, pad, width, wrap};
use crate::ui::theme::Theme;

/// Columns for the names of the rows, with the cursor.
const LABELS: usize = 16;
/// Rows of the comment that is answered.
const MOST_QUOTED: usize = 3;
const MOST_NOTES: usize = 4;
/// Columns between two hints, and behind the word for what letters do.
const GAP: usize = 3;
/// The text gets at least this many rows.
const LEAST_TEXT: u16 = 3;

impl PostSheet {
    pub fn draw(&self, frame: &mut Frame, body: Rect, theme: Theme, hits: &Hits) {
        let inside = draw_frame(
            frame,
            body,
            theme,
            &title(&self.page.key.0, &self.page.kind),
        );
        hits.add(inside, Target::Pane(Pane::Dialog));
        let columns = usize::from(inside.width);
        let (above, notes) = (self.above(columns, theme), self.notes(columns, theme));
        let height = |lines: &[Line]| u16::try_from(lines.len()).unwrap_or(0);
        let [top, rows, text, _, below, keys] = Layout::vertical([
            Constraint::Length(height(&above) + 1),
            Constraint::Length(if self.is_time() { 3 } else { 0 }),
            Constraint::Min(LEAST_TEXT),
            Constraint::Length(u16::from(!notes.is_empty())),
            Constraint::Length(height(&notes)),
            Constraint::Length(1),
        ])
        .areas(inside);
        frame.render_widget(Paragraph::new(above), top);
        if self.is_time() {
            self.draw_line(frame, rows, (SPENT, "Time spent", &self.spent), theme, hits);
            self.draw_line(
                frame,
                rows,
                (STARTED, "Started", &self.started),
                theme,
                hits,
            );
            self.draw_label(frame, rows, theme);
        }
        frame.render_widget(Paragraph::new(notes), below);
        self.draw_text(frame, text, theme, hits);
        self.draw_keys(frame, keys, theme, hits);
    }

    /// What the keys do now, or the command that is typed.
    fn draw_keys(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        if let Some(command) = &self.command {
            let limit = usize::from(area.width).saturating_sub(2);
            let (before, after) = command.text.visible(limit);
            let line = format!("{}{before}{after}", command.sign);
            frame.render_widget(Line::raw(line), area);
            let column = u16::try_from(1 + width(before)).unwrap_or(0);
            frame.set_cursor_position(Position::new(area.x + column, area.y));
            return;
        }
        let mode = self.mode(theme);
        let columns = mode.as_ref().map_or(0, |mode| mode.width() + GAP);
        let start = u16::try_from(columns).unwrap_or(0).min(area.width);
        let [first, keys] =
            Layout::horizontal([Constraint::Length(start), Constraint::Min(0)]).areas(area);
        if let Some(mode) = mode {
            frame.render_widget(Line::from(mode), first);
        }
        let mut hints = self.hints();
        // Half a hint helps nobody.
        let mut left = usize::from(keys.width);
        hints.retain(|hint| {
            let fits = hint.width() <= left;
            left = left.saturating_sub(hint.width() + GAP);
            fits
        });
        let line: Line = hints.iter().flat_map(|hint| hint.draw(theme)).collect();
        frame.render_widget(line, keys);
        place(hits, keys, &hints);
    }

    /// Whether letters are text or commands, as above a terminal.
    fn mode(&self, theme: Theme) -> Option<Span<'static>> {
        if self.is_time() {
            return None;
        }
        Some(if self.text.is_navigating() {
            let name = format!("NAVIGATION {}", self.text.unfinished());
            Span::styled(name.trim_end().to_string(), theme.selected())
        } else {
            Span::styled("TYPING", theme.typing())
        })
    }

    /// What is answered, and who will see this.
    fn above(&self, columns: usize, theme: Theme) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        if let Some(other) = &self.page.form.answered {
            let text = clean(&format!("{}: {}", other.author.name, plain(&other.text)));
            let rows = wrap(&text, columns.saturating_sub(2));
            let is_cut = rows.len() > MOST_QUOTED;
            for (at, row) in rows.into_iter().take(MOST_QUOTED).enumerate() {
                let more = if is_cut && at + 1 == MOST_QUOTED {
                    " …"
                } else {
                    ""
                };
                let row = fit(&format!("│ {row}{more}"), columns);
                lines.push(Line::styled(row, theme.dim()));
            }
        }
        let form = &self.page.form;
        let who = clean(&format!("Who sees it: {}", form.readers()));
        let style = if form.knows_readers && form.audience.is_none() {
            theme.dim()
        } else {
            theme.warning()
        };
        lines.push(Line::styled(fit(&who, columns), style));
        if self.is_time() {
            let text = "The remaining estimate goes down by the same time.";
            lines.push(Line::styled(fit(text, columns), theme.dim()));
        }
        if self.has_report {
            let text = "Or leave it only in this report. Jira doesn't get it then.";
            lines.push(Line::styled(fit(text, columns), theme.dim()));
        }
        lines
    }

    fn draw_line(
        &self,
        frame: &mut Frame,
        rows: Rect,
        (at, label, line): (usize, &str, &Input),
        theme: Theme,
        hits: &Hits,
    ) {
        let Some(area) = rows.rows().nth(at) else {
            return;
        };
        let is_here = self.focus == at;
        let (sign, style) = if is_here {
            (CURSOR, theme.selected())
        } else {
            (" ", theme.dim())
        };
        let limit = usize::from(area.width).saturating_sub(LABELS + 1);
        let (before, after) = line.visible(limit);
        let shown = if is_here {
            format!("{before}{after}")
        } else {
            fit(&clean(line.text()), limit)
        };
        let text = Line::from(vec![
            Span::styled(sign, theme.here()),
            Span::styled(pad(label, LABELS - 2), style),
            Span::raw(" "),
            Span::raw(shown),
        ]);
        frame.render_widget(text, area);
        let start = area.x + u16::try_from(LABELS).unwrap_or(0);
        if is_here {
            let column = u16::try_from(width(before)).unwrap_or(0);
            frame.set_cursor_position(Position::new(start + column, area.y));
        }
        hits.add(area, Target::Field { row: at, limit: 0 });
        let value = Rect { x: start, ..area }.intersection(area);
        hits.add(value, Target::Field { row: at, limit });
    }

    fn draw_label(&self, frame: &mut Frame, rows: Rect, theme: Theme) {
        let (sign, style) = if self.focus == TEXT {
            (CURSOR, theme.selected())
        } else {
            (" ", theme.dim())
        };
        if let Some(area) = rows.rows().nth(TEXT) {
            let label = Span::styled("Comment, if you like", style);
            frame.render_widget(
                Line::from(vec![Span::styled(sign, theme.here()), label]),
                area,
            );
        }
    }

    fn draw_text(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        // The cursor behind the last letter needs a column too.
        let columns = usize::from(area.width).saturating_sub(1);
        let visible = self.text.view(columns, usize::from(area.height));
        let rows = self.text.rows();
        hits.add(
            area,
            Target::Field {
                row: TEXT + rows.len() - 1,
                limit: columns,
            },
        );
        if self.text.text().is_empty() {
            let hint = "Markdown. Type @ to mention somebody.";
            frame.render_widget(Line::styled(fit(hint, columns), theme.dim()), area);
        }
        for (at, line) in visible.clone().zip(area.rows()) {
            frame.render_widget(Line::raw(self.text.shown(&rows[at])), line);
            let row = TEXT + at;
            hits.add(
                line,
                Target::Field {
                    row,
                    limit: columns,
                },
            );
        }
        if self.focus != TEXT {
            return;
        }
        let place = self.text.place();
        let to_u16 = |number: usize| u16::try_from(number).unwrap_or(0);
        let y = area.y + to_u16(place.row.saturating_sub(visible.start));
        let x = (area.x + to_u16(place.column)).min(area.right().saturating_sub(1));
        // After an arrow, the user reads the names.
        if self.offered.is_none() || self.names().is_none() {
            frame.set_cursor_position(Position::new(x, y));
        }
        self.draw_names(frame, area, (x, y), theme, hits);
    }

    /// Under the cursor, or above it at the end of the text.
    fn draw_names(
        &self,
        frame: &mut Frame,
        area: Rect,
        (x, y): (u16, u16),
        theme: Theme,
        hits: &Hits,
    ) {
        let Some(names) = self.names() else {
            return;
        };
        let has_letters = self.text.before_cursor().len() > names.start + 1;
        let here = self.offered.or(has_letters.then_some(0));
        let shown = names.people.iter().map(|person| clean(&person.name));
        let shown: Vec<String> = shown.collect();
        let longest = shown.iter().map(|name| width(name)).max().unwrap_or(0) + 2;
        let columns = u16::try_from(longest).unwrap_or(area.width).min(area.width);
        let rows = u16::try_from(shown.len()).unwrap_or(1);
        let below = area.bottom().saturating_sub(y + 1);
        let top = if below >= rows {
            y + 1
        } else {
            y.saturating_sub(rows)
        };
        let left = x.min(area.right().saturating_sub(columns));
        let list = Rect::new(left, top, columns, rows);
        frame.render_widget(Clear, list);
        for (at, ((name, person), row)) in
            shown.iter().zip(&names.people).zip(list.rows()).enumerate()
        {
            let is_here = here == Some(at);
            let (sign, style) = if is_here {
                (CURSOR, theme.selected())
            } else {
                (" ", Style::new())
            };
            let name = pad(name, usize::from(columns).saturating_sub(1));
            let line = vec![Span::styled(sign, theme.here()), Span::styled(name, style)];
            frame.render_widget(Line::from(line), row);
            hits.add(row, Target::Choice(person.id.clone()));
            if is_here {
                hits.choose(row);
            }
        }
    }

    /// The most important ones first, since the last ones may have no room.
    fn notes(&self, columns: usize, theme: Theme) -> Vec<Line<'static>> {
        let told = self.told.map(|text| (text, theme.warning()));
        let bad = self.problem.as_deref();
        let bad = bad.map(|text| (text, theme.danger()));
        let news = self.page.form.notes.iter();
        let news = news.map(|text| (text.as_str(), theme.warning()));
        let rows = told
            .into_iter()
            .chain(bad)
            .chain(news)
            .flat_map(|(text, style)| {
                let rows = text.lines().flat_map(|line| wrap(&clean(line), columns));
                rows.map(move |row| Line::styled(row, style))
            });
        rows.take(MOST_NOTES).collect()
    }

    fn hints(&self) -> Vec<Hint> {
        let ctrl = |keys: &str, what, c| {
            let event = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
            Hint::new(keys, what, Target::Key(event))
        };
        let send = match self.page.kind {
            PostKind::Time => "Log it",
            PostKind::Edit(_) => "Change it",
            PostKind::Comment | PostKind::Reply(_) => "Send",
        };
        let main = if self.is_alone {
            ctrl("Ctrl+r", "Restart", 'r')
        } else {
            ctrl("Ctrl+s", send, 's')
        };
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        let next = key("Tab", "Next", KeyCode::Tab);
        let ends_typing = !self.text.is_navigating() && self.can_navigate();
        let close = if ends_typing { "Stop typing" } else { "Close" };
        let close = key("Esc", close, KeyCode::Esc);
        let editor = ctrl("Ctrl+e", "Editor", 'e');
        let away = ctrl("Ctrl+x", "Throw away", 'x');
        let next = self.is_time().then_some(next);
        let others = if self.has_report {
            // The last one is cut off first, and here the text matters least.
            vec![main, ctrl("Ctrl+o", "Only here", 'o'), close, away, editor]
        } else if self.text.is_navigating() {
            let write = key("i", "Type", KeyCode::Char('i'));
            let undo = key("u", "Undo", KeyCode::Char('u'));
            vec![write, main, close, undo, editor, away]
        } else if self.is_time() {
            vec![main, editor, close, away]
        } else {
            vec![main, close, editor, away]
        };
        next.into_iter().chain(others).collect()
    }
}

/// Such as `Comment on PAY-142`.
pub(in crate::ui) fn title(key: &str, kind: &PostKind) -> String {
    let key = clean(key);
    match kind {
        PostKind::Comment => format!("Comment on {key}"),
        PostKind::Reply(_) => format!("Answer on {key}"),
        PostKind::Edit(_) => format!("Edit your comment on {key}"),
        PostKind::Time => format!("Log time on {key}"),
    }
}
