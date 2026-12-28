//! The runs with their jobs, the failed ones first.

use crate::ui::signs;
use std::collections::BTreeSet;

use ratatui::style::Style;
use ratatui::text::Span;

use super::Context;
use super::doc::{Doc, GAP};
use super::shorten::Long;
use super::subject::{NoChecks, Subject};
use super::words::{NOT_READ, age, count, duration, run_event, run_mark, step_text};
use crate::domain::{Check, Gap, Job, MergeBlock, MergeState, Pr, Run, RunState};
use crate::ui::screens::looks::{Looks, Reason, deployments_of, failure_of, missing_jobs, reasons};
use crate::ui::screens::new_there;
use crate::ui::text::{clean, pad, width};
use crate::ui::theme::Tone;

/// How much of a log is shown.
const LOG_LINES: usize = 20;
const INDENT: &str = "  ";

/// The name of the part that holds a run.
pub fn part(id: u64) -> String {
    format!("run {id}")
}

/// Each has a part of its own, so that a reason can lead there.
pub fn part_of_job(run: u64, job: u64) -> String {
    format!("{} job {job}", part(run))
}

/// The run of any of its parts.
pub fn run_of(part: &str) -> Option<u64> {
    part.strip_prefix("run ")?.split(' ').next()?.parse().ok()
}

pub fn part_of_missing(name: &str) -> String {
    format!("missing {name}")
}

pub fn part_of_other(name: &str) -> String {
    format!("other {name}")
}

pub fn draw(doc: &mut Doc, subject: &Subject, pr: &Pr, looks: &Looks, context: &Context) {
    let (current, earlier) = subject.runs_of(pr);
    let others = subject.run_index.other_checks(pr);
    if pr.is_open() {
        draw_missing(doc, pr);
    }
    if current.is_empty() && others.is_empty() {
        doc.note(match subject.no_checks(pr) {
            NoChecks::Unread => NOT_READ,
            NoChecks::NoneRan => "No checks ran yet.",
            NoChecks::NoneFound => "None among the newest runs. Look on GitHub.",
        });
        return;
    }
    draw_runs(doc, current, Some(looks), context);
    if !others.is_empty() {
        doc.gap();
        doc.part("others");
        doc.heading("Other checks", "Look at them on GitHub");
        draw_others(doc, others, context);
    }
    if !earlier.is_empty() {
        doc.gap();
        doc.part("earlier");
        doc.heading("Earlier runs", "");
        // Nobody needs their logs any more, so nobody reads them.
        draw_runs(doc, earlier, None, context);
    }
}

/// The required checks that nothing else here tells about, as they never started.
fn draw_missing(doc: &mut Doc, pr: &Pr) {
    let of_clean = pr.clean.gaps().iter().filter_map(|gap| match gap {
        Gap::RequiredMissing(name) => Some(name),
        _ => None,
    });
    let by = match &pr.merge {
        MergeState::Blocked { by, .. } => &by[..],
        MergeState::Ready | MergeState::Unknown(_) => &[],
    };
    let of_merge = by.iter().filter_map(|block| match block {
        MergeBlock::CheckMissing(name) => Some(name),
        _ => None,
    });
    let names: BTreeSet<&String> = of_clean.chain(of_merge).collect();
    if names.is_empty() {
        return;
    }
    doc.part("missing");
    doc.heading("Required, but not started", "Find out what they wait for");
    for name in names {
        doc.part(part_of_missing(name));
        let symbol = Span::styled(format!("{} ", signs::WAITS), doc.theme.sign(Tone::Quiet));
        doc.line_with(vec![symbol], Long::text(Span::raw(clean(name))), Vec::new());
    }
    doc.gap();
}

/// Those without a known run, so there is no more to tell about them.
fn draw_others(doc: &mut Doc, mut checks: Vec<Check>, context: &Context) {
    checks.sort_by_key(|check| urgency(check.state.into()));
    for check in checks {
        doc.part(part_of_other(&check.name));
        let mark = run_mark(check.state.into(), context.theme);
        let symbol = mark.sign();
        let word = Span::styled(format!("{GAP}{}", mark.word), mark.word_style);
        let by = event(doc, check.event.as_deref().unwrap_or_default());
        let at = check.at.map(|at| format!("{GAP}{}", age(context.now, at)));
        let at = at.map(|at| doc.dim(at));
        let after = [word].into_iter().chain(by).chain(at).collect();
        let name = Span::raw(clean(&check.name));
        doc.line_with(vec![symbol], Long::text(name), after);
    }
}

fn draw_runs(doc: &mut Doc, mut runs: Vec<&Run>, looks: Option<&Looks>, context: &Context) {
    runs.sort_by_key(|run| urgency(run.state));
    for run in runs {
        doc.gap();
        draw_run(doc, run, looks, context);
    }
}

