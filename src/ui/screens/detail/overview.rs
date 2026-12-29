//! What the state is, and what is next.

use crate::ui::signs;
use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::{Doc, GAP, LABEL};
use super::shorten::{Long, name};
use super::subject::{NoChecks, Subject};
use super::waiting::{Wait, waits};
use super::words::{age, link_text, open_threads, pr_state, run_mark, verdict_mark};
use super::{Context, agent, proofs, readiness, work};
use crate::domain::sprint_name::called_in_a_row;
use crate::domain::{Cleanliness, IssueParts, Link, MergeState, Pr, RunState, Story};
use crate::ui::screens::looks::Looks;
use crate::ui::screens::words::CLOSED_ISSUE;
use crate::ui::text::{clean, pad, width};
use crate::ui::theme::{Theme, Tone};

pub fn draw(doc: &mut Doc, subject: &Subject, looks: &Looks, context: &Context) {
    draw_waits(doc, subject, context);
    doc.gap();
    doc.part("state");
    if let Some(story) = subject.story {
        draw_story(doc, subject, story);
    }
    if subject.story.is_some() || !subject.sessions.is_empty() || !subject.works.is_empty() {
        let works = subject.works.iter().map(|x| work::head(x, context));
        let session = subject.newest_session();
        let session = session.map(|session| agent::state(session, context));
        let agents: Vec<_> = works.chain(session).collect();
        if agents.is_empty() {
            let nobody = if subject.knows_works() {
                "None"
            } else {
                "Not known yet"
            };
            doc.field("Agent", vec![Span::raw(nobody)]);
        }
        for (agent, state) in agents {
            doc.field_with("Agent", agent, state);
        }
    }
    if subject.prs.is_empty() {
        let nothing = if subject.knows_prs() {
            "None yet"
        } else {
            "Not known"
        };
        doc.field("Pull request", vec![Span::raw(nothing)]);
    }
    for pr in &subject.prs {
        doc.gap();
        doc.part(format!("pr {}", pr.id));
        draw_pr(doc, subject, pr);
    }
    proofs::draw(doc, subject, looks, context);
}

fn draw_waits(doc: &mut Doc, subject: &Subject, context: &Context) {
    doc.part("waiting");
    doc.heading("Waiting for", "");
    let waits = waits(subject);
    if waits.is_empty() {
        let text = if subject.is_done() {
            "Nobody. This story is done."
        } else {
            "Nobody."
        };
        doc.line(vec![Span::raw(text)]);
        return;
    }
    let is_late = |wait: &Wait| {
        let is_long_ago = |since| since < context.too_long_ago;
        wait.is_asked && wait.since.is_some_and(is_long_ago)
    };
    let ages = waits.iter().map(|wait| {
        let since = wait.since.map(|since| age(context.now, since));
        let mark = if is_late(wait) { ", late" } else { "" };
        since.unwrap_or_default() + mark
    });
    let ages: Vec<String> = ages.collect();
    let widest = |widths: &mut dyn Iterator<Item = usize>| widths.max().unwrap_or(0);
    let names = widest(&mut waits.iter().map(|wait| width(&wait.who) + 2)).max(LABEL);
    let texts = widest(&mut waits.iter().map(|wait| width(&wait.what)));
    let fixed = names + GAP.len() + widest(&mut ages.iter().map(|age| width(age)));
    let texts = texts.min(doc.width.saturating_sub(fixed));
    for (wait, since) in waits.iter().zip(ages) {
        let style = if wait.is_mine() {
            context.theme.warning().bold()
        } else {
            Style::new()
        };
        let since = format!("{GAP}{since}");
        let since = if is_late(wait) {
            Span::styled(since, context.theme.warning())
        } else {
            doc.dim(since)
        };
        doc.line(vec![
            Span::styled(pad(&wait.who, names), style),
            Span::raw(pad(&wait.what, texts)),
            since,
        ]);
    }
}

