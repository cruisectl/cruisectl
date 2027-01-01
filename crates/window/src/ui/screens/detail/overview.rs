//! What the state is, and what is next.

use crate::ui::signs;
use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::{Doc, GAP, LABEL, Link as RowLink, part_of_step};
use super::shorten::{Long, name};
use super::subject::{NoChecks, Subject};
use super::waiting::{Wait, WaitGoes, Whose, waits, waits_for_pr};
use super::words::{age, link_text, open_threads, pr_state, run_mark, verdict_mark};
use super::{Context, PageStep, agent, proofs, readiness, work};
use crate::domain::sprint_name::called_in_a_row;
use crate::domain::work::{
    PrNeeds, SeenTests, StageFacts, StagePr, StageResult, StageState, TestsEnd, WorkStage,
};
use crate::domain::{Cleanliness, IssueParts, Link, MergeState, Pr, RunState, Story};
use crate::ui::screens::looks::Looks;
use crate::ui::screens::words::CLOSED_ISSUE;
use crate::ui::text::{clean, pad, width};
use crate::ui::theme::{Theme, Tone};

/// The columns of a sign with its space.
const SIGN: usize = 2;
const BETWEEN_STAGES: &str = "  ";
/// Above what the user can do, but nobody waits for.
const NEXT: &str = "Next";

pub fn draw(
    doc: &mut Doc,
    subject: &Subject,
    looks: &Looks,
    steps: &[PageStep],
    context: &Context,
) {
    draw_waits(doc, subject, steps, context);
    draw_ways(doc, subject, looks);
    proofs::draw_list(doc, subject, looks, context);
    for pr in &subject.prs {
        doc.gap();
        doc.part(format!("pr {}", pr.id));
        draw_pr(doc, subject, pr);
    }
    doc.gap();
    doc.part("state");
    doc.heading("Facts", "");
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
    proofs::draw(doc, subject, looks);
}

/// First what the user has to do and how to begin, then what others do.
fn draw_waits(doc: &mut Doc, subject: &Subject, steps: &[PageStep], context: &Context) {
    doc.part("waiting");
    let waits = waits(subject);
    let (others, first): (Vec<&Wait>, Vec<&Wait>) =
        waits.iter().partition(|wait| wait.other().is_some());
    if waits.is_empty() {
        let over = subject.is_done().then_some("This story is done.");
        if steps.is_empty() {
            doc.heading("Waiting for", "");
            let nobody = ["Nobody."].into_iter().chain(over);
            doc.line(vec![Span::raw(nobody.collect::<Vec<_>>().join(" "))]);
        } else {
            doc.heading(NEXT, "");
            if let Some(over) = over {
                doc.line(vec![Span::raw(over)]);
            }
        }
        draw_page_steps(doc, "waiting", steps);
        return;
    }
    if !first.is_empty() {
        // My work and the number at the top have these words too, so they aren't for what the
        // user is free to do.
        let needs_you = first.iter().any(|wait| wait.is_yours());
        doc.heading(if needs_you { "Needs you" } else { NEXT }, "");
        draw_wait_rows(doc, &first, 0, context);
        draw_page_steps(doc, "waiting", steps);
        doc.gap();
    }
    if !others.is_empty() {
        doc.part("others");
        let names = others.iter().filter_map(|wait| wait.other());
        let names = names.map(|name| width(name) + 2).max();
        let names = names.unwrap_or(0).max(LABEL);
        doc.heading("Waiting for others", "");
        draw_wait_rows(doc, &others, names, context);
    }
    if first.is_empty() {
        draw_page_steps(doc, "others", steps);
    }
}

/// `names` are the columns for whoever has to act.
fn draw_wait_rows(doc: &mut Doc, waits: &[&Wait], names: usize, context: &Context) {
    let theme = context.theme;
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
    let texts = widest(&mut waits.iter().map(|wait| width(&wait.what)));
    let fixed = SIGN + names + GAP.len() + widest(&mut ages.iter().map(|age| width(age)));
    let texts = texts.min(doc.width.saturating_sub(fixed));
    for (wait, since) in waits.iter().zip(ages) {
        let (sign, tone) = match (&wait.whose, wait.goes) {
            (Whose::Yours, _) => (signs::LOOK, Tone::Ask),
            (Whose::Free, _) => (" ", Tone::Quiet),
            (Whose::Theirs(_), WaitGoes::On) => (signs::AT_WORK, Tone::Busy),
            (Whose::Theirs(_), WaitGoes::Quiet) => (signs::UNSURE, Tone::Quiet),
            (Whose::Theirs(_), WaitGoes::NotYet) => (signs::WAITS, Tone::Quiet),
        };
        let since = format!("{GAP}{since}");
        let since = if is_late(wait) {
            Span::styled(since, theme.warning())
        } else {
            doc.dim(since)
        };
        let who = wait.other().map(|name| pad(name, names));
        doc.line(vec![
            Span::styled(format!("{sign} "), theme.sign(tone)),
            Span::raw(who.unwrap_or_default()),
            Span::raw(pad(&wait.what, texts)),
            since,
        ]);
    }
}