/// Without `looks`, nothing is said about the log.
pub fn draw_run(doc: &mut Doc, run: &Run, looks: Option<&Looks>, context: &Context) {
    doc.part(part(run.id));
    let mark = run_mark(run.state, context.theme);
    let symbol = mark.sign();
    let name = Span::styled(clean(&run.workflow), context.theme.title());
    let word = Span::styled(format!("{GAP}{}", mark.word), mark.word_style);
    let at = doc.dim(format!("{GAP}{}", age(context.now, run.at)));
    let after = [word].into_iter().chain(event(doc, &run.event));
    doc.line_with(vec![symbol], Long::text(name), after.chain([at]).collect());
    if run.state == RunState::WaitingForApproval {
        draw_approval(doc, run);
        if let Some(looks) = looks {
            draw_new_there(doc, run, looks, context);
        }
        doc.gap();
    }

    if run.jobs.is_none() {
        doc.line(vec![doc.dim("  Jobs not read yet.")]);
    }
    let mut jobs: Vec<&Job> = run.known_jobs().iter().collect();
    jobs.sort_by_key(|job| urgency(job.state));
    let failed = jobs.partition_point(|job| job.state.has_failed());
    let names = jobs.iter().map(|job| width(&clean(&job.name)));
    let names = names.max().unwrap_or(0).min(context.width / 2);
    let (failed, others) = jobs.split_at(failed);
    for job in failed {
        doc.part(part_of_job(run.id, job.id));
        draw_job(doc, job, names);
    }
    if let Some(looks) = looks.filter(|_| run.state.has_failed()) {
        draw_failure(doc, run, looks, context);
    }
    for job in others {
        doc.part(part_of_job(run.id, job.id));
        draw_job(doc, job, names);
    }
}

/// Two runs with one name can differ only in what started them.
fn event(doc: &Doc, event: &str) -> Option<Span<'static>> {
    let event = run_event(event);
    (!event.is_empty()).then(|| doc.dim(format!("{GAP}{event}")))
}

/// What goes on once you agree.
fn draw_approval(doc: &mut Doc, run: &Run) {
    let waiting = run.known_jobs().iter();
    let waiting = waiting.filter(|job| job.state == RunState::WaitingForApproval);
    let names: Vec<_> = waiting.map(|job| job.name.as_str()).collect();
    let text = if names.is_empty() {
        "Waits for your approval.".into()
    } else {
        format!("Waits for your approval to run {}.", names.join(", "))
    };
    doc.wrapped(Span::raw("  "), &text, doc.theme.warning());
}

/// What each environment that waits would get.
fn draw_new_there(doc: &mut Doc, run: &Run, looks: &Looks, context: &Context) {
    if let Some((state, style)) = looks.state(&deployments_of(run), context.now, context.theme) {
        doc.gap();
        doc.wrapped(Span::raw("  "), &state, style);
    }
    let waiting = looks.deployments(run).map(|found| &found.waiting[..]);
    let columns = context.width.saturating_sub(INDENT.len());
    for its in waiting.unwrap_or_default() {
        doc.gap();
        let new = new_there::text(its, context.now, columns, context.theme);
        for line in new.about.into_iter().chain(new.commits) {
            let style = line.style;
            let spans = line.spans.into_iter().map(|span| span.patch_style(style));
            doc.line([Span::raw(INDENT)].into_iter().chain(spans).collect());
        }
    }
}

fn draw_job(doc: &mut Doc, job: &Job, names: usize) {
    let mark = run_mark(job.state, doc.theme);
    // Passed is the usual case, and its symbol says enough.
    let outcome = match (job.seconds, job.state) {
        (Some(seconds), _) => doc.dim(duration(seconds)),
        (None, RunState::Passed) => Span::raw(""),
        (None, _) => {
            let word = step_text(job).unwrap_or_else(|| mark.word.into());
            Span::styled(word, mark.word_style)
        }
    };
    doc.line(vec![
        Span::styled(format!("  {} ", mark.symbol), mark.style),
        Span::raw(format!("{}   ", pad(&clean(&job.name), names))),
        outcome,
    ]);
}

fn draw_failure(doc: &mut Doc, run: &Run, looks: &Looks, context: &Context) {
    if let Some((state, style)) = looks.state(&failure_of(run), context.now, context.theme) {
        doc.gap();
        doc.wrapped(Span::raw("    "), &state, style);
        doc.gap();
    }
    let Some(failure) = looks.failure(run) else {
        return;
    };
    for reason in reasons(failure) {
        draw_reason(doc, &reason);
    }
    if let Some(note) = missing_jobs(failure) {
        doc.wrapped(Span::raw("    "), note, doc.theme.warning());
        doc.gap();
    }
}

/// The message, or the end of the log, right below the jobs that failed.
fn draw_reason(doc: &mut Doc, reason: &Reason) {
    if !reason.lines.is_empty() {
        doc.gap();
        let title = Span::styled(format!("    {}", reason.title), doc.theme.title());
        let place = reason.place.as_ref();
        let place = place.map(|place| Span::raw(format!("{GAP}{place}")));
        let hidden = reason.lines.len().saturating_sub(LOG_LINES);
        let before = reason
            .before
            .map(|before| before.saturating_add(hidden as u64));
        let before = before.filter(|before| *before > 0).map(|before| {
            let before = usize::try_from(before).unwrap_or(usize::MAX);
            let before = count(before, "line", "lines");
            doc.dim(format!("{GAP}{before} before"))
        });
        doc.line([title].into_iter().chain(place).chain(before).collect());
        doc.recorded(4, &reason.lines[hidden..].join("\n"), Style::new());
    }
    for note in &reason.notes {
        doc.wrapped(Span::raw("    "), note, doc.theme.warning());
    }
    doc.gap();
}

fn urgency(state: RunState) -> u8 {
    match state {
        RunState::Failed | RunState::TimedOut | RunState::StartupFailure => 0,
        RunState::WaitingForApproval | RunState::ActionRequired | RunState::Other => 1,
        RunState::Running => 2,
        RunState::Queued => 3,
        RunState::Cancelled | RunState::Stale => 4,
        RunState::Passed => 5,
        RunState::Skipped | RunState::Neutral => 6,
    }
}
