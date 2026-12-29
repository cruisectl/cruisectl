//! All that is known about one of them, on the whole screen: each commit and file by its name.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::super::View;
use super::super::detail::doc::{Doc, GAP, Join};
use super::super::detail::pager::Pager;
use super::super::failure::page::Page;
use super::super::failure::text::Text;
use super::rows::{GOING_BY, about, name, name_style, nobody_looked};
use crate::domain::put_aside::{AsideCommit, AsideEntry, AsideKind, FirstOf, OnlyAside};
use crate::domain::{Sha, Subject};
use crate::ui::app::{Hint, place};
use crate::ui::forms::{Form, FormStep};
use crate::ui::hits::Target;
use crate::ui::text::{clean, width, wrap_path};
use crate::ui::theme::Theme;

const INDENT: &str = "  ";
/// Before the rest of a long name, so that it doesn't look like another one.
const REST: &str = "    ";
const COPY: &str = "To get a file back, copy it out of this folder.";
const NEEDS_GIT: &str = "To get one back, use Git in this folder, for example \"git show\" with \
    its number.";
const NO_GIT: &str = "Run no Git command inside of this folder: the agent could write its \
    settings, and Git starts programs that they name. Press r in the list to get \
    these commits back, or fetch them from another clone of the repo.";
const NO_GIT_OF_AGENT: &str = "The agent has a Git folder of its own in this one, .git/agent.git. \
    Run no Git command inside of that: the agent could write its settings, and Git starts \
    programs that they name. Press r in the list to put back the whole folder with these \
    commits, or fetch them from another clone of the repo.";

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
    /// Why the last look brought nothing.
    problem: Option<(String, Style)>,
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
    fn problem(&self, view: &View) -> Option<(String, Style)> {
        let has_failed = view.looks.has_failed(std::slice::from_ref(&self.at));
        let why = has_failed.then(|| view.looks.state(&self.at, view.now, view.theme));
        why.flatten()
    }
}

/// The keys of a page, with those of its own first.
pub fn hints<K: PartialEq>(page: &Page<K>, own: Vec<Hint>) -> Vec<Hint> {
    let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
    if page.is_typing() {
        return vec![
            key("Enter", "Keep", KeyCode::Enter),
            key("Esc", "Cancel", KeyCode::Esc),
        ];
    }
    let is_searching = page.is_searching();
    let mut hints = own;
    if is_searching {
        hints.push(key("n", "Next", KeyCode::Char('n')));
        hints.push(key("N", "Previous", KeyCode::Char('N')));
    }
    if page.has_rows() {
        hints.push(key("/", "Search", KeyCode::Char('/')));
    }
    let back = if is_searching { "End search" } else { "Close" };
    hints.push(key("Esc", back, KeyCode::Esc));
    hints
}

