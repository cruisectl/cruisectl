//! The rows of the screen: why the jobs failed, and a whole log.

use std::borrow::Cow;

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::domain::{
    FailedJob, FailedStep, FailedTest, FailedTests, Failure, Finding, Job, LineKind, Log, LogLine,
    NoJobs, NoLog, Run, RunState, Source,
};
use crate::ui::screens::detail::doc::{Doc, GAP, Join, code, pieces};
use crate::ui::screens::looks::{BROKEN, NO_FAILED_JOB, NO_NOTES, missing_jobs, place};
use crate::ui::screens::words::{age, count, duration, run_mark};
use crate::ui::text::clean;
use crate::ui::theme::Theme;

/// The part of a log with the message.
pub const MESSAGE: &str = "message";
const EMPTY: &str = "The log is empty.";
const INDENT: &str = "    ";
/// So many tests are compared with other runs, and so many of these are named. The log
/// has to stay near.
const MOST_TESTS: usize = 5;
const MOST_RUNS: usize = 3;
/// Before the line with the message.
const POINTER: &str = "  > ";

#[derive(Debug)]
pub struct Text {
    pub doc: Doc,
    /// The logs that open from the parts of the text.
    logs: Vec<LogOf>,
}

/// A log that can be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogOf {
    pub job: u64,
    pub name: String,
    /// Without one, it is the log of the whole job.
    pub step: Option<FailedStep>,
    pub state: RunState,
    pub message: Option<Message>,
}

/// Where the message of a job stands in its log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// The number of its line, if the whole log was counted.
    line: Option<u64>,
    /// What stands around it, and which of these lines it is.
    lines: Vec<String>,
    at: usize,
}

impl LogOf {
    fn part(&self) -> String {
        format!("job {}", self.job)
    }
}

impl Text {
    fn new(width: usize, theme: Theme) -> Self {
        Self::of(Doc::new(width, theme))
    }

    /// Without any logs to open.
    pub fn of(doc: Doc) -> Self {
        Self {
            doc,
            logs: Vec::new(),
        }
    }

    /// The log that opens from this row.
    pub fn log_at(&self, row: usize) -> Option<&LogOf> {
        let part = &self.doc.rows.get(row)?.part;
        self.logs.iter().find(|log| log.part() == *part)
    }

    /// The row with the name of a job. What follows belongs to it.
    fn job(&mut self, log: LogOf) {
        self.doc.part(log.part());
        let step = log.step.as_ref().map(|step| clean(&step.name));
        self.name(log.state, &log.name, step);
        self.logs.push(log);
    }

    fn name(&mut self, state: RunState, name: &str, about: Option<String>) {
        let theme = self.doc.theme;
        let mark = run_mark(state, theme);
        self.doc.line(vec![
            Span::styled(format!("{} ", mark.symbol), mark.style),
            Span::styled(clean(name), theme.title()),
            self.doc
                .dim(about.map_or_else(String::new, |about| format!("{GAP}{about}"))),
        ]);
    }

    /// A job that didn't fail, with its whole log if it can have one.
    fn other_job(&mut self, job: &Job) {
        let time = job.seconds.map(duration);
        let about = time.unwrap_or_else(|| run_mark(job.state, self.doc.theme).word.into());
        if is_without_log(job.state) {
            self.doc.part(format!("no log {}", job.id));
        } else {
            let log = whole_log(job);
            self.doc.part(log.part());
            self.logs.push(log);
        }
        self.name(job.state, &job.name, Some(about));
    }

    fn warning(&mut self, text: &str) {
        let style = self.doc.theme.warning();
        self.doc.wrapped(Span::raw("  "), text, style);
    }

    fn page_of(&mut self, url: &str) {
        let text = format!("Look at the run on GitHub: {url}");
        self.doc.wrapped(Span::raw("  "), &text, Style::new());
    }

    /// The lines as they are, with the message marked.
    fn lines(&mut self, lines: &[LogLine], message: Option<usize>) {
        for (index, line) in lines.iter().enumerate() {
            let lead = if message == Some(index) {
                POINTER
            } else {
                INDENT
            };
            self.log_line(lead, line, message == Some(index));
        }
    }

