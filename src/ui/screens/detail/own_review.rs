//! What an agent of ours has found in a pull request. It stands apart from the comments, since
//! only cruisectl has it, and nobody on GitHub can answer it.

use std::collections::BTreeMap;

use ratatui::style::Style;
use ratatui::text::Span;

use super::Context;
use super::doc::{Doc, GAP};
use super::shorten::{Long, fit_path};
use super::subject::Subject;
use crate::domain::review::{
    About, AiFinding, Decision, FindingPlace, FindingState, LeftOut, PlaceFound, Reply, Weight,
};
use crate::domain::work::{SeenFinding, SeenReview, WorkId, WorkView};
use crate::domain::{self, Pr};
use crate::ui::forms::settle::words::{Agents, Text, doubt_of_description, left_out, of_seen};
use crate::ui::screens::looks::Looks;
use crate::ui::signs;
use crate::ui::text::clean;
use crate::ui::theme::Tone;

/// Before what was found.
const INDENT: usize = 2;
const NO_REVIEW: &str = "No other agent has reviewed it yet.";
const NOTHING: &str = "It has found nothing.";
const LOST: &str = "Some of what the review has found can't be read any more.";

/// Which findings the user folded or unfolded, by the name of their rows.
pub type Folds = BTreeMap<String, bool>;

/// The works that build this pull request, and how the user wants to see their reviews.
pub struct OwnReviews<'a> {
    works: Vec<&'a WorkView>,
    /// The short name of the newest commit on GitHub.
    head: String,
    folds: Option<&'a Folds>,
}

/// The works whose reviews are about this pull request.
pub fn works<'a>(subject: &Subject<'a>, pr: &Pr) -> Vec<&'a WorkView> {
    let works = subject.works.iter().copied();
    works
        .filter(|work| work.pr.as_ref() == Some(&pr.id))
        .collect()
}

/// The name of the rows of a finding.
fn part(work: WorkId, finding: &AiFinding) -> String {
    format!("finding {} {}", work.0, finding.id.0)
}

impl<'a> OwnReviews<'a> {
    pub fn of(subject: &Subject<'a>, pr: &Pr, folds: Option<&'a Folds>) -> Self {
        let works = works(subject, pr);
        let head = pr.head.short();
        Self { works, head, folds }
    }

    pub fn is_empty(&self) -> bool {
        self.works.is_empty()
    }

    /// The names of all rows that can be folded.
    pub fn parts(&self, looks: &Looks) -> Vec<String> {
        let parts = self.works.iter().flat_map(|work| {
            let review = looks.work(work.id).and_then(|page| page.review.as_ref());
            let findings = review.into_iter().flat_map(|review| &review.findings);
            findings.map(|one| part(work.id, &one.finding))
        });
        parts.collect()
    }

    /// Whether the finding with this part of the text shows only one row. `None` if it is
    /// no finding.
    pub fn is_folded_at(&self, name: &str, looks: &Looks) -> Option<bool> {
        self.works.iter().find_map(|work| {
            let review = looks.work(work.id)?.review.as_ref()?;
            let mut findings = review.findings.iter().map(|one| &one.finding);
            let finding = findings.find(|one| part(work.id, one) == name)?;
            Some(self.has_folded(name, finding))
        })
    }

    /// What is settled shows only one row until the user wants to see more.
    fn has_folded(&self, name: &str, finding: &AiFinding) -> bool {
        let chosen = self.folds.and_then(|folds| folds.get(name)).copied();
        chosen.unwrap_or_else(|| !finding.stands())
    }

    pub fn draw(&self, doc: &mut Doc, looks: &Looks, context: &Context) {
        for work in &self.works {
            self.draw_one(doc, work, looks, context);
            doc.gap();
        }
    }

    fn draw_one(&self, doc: &mut Doc, work: &WorkView, looks: &Looks, context: &Context) {
        doc.part(format!("own review {}", work.id.0));
        let page = looks.work(work.id);
        let review = page.and_then(|page| page.review.as_ref());
        doc.heading(
            "Review by cruisectl",
            &review.map(counts).unwrap_or_default(),
        );
        let at = domain::Subject::Work(work.id);
        if let Some((state, style)) = looks.state(&at, context.now, context.theme) {
            doc.wrapped(Span::raw(""), &state, style);
        }
        let Some(review) = review else {
            if page.is_some() {
                doc.prose_note(NO_REVIEW);
            }
            return;
        };
        let agents = Agents {
            writer: work.agent.clone(),
            reviewer: review.by.clone(),
        };
        draw_start(doc, review, &self.head, &agents);
        let mut findings: Vec<&SeenFinding> = review.findings.iter().collect();
        // What matters most comes first, and otherwise the oldest.
        findings.sort_by_key(|one| {
            let is_small = one.finding.weight == Weight::Low;
            (!one.finding.stands(), is_small)
        });
        for one in findings {
            let name = part(work.id, &one.finding);
            let is_folded = self.has_folded(&name, &one.finding);
            doc.part(name);
            draw_finding(doc, one, is_folded, &agents);
        }
    }
}

