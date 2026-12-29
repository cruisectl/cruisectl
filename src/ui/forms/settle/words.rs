//! What there is to read about one weakened check, or about one finding.
//!
//! Only our own sentences stand without a bar. All that comes from a repo or from an agent
//! has one, or it could pass for a sentence of ours that asks for a yes.

use crate::clean::clean_code;
use crate::domain::review::{
    About, AiFinding, Decision, Described, FindingPlace, FindingState, LeftOut, PlaceFound, Reply,
    Weight,
};
use crate::domain::weakened::{
    ControlFile, ControlFileNamer, Controls, LinePart, WeakChange, Weakened,
};
use crate::domain::work::{
    Answerer, AskedPoint, Dispute, Echo, Open, PersonsAnswer, PersonsAnswers, PointTrial,
    RefusedNote, SeenFinding,
};
use crate::domain::{BAR, named as named_person};
use crate::ui::screens::words::{count, limits_of_trial};
use crate::ui::text::{chop, clean, wrap};

/// One paragraph or one line, before it is known how wide it can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    Ours(String),
    /// Words of an agent or of the user.
    Quoted(String),
    /// A line of a file, in which each space counts.
    Code(String),
    Gap,
}

impl Text {
    pub fn rows(&self, columns: usize) -> Vec<String> {
        let room = columns.saturating_sub(BAR.chars().count());
        let behind_bar = |rows: Vec<String>| {
            if rows.is_empty() {
                return vec![BAR.into()];
            }
            rows.into_iter().map(|row| format!("{BAR}{row}")).collect()
        };
        match self {
            Self::Ours(text) => wrap(text, columns),
            Self::Quoted(text) => behind_bar(wrap(text, room)),
            Self::Code(text) => behind_bar(chop(text, room)),
            Self::Gap => vec![String::new()],
        }
    }
}

const TRIER: &str = "The agent that tried the app";

/// The two agents that don't agree about a point, by the names that a text has for them.
pub struct Agents {
    writer: String,
    finder: String,
}

impl Agents {
    /// Two agents can be the same program, so each has its part beside its name.
    pub fn of_review(writer: Option<&String>, reviewer: Option<&String>) -> Self {
        Self {
            writer: named("The writer", writer),
            finder: named("The reviewer", reviewer),
        }
    }

    pub fn about(asked: &AskedPoint, dispute: &Dispute, writer: Option<&String>) -> Self {
        let agents = Self::of_review(writer, dispute.by.as_ref());
        let trial = asked.trial.as_ref();
        let about = trial.and_then(|trial| trial.about.as_ref());
        let finder = if about.is_some_and(|about| !about.has_started) {
            // No agent is needed to see that an app doesn't start.
            "cruisectl".into()
        } else if asked.point.is_of_trial() {
            named(TRIER, trial.and_then(|trial| trial.by.as_ref()))
        } else {
            agents.finder
        };
        Self { finder, ..agents }
    }

    pub fn finder(&self) -> &str {
        &self.finder
    }
}

fn named(part: &str, name: Option<&String>) -> String {
    name.map_or(part.into(), |name| format!("{part} ({})", clean(name)))
}

/// The name of an agent, not at the start of a sentence.
fn within(name: &str) -> String {
    name.replacen("The", "the", 1)
}

pub fn ours(text: impl Into<String>) -> Text {
    Text::Ours(text.into())
}

pub fn quoted(text: &str) -> Vec<Text> {
    let lines = text.lines().skip_while(|line| line.trim().is_empty());
    lines.map(|line| Text::Quoted(clean(line))).collect()
}

pub(super) fn code(text: &str) -> Vec<Text> {
    let text = clean_code(text);
    text.lines().map(|line| Text::Code(line.into())).collect()
}

/// A note of the user, and why the agent did nothing about it.
pub fn of_note(refused: &RefusedNote, writer: Option<&str>) -> Vec<Text> {
    let RefusedNote { note, reason, .. } = refused;
    let place = note.note.place();
    let mut texts = vec![ours(format!("You wrote this at {place}{}:", note.doubt()))];
    texts.extend(quoted(&note.note.body));
    texts.push(Text::Gap);
    let agent = named("The agent", writer.map(str::to_owned).as_ref());
    match reason {
        Some(reason) => {
            texts.push(ours(format!("{agent} says why it did nothing:")));
            texts.extend(quoted(reason));
        }
        None => texts.push(ours(format!("{agent} gave no clear answer about it."))),
    }
    texts
}

