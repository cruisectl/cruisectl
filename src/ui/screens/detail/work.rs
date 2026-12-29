//! What an agent does with a story by itself: what it asks, what it has done and what that
//! has cost.

use crate::ui::signs::{self, LOOK};
use crate::ui::theme::Tone;
use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::Span;

use super::Context;
use super::doc::{Doc, GAP};
use super::shorten::Long;
use super::words::{NO_MEMORY_LIMIT, POINT, age, count, duration, price, work_mark};
use crate::clean::in_one_line;
use crate::domain::half_merge::MergeAt;
use crate::domain::work::{
    AgentNow, CopilotPart, Hold, HowEnded, Need, Open, PastStep, Phase, RunNotes, SeenPlan,
    SeenTests, SeenTrial, Spent, Step, TestsEnd, Tried, WorkId, WorkPage, WorkView,
};
use crate::domain::{BAR, Subject, grouped};
use crate::ui::screens::looks::Looks;
use crate::ui::text::clean;

/// For texts that belong to the row above.
const INDENT: usize = 2;
/// If the settings of the work name no agent.
const AN_AGENT: &str = "An agent";

/// All parts of the text about a work begin with this name.
pub fn part(id: WorkId) -> String {
    format!("work {}", id.0)
}

/// The name of the agent, to say something about it.
pub fn agent(work: &WorkView) -> String {
    work.agent.as_deref().map_or(AN_AGENT.into(), clean)
}

/// `merge` is where one may wait for the user.
pub fn draw(
    doc: &mut Doc,
    work: &WorkView,
    merge: Option<&MergeAt>,
    looks: &Looks,
    context: &Context,
) {
    let name = part(work.id);
    doc.part(&*name);
    let (agent, rest) = head(work, context);
    doc.line_with(Vec::new(), agent, rest);
    draw_question(doc, work);
    draw_left(doc, work);
    super::half_merge::draw(doc, (&name, merge), looks, context);
    let page = looks.work(work.id);
    if let Some(page) = page.filter(|_| is_at_end_of_rounds(work)) {
        doc.part(format!("{name} tried"));
        draw_tries(doc, page, context);
    }
    // Whoever answers a question about their notes has to see them.
    let asks_about_notes = matches!(work.hold, Some(Hold::Needs(Need::NotesRefused(_))));
    let notes = page.filter(|page| !page.notes.is_empty());
    let draw_notes_of = |doc: &mut Doc, page| {
        doc.part(format!("{name} answers"));
        super::notes::draw(doc, page);
    };
    if let Some(page) = notes.filter(|_| asks_about_notes) {
        draw_notes_of(doc, page);
    }
    let tests = page.and_then(|page| page.tests.as_ref());
    let setup = page.and_then(|page| page.setup.as_ref());
    // Whoever answers has to know what the tests lacked.
    let is_about_tests = asks_about(work, Step::Test);
    let is_about_setup = asks_about(work, Step::Prepare);
    let asked = tests.filter(|_| is_about_tests);
    if let Some(tests) = asked {
        doc.part(format!("{name} tests"));
        draw_tests(doc, tests, context);
    }
    if let Some(setup) = setup.filter(|_| is_about_setup) {
        doc.part(format!("{name} setup"));
        draw_setup(doc, setup, context);
    }
    let is_about_trial = asks_about(work, Step::Try) || asks_about_app(work);
    let trial = page.and_then(|page| page.trial.as_ref());
    let draw_trial = |doc: &mut Doc, trial: &SeenTrial| {
        doc.part(format!("{name} trial"));
        let when = trial.at.map(|at| ago(at, context));
        super::trial::draw(doc, work.id, trial, when.as_deref());
    };
    if let Some(trial) = trial.filter(|_| is_about_trial) {
        draw_trial(doc, trial);
    }
    doc.part(format!("{name} facts"));
    doc.gap();
    draw_facts(doc, work, page, context);
    let state = looks.state(&Subject::Work(work.id), context.now, context.theme);
    if let Some((text, style)) = state {
        doc.gap();
        doc.wrapped(Span::raw(""), &text, style);
    }
    let unread = page.into_iter().flat_map(|page| &page.unread);
    for text in unread {
        doc.gap();
        doc.wrapped(
            Span::raw(""),
            &format!("{} {text}", signs::LOOK),
            doc.theme.warning(),
        );
    }
    if let Some(page) = notes.filter(|_| !asks_about_notes) {
        draw_notes_of(doc, page);
    }
    if let Some(notes) = &work.last_run {
        doc.part(format!("{name} notes"));
        draw_notes(doc, notes, page);
    }
    if let Some(tests) = tests.filter(|_| !is_about_tests) {
        doc.part(format!("{name} tests"));
        draw_tests(doc, tests, context);
    }
    if let Some(setup) = setup.filter(|_| !is_about_setup) {
        doc.part(format!("{name} setup"));
        draw_setup(doc, setup, context);
    }
    if let Some(trial) = trial.filter(|_| !is_about_trial) {
        draw_trial(doc, trial);
    }
    let Some(page) = page else {
        return;
    };
    doc.part(format!("{name} steps"));
    draw_steps(doc, page, work, context);
    if let Some(words) = &page.words {
        doc.part(format!("{name} words"));
        doc.gap();
        doc.heading("You told the agent", "");
        doc.quoted(0, words);
    }
    if let Some(plan) = &page.plan {
        doc.part(format!("{name} plan"));
        draw_plan(doc, plan, context);
    }
}