    fn log_line(&mut self, lead: &'static str, line: &LogLine, is_message: bool) {
        let theme = self.doc.theme;
        let style = match line.kind {
            _ if is_message => theme.danger(),
            LineKind::Plain => Style::new(),
            LineKind::Group => theme.title(),
            LineKind::Command => theme.active(),
            LineKind::Debug | LineKind::Cut => theme.dim(),
            LineKind::Notice => theme.good(),
            LineKind::Warning => theme.warning(),
            LineKind::Error => theme.danger().not_bold(),
            // Notes for GitHub's own page.
            LineKind::GroupEnd | LineKind::Action => return,
        };
        let indent = lead.len();
        let limit = self.doc.width.saturating_sub(indent).max(1);
        let text = code(&said(line));
        for (index, piece) in pieces(&text, limit).into_iter().enumerate() {
            let (join, lead) = match index {
                0 => (Join::None, Cow::Borrowed(lead)),
                _ => (Join::Direct, Cow::Owned(" ".repeat(indent))),
            };
            let lead = Span::styled(lead, theme.danger());
            let line = Line::from(vec![lead, Span::styled(piece, style)]);
            self.doc.push(line, indent, join);
        }
    }
}

/// A color alone would say nothing to some.
fn said(line: &LogLine) -> String {
    let kind = match line.kind {
        LineKind::Error => "Error: ",
        LineKind::Warning => "Warning: ",
        LineKind::Notice => "Notice: ",
        _ => "",
    };
    format!("{kind}{}", line.text)
}

/// Whether nothing of the job ran, at least so far.
fn is_without_log(state: RunState) -> bool {
    matches!(
        state,
        RunState::Queued
            | RunState::Skipped
            | RunState::WaitingForApproval
            | RunState::ActionRequired
    )
}

fn whole_log(job: &Job) -> LogOf {
    LogOf {
        job: job.id,
        name: job.name.clone(),
        step: None,
        state: job.state,
        message: None,
    }
}

/// Why the run failed. The reason comes first. One that didn't fail names its jobs.
pub fn why(
    failure: Option<&Failure>,
    run: &Run,
    (width, theme): (usize, Theme),
    now: Timestamp,
) -> Text {
    let mut text = Text::new(width, theme);
    let Some(failure) = failure else {
        return text;
    };
    let mut jobs = failure.jobs.iter();
    let has_ended_well = failure.has_ended_well();
    if failure.state == RunState::Passed && !failure.jobs.is_empty() {
        text.doc.note("The run passed, although a job failed.");
        text.doc.gap();
    }
    if failure.is_workflow_broken {
        text.warning(BROKEN);
        text.page_of(&run.url);
    } else if let Some(first) = jobs.next() {
        text.job(log_of(first));
        reason(&mut text, first, |text| {
            tests(text, &failure.tests, run, now);
        });
    } else if failure.is_running() {
        text.doc.note("No job has failed so far.");
    } else if has_ended_well {
        if failure.rest.is_empty() && failure.missing.is_none() {
            text.doc.note("This run has no jobs.");
        }
    } else {
        text.warning(NO_FAILED_JOB);
        text.page_of(&run.url);
    }
    let missing = failure.missing.filter(|_| has_ended_well);
    let missing = missing.map(|why| match why {
        NoJobs::TooMany => "This run has too many jobs to read all of them. Open it on GitHub.",
        NoJobs::Failed => "GitHub didn't send all jobs. cruisectl tries it again.",
    });
    if let Some(note) = missing.or_else(|| missing_jobs(failure)) {
        text.doc.gap();
        text.warning(note);
    }
    if jobs.len() > 0 {
        text.doc.gap();
        text.doc.part("others");
        text.doc.heading("Other failed jobs", "");
        for job in jobs {
            text.job(log_of(job));
            in_short(&mut text, job);
        }
    }
    let has_failed = |job: &&Job| failure.jobs.iter().any(|failed| failed.id == job.id);
    let running = run.known_jobs().iter();
    let running = running.filter(|job| job.state == RunState::Running && !has_failed(job));
    let running: Vec<&Job> = running.filter(|_| failure.is_running()).collect();
    let is_unknown = failure.is_running() && run.jobs.is_none();
    if !running.is_empty() || is_unknown {
        text.doc.gap();
        text.doc.part("running");
        text.doc.heading("Still running", "");
        if is_unknown {
            text.doc.note("  Jobs not read yet.");
        }
        for job in running {
            text.job(whole_log(job));
        }
    }
    // Those that run stand above, with what is newest about them.
    let is_other = |job: &&Job| !failure.is_running() || job.state != RunState::Running;
    let rest: Vec<&Job> = failure.rest.iter().filter(is_other).collect();
    if !rest.is_empty() {
        text.doc.gap();
        text.doc.part("rest");
        if has_ended_well && failure.jobs.is_empty() {
            text.doc.heading("Jobs", "");
        } else {
            text.doc.heading("Other jobs", "");
        }
        for job in rest {
            text.other_job(job);
        }
    }
    text.doc.trim_end();
    text
}