/// `folder` is the work folder, if it is known.
pub fn of_change(change: &WeakChange, folder: Option<&str>) -> Vec<Text> {
    let mut texts = match change {
        WeakChange::Check(weak) => of_check(weak),
        WeakChange::Controls(controls) => of_files(controls),
    };
    if !change.is_whole() {
        let place = folder.map_or(".".into(), |folder| format!(": {}", clean_code(folder)));
        let text = format!(
            "Not all of it is shown here, but what you decide counts for all of it. Look at \
             the changes in the work folder first{place}"
        );
        texts.extend([Text::Gap, ours(text)]);
    }
    texts
}

fn of_check(weak: &Weakened) -> Vec<Text> {
    let place = match weak.line {
        Some(line) if weak.is_old_line => format!("It was at line {line} of this file:"),
        Some(line) => format!("At line {line} of this file:"),
        None => "In this file:".into(),
    };
    let mut texts = quoted(&clean_code(&weak.words));
    texts.extend([Text::Gap, ours(place), Text::Code(clean_code(&weak.path))]);
    for (when, text) in [("Before:", &weak.was), ("After:", &weak.now)] {
        if !text.trim().is_empty() {
            texts.extend([Text::Gap, ours(when)]);
            texts.extend(code(text));
        }
    }
    texts
}

fn of_files(controls: &Controls) -> Vec<Text> {
    let all = controls.files.len() + controls.more;
    let is_mixed = controls.has_named() && !controls.are_only_named();
    let start = match all {
        1 if controls.has_named() => "This file has changed, and a check may use it.".into(),
        1 => "This file decides what is checked, and it has changed.".into(),
        all if is_mixed => format!(
            "These {all} files have changed. They decide what is checked, or a check may use them."
        ),
        all if controls.has_named() => {
            format!("These {all} files have changed, and checks may use them.")
        }
        all => format!("These {all} files decide what is checked, and they have changed."),
    };
    let mut texts = vec![ours(start)];
    for file in &controls.files {
        texts.push(Text::Gap);
        texts.extend(of_file(file, is_mixed));
    }
    if controls.more > 0 {
        let more = count(
            controls.more,
            "more file has no room here.",
            "more files have no room here.",
        );
        texts.extend([Text::Gap, ours(more)]);
    }
    texts
}

/// `is_mixed` if a check may only use some of the files, so that each says what it is.
fn of_file(file: &ControlFile, is_mixed: bool) -> Vec<Text> {
    let mut texts = vec![Text::Code(clean_code(&file.path))];
    if let Some(old) = &file.old_path {
        texts.extend([
            ours("Before, it was this file:"),
            Text::Code(clean_code(old)),
        ]);
    }
    if let Some(namer) = &file.named_by {
        match namer {
            ControlFileNamer::File(path) => {
                texts.extend([
                    ours("This file names it, its folder, or a file with the same name:"),
                    Text::Code(clean_code(path)),
                ]);
            }
            ControlFileNamer::TestCommand => {
                texts.push(ours(
                    "The command for the tests names it, its folder, or a file with the same name.",
                ));
            }
        }
        texts.push(ours(
            "It can be a part of a check, or only what is checked.",
        ));
    } else if is_mixed {
        texts.push(ours("This file decides what is checked."));
    }
    texts.extend(file.words.iter().map(|words| ours(clean(words))));
    for line in &file.lines {
        let below = line.below.iter();
        texts.extend(below.map(|below| Text::Code(format!("      {}", joined(below)))));
        let mark = if line.is_new { '+' } else { '-' };
        let text = format!("{mark}{:>4} {}", line.number, joined(&line.parts));
        texts.push(Text::Code(text));
    }
    let hidden = [
        (file.hidden_old, "old line", "old lines"),
        (file.hidden_new, "new line", "new lines"),
    ];
    let hidden = hidden.into_iter().filter(|(number, ..)| *number > 0);
    let hidden: Vec<String> = hidden
        .map(|(number, one, more)| count(number, one, more))
        .collect();
    if !hidden.is_empty() {
        texts.push(ours(format!("Not shown here: {}.", hidden.join(" and "))));
    }
    texts
}