/// The agent with its state and the repo. Both are in the first row, since a story can have
/// a work in each of several repos.
pub fn head(work: &WorkView, context: &Context) -> (Long, Vec<Span<'static>>) {
    let dim = context.theme.dim();
    let since = age(context.now, work.since);
    let mut rest = vec![Span::raw(GAP)];
    rest.extend(work_mark(work, context.theme).spans());
    rest.push(Span::styled(format!("{GAP}{since}"), dim));
    rest.push(Span::styled(format!("{GAP}{}", clean(&work.repo)), dim));
    (Long::text(Span::raw(agent(work))), rest)
}

/// Every time that the text says, so that it is made anew when one of them reads differently.
pub fn times(
    work: &WorkView,
    merge: Option<&MergeAt>,
    looks: &Looks,
    context: &Context,
) -> Vec<String> {
    let age = |since: Timestamp| age(context.now, since);
    let state = looks.state(&Subject::Work(work.id), context.now, context.theme);
    let wait = work.wait.iter();
    let wait = wait.flat_map(|wait| {
        [
            Some(age(wait.since)),
            wait.until.map(|end| left(end, context)),
        ]
    });
    let merge = super::half_merge::problem(merge, looks, context);
    let own = [
        Some(age(work.since)),
        state.map(|(text, _)| text),
        merge.map(|(text, _)| text),
    ];
    let page = looks.work(work.id).into_iter().flat_map(|page| {
        let steps = page.steps.iter().map(|step| step.began);
        let others = [
            page.story_changed,
            page.plan.as_ref().map(|plan| plan.at),
            page.tests.as_ref().map(|tests| tests.at),
            page.setup.as_ref().map(|setup| setup.at),
            page.trial.as_ref().and_then(|trial| trial.at),
        ];
        steps.chain(others.into_iter().flatten())
    });
    let page = page.map(|at| Some(age(at)));
    let running = running(work, context).into_iter().flat_map(|running| {
        let rows = [Some(running.time), running.agent].into_iter().flatten();
        rows.chain(running.so_far).map(Some)
    });
    let all = own.into_iter().chain(wait).chain(running).chain(page);
    all.flatten().collect()
}

/// How long it is until then.
fn left(end: Timestamp, context: &Context) -> String {
    age(end, context.now)
}

/// An agent has used up its rounds, or they don't help.
fn is_at_end_of_rounds(work: &WorkView) -> bool {
    matches!(
        work.hold,
        Some(Hold::Needs(Need::RoundsUsed(_) | Need::NoProgress { .. }))
    )
}

fn asks_about(work: &WorkView, about: Step) -> bool {
    match &work.hold {
        Some(Hold::Needs(need)) => match need {
            Need::TestsRed => about == Step::Test,
            Need::StepFailed { step, .. } | Need::StepLimit { step, .. } => *step == about,
            _ => false,
        },
        _ => false,
    }
}

/// Whether another trial, or what the last one has found, waits for the user.
fn asks_about_app(work: &WorkView) -> bool {
    match &work.hold {
        Some(Hold::Needs(Need::TrialsUsed)) => true,
        Some(Hold::Needs(Need::Disputed(points))) => points.iter().any(Open::is_of_trial),
        _ => false,
    }
}