fn log_of(job: &FailedJob) -> LogOf {
    LogOf {
        job: job.id,
        name: job.name.clone(),
        step: job.step.clone(),
        state: RunState::Failed,
        message: message(job).map(|at| Message {
            line: job.log.before.map(|before| before + at as u64),
            lines: job.log.lines.iter().map(|line| line.text.clone()).collect(),
            at,
        }),
    }
}

/// The line of the shown log with the message.
fn message(job: &FailedJob) -> Option<usize> {
    job.finding.as_ref()?.index_in(&job.log.lines)
}

/// `more` adds what comes before the log.
fn reason(text: &mut Text, job: &FailedJob, more: impl FnOnce(&mut Text)) {
    let lines = &job.log.lines[..];
    let lines = if job.log.is_blank() { &[] } else { lines };
    let theme = text.doc.theme;
    if let Some(finding) = &job.finding {
        let title = Span::styled(format!("  {}", why_word(finding)), theme.title());
        let place = finding.place.as_ref().map(place);
        let place = place.map(|place| Span::raw(format!("{GAP}{place}")));
        text.doc.line([title].into_iter().chain(place).collect());
        // The answer comes first, however long the lines before it are.
        let start = message(job).filter(|_| finding.from != Source::Annotation);
        let start = start.and_then(|at| {
            let mut said = finding.text.iter();
            said.position(|said| *said == lines[at].text)
        });
        let said = finding.text[start.unwrap_or(0)..].join("\n");
        text.doc.recorded(INDENT.len(), &said, theme.danger());
    }
    more(text);
    if job.finding.is_some() {
        if !lines.is_empty() {
            let title = match message(job) {
                Some(_) => "  The log around it",
                None => "  The end of the log",
            };
            text.doc.gap();
            text.doc.line(vec![Span::styled(title, theme.title())]);
        }
    } else if !lines.is_empty() {
        let title = "  No clear message. The log ends like this:";
        text.doc.line(vec![Span::styled(title, theme.title())]);
    }
    if !lines.is_empty() {
        if let Some(before) = job.log.before.filter(|before| *before > 0) {
            let before = usize::try_from(before).unwrap_or(usize::MAX);
            let before = count(before, "line", "lines");
            text.doc.note(&format!("{INDENT}{before} before"));
        }
        text.lines(lines, message(job));
    }
    notes(text, job);
}

/// In which other runs the same tests failed. Then the change is often not the reason.
fn tests(text: &mut Text, failed: &FailedTests, run: &Run, now: Timestamp) {
    if failed.shown.is_empty() {
        return;
    }
    text.doc.gap();
    if failed.compared == 0 {
        let unknown = "cruisectl has read no other run with failed tests to compare with yet.";
        text.doc
            .wrapped(Span::raw("  "), unknown, text.doc.theme.dim());
        text.doc.gap();
        return;
    }
    let others = count(failed.compared, "other failed run", "other failed runs");
    let title = format!("  The same tests in the {others} that cruisectl has read");
    let title = Span::styled(title, text.doc.theme.title());
    text.doc.line(vec![title]);
    for test in failed.shown.iter().take(MOST_TESTS) {
        let is_sure = failed.in_part == 0;
        let said = elsewhere(test, run, is_sure, now);
        text.doc.wrapped(Span::raw(INDENT), &said, Style::new());
    }
    let shown = failed.shown.iter().take(MOST_TESTS);
    if failed.in_part > 0 && shown.into_iter().any(|test| test.elsewhere.is_empty()) {
        let unsure = "Not everything that failed in them was read, so that isn't sure.";
        text.doc
            .wrapped(Span::raw(INDENT), unsure, text.doc.theme.dim());
    }
    let more = failed.shown.len().saturating_sub(MOST_TESTS) + failed.more;
    if more > 0 {
        let more = count(more, "more test", "more tests");
        text.doc.note(&format!("{INDENT}{more} failed here"));
    }
    text.doc.gap();
}

/// `cart::adds also failed on main, 2d ago`
fn elsewhere(test: &FailedTest, run: &Run, is_sure: bool, now: Timestamp) -> String {
    let runs = test.elsewhere.iter().take(MOST_RUNS).map(|at| {
        let place = if at.run == run.id {
            format!("in attempt {} of this run", at.attempt)
        } else {
            format!("on {}", at.branch)
        };
        match &age(now, at.at)[..] {
            "now" => format!("{place} just now"),
            age => format!("{place}, {age} ago"),
        }
    });
    let mut runs: Vec<String> = runs.collect();
    let more = test.elsewhere.len().saturating_sub(MOST_RUNS) + test.more;
    if more > 0 {
        runs.push(format!(
            "on {}",
            count(more, "more branch", "more branches")
        ));
    }
    if runs.is_empty() {
        let not_there = if is_sure {
            "failed in none of them"
        } else {
            "wasn't found in them"
        };
        return format!("{} {not_there}", test.name);
    }
    format!("{} also failed {}", test.name, runs.join(", and "))
}