fn joined(parts: &[LinePart]) -> String {
    let part = |part: &LinePart| match part.skipped {
        0 => clean_code(&part.text),
        skipped => {
            let left_out = count(skipped, "character", "characters");
            format!(" [{left_out}] {}", clean_code(&part.text))
        }
    };
    parts.iter().map(part).collect()
}

/// What an agent said when its last run ended. It can explain the change, or something else.
pub fn last_words(writer: &str, words: &str) -> Vec<Text> {
    if words.trim().is_empty() {
        return Vec::new();
    }
    let start = format!("{writer} said this at the end of its last run:");
    [Text::Gap, ours(start)]
        .into_iter()
        .chain(quoted(words))
        .collect()
}

/// Whether the user only has to decide because of what people have written, there or in the
/// comment itself.
pub fn is_answered(asked: &AskedPoint) -> bool {
    let answers = &asked.answers;
    let has_answers = !answers.shown.is_empty() || answers.unread > 0;
    asked.reason.is_none() && (has_answers || asked.echo.is_possible())
}

/// Who has changed a text on GitHub.
fn changer(name: &str) -> String {
    match name {
        // The name that GitHub has for an account that is gone.
        "ghost" => "somebody whom GitHub doesn't name".into(),
        _ => named_person(&clean(name)),
    }
}

fn of_echo(echo: &Echo) -> Vec<Text> {
    let named = |name: &String| named_person(&clean(name));
    let mut texts = Vec::new();
    if let Some(bot) = &echo.bot {
        texts.push(if bot.ends_with("[bot]") {
            format!(
                "In a public repo, everybody can get a bot to repeat their words, and {} isn't in \
                 your settings. Look whether an agent should do what it says. If you trust this bot, \
                 add its name to ai_reviewers there, and you aren't asked about each of its comments.",
                named(bot)
            )
        } else {
            format!(
                "Your settings count {} as an AI, but this is the account of a person, and GitHub \
                 doesn't confirm that they may change this repo. Look whether an agent should do \
                 what they say.",
                named(bot)
            )
        });
    }
    if let Some(stranger) = &echo.stranger {
        texts.push(format!(
            "{} wrote in this thread before the AI did, or in another one where it said the same. \
             GitHub doesn't confirm that they may change this repo. The AI can have repeated their \
             words. Look whether an agent should do what it says.",
            named(stranger)
        ));
    }
    if let Some(editor) = &echo.editor {
        texts.push(format!(
            "The words can be those of {} and not those of the AI. Look whether an agent should \
             do what they say.",
            changer(editor)
        ));
    }
    let texts = texts.into_iter().map(ours);
    texts.flat_map(|text| [Text::Gap, text]).collect()
}

/// The start of an answer that somebody else than its author has changed.
fn of_changed(answer: &PersonsAnswer, who: Answerer) -> String {
    let editor = changer(answer.editor.as_deref().unwrap_or_default());
    if answer.is_yours {
        return format!(
            "You have answered, but {editor} has changed that on GitHub, so it doesn't count as \
             your word"
        );
    }
    let name = named_person(&clean(&answer.name));
    let rights = match who {
        Answerer::User | Answerer::Writer => "Both may change this repo",
        Answerer::Reader => "One of them can't change this repo",
        Answerer::Unknown => "GitHub doesn't tell whether both may change this repo",
    };
    format!("{name} has answered, and {editor} has changed that on GitHub. {rights}")
}

fn of_persons(answers: &PersonsAnswers) -> Vec<Text> {
    let mut texts = Vec::new();
    if answers.more > 0 {
        let more = count(answers.more, "answer", "answers");
        let from = match answers.more_with_say {
            0 => "of people who can't change this repo",
            all if all == answers.more => "of people who may be allowed to change this repo",
            _ => "and some are of people who may be allowed to change this repo",
        };
        let text = format!("Not shown here: {more}, {from}. Read them on GitHub.");
        texts.extend([Text::Gap, ours(text)]);
    }
    for answer in &answers.shown {
        let name = named_person(&clean(&answer.name));
        let start = match answer.who {
            who if answer.editor.is_some() => of_changed(answer, who),
            Answerer::User => "You have answered".into(),
            Answerer::Writer => format!("{name} may change this repo and has answered"),
            Answerer::Reader => format!("{name} can't change this repo and has answered"),
            Answerer::Unknown => format!(
                "{name} has answered, and GitHub doesn't tell whether they may change this repo"
            ),
        };
        texts.push(Text::Gap);
        if clean(&answer.text).trim().is_empty() {
            let text = format!("{start}. That can't be shown here, so read it on GitHub.");
            texts.push(ours(text));
        } else {
            texts.push(ours(format!("{start}:")));
            texts.extend(quoted(&answer.text));
        }
    }
    if answers.unread > 0 {
        let unread = count(
            answers.unread,
            "newer answer that cruisectl hasn't read",
            "newer answers that cruisectl hasn't read",
        );
        let text = format!("GitHub has {unread}. Read them there before you decide.");
        texts.extend([Text::Gap, ours(text)]);
    }
    texts
}

