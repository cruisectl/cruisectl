//! All that is known about one of them, on the whole screen: each commit and file by its name.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Clear;

use super::super::View;
use super::super::detail::doc::{Doc, GAP};
use super::super::detail::frame::with_margin;
use super::super::detail::pager::Pager;
use super::super::detail::shorten::Long;
use super::super::failure::page::Page;
use super::super::failure::text::Text;
use super::rows::{GOING_BY, about, name, name_style, nobody_looked};
use crate::domain::Subject;
use crate::domain::put_aside::{AsideCommit, AsideEntry, AsideKind, FirstOf, OnlyAside};
use crate::ui::app::{Hint, place};
use crate::ui::forms::{Form, FormStep};
use crate::ui::hits::Target;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

const INDENT: &str = "  ";
const COPY: &str = "To get something back, copy it out of this folder.";
const NO_GIT: &str = "Run no Git command inside of this folder: the agent could write its \
    settings, and Git starts programs that they name.";

pub fn open(entry: AsideEntry) -> Box<dyn Form> {
    Box::new(AsidePage {
        at: Subject::OnlyAside(entry.id.clone()),
        entry,
        page: Page::new(Pager::default()),
    })
}

/// What the rows depend on.
#[derive(Debug, PartialEq)]
struct Basis {
    width: usize,
    theme: Theme,
    read: Option<Timestamp>,
    /// It has ages in it.
    about: Vec<(String, Style)>,
}

/// What is in it comes from the looks of the view.
#[derive(Debug)]
struct AsidePage {
    /// As it was when this opened.
    entry: AsideEntry,
    at: Subject,
    page: Page<Basis>,
}

impl AsidePage {
    fn hints(&self) -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        if self.page.is_typing() {
            return vec![
                key("Enter", "Keep", KeyCode::Enter),
                key("Esc", "Cancel", KeyCode::Esc),
            ];
        }
        let is_searching = self.page.is_searching();
        let mut hints = Vec::new();
        if is_searching {
            hints.push(key("n", "Next", KeyCode::Char('n')));
            hints.push(key("N", "Previous", KeyCode::Char('N')));
        }
        if self.page.has_rows() {
            hints.push(key("/", "Search", KeyCode::Char('/')));
        }
        let back = if is_searching { "End search" } else { "Close" };
        hints.push(key("Esc", back, KeyCode::Esc));
        hints
    }
}

impl Form for AsidePage {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        // The column for the cursor can still have that of the list behind.
        frame.render_widget(Clear, with_margin(area));
        let rows = [Constraint::Fill(1), Constraint::Length(1)];
        let [body, keys] = Layout::vertical(rows).areas(area);
        let width = usize::from(area.width);
        let name = (name(&self.entry), name_style());
        let about = [vec![name], about(&self.entry, view)].concat();
        let basis = Basis {
            width,
            theme: view.theme,
            read: view.looks.read_at(&self.at),
            about: about.clone(),
        };
        let make = || {
            let mut doc = Doc::new(width, view.theme);
            begin(&mut doc, &about, self.entry.id.kind);
            if let Some(only) = view.looks.only_aside(&self.entry.id) {
                go_on(&mut doc, only, view);
            }
            Text::of(doc)
        };
        self.page
            .draw(frame, body, (view.hits, view.theme), (basis, make));

        let hints = self.hints();
        let line = Line::from_iter(hints.iter().flat_map(|hint| hint.draw(view.theme)));
        frame.render_widget(line, keys);
        place(view.hits, keys, hints.iter());
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        if !self.page.on_key(key) && key.code == KeyCode::Esc {
            return FormStep::Close;
        }
        FormStep::Stay
    }

    fn on_choice(&mut self, id: &str, _is_double: bool) -> FormStep {
        self.page.on_choice(id);
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.page.on_point(text, limit, column);
    }

    fn on_paste(&mut self, text: &str) {
        self.page.on_paste(text);
    }

    fn first_look(&self) -> Option<Subject> {
        Some(self.at.clone())
    }
}

/// Which one it is, what it is, where it is, and what the user can do with it.
fn begin(doc: &mut Doc, about: &[(String, Style)], kind: AsideKind) {
    doc.part("about");
    for (text, style) in about {
        doc.wrapped(Span::raw(""), text, *style);
    }
    doc.gap();
    doc.prose_note(match kind {
        AsideKind::WorkFolder => COPY,
        AsideKind::AgentGit | AsideKind::LeftByAgent => NO_GIT,
    });
}

/// What is in it.
fn go_on(doc: &mut Doc, only: &OnlyAside, view: &View) {
    doc.gap();
    for text in nobody_looked(only) {
        doc.wrapped(Span::raw(""), &text, view.theme.warning());
    }
    if only.is_empty() {
        let text = format!("Nothing would be lost with it, {GOING_BY}.");
        doc.wrapped(Span::raw(""), &text, Style::new());
        return;
    }
    names(doc, "Other repos", &only.repos);
    names(doc, "Very deep folders", &only.too_deep);
    let unknown = doc.rows.len();
    commits(doc, "Commits", &only.own, view);
    commits(doc, "Commits of the agent", &only.agent, view);
    names(doc, "Staged files", &only.staged);
    if let Some(files) = &only.files {
        names(doc, "Changed files", &files.changed);
        names(doc, "New files and folders", &files.new);
        names(doc, "Ignored files and folders", &files.ignored);
    }
    if doc.rows.len() > unknown {
        doc.gap();
        doc.prose_note(&format!(
            "These commits and files are nowhere else, {GOING_BY}."
        ));
    }
}

fn names(doc: &mut Doc, heading: &'static str, names: &FirstOf<String>) {
    list(doc, heading, names, |doc, name| {
        let name = Long::path(Span::raw(clean(name)));
        doc.line_with(vec![Span::raw(INDENT)], name, Vec::new());
    });
}

fn commits(doc: &mut Doc, heading: &'static str, commits: &FirstOf<AsideCommit>, view: &View) {
    list(doc, heading, commits, |doc, commit| {
        let day = |at: Timestamp| {
            let day = view.time_zone.to_datetime(at).date();
            day.strftime("%-d %b %Y").to_string()
        };
        let old = commit.is_amended.then(|| "an earlier version".to_owned());
        let after = [old, commit.date.map(day)].into_iter().flatten();
        let after = after.map(|text| doc.dim(format!("{GAP}{text}"))).collect();
        let id = doc.dim(format!("{INDENT}{}  ", clean(&commit.id.short())));
        let title = Long::text(Span::raw(clean(&commit.title)));
        doc.line_with(vec![id], title, after);
    });
}

fn list<T>(doc: &mut Doc, heading: &'static str, all: &FirstOf<T>, row: impl Fn(&mut Doc, &T)) {
    if all.is_empty() {
        return;
    }
    doc.gap();
    doc.part(heading);
    doc.heading(heading, &all.total.to_string());
    for one in &all.first {
        row(doc, one);
    }
    let more = all.total.saturating_sub(all.first.len());
    if more > 0 {
        doc.note(&format!("{INDENT}and {more} more"));
    }
}
