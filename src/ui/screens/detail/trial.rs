//! What an agent has seen when it tried the app of a story.

use ratatui::style::{Style, Stylize};
use ratatui::text::Span;

use super::doc::{Doc, GAP, Link};
use super::shorten::Long;
use super::words::{POINT, count};
use crate::clean::clean_lines;
use crate::domain::BAR;
use crate::domain::trial::TrialOutcome;
use crate::domain::work::{FindingNow, SeenCriterion, SeenFinding, SeenTrial, WorkId};
use crate::ui::signs;
use crate::ui::text::{clean, width};
use crate::ui::theme::Tone;

/// For texts that belong to the row above.
const INDENT: usize = 2;
const PICTURE: &str = "See the picture";

/// `when` is how long ago it was, if that is known.
pub fn draw(doc: &mut Doc, work: WorkId, trial: &SeenTrial, when: Option<&str>) {
    doc.gap();
    let by = trial.by.as_deref().map(|by| format!("by {}", clean(by)));
    let about: Vec<String> = by.into_iter().chain(when.map(str::to_owned)).collect();
    doc.heading("Last trial of the app", &about.join(", "));
    draw_doubts(doc, trial);
    for criterion in &trial.criteria {
        draw_criterion(doc, criterion);
    }
    if !trial.findings.is_empty() {
        doc.gap();
        doc.heading("What didn't work", "");
        for finding in &trial.findings {
            draw_finding(doc, work, finding);
        }
    }
    if trial.gone > 0 {
        let are = if trial.gone == 1 { "is" } else { "are" };
        let gone = count(trial.gone, "earlier finding", "earlier findings");
        doc.prose_note(&format!("{gone} {are} gone."));
    }
    if trial.left_out > 0 {
        let (more, were) = match trial.left_out {
            1 => ("more finding", "wasn't"),
            _ => ("more findings", "weren't"),
        };
        let text = format!("It had {} {more}, which {were} kept.", trial.left_out);
        warn(doc, &text);
    }
    if !trial.checked.is_empty() {
        doc.gap();
        doc.wrapped(
            Span::raw(""),
            "The agent says that it has tried:",
            Style::new(),
        );
        for text in &trial.checked {
            doc.wrapped(Span::raw(POINT), &clean(text), Style::new());
        }
    }
}

/// Why the trial says less than it seems to.
fn draw_doubts(doc: &mut Doc, trial: &SeenTrial) {
    if trial.is_old {
        let commit = clean(&trial.commit);
        let text = format!("It tried commit {commit}, and there is a newer one.");
        warn(doc, &text);
    }
    let Some(about) = &trial.about else {
        warn(doc, "It isn't known any more how the app was tried.");
        return;
    };
    if !about.has_started {
        warn(doc, "The app didn't start, so no agent has tried anything.");
        return;
    }
    if trial.is_all_untried() {
        warn(doc, "It could try none of the acceptance criteria.");
    }
    if !about.has_browser {
        warn(doc, "It had no browser, so it has seen no page.");
    }
    match &about.changed {
        None => warn(
            doc,
            "Nobody knows whether files of the commit were changed meanwhile.",
        ),
        Some(files) if !files.is_empty() => {
            let files: Vec<String> = files.iter().map(|file| clean(file)).collect();
            let text = format!(
                "These files of the commit were changed meanwhile, so it may have tried something \
                 else: {}",
                files.join(", ")
            );
            warn(doc, &text);
        }
        Some(_) => {}
    }
    if about.lost_pictures > 0 {
        let pictures = count(about.lost_pictures, "picture", "pictures");
        warn(doc, &format!("{pictures} that it names could not be kept."));
    }
}

fn warn(doc: &mut Doc, text: &str) {
    let style = doc.theme.warning();
    doc.wrapped(
        Span::styled(format!("{} ", signs::LOOK), style),
        text,
        style,
    );
}

fn draw_criterion(doc: &mut Doc, criterion: &SeenCriterion) {
    let (sign, tone, state) = match criterion.outcome {
        TrialOutcome::Works => (signs::DONE, Tone::Good, "works"),
        TrialOutcome::Fails => (signs::FAILED, Tone::Bad, "doesn't work"),
        TrialOutcome::NotTried => (signs::UNSURE, Tone::Quiet, "not tried"),
    };
    let words = criterion.words.as_deref();
    let words = words.unwrap_or("A criterion whose words can't be read any more");
    draw_row(doc, (sign, tone), words, state);
    if let Some(says) = &criterion.says {
        doc.quoted(INDENT, &clean_lines(says));
    }
}

/// Both the words and the state can be long, so the state is only in the same row if the words
/// leave room for it.
fn draw_row(doc: &mut Doc, (sign, tone): (&str, Tone), words: &str, state: &str) {
    let theme = doc.theme;
    let sign = Span::styled(format!("{sign} "), theme.sign(tone));
    let words = clean(words);
    let state_style = theme.word(tone);
    let needed = INDENT + width(&words) + width(GAP) + width(state);
    if needed <= doc.width {
        let state = Span::styled(format!("{GAP}{state}"), state_style);
        doc.line_with(vec![sign], Long::text(Span::raw(words)), vec![state]);
    } else {
        doc.wrapped(sign, &words, Style::new());
        doc.wrapped(Span::raw(" ".repeat(INDENT)), state, state_style);
    }
}

fn draw_finding(doc: &mut Doc, work: WorkId, finding: &SeenFinding) {
    let (sign, tone, state) = match finding.state {
        FindingNow::Open => (signs::FAILED, Tone::Bad, "open"),
        FindingNow::Wanted => (signs::FAILED, Tone::Bad, "you want it fixed"),
        // Nobody has looked at the app since.
        FindingNow::SaidFixed => (
            signs::UNSURE,
            Tone::Quiet,
            "fixed, as the agent says that wrote it",
        ),
        FindingNow::Rejected { is_agreed: true } => {
            (signs::OVER, Tone::Quiet, "both agents say it's no fault")
        }
        FindingNow::Rejected { is_agreed: false } => (
            signs::LOOK,
            Tone::Ask,
            "the agent that wrote it says it's wrong",
        ),
        FindingNow::Left => (signs::OVER, Tone::Quiet, "left as it is, as you said"),
    };
    draw_row(doc, (sign, tone), &finding.words, state);
    for (step, number) in finding.steps.iter().zip(1..) {
        let lead = format!("{}{number}. ", " ".repeat(INDENT));
        doc.wrapped(Span::raw(lead), &clean(step), Style::new());
    }
    if let Some(output) = &finding.output {
        let lead = format!("{}{BAR}", " ".repeat(INDENT));
        let lead = doc.edge(lead);
        doc.recorded_behind(&lead, output, Style::new());
    }
    if let Some(picture) = &finding.picture {
        let lead = " ".repeat(INDENT);
        doc.line(vec![Span::raw(lead), Span::raw(PICTURE).underlined()]);
        let range = INDENT..INDENT + width(PICTURE);
        doc.link(vec![(range, Link::Picture(work, picture.clone()))]);
    }
}
