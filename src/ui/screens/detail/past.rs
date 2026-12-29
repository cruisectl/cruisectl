//! The steps that a work has behind it, in columns.

use ratatui::style::Style;
use ratatui::text::Span;

use super::Context;
use super::doc::{Doc, GAP};
use super::shorten::Long;
use super::words::{count, duration, price};
use super::work::ago;
use crate::domain::work::{Hold, HowEnded, PastStep, Tried, WorkPage, WorkView};
use crate::ui::signs;
use crate::ui::text::{pad, width};
use crate::ui::theme::Theme;

/// For texts that belong to the row above.
const INDENT: usize = 2;
/// More tries than these are only counted at a question.
const MOST_TRIES: usize = 5;

/// The newest comes first.
pub fn draw_steps(doc: &mut Doc, page: &WorkPage, work: &WorkView, context: &Context) {
    if page.steps.is_empty() && page.unread.is_empty() {
        doc.note("No step has begun yet.");
    }
    let newest = page.steps.last().map(|step| step.id);
    let state = |step: &PastStep| {
        // Nobody knows about another one without an end whether it still runs.
        let is_newest = Some(step.id) == newest;
        match work.hold {
            _ if is_newest && work.step == Some(step.step) => OpenStep::Runs,
            Some(Hold::Paused) if is_newest && work.was_stopped => OpenStep::Paused,
            Some(Hold::TakenOver) if is_newest && work.was_stopped => OpenStep::TakenOver,
            _ => OpenStep::Lost,
        }
    };
    let steps = page.steps.iter().rev();
    let rows = steps.map(|step| Row::new(step, state(step), context));
    draw_rows(doc, &rows.collect::<Vec<_>>());
    if page.earlier > 0 {
        doc.note(&count(page.earlier, "earlier step", "earlier steps"));
    }
}

/// Whoever decides about more rounds has to know what came of the last ones.
pub fn draw_tries(doc: &mut Doc, page: &WorkPage, context: &Context) {
    let steps = page.steps.iter().rev();
    let tries: Vec<_> = steps.filter(|step| step.tried.is_some()).collect();
    if tries.is_empty() {
        return;
    }
    doc.gap();
    doc.heading("What was tried", "the newest first");
    let rows = tries.iter().take(MOST_TRIES);
    let rows = rows.map(|step| Row::new(step, OpenStep::Lost, context));
    draw_rows(doc, &rows.collect::<Vec<_>>());
    if tries.len() > MOST_TRIES {
        let earlier = tries.len() - MOST_TRIES;
        doc.note(&count(earlier, "earlier try", "earlier tries"));
    }
}

/// Why nobody has told yet how a step ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenStep {
    Runs,
    /// The user has stopped it with a pause.
    Paused,
    /// The user has stopped it to work there.
    TakenOver,
    Lost,
}

struct Row<'a> {
    past: &'a PastStep,
    state: OpenStep,
    name: String,
    /// How long it took, its price and when it began, as far as that is known.
    facts: [String; 3],
}

impl<'a> Row<'a> {
    fn new(past: &'a PastStep, state: OpenStep, context: &Context) -> Self {
        let took = past.end.as_ref().map(|end| {
            let seconds = end.at.duration_since(past.began).as_secs().max(0);
            duration(u32::try_from(seconds).unwrap_or(u32::MAX))
        });
        let price = past.end.as_ref().and_then(|end| price(end.spent.as_ref()?));
        Self {
            past,
            state,
            name: past.step.to_string(),
            facts: [
                took.unwrap_or_default(),
                price.unwrap_or_default(),
                ago(past.began, context),
            ],
        }
    }
}