fn draw_story(doc: &mut Doc, subject: &Subject, story: &Story) {
    let sprint = subject.snapshot.sprints.iter();
    let sprint = sprint
        .clone()
        .find(|sprint| Some(sprint.id) == story.sprint);
    let sprint = match (sprint, story.sprint) {
        (Some(sprint), _) => {
            let sprints = &subject.snapshot.sprints;
            called_in_a_row(sprints, sprint.id, &sprint.name)
        }
        (None, Some(_)) => "Another sprint".into(),
        (None, None) => "None, in the backlog".into(),
    };
    let person = match &story.assignee {
        Some(person) if subject.is_me(person) => format!("{} (you)", clean(&person.name)),
        Some(person) => clean(&person.name),
        None => "Nobody yet".into(),
    };
    let points = story.points.map(|points| points.to_string());
    let points = points.unwrap_or_else(|| "Not estimated".into());
    let board = subject.snapshot.board;
    let mut status = clean(&story.status.name);
    if subject.snapshot.hides_closed(story) {
        status = format!("{status}, {CLOSED_ISSUE}");
    }
    let rows = [("Status", status), ("Person", person), ("Points", points)];
    let place = if board.has_sprints() {
        Some(("Sprint", sprint))
    } else if !board.has_backlog() {
        None
    } else if subject.snapshot.is_in_backlog(story) {
        Some(("Place", "In the backlog".into()))
    } else {
        Some(("Place", "On the board".into()))
    };
    for (label, value) in rows.into_iter().chain(place) {
        doc.field(label, vec![Span::raw(value)]);
    }
    if let Some(parts) = &story.on_github {
        draw_parts(doc, parts);
    }
    match readiness::row(story) {
        Some((sign, text)) => doc.signed_field("Readiness", sign, &text),
        None => doc.field("Readiness", vec![Span::raw("Not checked yet")]),
    }
}

/// What only an issue has, as far as this one has it.
fn draw_parts(doc: &mut Doc, parts: &IssueParts) {
    let people = parts.also_assigned.iter().map(|person| &*person.name);
    let people = people.collect::<Vec<_>>().join(", ");
    let milestone = parts.milestone.as_deref().unwrap_or_default();
    for (label, text) in [
        ("Also assigned", &*people),
        ("Labels", &parts.labels.join(", ")),
        ("Milestone", milestone),
    ] {
        // Nothing is written for an empty one.
        doc.long_field(label, text, Style::new());
    }
}

fn draw_pr(doc: &mut Doc, subject: &Subject, pr: &Pr) {
    let title = format!("#{} {}", pr.id.number, clean(&pr.title));
    let state = doc.dim(format!("{GAP}{}", pr_state(pr)));
    doc.field_with("Pull request", Long::text(Span::raw(title)), vec![state]);
    // What the branch or the title says needs no word.
    if !matches!(pr.link, Link::Branch | Link::Title) {
        doc.field("Story", vec![Span::raw(link_text(pr))]);
    }
    if !pr.also.is_empty() {
        let also: Vec<String> = pr.also.iter().map(|key| clean(&key.0)).collect();
        doc.long_field("Also names", &also.join(", "), Style::new());
    }
    if !subject.is_me(&pr.author) {
        doc.field("Author", vec![Span::raw(clean(&pr.author.name))]);
    }
    if pr.is_open() {
        draw_answer(doc, &pr.clean);
        draw_merge(doc, pr);
    }
    let states = subject.run_index.check_states(pr);
    let nothing = match subject.no_checks(pr) {
        NoChecks::Unread => "Not read yet",
        NoChecks::NoneRan => "None ran yet",
        NoChecks::NoneFound => "None among the newest runs",
    };
    doc.field("Checks", checks(&states, nothing, doc.theme));
    doc.field_list("Reviews", reviews(pr, doc.theme));
    doc.field("Comments", vec![Span::raw(comments(pr))]);
}

/// Whether it is clean, with everything that speaks against it.
fn draw_answer(doc: &mut Doc, clean: &Cleanliness) {
    let theme = doc.theme;
    let (sign, text, tone, flaws) = match clean {
        Cleanliness::Clean(_) => (signs::DONE, "Clean", Tone::Good, &[][..]),
        Cleanliness::NotClean { flaws, .. } => (signs::FAILED, "Not clean", Tone::Bad, &flaws[..]),
        Cleanliness::Unknown(_) => (signs::UNSURE, "Not proven", Tone::Quiet, &[][..]),
    };
    let sign = Span::styled(format!("{sign} "), theme.sign(tone));
    doc.field("State", vec![sign, Span::styled(text, theme.word(tone))]);
    let flaws = flaws.iter().map(ToString::to_string);
    draw_reasons(doc, signs::FAILED, flaws);
    draw_reasons(
        doc,
        signs::UNSURE,
        clean.gaps().iter().map(ToString::to_string),
    );
}