impl Form for AsidePage {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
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
            problem: self.problem(view),
        };
        let make = || {
            let mut doc = Doc::new(width, view.theme);
            let kind = self.entry.id.kind;
            begin(&mut doc, &about, kind);
            if let Some((why, style)) = self.problem(view) {
                doc.gap();
                doc.part("problem");
                doc.wrapped(Span::raw(""), &why, style);
            }
            match view.looks.only_aside(&self.entry.id) {
                Some(only) => go_on(&mut doc, only, kind, view),
                // The search would say that something isn't there.
                None => doc.is_partial = true,
            }
            Text::of(doc)
        };
        self.page
            .draw(frame, body, (view.hits, view.theme), (basis, make));

        let hints = hints(&self.page, Vec::new());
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

    fn says_problem(&self) -> bool {
        true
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
fn go_on(doc: &mut Doc, only: &OnlyAside, kind: AsideKind, view: &View) {
    doc.gap();
    for text in nobody_looked(only) {
        doc.wrapped(Span::raw(""), &text, view.theme.warning());
        doc.is_partial = true;
    }
    if only.is_empty() {
        let text = format!("Nothing would be lost with it, {GOING_BY}.");
        doc.wrapped(Span::raw(""), &text, Style::new());
        return;
    }
    names(doc, "Other repos", &only.repos);
    names(doc, "Very deep folders", &only.too_deep);
    let unknown = doc.rows.len();
    // The others have all in one Git folder, and the start of the page is about that.
    let is_work_folder = kind == AsideKind::WorkFolder;
    let how = |text| if is_work_folder { text } else { "" };
    commits(doc, ("Commits", how(NEEDS_GIT)), &only.own, view);
    let of_agent = ("Commits of the agent", how(NO_GIT_OF_AGENT));
    commits(doc, of_agent, &only.agent, view);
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

pub fn names(doc: &mut Doc, heading: &'static str, names: &FirstOf<String>) {
    list(doc, (heading, ""), names, |doc, name| {
        whole(doc, &clean(name));
    });
}

fn commits(
    doc: &mut Doc,
    heading: (&'static str, &str),
    commits: &FirstOf<AsideCommit>,
    view: &View,
) {
    list(doc, heading, commits, |doc, commit| {
        let old = commit.is_amended.then(|| "an earlier version".to_owned());
        let date = commit.date.map(|date| day(date, view));
        let after: Vec<String> = [old, date].into_iter().flatten().collect();
        commit_row(doc, (&commit.id, &commit.title), &after);
    });
}

pub fn day(at: Timestamp, view: &View) -> String {
    let day = view.time_zone.to_datetime(at).date();
    day.strftime("%-d %b %Y").to_string()
}

/// A commit by its number and title. What comes `after` them gets a row of its own if there is no
/// room.
pub fn commit_row(doc: &mut Doc, (id, title): (&Sha, &str), after: &[String]) {
    let id = doc.dim(format!("{INDENT}{}  ", clean(&id.short())));
    let title = clean(title);
    let after_title = after.iter().map(|text| GAP.len() + width(text));
    let columns = id.width() + width(&title) + after_title.sum::<usize>();
    if columns <= doc.width || title.trim().is_empty() {
        let after = after.iter().map(|text| doc.dim(format!("{GAP}{text}")));
        let spans = [id, Span::raw(title)].into_iter().chain(after);
        doc.line(spans.collect());
        return;
    }
    let indent = " ".repeat(id.width());
    doc.wrapped(id, &title, Style::new());
    if !after.is_empty() {
        let after = doc.dim(format!("{indent}{}", after.join(GAP)));
        doc.line(vec![after]);
    }
}

/// All of a name, on as many rows as it needs.
fn whole(doc: &mut Doc, name: &str) {
    if INDENT.len() + width(name) <= doc.width {
        doc.line(vec![Span::raw(INDENT), Span::raw(name.to_owned())]);
        return;
    }
    let limit = doc.width.saturating_sub(REST.len()).max(1);
    let (mut lead, mut join) = (INDENT, Join::None);
    for row in wrap_path(name, limit) {
        let line = vec![Span::raw(lead), Span::raw(row)];
        doc.push(Line::from(line), lead.len(), join);
        (lead, join) = (REST, Join::Direct);
    }
}

/// `how` says how to get these back, if the start of the page doesn't.
pub fn list<T>(
    doc: &mut Doc,
    (heading, how): (&'static str, &str),
    all: &FirstOf<T>,
    row: impl Fn(&mut Doc, &T),
) {
    if all.is_empty() {
        return;
    }
    doc.gap();
    doc.part(heading);
    doc.heading(heading, &all.total.to_string());
    if !how.is_empty() {
        let lead = Span::raw(INDENT);
        let style = doc.theme.dim();
        doc.wrapped(lead, how, style);
    }
    for one in &all.first {
        row(doc, one);
    }
    let more = all.total.saturating_sub(all.first.len());
    if more > 0 {
        doc.note(&format!(
            "{INDENT}and {more} more, which the search doesn't find"
        ));
        doc.is_partial = true;
    }
}
