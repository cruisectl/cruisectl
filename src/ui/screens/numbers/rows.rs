//! The rows of the numbers: figures, reasons, and agents and repos side by side.

use ratatui::text::Span;

use super::super::list::Entry;
use super::super::table::Group;
use super::super::words::{count, duration, price};
use crate::domain::numbers::{Figures, Middle, Model, Ran, Reason, Share, StopKind, Total};
use crate::domain::work::Spent;
use crate::ui::hits::{NumberRow, Spot};
use crate::ui::text::{clean, pad, width};
use crate::ui::theme::Theme;

const UNKNOWN: &str = "unknown";
const TOO_FEW: &str = "too few to compare";
const COMPARED: &str = "the middle one of each: rounds, cost, work";
/// Explains the numbers in brackets behind the figures.
const HOW_MANY: &str = " (how many known)";
const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
/// In millionths of a dollar.
const CENT: u64 = 10_000;

pub(super) struct Row {
    id: NumberRow,
    name: String,
    value: String,
    note: String,
    /// The figures that are compared with those of others.
    below: Option<String>,
}

impl Entry for Row {
    type Id = NumberRow;

    fn id(&self) -> NumberRow {
        self.id.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Number(self.id.clone())
    }

    fn texts(&self) -> Vec<&str> {
        let below = self.below.as_deref();
        let texts = [self.name.as_str(), &self.value, &self.note];
        texts.into_iter().chain(below).collect()
    }

    fn below(&self) -> Option<&str> {
        self.below.as_deref()
    }
}

impl Row {
    pub fn cells(&self, theme: Theme) -> Vec<Span<'static>> {
        vec![
            Span::raw(self.name.clone()),
            Span::raw(self.value.clone()),
            Span::styled(self.note.clone(), theme.dim()),
        ]
    }

    fn figure(name: &'static str, value: String, note: impl Into<String>) -> Self {
        Self {
            id: NumberRow::Figure(name),
            name: name.into(),
            value,
            note: note.into(),
            below: None,
        }
    }
}

/// How to say a figure that has a middle.
#[derive(Clone, Copy)]
struct Unit {
    say: fn(u64) -> String,
    /// What is true for those of which only a part is known.
    more: &'static str,
    /// "At least" less than this says nothing.
    least: u64,
}

const ROUNDS: Unit = Unit {
    say: |rounds| rounds.to_string(),
    more: "had more",
    least: 0,
};
const TIME: Unit = Unit {
    say: long,
    more: "took longer",
    least: 0,
};
const PRICE: Unit = Unit {
    say: money,
    more: "cost more",
    least: CENT,
};

/// If the figures are of one month.
#[derive(Clone, Copy)]
pub(super) struct InMonth {
    /// Whether another one has begun since.
    pub is_over: bool,
}

pub(super) fn figures(of: &Figures, month: Option<InMonth>) -> Vec<Group<Row>> {
    vec![stories(of, month), each(of), reasons(of)]
}

fn stories(of: &Figures, month: Option<InMonth>) -> Group<Row> {
    let finished = match (of.finished, of.tried_before) {
        (0, _) => String::new(),
        (_, 0) => "merged".into(),
        (_, tried) => format!("merged, {tried} of them after another try"),
    };
    let is_over = month.is_some_and(|month| month.is_over);
    let under_way = if is_over { "when the month ended" } else { "" };
    let some = |name, number: usize, note: &str| {
        (number > 0).then(|| Row::figure(name, number.to_string(), note))
    };
    let first = [
        Row::figure("Finished", of.finished.to_string(), finished),
        Row::figure("Under way", of.under_way.to_string(), under_way),
    ];
    // All the time has these among the others.
    let undated = month.map_or(0, |_| of.undated);
    let undated = some("Without a date", undated, "over, but nobody knows when");
    let dropped = some("Dropped", of.dropped, "by you");
    let closed = "on GitHub, after the team had it";
    let closed = some("Closed", of.closed, closed);
    let paid = total(of.paid).map(|paid| {
        // What a story has cost can be more: its tries from before are in that.
        let note = match month {
            Some(_) => "of all that ended in this month",
            None => "of all that is over",
        };
        Row::figure("Cost of all", paid, note)
    });
    let more = [undated, dropped, closed, paid].into_iter().flatten();
    Group {
        name: "Stories".into(),
        note: String::new(),
        entries: first.into_iter().chain(more).collect(),
        empty: "",
    }
}