pub fn of_point(asked: &AskedPoint, dispute: &Dispute, agents: &Agents) -> Vec<Text> {
    let no_finding = format!(
        "What {} has found can't be read any more, so no agent can fix it. You can only leave it \
         for a reason.",
        within(&agents.finder)
    );
    let mut texts = match &asked.finding {
        Some(finding) => of_finding(asked, finding, agents),
        None => vec![ours(match asked.point {
            Open::Remark(_) => "What the comment of the other AI says can't be read any more.",
            _ => &no_finding,
        })],
    };
    texts.extend(of_echo(&asked.echo));
    texts.extend(of_persons(&asked.answers));
    if let Some(reason) = &asked.reason {
        let start = format!("{} says why this is wrong:", agents.writer);
        texts.extend([Text::Gap, ours(start)]);
        texts.extend(quoted(reason));
    }
    if let Some(finding) = &asked.finding {
        texts.extend(of_reply(finding, agents));
    }
    texts.extend(of_answer(asked));
    if asked.point.is_of_trial() {
        let checked = asked.trial.iter();
        texts.extend(checked.flat_map(|trial| of_checked("tried", &trial.checked, agents)));
    // It says nothing about a comment that it wasn't given.
    } else if !is_answered(asked) {
        texts.extend(of_review(dispute, agents));
    }
    texts
}

/// The same for a finding about the title or the description.
pub fn of_wrong_words(asked: &AskedPoint, dispute: &Dispute, agents: &Agents) -> Vec<Text> {
    let mut texts = vec![
        ours(
            "No agent settles this for you. Correct the title or the description on GitHub and \
             go on, or leave this finding for a reason.",
        ),
        Text::Gap,
    ];
    match &asked.finding {
        Some(finding) => {
            texts.extend(of_finding(asked, finding, agents));
            texts.extend(of_reply(finding, agents));
        }
        None => texts.push(ours("What the reviewer has found can't be read any more.")),
    }
    texts.extend(of_answer(asked));
    texts.extend(of_review(dispute, agents));
    texts
}

/// All that the agents have found, for a user who leaves all of it.
pub fn of_left(dispute: &Dispute, writer: Option<&String>) -> Vec<Text> {
    let all = dispute.points.len();
    let mut texts = vec![ours(
        "Send this if all of it can stay as it is. No agent works on it then, and what else is \
         open is asked after that.",
    )];
    for (number, asked) in (1..).zip(&dispute.points) {
        texts.push(Text::Gap);
        if all > 1 {
            texts.push(ours(format!("{number} of {all}")));
        }
        let agents = Agents::about(asked, dispute, writer);
        match &asked.finding {
            Some(finding) => {
                texts.extend(of_finding(asked, finding, &agents));
                texts.extend(of_reply(finding, &agents));
            }
            None => texts.push(ours(format!(
                "What {} has found can't be read any more.",
                within(&agents.finder)
            ))),
        }
        texts.extend(of_answer(asked));
    }
    // Findings of the same trial all have the same list.
    let mut shown: Vec<Vec<Text>> = Vec::new();
    for asked in &dispute.points {
        let Some(trial) = &asked.trial else {
            continue;
        };
        let agents = Agents::about(asked, dispute, writer);
        let tried = of_checked("tried", &trial.checked, &agents);
        if !shown.contains(&tried) {
            shown.push(tried);
        }
    }
    texts.extend(shown.into_iter().flatten());
    if dispute
        .points
        .iter()
        .any(|asked| !asked.point.is_of_trial())
    {
        texts.extend(of_review(
            dispute,
            &Agents::of_review(writer, dispute.by.as_ref()),
        ));
    }
    texts
}