/// What the user has to know before they say what comes next.
fn draw_question(doc: &mut Doc, work: &WorkView) {
    let warning = doc.theme.warning();
    if let Some(trouble) = &work.trouble {
        doc.gap();
        doc.wrapped(Span::raw(""), &format!("{LOOK} {trouble}"), warning);
    }
    let Some(hold) = &work.hold else {
        return;
    };
    doc.gap();
    doc.wrapped(Span::raw(""), &hold.to_string(), warning);
    draw_whole(doc, &hold.details(), &hold.unsaid());
    if work.can_be_handed_back() && work.step.is_some() {
        doc.wrapped(Span::raw(""), STILL_IN_FOLDER, Style::new());
    }
    if !work.conflict.is_empty() {
        let files: Vec<_> = work.conflict.iter().map(|file| clean(file)).collect();
        let text = format!(
            "cruisectl was merging the main branch. Solve the marks of the conflict in {}, if \
             there are any left.",
            files.join(", ")
        );
        doc.gap();
        doc.wrapped(Span::raw(""), &text, Style::new());
    }
}

const STILL_IN_FOLDER: &str =
    "Its last step is still ending. Wait with your changes until this line is gone.";

/// What the words of a question have no room for.
fn draw_whole(doc: &mut Doc, details: &[String], unsaid: &[String]) {
    for text in details {
        doc.wrapped(Span::raw(POINT), text, Style::new());
    }
    for text in unsaid {
        doc.gap();
        doc.quoted(0, text);
    }
}

/// What a work that is over has left behind has to be shown.
fn draw_left(doc: &mut Doc, work: &WorkView) {
    let Some(left) = work.left.as_ref().filter(|_| work.phase.is_over()) else {
        return;
    };
    doc.gap();
    warn(doc, &left.to_string());
    draw_whole(doc, &left.details(), &left.unsaid());
}

fn draw_facts(doc: &mut Doc, work: &WorkView, page: Option<&WorkPage>, context: &Context) {
    let theme = doc.theme;
    if let Some(title) = page.and_then(|page| page.title.as_ref()) {
        doc.long_field("Story", title, Style::new());
    }
    if let Some(changed) = page.and_then(|page| page.story_changed) {
        let text = format!(
            "Somebody changed it {}, after an agent had read it.",
            ago(changed, context)
        );
        doc.long_field("", &text, theme.warning());
    }
    let phase = match work.phase {
        Phase::Queued => match work.place {
            Some(place) => format!("waits to begin, as number {}", place + 1),
            None => "waits to begin".into(),
        },
        Phase::Doing(step) => step.to_string(),
        Phase::Checking => "waiting for GitHub".into(),
        Phase::Clean => "ready for the team".into(),
        Phase::WithTeam => "with the team".into(),
        Phase::Merged => "merged".into(),
        Phase::Dropped => "dropped".into(),
    };
    doc.field("Step", vec![Span::raw(phase)]);
    let running = running(work, context);
    if let Some(running) = &running {
        doc.field("Runs for", vec![Span::raw(running.time.clone())]);
        if let Some(agent) = &running.agent {
            doc.long_field("Agent", agent, Style::new());
        }
        let so_far = running.so_far.iter();
        let so_far = so_far.map(|text| vec![Span::raw(text.clone())]);
        let so_far: Vec<_> = so_far.collect();
        if !so_far.is_empty() {
            doc.field_list("So far", so_far);
        }
    }
    if let Some(wait) = &work.wait {
        let since = format!("{GAP}since {}", age(context.now, wait.since));
        let until = wait.until;
        let until = until.map(|until| format!(", for {} more", left(until, context)));
        let why = Long::text(Span::raw(wait.why.to_string()));
        let rest = doc.dim(since + &until.unwrap_or_default());
        doc.field_with("Waits", why, vec![rest]);
    }
    if work.round > 0 {
        doc.field("Round", vec![Span::raw(work.round.to_string())]);
    }
    let branch = Long::path(Span::raw(clean(&work.branch)));
    doc.field_with("Branch", branch, Vec::new());
    if let Some(folder) = page.and_then(|page| page.folder.as_ref()) {
        let folder = Long::path(Span::raw(clean(folder)));
        doc.field_with("Work folder", folder, Vec::new());
    }
    if let Some(pr) = &work.pr {
        let number = Span::raw(format!("#{}", pr.number));
        let repo = Long::path(Span::raw(clean(&pr.repo)));
        doc.field_with("Pull request", repo, vec![number]);
    }
    if let Some(copilot) = &work.copilot {
        let (text, style) = match &copilot.part {
            CopilotPart::Asks => (COPILOT_ASKS.into(), Style::new()),
            CopilotPart::AsksAgain(why) => (format!("asked again later. {why}"), Style::new()),
            CopilotPart::LeftOut(why) => {
                (format!("no review of this commit. {why}"), theme.warning())
            }
            CopilotPart::Off(why) => (format!("not asked any more. {why}"), theme.warning()),
            CopilotPart::OffByUser => (COPILOT_IS_OFF.into(), Style::new()),
        };
        doc.long_field("Copilot", &text, style);
    }
    let used = used(&work.spent);
    if !used.is_empty() {
        // What the step uses that runs isn't in there.
        let is_before = running.is_some();
        doc.field_list(
            if is_before { "Used before" } else { "Used" },
            used.into_iter().map(|text| vec![Span::raw(text)]).collect(),
        );
    }
}