fn each(of: &Figures) -> Group<Row> {
    let number = of.finished;
    let note = match number {
        0 => String::new(),
        _ if of.are_few() => format!("only {number}, {TOO_FEW}"),
        _ => format!("the middle one of {number}"),
    };
    let tries = match (of.tried_before, number) {
        (0, _) => "",
        (_, 1) => "with its earlier tries",
        _ => "with their earlier tries",
    };
    let note = joined(&note, tries);
    let share = |name, share: Share, note: &str| {
        let (value, known) = share_of(share, of.are_few());
        Row::figure(name, value, joined(&known, note))
    };
    let middle = |name, middle: Middle, unit: Unit, note: &str| {
        let (value, known) = middle_of(middle, unit, of.are_few());
        Row::figure(name, value, joined(&known, note))
    };
    let called_clean = of.corrected.yes + of.corrected.no + of.corrected.unknown;
    let corrected = if called_clean == 0 {
        let note = "none of them was called clean";
        Row::figure("Corrected by the team", "no case".into(), note)
    } else {
        let note = "of those called clean";
        share("Corrected by the team", of.corrected, note)
    };
    let worked = "of agents and tests, without waiting";
    let stepped_in = "paused, taken over or a try dropped";
    let entries = vec![
        share("Needed you", of.needed_me, ""),
        share("You stepped in", of.stepped_in, stepped_in),
        corrected,
        middle("Rounds of fixes", of.rounds, ROUNDS, ""),
        middle("Work", of.worked, TIME, worked),
        middle("Cost", of.price, PRICE, ""),
        middle("From start to merge", of.lasted, TIME, ""),
    ];
    Group {
        name: "Each finished story".into(),
        note,
        entries: if number == 0 { Vec::new() } else { entries },
        empty: "No story was merged in this time.",
    }
}

fn reasons(of: &Figures) -> Group<Row> {
    let row = |reason: &Reason| {
        let is_more = reason.times > reason.works;
        let times = is_more.then(|| format!("{} times", reason.times));
        Row {
            id: NumberRow::Reason(reason.kind),
            name: why(reason.kind).into(),
            value: count(reason.works, "work", "works"),
            note: times.unwrap_or_default(),
            below: None,
        }
    };
    let has_reasons = !of.reasons.is_empty();
    // Some of them can be in the list, with only a part of their reasons.
    let missing = match of.without_notes {
        0 => None,
        1 => Some("1 work lacks notes".to_owned()),
        more => Some(format!("{more} works lack notes")),
    };
    let empty = if missing.is_some() {
        "No work got stuck, as far as anybody noted it."
    } else {
        "No work got stuck in this time."
    };
    let missing = missing.filter(|_| has_reasons);
    let note = missing.map(|missing| format!("there may be more, since {missing}"));
    Group {
        name: "Why works stopped".into(),
        note: note.unwrap_or_default(),
        entries: of.reasons.iter().map(row).collect(),
        empty,
    }
}

/// Which one is better is for the user to say.
pub(super) fn agents(all: &[(Ran, Figures)]) -> Option<Group<Row>> {
    let rows = all.iter().map(|(ran, figures)| {
        let id = NumberRow::Agent(ran.clone());
        (id, name_of(ran), figures)
    });
    side_by_side("Agents and models", rows.collect())
}

/// One alone would say the same as the page.
pub(super) fn repos(all: &[(String, Figures)]) -> Option<Group<Row>> {
    let rows = all.iter().filter(|_| all.len() > 1).map(|(repo, figures)| {
        let id = NumberRow::Repo(repo.clone());
        (id, clean(repo), figures)
    });
    side_by_side("Repos", rows.collect())
}