/// Each in a row of its own, to press or to click. `above` is the part that they belong to.
pub fn draw_page_steps(doc: &mut Doc, above: &str, steps: &[PageStep]) {
    let keys = steps.iter().map(|step| width(&step.key)).max();
    let keys = keys.unwrap_or(0);
    for step in steps {
        // Its words, because one command can mean something else after a change.
        doc.part(part_of_step(above, step.what));
        let key = format!("{}{}  ", " ".repeat(SIGN), pad(&step.key, keys));
        let end = width(&key) + width(step.what);
        doc.line(vec![
            Span::styled(key, doc.theme.key()),
            Span::raw(step.what),
        ]);
        doc.link(vec![(SIGN..end, RowLink::Step(step.cmd))]);
    }
}

/// How far each work is, where that is known.
fn draw_ways(doc: &mut Doc, subject: &Subject, looks: &Looks) {
    let works = proofs::works(subject);
    for work in &works {
        let tests = looks.work(work.id).and_then(|page| page.tests.as_ref());
        let pr = subject
            .prs
            .iter()
            .find(|pr| Some(&pr.id) == work.pr.as_ref());
        let facts = StageFacts {
            tests: tests.map(result_of_tests).unwrap_or_default(),
            pr: pr.map(|pr| pr_on_the_way(subject, pr)),
        };
        let Some(way) = work.way(facts) else {
            continue;
        };
        doc.gap();
        doc.part(format!("way {}", work.id.0));
        if works.len() > 1 {
            doc.note(&clean(&work.repo));
        }
        draw_way(doc, &way);
    }
}

fn result_of_tests(tests: &SeenTests) -> StageResult {
    if tests.command.is_none() || tests.is_setup {
        return StageResult::Unknown;
    }
    match tests.how {
        TestsEnd::Passed => StageResult::Passed,
        TestsEnd::Code(_) | TestsEnd::Signal | TestsEnd::TimeUp => StageResult::Failed,
        TestsEnd::NotRun | TestsEnd::OutOfMemory(_) => StageResult::Unknown,
    }
}

fn pr_on_the_way(subject: &Subject, pr: &Pr) -> StagePr {
    let clean = match &pr.clean {
        Cleanliness::Clean(_) => StageResult::Passed,
        Cleanliness::NotClean { .. } => StageResult::Failed,
        Cleanliness::Unknown(_) => StageResult::Unknown,
    };
    let waits = waits_for_pr(subject, pr);
    let mut yours = waits.iter().filter(|wait| wait.is_yours());
    let needs = if !pr.is_open() {
        PrNeeds::Nothing
    } else if yours.clone().any(|wait| wait.is_merge) {
        PrNeeds::YourMerge
    } else if yours.next().is_some() {
        PrNeeds::You
    } else {
        PrNeeds::Others
    };
    StagePr { clean, needs }
}

/// On as many rows as it needs.
fn draw_way(doc: &mut Doc, way: &[(WorkStage, StageState)]) {
    let theme = doc.theme;
    let mut row: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for (stage, state) in way {
        let (sign, tone) = match state {
            StageState::Done => (signs::DONE, Tone::Good),
            StageState::Unsure => (signs::UNSURE, Tone::Quiet),
            StageState::Failed => (signs::FAILED, Tone::Bad),
            StageState::AtWork => (signs::AT_WORK, Tone::Busy),
            StageState::NeedsYou => (signs::LOOK, Tone::Ask),
            StageState::Waits | StageState::NotYet => (signs::WAITS, Tone::Quiet),
        };
        let name = name_of_stage(*stage);
        let columns = SIGN + width(name);
        if !row.is_empty() && used + BETWEEN_STAGES.len() + columns > doc.width {
            doc.line(std::mem::take(&mut row));
            used = 0;
        }
        if !row.is_empty() {
            row.push(Span::raw(BETWEEN_STAGES));
            used += BETWEEN_STAGES.len();
        }
        let style = match state {
            state if state.is_here() => Style::new().bold(),
            StageState::NotYet => theme.dim(),
            _ => Style::new(),
        };
        row.push(Span::styled(format!("{sign} "), theme.sign(tone)));
        row.push(Span::styled(name, style));
        used += columns;
    }
    doc.line(row);
}

fn name_of_stage(stage: WorkStage) -> &'static str {
    match stage {
        WorkStage::Plan => "Plan",
        WorkStage::Build => "Build",
        WorkStage::Test => "Test",
        WorkStage::Checks => "Checks",
        WorkStage::You => "Your check",
        WorkStage::Team => "Team",
        WorkStage::Merge => "Merge",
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