/// Whether GitHub would merge it, with all that stops it in one line. What nobody
/// knows is written out below, unless the state says it already.
fn draw_merge(doc: &mut Doc, pr: &Pr) {
    let (symbol, tone, gaps) = match &pr.merge {
        MergeState::Ready => (signs::DONE, Tone::Good, &[][..]),
        MergeState::Blocked { gaps, .. } => (signs::LOOK, Tone::Ask, &gaps[..]),
        MergeState::Unknown(gaps) => (signs::UNSURE, Tone::Quiet, &gaps[..]),
    };
    doc.signed_field("Merge", (symbol, tone), &pr.merge.short());
    let known = pr.clean.gaps();
    let others = gaps.iter().filter(|gap| !known.contains(gap));
    draw_reasons(doc, signs::UNSURE, others.map(ToString::to_string));
}

/// Each on rows of its own. Some have the same words, such as those about comments.
fn draw_reasons(doc: &mut Doc, symbol: &str, reasons: impl Iterator<Item = String>) {
    let mut counted: Vec<(String, usize)> = Vec::new();
    for reason in reasons {
        match counted.iter_mut().find(|(text, _)| *text == reason) {
            Some((_, times)) => *times += 1,
            None => counted.push((reason, 1)),
        }
    }
    for (reason, times) in counted {
        let times = match times {
            1 => String::new(),
            times => format!(" ({times} times)"),
        };
        let below_the_label = Span::raw(" ".repeat(LABEL));
        let text = format!("{symbol} {reason}{times}");
        doc.wrapped(below_the_label, &text, Style::new());
    }
}

/// How many jobs are in which state, the most urgent first, or `nothing` without any.
fn checks(
    states: &[(RunState, Option<Timestamp>)],
    nothing: &'static str,
    theme: Theme,
) -> Vec<Span<'static>> {
    let mut counts = Vec::new();
    let mut worst = None;
    for state in [
        RunState::Failed,
        RunState::TimedOut,
        RunState::StartupFailure,
        RunState::WaitingForApproval,
        RunState::ActionRequired,
        RunState::Other,
        RunState::Running,
        RunState::Queued,
        RunState::Cancelled,
        RunState::Stale,
        RunState::Passed,
        RunState::Neutral,
        RunState::Skipped,
    ] {
        let number = states.iter().filter(|(other, _)| *other == state).count();
        if number > 0 {
            let mark = run_mark(state, theme);
            counts.push(format!("{number} {}", mark.word));
            worst.get_or_insert(mark);
        }
    }
    match worst {
        Some(mark) => mark.beside(counts.join(", ")).into(),
        None => vec![Span::raw(nothing)],
    }
}

fn reviews(pr: &Pr, theme: Theme) -> Vec<Vec<Span<'static>>> {
    if pr.reviewers.is_empty() {
        return vec![vec![Span::raw("Nobody was asked yet")]];
    }
    let review = |review: &crate::domain::Review| {
        let mark = verdict_mark(review.verdict, theme);
        let text = format!("{} {}", name(&review.name()), mark.word);
        mark.beside(text).into()
    };
    pr.reviewers.iter().map(review).collect()
}

fn comments(pr: &Pr) -> String {
    let Some(remarks) = &pr.remarks else {
        return match pr.open_threads {
            None => "Not read yet".into(),
            Some(0) => "No open threads, the rest is not read yet".into(),
            Some(number) => format!("{}, not read yet", open_threads(number)),
        };
    };
    let open = remarks.iter().filter(|c| c.open).count();
    match (open, remarks.len() - open) {
        (0, 0) => "None".into(),
        (0, done) => format!("{done} done"),
        (open, 0) => format!("{open} open"),
        (open, done) => format!("{open} open, {done} done"),
    }
}