/// The figures stand below each row, since all of them next to it only fit into a wide window.
fn side_by_side(name: &str, all: Vec<(NumberRow, String, &Figures)>) -> Option<Group<Row>> {
    let compared = |of: &&Figures| !of.are_few();
    let mut widths = [0; 3];
    let mut note = "";
    let mut has_unknown = false;
    for of in all.iter().map(|(.., of)| *of).filter(compared) {
        for (width_of, part) in widths.iter_mut().zip(middles(of)) {
            *width_of = width(&part).max(*width_of);
        }
        note = COMPARED;
        has_unknown |= [of.rounds, of.price, of.worked].iter().any(is_partly_known);
    }
    let how_many = if has_unknown { HOW_MANY } else { "" };
    let rows = all.into_iter().map(|(id, name, of)| {
        let is_compared = compared(&of);
        let below = is_compared.then(|| {
            let parts = middles(of).into_iter().zip(widths);
            let parts: Vec<String> = parts.map(|(part, width)| pad(&part, width)).collect();
            parts.join("  ").trim_end().to_owned()
        });
        Row {
            id,
            name,
            value: format!("{} finished", of.finished),
            note: if is_compared {
                needed(of.needed_me)
            } else {
                TOO_FEW.into()
            },
            below,
        }
    });
    let entries: Vec<Row> = rows.collect();
    (!entries.is_empty()).then(|| Group {
        name: name.into(),
        note: format!("{note}{how_many}"),
        entries,
        empty: "",
    })
}

/// Whether its figure says of how many it is known.
fn is_partly_known(of: &Middle) -> bool {
    !of.are_few() && of.unknown > 0
}

fn needed(of: Share) -> String {
    let known = of.yes + of.no;
    if of.are_few() {
        format!("needed you: {known} known")
    } else {
        format!("{} of {known} needed you", of.yes)
    }
}

/// Rounds, cost and work, short enough for one line of a small window.
fn middles(of: &Figures) -> [String; 3] {
    let middle = |name: &str, of: Middle, unit: Unit| {
        if of.are_few() {
            return format!("{name}: {} known", of.known);
        }
        // "At least" is true for the lower one of the two, and the higher one adds nothing.
        let between = of.between.map(|(low, high)| {
            let is_enough = of.at_least > 0 && low > 0;
            (low, if is_enough { low } else { high })
        });
        let (value, _) = middle_of(Middle { between, ..of }, unit, true);
        let value = match (name, value.as_str()) {
            (_, UNKNOWN) => format!("{name} {UNKNOWN}"),
            ("rounds", said) if said == "1" || said.ends_with("at least 1") => {
                format!("{value} round")
            }
            ("rounds", _) => format!("{value} rounds"),
            _ => value,
        };
        if is_partly_known(&of) {
            format!("{value} ({})", of.known)
        } else {
            value
        }
    };
    [
        middle("rounds", of.rounds, ROUNDS),
        middle("cost", of.price, PRICE),
        middle("work", of.worked, TIME),
    ]
}

/// With what to say about those that nobody knows.
fn share_of(share: Share, all_are_few: bool) -> (String, String) {
    let known = share.yes + share.no;
    if known == 0 {
        return (UNKNOWN.into(), String::new());
    }
    let is_few = share.are_few() && !all_are_few;
    let note = known_of(known, share.unknown, is_few);
    (format!("{} of {known}", share.yes), note)
}

fn middle_of(middle: Middle, unit: Unit, all_are_few: bool) -> (String, String) {
    let Some((low, high)) = middle.between else {
        return (UNKNOWN.into(), String::new());
    };
    let value = match ((unit.say)(low), (unit.say)(high)) {
        (low, high) if low == high => low,
        (low, high) => format!("{low} to {high}"),
    };
    let is_few = middle.are_few() && !all_are_few;
    let known = known_of(middle.known, middle.unknown, is_few);
    if middle.at_least == 0 {
        return (value, known);
    }
    let more = format!("{} {}", middle.at_least, unit.more);
    let value = match (low, high) {
        // What lacks a part is never zero, so all of that lies above.
        (0, 0) => value,
        (0, _) => match at_least(high, &(unit.say)(high), unit) {
            high if high == UNKNOWN => high,
            high => format!("{} to {high}", (unit.say)(0)),
        },
        // A single one that was more can move the middle.
        _ => at_least(low, &value, unit),
    };
    (value, joined(&known, &more))
}