/// Why something about a job is missing.
fn notes(text: &mut Text, job: &FailedJob) {
    if let Some(note) = note(&job.log) {
        text.warning(&note);
    } else if job.finding.is_none() && job.log.is_empty() {
        text.doc.note(&format!("  {EMPTY}"));
    }
    if job.lacks_notes {
        text.warning(NO_NOTES);
    }
}

/// The message of a job that isn't the first one.
fn in_short(text: &mut Text, job: &FailedJob) {
    let line = message(job).map(|at| job.log.lines[at].text.as_str());
    let first = || job.finding.as_ref()?.text.first().map(String::as_str);
    if let (Some(line), Some(finding)) = (line.or_else(first), &job.finding) {
        let guess = if finding.is_sure { "" } else { "Probably: " };
        let line = clean(line.trim());
        text.doc
            .line(vec![Span::raw(format!("{INDENT}{guess}{line}"))]);
    } else {
        notes(text, job);
    }
}

fn why_word(finding: &Finding) -> &'static str {
    if finding.is_sure {
        "Why it failed"
    } else {
        "Probably why it failed"
    }
}

/// What to know about a log that isn't complete.
fn note(log: &Log) -> Option<Cow<'static, str>> {
    let is_empty = log.lines.is_empty();
    let note = match log.missing.as_ref()? {
        NoLog::Refused(why) => return Some(format!("The log can't be read. {why}").into()),
        NoLog::Gone => "The log is no longer available.",
        NoLog::StillRunning => "The job still runs. The log of a step comes when it ends.",
        NoLog::TooLarge if is_empty => "The log is too large. Look at it on GitHub.",
        NoLog::TooLarge => "The log is too large, so only its end was read.",
        NoLog::Failed => "The log could not be read. cruisectl tries it again.",
    };
    Some(note.into())
}

/// A log as far as GitHub has it, and its page there, if that is known. Without a known
/// message, its end is in front.
pub fn whole(log: Option<&Log>, of: &LogOf, url: Option<&str>, width: usize, theme: Theme) -> Text {
    let mut text = Text::new(width, theme);
    let Some(log) = log else {
        return text;
    };
    let message = of.message.as_ref();
    let message = message.and_then(|message| place_of(&log.lines, message));
    text.doc.follows = of.message.is_none();
    // The end is the next best place.
    let end = || log.lines.len().checked_sub(1);
    let front = message.or_else(end).filter(|_| of.message.is_some());
    text.doc.part("before");
    // Nobody counts what comes before the end of a large log, also while it grows.
    let is_large = log.missing == Some(NoLog::TooLarge) || log.before.is_none();
    let is_told = is_large && !log.lines.is_empty();
    if is_told {
        text.warning("Only the end of the log is here, because it is too large.");
        if let Some(url) = url {
            text.page_of(url);
        }
        text.doc.gap();
    } else if log.missing.is_none() && log.is_blank() {
        text.doc.note(EMPTY);
    }
    for (index, line) in log.lines.iter().enumerate() {
        let is_message = message == Some(index);
        if front == Some(index) {
            text.doc.part(MESSAGE);
        }
        text.log_line(if is_message { POINTER } else { INDENT }, line, is_message);
        if front == Some(index) {
            text.doc.part("after");
        }
    }
    let is_told = is_told && log.missing == Some(NoLog::TooLarge);
    if let Some(note) = note(log).filter(|_| !is_told) {
        text.doc.gap();
        text.warning(&note);
    }
    text
}

/// The line of the message, by its number, or else the one with the most of the same
/// lines around it: many tools repeat what failed at the end.
fn place_of(lines: &[LogLine], message: &Message) -> Option<usize> {
    let Message {
        line,
        lines: around,
        at,
    } = message;
    let text = around.get(*at)?;
    let is_it = |index: &usize| lines.get(*index).is_some_and(|line| line.text == *text);
    let number = line.and_then(|line| usize::try_from(line).ok());
    let same_around = |index: &usize| {
        let there = around.iter().enumerate().filter(|(other, text)| {
            let line = (index + other).checked_sub(*at);
            line.and_then(|line| lines.get(line))
                .is_some_and(|line| line.text == **text)
        });
        there.count()
    };
    let best = || (0..lines.len()).filter(is_it).max_by_key(same_around);
    number.filter(is_it).or_else(best)
}
