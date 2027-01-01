//! What shows that a criterion is met, on the whole screen: the file of the reviewed commit
//! with the test or the change, or the log of a check.

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Clear;

use super::View;
use super::detail::doc::{Doc, GAP, Join, code, pieces};
use super::detail::frame::with_margin;
use super::detail::pager::Pager;
use super::detail::proofs::mark;
use super::detail::shorten::{Long, fit_line, fit_with};
use super::failure::page::{Page, Reader};
use super::failure::text::{LogOf, Text, whole};
use super::top_page::TopPage;
use super::words::{EMPTY_FILE, count};
use crate::domain::proof::{Opens, ProofFile, SeenProof, Target};
use crate::domain::work::WorkId;
use crate::domain::{RunState, Subject};
use crate::ui::forms::Opened;
use crate::ui::notices::NOTHING_TO_OPEN;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

/// The part of a file with the proof.
const HERE: &str = "proof";
/// So many lines stand above it when the file opens.
const ABOVE: usize = 5;
/// Before the line with the proof, and before the others.
const POINTER: &str = "> ";
const OTHER: &str = "  ";
const NO_LINE: &str = "This file doesn't have the test or the line of the proof.";

/// A proof of a work.
#[derive(Clone, Debug, PartialEq)]
pub struct Proven {
    pub work: WorkId,
    pub proof: SeenProof,
}

/// An error is for the user.
pub fn open(proven: &Proven) -> Result<Opened, String> {
    let proof = &proven.proof;
    let (at, log, pager) = match &proof.opens {
        Some(Opens::File) => {
            let at = Subject::Proof(proven.work, proof.criterion.clone());
            (at, None, Pager::at_part(HERE.into()).below(ABOVE))
        }
        Some(Opens::Log {
            repo,
            run,
            job,
            url,
        }) => {
            let at = Subject::Log {
                repo: repo.clone(),
                run: *run,
                job: *job,
                step: None,
            };
            let name = match &proof.target {
                Some(Target::Check { name }) => name.clone(),
                _ => String::new(),
            };
            let log = LogOf {
                job: *job,
                name,
                step: None,
                state: RunState::Other,
                message: None,
            };
            (at, Some((log, url.clone())), Pager::default())
        }
        None => return Err(NOTHING_TO_OPEN.into()),
    };
    Ok(Opened::Page(Box::new(Evidence {
        proof: proof.clone(),
        at,
        log,
        page: Page::new(pager),
    })))
}

/// What the rows depend on.
#[derive(Debug, PartialEq)]
struct Basis {
    width: usize,
    theme: Theme,
    read: Option<Timestamp>,
}

/// What it shows comes from the looks of the view.
#[derive(Debug)]
struct Evidence {
    /// As it was when this opened.
    proof: SeenProof,
    at: Subject,
    /// The log and its page on GitHub, if it is about a check.
    log: Option<(LogOf, Option<String>)>,
    page: Page<Basis>,
}

impl Evidence {
    /// Where it stands.
    fn place(&self, view: &View, width: usize) -> Line<'static> {
        let dim = |text: String| Span::styled(text, view.theme.dim());
        if let Some((log, _)) = &self.log {
            let text = format!("Log of {}", clean(&log.name));
            return fit_line(vec![dim(text)], width).0;
        }
        let Some(file) = view.looks.proof(&self.at) else {
            return Line::default();
        };
        let line = file.line.map(|line| format!(":{line}"));
        let commit = format!("{GAP}as of {}", file.commit.short());
        let after = vec![Span::raw(line.unwrap_or_default()), dim(commit)];
        let path = Long::path(Span::raw(clean(&file.path)));
        fit_with(Vec::new(), path, after, width).0
    }
}

impl TopPage for Evidence {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        // The column for the cursor can still have that of the page behind.
        frame.render_widget(Clear, with_margin(area));
        let rows = [
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ];
        let [title, where_it_is, _, body] = Layout::vertical(rows).areas(area);
        let width = usize::from(area.width);
        let theme = view.theme;
        let text = Span::styled(clean(&self.proof.text), theme.title());
        frame.render_widget(
            fit_line(vec![mark(&self.proof, theme), text], width).0,
            title,
        );
        frame.render_widget(self.place(view, width), where_it_is);

        let basis = Basis {
            width,
            theme,
            read: view.looks.read_at(&self.at),
        };
        let make = || match &self.log {
            Some((log, url)) => {
                let url = url.as_deref();
                whole(view.looks.log(&self.at), log, url, width, theme)
            }
            None => Text::of(rows_of(view.looks.proof(&self.at), width, theme)),
        };
        self.page
            .draw(frame, body, (view.hits, theme), (basis, make));
    }

    fn reader(&self) -> &Reader {
        &self.page.reader
    }

    fn reader_mut(&mut self) -> &mut Reader {
        &mut self.page.reader
    }

    fn looks_at(&self) -> Subject {
        self.at.clone()
    }
}

/// The lines of the file with their numbers.
fn rows_of(file: Option<&ProofFile>, width: usize, theme: Theme) -> Doc {
    let mut doc = Doc::new(width, theme);
    let Some(file) = file else {
        return doc;
    };
    let lines = |count: u32| self::count(usize::try_from(count).unwrap_or(0), "line", "lines");
    doc.part("before");
    if file.lines.is_empty() {
        doc.note(EMPTY_FILE);
        return doc;
    }
    if file.line.is_none() {
        doc.wrapped(Span::raw(""), NO_LINE, theme.warning());
        doc.gap();
    }
    if file.before > 0 {
        doc.note(&format!("{} before", lines(file.before)));
    }
    let last = u32::try_from(file.lines.len()).unwrap_or(u32::MAX);
    let digits = file.before.saturating_add(last).to_string().len();
    for (number, line) in (file.before.saturating_add(1)..).zip(&file.lines) {
        let is_here = file.line == Some(number);
        if is_here {
            doc.part(HERE);
        }
        let (pointer, style) = if is_here {
            (POINTER, theme.title())
        } else {
            (OTHER, Style::new())
        };
        let indent = pointer.len() + digits + 1;
        let limit = width.saturating_sub(indent).max(1);
        for (index, piece) in pieces(&code(line), limit).into_iter().enumerate() {
            let (join, lead) = match index {
                0 => (Join::None, format!("{pointer}{number:>digits$} ")),
                _ => (Join::Direct, " ".repeat(indent)),
            };
            let look = if is_here { theme.key() } else { theme.dim() };
            let row = vec![Span::styled(lead, look), Span::styled(piece, style)];
            doc.push(Line::from(row), indent, join);
        }
        if is_here {
            doc.part("after");
        }
    }
    if file.after > 0 {
        doc.note(&format!("{} after", lines(file.after)));
    }
    doc
}