fn of_finding(asked: &AskedPoint, finding: &AiFinding, agents: &Agents) -> Vec<Text> {
    let finder = &agents.finder;
    let start = match (&asked.point, finding.weight) {
        // Our reviewer has only judged what the writer says about it.
        (Open::Remark(_), _) => match &asked.echo.editor {
            // A long comment pushes all that stands below it out of sight.
            Some(editor) => format!(
                "This stands under the name of another AI, but {} has changed it on GitHub:",
                changer(editor)
            ),
            None => "Another AI wrote this about the pull request:".into(),
        },
        (_, Weight::High) => format!("{finder} has found this and calls it important:"),
        (_, Weight::Low) => format!("{finder} has found this and calls it less important:"),
    };
    let mut texts = vec![ours(start)];
    texts.extend(quoted(finding.words.as_str()));
    if matches!(asked.point, Open::Remark(_)) && finding.words.can_go_on() {
        let more = "There can be more of it on GitHub, but an agent gets no more than this.";
        texts.push(ours(more));
    }
    texts.extend(of_about(finding.about).map(ours));
    if let Some(place) = &finding.place {
        texts.push(Text::Gap);
        texts.extend(of_place(place));
    }
    if finding.criterion.is_some() {
        texts.push(Text::Gap);
        texts.extend(of_criterion(asked.criterion.as_deref()));
    }
    texts.extend(asked.trial.iter().flat_map(how_seen));
    texts
}

/// If it is about more than the code.
fn of_about(about: About) -> Option<&'static str> {
    match about {
        About::Code => None,
        About::NotDone => {
            Some("The pull request is said to tell of something that the change doesn't do.")
        }
        About::NotDescribed => {
            Some("The change is said to do something that the pull request doesn't tell.")
        }
        About::NotNeeded => Some("The change is said to do something that the story doesn't need."),
    }
}

/// `words` are those of the criterion, if they are known.
fn of_criterion(words: Option<&str>) -> Vec<Text> {
    let start = "Because of it, a criterion of the story isn't met";
    let Some(words) = words else {
        let text = format!("{start}, but cruisectl doesn't know which one.");
        return vec![ours(text)];
    };
    let mut texts = vec![ours(format!("{start}:"))];
    texts.extend(quoted(words));
    texts
}

/// All that there is to read about a finding on a page, where its place stands above if the pull
/// request has it.
pub fn of_seen(seen: &SeenFinding, agents: &Agents) -> Vec<Text> {
    let finding = &seen.finding;
    let mut texts = quoted(finding.words.as_str());
    texts.extend(of_about(finding.about).map(ours));
    match &finding.place {
        // Only a file of the pull request is named above.
        Some(place) if place.found == PlaceFound::NoFile => texts.extend(of_place(place)),
        Some(place) => texts.extend(doubt_of_place(place.found).map(ours)),
        None => {}
    }
    if finding.criterion.is_some() {
        texts.extend(of_criterion(seen.criterion.as_deref()));
    }
    if let FindingState::Rejected { reason, .. } = &finding.state {
        texts.push(ours(format!("{} says why this is wrong:", agents.writer)));
        texts.extend(quoted(reason.as_str()));
    }
    let reply = of_reply(finding, agents).into_iter();
    texts.extend(reply.filter(|text| *text != Text::Gap));
    match &finding.decision {
        Some(Decision::Rejects(reason)) => {
            texts.push(ours("You have left this, because:"));
            texts.extend(quoted(reason.as_str()));
        }
        Some(Decision::Wants) if finding.stands() => {
            texts.push(ours("You want this to be fixed."));
        }
        Some(Decision::Wants) | None => {}
    }
    texts
}

/// How to see it in the app.
fn how_seen(trial: &PointTrial) -> Vec<Text> {
    let mut texts = Vec::new();
    if !trial.steps.is_empty() {
        texts.extend([Text::Gap, ours("This is how to see it in the app:")]);
        let steps = (1..).zip(&trial.steps);
        texts.extend(steps.flat_map(|(number, step)| quoted(&format!("{number}. {step}"))));
    }
    if let Some(output) = &trial.output {
        texts.extend([Text::Gap, ours("The app showed this:")]);
        texts.extend(code(output));
    }
    if trial.has_picture {
        let text = "There is a picture of it. You can open it on the Agent tab.";
        texts.extend([Text::Gap, ours(text)]);
    }
    for limit in limits_of_trial(trial.about.as_ref()) {
        texts.extend([Text::Gap, ours(limit)]);
    }
    texts
}