fn known_of(known: usize, unknown: usize, is_few: bool) -> String {
    let of = (unknown > 0).then(|| format!("known for {known} of {}", known + unknown));
    let few = if is_few { TOO_FEW } else { "" };
    joined(&of.unwrap_or_default(), few)
}

fn joined(first: &str, second: &str) -> String {
    let parts = [first, second].into_iter().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(", ")
}

/// `None` if nothing is over that could have cost something.
fn total(total: Total) -> Option<String> {
    match (total.known, total.is_at_least) {
        (None, false) => None,
        (None, true) => Some(UNKNOWN.into()),
        (Some(known), false) => Some(money(known)),
        (Some(known), true) => Some(at_least(known, &money(known), PRICE)),
    }
}

fn at_least(value: u64, said: &str, unit: Unit) -> String {
    if value < unit.least {
        return UNKNOWN.into();
    }
    format!("at least {said}")
}

fn money(micro_dollars: u64) -> String {
    let spent = Spent {
        micro_dollars: Some(micro_dollars),
        ..Spent::NO_AGENT
    };
    price(&spent).unwrap_or_else(|| UNKNOWN.into())
}

/// The minutes of a long time say nothing any more.
fn long(seconds: u64) -> String {
    match u32::try_from(seconds) {
        Ok(seconds) if u64::from(seconds) < DAY => duration(seconds),
        _ => format!("{}d {}h", seconds / DAY, seconds % DAY / HOUR),
    }
}

/// The program and its model, as the settings name them.
pub(super) fn name_of(ran: &Ran) -> String {
    let Some(agent) = &ran.agent else {
        return "unknown agent".into();
    };
    let agent = clean(agent);
    match &ran.model {
        Model::Named(model) => format!("{agent}: {}", clean(model)),
        Model::ByProgram => format!("{agent}, its own model"),
        Model::Several => format!("{agent}, several models"),
        Model::Unknown => format!("{agent}, unknown model"),
    }
}

fn why(kind: StopKind) -> &'static str {
    match kind {
        StopKind::StoryNotReady => "Story not ready",
        StopKind::StoryNotChecked => "Story not checked",
        StopKind::ChecksNotAgreed => "Checks not agreed",
        StopKind::ChecksNotSettled => "Checks not settled",
        StopKind::GaveUp => "Agent gave up",
        StopKind::NothingBuilt => "Agent changed nothing",
        StopKind::NoProgress => "No progress",
        StopKind::RoundsUsed => "Too many rounds",
        StopKind::TestsRed => "Tests failed",
        StopKind::ChecksNotGreen => "Checks not green",
        StopKind::NotProven => "Not proven clean",
        StopKind::WaitedTooLong => "Waited too long",
        StopKind::Unclear => "Unclear what was done",
        StopKind::WeakenedChecks => "Weakened checks",
        StopKind::Disputed => "Points in dispute",
        StopKind::NotesRefused => "Notes not followed",
        StopKind::Limit => "Your limit reached",
        StopKind::UsageLimit => "Agent's usage limit",
        StopKind::PriceUnknown => "Cost not known",
        StopKind::LoginMissing => "Login missing",
        StopKind::StepFailed => "A step failed",
        StopKind::Stalled => "Agent stalled",
        StopKind::ChangedOutside => "Changed by others",
        StopKind::OpenWithTeam => "Open with the team",
        StopKind::NotReadable => "Not readable",
        StopKind::AsksToPush => "Asked to push",
        StopKind::Paused => "Paused by you",
        StopKind::TakenOver => "Taken over by you",
        StopKind::Other => "Another reason",
    }
}