/// How many are open and settled.
fn counts(review: &SeenReview) -> String {
    let all = review.findings.len();
    let open = review.findings.iter();
    let open = open.filter(|one| one.finding.stands()).count();
    let counts = [(open, "open"), (all - open, "settled")];
    let counts = counts.into_iter().filter(|(number, _)| *number > 0);
    let counts: Vec<String> = counts
        .map(|(number, what)| format!("{number} {what}"))
        .collect();
    counts.join(", ")
}

/// What it was about, and how far it can be trusted.
fn draw_start(doc: &mut Doc, review: &SeenReview, head: &str, agents: &Agents) {
    let reviewer = agents.reviewer();
    if let Some(commit) = &review.commit {
        // A work only knows what it has pushed itself, and anybody else can push too.
        let newer = if review.is_old || commit != head {
            " It hasn't seen the newer commits yet."
        } else {
            ""
        };
        doc.prose_note(&format!(
            "{reviewer} has read the changes up to {}.{newer}",
            clean(commit)
        ));
        let is_cut = review.left_out.high + review.left_out.low > 0;
        if review.findings.is_empty() && !review.has_lost_parts && !is_cut {
            doc.prose_note(NOTHING);
        }
    }
    let warning = doc.theme.warning();
    let left_out = left_out(&LeftOut {
        checked: 0,
        ..review.left_out
    });
    let description = review.description.and_then(doubt_of_description);
    let description = description.map(|text| format!("{reviewer} {text}"));
    let lost = review.has_lost_parts.then(|| LOST.to_owned());
    for text in [lost, left_out, description].into_iter().flatten() {
        doc.wrapped(Span::raw(""), &format!("{} {text}", signs::LOOK), warning);
    }
}

fn draw_finding(doc: &mut Doc, one: &SeenFinding, is_folded: bool, agents: &Agents) {
    let finding = &one.finding;
    let theme = doc.theme;
    let (sign, tone, state) = state(finding);
    let place = place(finding);
    let after = vec![
        Span::styled(format!("{GAP}{sign}"), theme.sign(tone)),
        Span::styled(format!(" {state}"), theme.word(tone)),
    ];
    if is_folded {
        let place = fit_path(&place, doc.width * 2 / 5);
        let mut row = vec![
            Span::raw(format!("{} ", signs::FOLDED)),
            Span::styled(place, theme.key()),
        ];
        row.extend(after);
        row.push(Span::raw(format!("{GAP}{}", clean(finding.words.as_str()))));
        doc.line(row);
        return;
    }
    let place = Long::path(Span::styled(place, theme.key()));
    doc.line_with(vec![Span::raw(format!("{} ", signs::OPEN))], place, after);
    for text in of_seen(one, agents) {
        match text {
            Text::Ours(text) => doc.wrapped(Span::raw(" ".repeat(INDENT)), &text, Style::new()),
            Text::Quoted(text) | Text::Code(text) => doc.quoted(INDENT, &text),
            Text::Gap => doc.gap(),
        }
    }
    doc.gap();
}

fn place(finding: &AiFinding) -> String {
    match (&finding.place, finding.about) {
        // The reviewer can write anything there, which isn't for a row of ours.
        (Some(place), _) if !is_known(place) => "A file that wasn't found".into(),
        (Some(place), _) => {
            let path = clean(&place.path);
            place
                .line
                .map_or(path.clone(), |line| format!("{path}:{line}"))
        }
        (None, About::NotDone | About::NotDescribed) => "Title or description".into(),
        (None, About::Code | About::NotNeeded) => "General".into(),
    }
}

/// Whether the pull request has such a file, also if nobody could look into it.
fn is_known(place: &FindingPlace) -> bool {
    match place.found {
        PlaceFound::Yes | PlaceFound::NoLine | PlaceFound::Unread => true,
        PlaceFound::NoFile => false,
    }
}

/// How it stands, in a few words.
fn state(finding: &AiFinding) -> (&'static str, Tone, String) {
    let weight = match finding.weight {
        Weight::High => "important",
        Weight::Low => "less important",
    };
    match (&finding.decision, &finding.state) {
        (_, FindingState::Gone { fixed: Some(fix) }) => {
            (signs::DONE, Tone::Good, format!("fixed in {}", fix.short()))
        }
        (_, FindingState::Gone { fixed: None }) => (signs::DONE, Tone::Good, "gone".into()),
        (Some(Decision::Rejects(_)), _) => (signs::OVER, Tone::Quiet, "left by you".into()),
        // Only the word of the writer.
        (_, FindingState::Fixed(fix)) => {
            let state = format!("{weight}, said to be fixed in {}", fix.short());
            (signs::UNSURE, Tone::Quiet, state)
        }
        // Nobody asks about it any more.
        (Some(Decision::Wants), _) => {
            let state = format!("{weight}, you want it fixed");
            (signs::WAITS, Tone::Quiet, state)
        }
        (None, FindingState::Rejected { reply, .. }) => match reply {
            Reply::Agrees => (signs::OVER, Tone::Quiet, "taken back".into()),
            Reply::NotYet => {
                let state = format!("{weight}, rejected by the writer");
                (signs::UNSURE, Tone::Quiet, state)
            }
            Reply::No => (signs::LOOK, Tone::Ask, format!("{weight}, disputed")),
        },
        (None, FindingState::Open) => match finding.weight {
            Weight::High => (signs::LOOK, Tone::Ask, weight.into()),
            Weight::Low => (signs::WAITS, Tone::Quiet, weight.into()),
        },
    }
}