/// What is known of the step that runs, for the rows of the same names.
struct RunningRows {
    time: String,
    /// `None` if the step has no agent, or if that hasn't started yet.
    agent: Option<String>,
    so_far: Vec<String>,
}

const LATER: &str = "more is known when the step ends";
const ALL_LATER: &str = "known when the step ends";

fn running(work: &WorkView, context: &Context) -> Option<RunningRows> {
    let running = work.running.as_ref()?;
    let took = context.now.duration_since(running.began).as_mins();
    let time = minutes(u64::try_from(took).unwrap_or(0));
    let Some(limit) = running.limit else {
        return Some(RunningRows {
            time,
            agent: None,
            so_far: Vec::new(),
        });
    };
    let agent = match (running.heard, running.agent.act) {
        (None, _) => "hasn't told anything yet".into(),
        (Some(heard), None) => format!("last sign {}", ago(heard, context)),
        (Some(heard), Some(act)) => format!("{act}, last sign {}", ago(heard, context)),
    };
    Some(RunningRows {
        time: format!("{time}, at most {}", minutes(limit.div_ceil(60))),
        agent: Some(agent),
        so_far: so_far(&running.agent),
    })
}

fn so_far(agent: &AgentNow) -> Vec<String> {
    let counted = Spent {
        seconds: 0,
        turns: agent.turns,
        tokens: agent.tokens,
        micro_dollars: agent.micro_dollars,
        // Whoever counts the tokens would tell the price too, if there was one.
        is_price_complete: agent.tokens.is_none() || agent.micro_dollars.is_some(),
    };
    let turns = turns(&counted);
    let tokens = agent
        .tokens
        .map(|tokens| format!("{} tokens", grouped(tokens)));
    let counted: Vec<_> = [turns, tokens, price(&counted)]
        .into_iter()
        .flatten()
        .collect();
    let later = match (counted.is_empty(), agent.tokens.or(agent.micro_dollars)) {
        (true, _) => Some(ALL_LATER),
        (false, None) => Some(LATER),
        (false, Some(_)) => None,
    };
    counted.into_iter().chain(later.map(Into::into)).collect()
}

fn minutes(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, 0) => "less than a minute".into(),
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

/// The time, the turns and the price, as far as they are known. If the price isn't, the tokens
/// say how much it was. A part that nobody counted can be missing there, so the text only
/// speaks of those that somebody did.
fn used(spent: &Spent) -> Vec<String> {
    let time = (spent.seconds > 0).then(|| time(spent));
    let tokens = spent.tokens.filter(|_| !spent.is_price_complete);
    let tokens = tokens.map(|tokens| format!("{} tokens counted", grouped(tokens)));
    let all = [time, turns(spent), tokens, price(spent)];
    all.into_iter().flatten().collect()
}

fn turns(spent: &Spent) -> Option<String> {
    let turns = usize::try_from(spent.turns?).ok()?;
    Some(count(turns, "turn", "turns"))
}

fn time(spent: &Spent) -> String {
    duration(u32::try_from(spent.seconds).unwrap_or(u32::MAX))
}