fn of_place(place: &FindingPlace) -> Vec<Text> {
    let start = match place.line {
        Some(line) => format!("It names line {line} of this file:"),
        None => "It names this file:".into(),
    };
    let mut texts = vec![ours(start), Text::Code(clean_code(&place.path))];
    texts.extend(doubt_of_place(place.found).map(ours));
    texts
}

/// If a reviewer names a place that we couldn't find.
fn doubt_of_place(found: PlaceFound) -> Option<&'static str> {
    match found {
        PlaceFound::Yes => None,
        PlaceFound::NoFile => Some("The pull request changes no such file."),
        PlaceFound::NoLine => Some("The file has no such line."),
        PlaceFound::Unread => Some("cruisectl couldn't look into this file."),
    }
}

/// What the reviewer says to the reason. That it says nothing must not read like a yes.
fn of_reply(finding: &AiFinding, agents: &Agents) -> Vec<Text> {
    let finder = &agents.finder;
    let mut texts = Vec::new();
    if let FindingState::Rejected { reply, .. } = &finding.state {
        let text = match reply {
            Reply::NotYet => format!("{finder} hasn't looked at that reason yet."),
            Reply::No => format!(
                "{finder} hasn't agreed: it still sees the problem, can't tell, or said \
                 nothing about it."
            ),
            Reply::Agrees => format!("{finder} agrees with that reason."),
        };
        texts.extend([Text::Gap, ours(text)]);
    }
    if let Some(more) = &finding.more {
        texts.extend([Text::Gap, ours(format!("{finder} adds:"))]);
        texts.extend(quoted(more.as_str()));
    }
    texts
}

/// What the user has said about it before.
fn of_answer(asked: &AskedPoint) -> Vec<Text> {
    if asked.is_answer_lost {
        let text = "You have decided about this before, but that can't be read any more.";
        return vec![Text::Gap, ours(text)];
    }
    let decision = asked.finding.as_ref().and_then(|one| one.decision.as_ref());
    match decision {
        None => Vec::new(),
        Some(Decision::Wants) => {
            vec![
                Text::Gap,
                ours("You have wanted this to be fixed before. It is still open."),
            ]
        }
        Some(Decision::Rejects(reason)) => {
            let mut texts = vec![Text::Gap, ours("You have left this before, because:")];
            texts.extend(quoted(reason.as_str()));
            texts
        }
    }
}

fn of_checked(did: &str, checked: &[String], agents: &Agents) -> Vec<Text> {
    if checked.is_empty() {
        return Vec::new();
    }
    let start = format!("{} {did} this:", agents.finder);
    let checked = checked.iter().flat_map(|one| quoted(one));
    [Text::Gap, ours(start)]
        .into_iter()
        .chain(checked)
        .collect()
}

/// How far the review can be trusted.
fn of_review(dispute: &Dispute, agents: &Agents) -> Vec<Text> {
    let finder = &agents.finder;
    let mut texts = of_checked("looked at", &dispute.checked, agents);
    if let Some(text) = left_out(&dispute.left_out) {
        texts.extend([Text::Gap, ours(text)]);
    }
    if let Some(text) = dispute.description.and_then(doubt_of_description) {
        texts.extend([Text::Gap, ours(format!("{finder} {text}"))]);
    }
    texts
}

/// What a review had besides that isn't here.
pub fn left_out(left_out: &LeftOut) -> Option<String> {
    let more = [
        (left_out.high, "important finding", "important findings"),
        (
            left_out.low,
            "less important finding",
            "less important findings",
        ),
        (left_out.checked, "part that it saw", "parts that it saw"),
    ];
    let more = more.into_iter().filter(|(number, ..)| *number > 0);
    let more: Vec<String> = more
        .map(|(number, one, more)| count(number, one, more))
        .collect();
    (!more.is_empty()).then(|| {
        format!(
            "Its answer was too long. Left out here: {}.",
            more.join(", ")
        )
    })
}

/// Behind the name of the reviewer.
pub fn doubt_of_description(described: Described) -> Option<&'static str> {
    match described {
        Described::Fits => None,
        Described::Differs => Some("says that the description doesn't fit the change."),
        Described::Unsure => Some("can't tell whether the description fits the change."),
    }
}