fn draw_rows(doc: &mut Doc, rows: &[Row]) {
    let widest = |of: &dyn Fn(&Row) -> usize| rows.iter().map(of).max().unwrap_or(0);
    let names = widest(&|row| width(&row.name));
    let columns = [0, 1, 2].map(|index| widest(&|row| width(&row.facts[index])));
    for row in rows {
        // Numbers are compared from their ends. A column that nobody fills takes no room.
        let facts = row.facts.iter().zip(columns).filter(|(_, wide)| *wide > 0);
        let facts = facts.map(|(fact, wide)| {
            let free = " ".repeat(wide.saturating_sub(width(fact)));
            doc.dim(format!("{GAP}{free}{fact}"))
        });
        let facts = facts.collect();
        let (sign, style, text) = how(row, doc.theme);
        doc.line_with(
            vec![Span::styled(format!("{sign} "), style)],
            Long::text(Span::raw(pad(&row.name, names))),
            facts,
        );
        if let Some(tried) = &row.past.tried {
            draw_tried(doc, tried, row.state == OpenStep::Runs);
        }
        if let Some(text) = text {
            doc.quoted(INDENT, text);
        }
    }
}

/// How a step ended, and what is to say about that.
fn how<'a>(row: &Row<'a>, theme: Theme) -> (&'static str, Style, Option<&'a str>) {
    match row.past.end.as_ref().map(|end| &end.how) {
        None => match row.state {
            OpenStep::Runs => (signs::AT_WORK, theme.active(), None),
            OpenStep::Paused => (signs::PAUSED, theme.dim(), Some("You paused it.")),
            OpenStep::TakenOver => {
                let text = "It was stopped when you took over.";
                (signs::PAUSED, theme.dim(), Some(text))
            }
            OpenStep::Lost => {
                let text = "Nobody has seen how it ended.";
                (signs::UNSURE, theme.dim(), Some(text))
            }
        },
        Some(HowEnded::Unknown) => {
            let text = "It isn't known how it ended.";
            (signs::UNSURE, theme.dim(), Some(text))
        }
        Some(HowEnded::Done) => (signs::DONE, theme.good(), None),
        Some(HowEnded::Found(text)) => (signs::LOOK, theme.warning(), Some(text)),
        Some(HowEnded::Failed(text)) => (signs::FAILED, theme.danger(), Some(text)),
    }
}

/// What an agent had to settle, and what it says about it.
fn draw_tried(doc: &mut Doc, tried: &Tried, runs: bool) {
    let Tried {
        about,
        fixed,
        rejected,
    } = tried;
    let lead = " ".repeat(INDENT);
    let is = if runs { "is" } else { "was" };
    let text = format!("It {is} about {}.", listed(about));
    doc.wrapped(Span::raw(lead.clone()), &text, Style::new());
    let says = match (*fixed, *rejected) {
        (0, 0) => return,
        (fixed, 0) => format!("fixed {fixed}"),
        (0, rejected) => format!("rejected {rejected}"),
        (fixed, rejected) => format!("fixed {fixed} and rejected {rejected}"),
    };
    let text = format!("Of the comments and findings, the agent says that it {says}.");
    doc.wrapped(Span::raw(lead), &text, Style::new());
}

/// As in a sentence.
fn listed(names: &[String]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

#[cfg(test)]
mod tests {
    use jiff::{SignedDuration, Timestamp};
    use uuid::Uuid;

    use super::*;
    use crate::domain::work::{PastEnd, Spent, Step};

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    /// Nothing else says how long it took.
    #[test]
    fn in_a_narrow_pane_the_name_gives_way_and_not_the_time() {
        let context = Context {
            width: 40,
            now: NOW,
            too_long_ago: NOW,
            theme: Theme::default(),
        };
        let began = NOW - SignedDuration::from_mins(40);
        let spent = Spent {
            micro_dollars: Some(200_000),
            is_price_complete: true,
            ..Spent::default()
        };
        let step = PastStep {
            id: Uuid::nil(),
            step: Step::Build,
            began,
            tried: None,
            end: Some(PastEnd {
                at: began + SignedDuration::from_secs(182),
                how: HowEnded::Done,
                spent: Some(spent),
            }),
        };
        let mut doc = Doc::new(context.width, context.theme);
        draw_rows(&mut doc, &[Row::new(&step, OpenStep::Lost, &context)]);

        let row = doc.rows[0].line.to_string();
        assert!(row.starts_with("✓ building"), "{row}");
        assert!(row.ends_with("3m 2s   $0.20   40m ago"), "{row}");
    }
}