fn ago(since: Timestamp, context: &Context) -> String {
    match age(context.now, since).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

/// What the program did besides its work, or wanted to do.
fn draw_notes(doc: &mut Doc, notes: &RunNotes, page: Option<&WorkPage>) {
    let RunNotes {
        step,
        words,
        refused,
        blocked,
        left_out,
        about_login,
        is_memory_open,
        out_of_memory,
    } = notes;
    let is_quiet = words.trim().is_empty()
        && about_login.is_none()
        && !is_memory_open
        && out_of_memory.is_none();
    if is_quiet
        && [refused, blocked, left_out]
            .iter()
            .all(|list| list.is_empty())
    {
        return;
    }
    let mut steps = page.into_iter().flat_map(|page| &page.steps);
    let step = steps.find(|past| past.id == *step);
    let step = step.map(|past| past.step.to_string()).unwrap_or_default();
    doc.gap();
    doc.heading("Last run of the agent", &step);
    if !words.trim().is_empty() {
        doc.quoted(0, words);
    }
    let warning = doc.theme.warning();
    for text in refused {
        warn(doc, &format!("It wasn't allowed to do this: {text}"));
    }
    for text in blocked {
        warn(doc, text);
    }
    if !left_out.is_empty() {
        let names = left_out.join(", ");
        let text = format!("It didn't use these proxies of your settings: {names}");
        doc.wrapped(Span::raw(""), &text, Style::new());
    }
    if let Some(text) = about_login {
        doc.wrapped(Span::raw(""), text, warning);
    }
    if *is_memory_open {
        warn(doc, NO_MEMORY_LIMIT);
    }
    if let Some(full) = out_of_memory {
        let advice = full.advice("The agent with all that it starts");
        warn(
            doc,
            &format!("The memory ran out while it worked. {advice}."),
        );
    }
}

const COPILOT_ASKS: &str = "asked to review each pushed commit, which can cost money";
const COPILOT_IS_OFF: &str = "not asked any more, as you wanted";

fn warn(doc: &mut Doc, text: &str) {
    let style = doc.theme.warning();
    doc.wrapped(
        Span::styled(format!("{} ", signs::LOOK), style),
        text,
        style,
    );
}

fn draw_tests(doc: &mut Doc, tests: &SeenTests, context: &Context) {
    doc.gap();
    doc.heading("Last tests", &ago(tests.at, context));
    let Some(command) = &tests.command else {
        doc.prose_note(
            "Your settings name no test command for this repo, so nobody has tested it.",
        );
        return;
    };
    draw_result(doc, tests, command);
    if tests.is_setup {
        doc.prose_note(if tests.how == TestsEnd::TimeUp {
            "This was the setup, so the tests didn't run. If it needs more time, raise \
             \"setup_minutes\" in your settings."
        } else {
            "This was the setup, so the tests didn't run."
        });
    }
    draw_output(doc, tests);
}

/// The setup of the work folder, before the first agent. If it failed, the question says what
/// helps.
fn draw_setup(doc: &mut Doc, setup: &SeenTests, context: &Context) {
    doc.gap();
    doc.heading("Setup of the work folder", &ago(setup.at, context));
    draw_result(doc, setup, setup.command.as_deref().unwrap_or_default());
    draw_output(doc, setup);
}

fn draw_result(doc: &mut Doc, tests: &SeenTests, command: &str) {
    let theme = doc.theme;
    doc.field_with(
        "Command",
        Long::text(Span::raw(in_one_line(command))),
        Vec::new(),
    );
    let (sign, text, tone) = match tests.how {
        TestsEnd::Passed => (signs::DONE, "passed".into(), Tone::Good),
        TestsEnd::Code(code) => {
            let text = format!("failed with exit code {code}");
            (signs::FAILED, text, Tone::Bad)
        }
        TestsEnd::Signal if tests.is_setup => {
            (signs::FAILED, "was ended from outside".into(), Tone::Bad)
        }
        TestsEnd::Signal => (signs::FAILED, "were ended from outside".into(), Tone::Bad),
        TestsEnd::TimeUp => (signs::FAILED, "took too long".into(), Tone::Bad),
        TestsEnd::OutOfMemory(_) => (signs::LOOK, "ran out of memory".into(), Tone::Ask),
        TestsEnd::NotRun => (signs::LOOK, "didn't start".into(), Tone::Ask),
    };
    let sign = Span::styled(format!("{sign} "), theme.sign(tone));
    doc.field("Result", vec![sign, Span::styled(text, theme.word(tone))]);
}

/// What the sandbox kept from them, and what they wrote.
fn draw_output(doc: &mut Doc, tests: &SeenTests) {
    for text in &tests.blocked {
        warn(doc, text);
    }
    if tests.is_memory_open {
        warn(doc, NO_MEMORY_LIMIT);
    }
    if tests.output.trim().is_empty() {
        doc.note(if tests.is_setup {
            "It wrote nothing."
        } else {
            "They wrote nothing."
        });
    } else {
        doc.gap();
        let lead = doc.edge(BAR);
        doc.recorded_behind(&lead, &tests.output, Style::new());
    }
}

fn draw_steps(doc: &mut Doc, page: &WorkPage, work: &WorkView, context: &Context) {
    doc.gap();
    doc.heading("Steps", "the newest first");
    if page.steps.is_empty() && page.unread.is_empty() {
        doc.note("No step has begun yet.");
    }
    let newest = page.steps.last().map(|step| step.id);
    for step in page.steps.iter().rev() {
        // Nobody knows about another one without an end whether it still runs.
        let runs = Some(step.id) == newest && work.step == Some(step.step);
        draw_step(doc, step, runs, context);
    }
    if page.earlier > 0 {
        doc.note(&count(page.earlier, "earlier step", "earlier steps"));
    }
}

/// More tries than these are only counted at a question.
const MOST_TRIES: usize = 5;

/// Whoever decides about more rounds has to know what came of the last ones.
fn draw_tries(doc: &mut Doc, page: &WorkPage, context: &Context) {
    let steps = page.steps.iter().rev();
    let tries: Vec<_> = steps.filter(|step| step.tried.is_some()).collect();
    if tries.is_empty() {
        return;
    }
    doc.gap();
    doc.heading("What was tried", "the newest first");
    for step in tries.iter().take(MOST_TRIES) {
        draw_step(doc, step, false, context);
    }
    if tries.len() > MOST_TRIES {
        let earlier = tries.len() - MOST_TRIES;
        doc.note(&count(earlier, "earlier try", "earlier tries"));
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

fn draw_step(doc: &mut Doc, past: &PastStep, runs: bool, context: &Context) {
    let theme = doc.theme;
    let how = past.end.as_ref().map(|end| &end.how);
    let (symbol, style, text) = match how {
        None if runs => (signs::AT_WORK, theme.active(), None),
        None => (
            signs::UNSURE,
            theme.dim(),
            Some("Nobody has seen how it ended."),
        ),
        Some(HowEnded::Unknown) => {
            let text = "It isn't known how it ended.";
            (signs::UNSURE, theme.dim(), Some(text))
        }
        Some(HowEnded::Done) => (signs::DONE, theme.good(), None),
        Some(HowEnded::Found(text)) => (signs::LOOK, theme.warning(), Some(&**text)),
        Some(HowEnded::Failed(text)) => (signs::FAILED, theme.danger(), Some(&**text)),
    };
    let took = past.end.as_ref().map(|end| {
        let seconds = end.at.duration_since(past.began).as_secs().max(0);
        duration(u32::try_from(seconds).unwrap_or(u32::MAX))
    });
    let price = past.end.as_ref().and_then(|end| price(end.spent.as_ref()?));
    let rest = [Some(ago(past.began, context)), took, price];
    let rest = rest.into_iter().flatten();
    let rest = rest.map(|text| doc.dim(format!("{GAP}{text}"))).collect();
    let mark = Span::styled(format!("{symbol} "), style);
    doc.line_with(
        vec![mark],
        Long::text(Span::raw(past.step.to_string())),
        rest,
    );
    if let Some(tried) = &past.tried {
        draw_tried(doc, tried, runs);
    }
    if let Some(text) = text {
        doc.quoted(INDENT, text);
    }
}

fn draw_plan(doc: &mut Doc, plan: &SeenPlan, context: &Context) {
    doc.gap();
    doc.heading("Plan", &ago(plan.at, context));
    if plan.is_old {
        warn(doc, "The story has changed since.");
    }
    doc.quoted(0, &plan.text);
}
