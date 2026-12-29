//! Why a run failed, on the whole screen, and the log of a step.

pub(super) mod page;
pub(super) mod text;

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Clear;

use self::page::{Page, Reader};
use self::text::{LogOf, MESSAGE, whole, why};
use super::View;
use super::detail::doc::GAP;
use super::detail::frame::with_margin;
use super::detail::pager::Pager;
use super::detail::shorten::fit_line;
use super::looks::failure_of;
use super::top_page::{OwnCmd, TopPage, TopStep};
use super::words::{run_mark, run_word};
use crate::domain::{Run, Snapshot, Subject};
use crate::ui::Cmd;
use crate::ui::forms::Opened;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

/// So many lines stand above the message when a log opens.
const ABOVE: usize = 5;

/// For the run with this ID.
pub fn open(run: u64, s: &Snapshot) -> Result<Opened, String> {
    let run = s.runs.iter().find(|known| known.id == run);
    let run = run.ok_or("This run isn't there any more.")?;
    Ok(Opened::Page(Box::new(Why {
        run: run.clone(),
        found: Page::new(Pager::default()),
        log: None,
    })))
}

/// What the rows depend on.
#[derive(Debug, PartialEq)]
struct Basis {
    width: usize,
    theme: Theme,
    read: Option<Timestamp>,
    run: Run,
}

/// What it shows comes from the looks of the view, so that nothing is kept twice.
#[derive(Debug)]
struct Why {
    /// As it was when this opened.
    run: Run,
    found: Page<Basis>,
    /// The log in front, if one is open.
    log: Option<(LogOf, Page<Basis>)>,
}

impl Why {
    fn log_subject(&self, log: &LogOf) -> Subject {
        Subject::Log {
            repo: self.run.repo.clone(),
            run: self.run.id,
            job: log.job,
            step: log.step.as_ref().map(|step| step.number),
        }
    }

    /// The same attempt, as far as anyone knows by now.
    fn newest<'a>(&'a self, s: &'a Snapshot) -> &'a Run {
        let is_same = |run: &&Run| (run.id, run.attempt) == (self.run.id, self.run.attempt);
        s.runs.iter().find(is_same).unwrap_or(&self.run)
    }

    /// The log for the row with the cursor.
    fn log_at_cursor(&self) -> Option<LogOf> {
        let (text, row) = self.found.reader.at_cursor()?;
        text.log_at(row).cloned()
    }

    fn open_log(&mut self) {
        let Some(log) = self.log_at_cursor() else {
            return;
        };
        let pager = match &log.message {
            Some(_) => Pager::at_part(MESSAGE.into()).below(ABOVE),
            None => Pager::default(),
        };
        self.log = Some((log, Page::new(pager)));
    }

    /// The run, or the job whose log is in front.
    fn title(&self, run: &Run, width: usize, theme: Theme) -> Line<'static> {
        let dim = |text: String| Span::styled(text, theme.dim());
        let (state, name, about) = match &self.log {
            Some((log, _)) => {
                let step = log.step.as_ref().map(|step| clean(&step.name));
                let step = step.unwrap_or_else(|| "all steps".into());
                (log.state, &log.name, format!("{GAP}Log of {step}"))
            }
            None => {
                let [repo, branch] = [&run.repo, &run.branch].map(|text| clean(text));
                let state = run_word(run.state);
                let about = format!("{GAP}{state}{GAP}{repo}{GAP}{branch}");
                (run.state, &run.workflow, about)
            }
        };
        let mark = run_mark(state, theme);
        let symbol = mark.sign();
        let name = Span::styled(clean(name), theme.title());
        fit_line(vec![symbol, name, dim(about)], width).0
    }
}

impl TopPage for Why {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        // The column for the cursor can still have that of the page behind.
        frame.render_widget(Clear, with_margin(area));
        let rows = [
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ];
        let [title, _, body] = Layout::vertical(rows).areas(area);
        let run = self.newest(view.snapshot);
        let width = usize::from(area.width);
        let theme = view.theme;
        frame.render_widget(self.title(run, width, theme), title);

        let basis = |at: &Subject| Basis {
            width,
            theme,
            read: view.looks.read_at(at),
            run: run.clone(),
        };
        let with = (view.hits, theme);
        match &self.log {
            Some((log, page)) => {
                let at = self.log_subject(log);
                let make = || whole(view.looks.log(&at), log, Some(&run.url), width, theme);
                page.draw(frame, body, with, (basis(&at), make));
            }
            None => {
                let at = failure_of(&self.run);
                let now = view.looks.read_at(&at).unwrap_or(view.now);
                let make = || why(view.looks.failure(&self.run), run, (width, theme), now);
                self.found.draw(frame, body, with, (basis(&at), make));
            }
        }
    }

    fn reader(&self) -> &Reader {
        let page = self.log.as_ref().map_or(&self.found, |(_, page)| page);
        &page.reader
    }

    fn reader_mut(&mut self) -> &mut Reader {
        let page = self.log.as_mut().map_or(&mut self.found, |(_, page)| page);
        &mut page.reader
    }

    fn looks_at(&self) -> Subject {
        match &self.log {
            Some((log, _)) => self.log_subject(log),
            None => failure_of(&self.run),
        }
    }

    fn own(&self) -> Vec<OwnCmd> {
        let opens = self.log.is_none() && self.log_at_cursor().is_some();
        let open = OwnCmd {
            cmd: Cmd::Open,
            name: "Whole log",
            refusal: None,
        };
        opens.then_some(open).into_iter().collect()
    }

    fn on_own(&mut self, _cmd: Cmd) -> TopStep {
        self.open_log();
        TopStep::Stay
    }

    fn has_step_back(&self) -> bool {
        self.log.is_some()
    }

    fn step_back(&mut self) {
        self.log = None;
    }
}
