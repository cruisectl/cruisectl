//! What shows that each criterion of the story is met, as the last part of the Overview.

use std::cmp::Reverse;

use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::{Doc, GAP, Link};
use super::subject::Subject;
use super::words::capital;
use super::{Context, Detail, Tab};
use crate::domain::proof::{
    CheckBy, CriterionId, Fit, ProofPage, ProofState, RunBy, Seen, SeenCheck, SeenDispute,
    SeenProof, SeenWay, Target, Why,
};
use crate::domain::work::{Phase, WorkId, WorkView};
use crate::domain::{self, Snapshot};
use crate::ui::forms::check;
use crate::ui::screens::looks::Looks;
use crate::ui::screens::proof::Proven;
use crate::ui::signs;
use crate::ui::text::{clean, fit, pad, width};
use crate::ui::theme::{Theme, Tone};

/// Below the mark of a criterion.
const INDENT: &str = "  ";
/// The columns of a sign with its space.
const MARK: usize = 2;
const NOTHING_TO_OPEN: &str = "Nothing to open.";
const LOOK_YOURSELF: &str = "Only you can say whether this is met, so look at it yourself.";
const NOT_COMPARED: &str = "The reviewing agent named this proof without knowing this check, so \
    look yourself whether it fits.";

/// The works whose proofs count: of each repo the one that comes first. Nothing of a dropped
/// one gets into the product.
pub fn works<'a>(subject: &Subject<'a>) -> Vec<&'a WorkView> {
    let mut works: Vec<&WorkView> = Vec::new();
    for work in &subject.works {
        let is_known = works.iter().any(|known| known.repo == work.repo);
        if work.phase != Phase::Dropped && !is_known {
            works.push(work);
        }
    }
    works
}

/// The parts of its row in the list and of what is known about it.
fn parts(work: WorkId, criterion: &CriterionId) -> [String; 2] {
    let row = format!("criterion {} {}", work.0, criterion.0);
    [row, part(work, criterion)]
}

/// All rows about a criterion below the list have this name.
fn part(work: WorkId, criterion: &CriterionId) -> String {
    format!("proof {} {}", work.0, criterion.0)
}

/// One row for each criterion, and what couldn't be read.
pub fn draw_list(doc: &mut Doc, subject: &Subject, looks: &Looks, context: &Context) {
    let works = works(subject);
    for work in &works {
        doc.gap();
        doc.part(format!("proofs {}", work.id.0));
        let page = looks.proofs(work.id);
        let summary = page.map(summary).unwrap_or_default();
        doc.heading("Acceptance criteria", &summary);
        if works.len() > 1 {
            doc.note(&clean(&work.repo));
        }
        let at = domain::Subject::Proofs(work.id);
        if let Some((text, style)) = looks.state(&at, context.now, context.theme) {
            doc.wrapped(Span::raw(""), &text, style);
        }
        if let Some(page) = page {
            draw_rows(doc, work.id, page);
        }
    }
}

/// What is known about each criterion, what needs a look first.
pub fn draw(doc: &mut Doc, subject: &Subject, looks: &Looks) {
    let works = works(subject);
    for work in &works {
        let page = looks.proofs(work.id);
        let criteria = page.and_then(|page| page.criteria.as_deref());
        let Some(criteria) = criteria.filter(|all| !all.is_empty()) else {
            continue;
        };
        doc.gap();
        doc.part(format!("details {}", work.id.0));
        doc.heading("Proof", "");
        if works.len() > 1 {
            doc.note(&clean(&work.repo));
        }
        let mut sorted: Vec<&SeenProof> = criteria.iter().collect();
        sorted.sort_by_key(|proof| proof.rank());
        for (index, proof) in sorted.into_iter().enumerate() {
            if index > 0 {
                doc.gap();
            }
            doc.part(part(work.id, &proof.criterion));
            draw_proof(doc, proof);
        }
    }
}

/// How many criteria have a proof, and for which commit.
fn summary(page: &ProofPage) -> String {
    let all = page.criteria.as_deref().unwrap_or_default();
    if all.is_empty() {
        return String::new();
    }
    let holds = all.iter().filter(|proof| proof.holds()).count();
    let has = if all.len() == 1 { "has" } else { "have" };
    let at = page.commit.as_ref().map(|commit| {
        let commit = commit.short();
        format!(" at {commit}")
    });
    let at = at.unwrap_or_default();
    format!("{holds} of {} {has} a proof{at}", all.len())
}

fn draw_rows(doc: &mut Doc, work: WorkId, page: &ProofPage) {
    let warning = doc.theme.warning();
    for text in &page.unread {
        doc.wrapped(
            Span::styled(format!("{} ", signs::LOOK), warning),
            text,
            warning,
        );
    }
    let Some(criteria) = &page.criteria else {
        return;
    };
    if criteria.is_empty() {
        doc.prose_note("The story has no acceptance criteria, so there is nothing to prove.");
    }
    let theme = doc.theme;
    let rows: Vec<_> = criteria
        .iter()
        .map(|proof| (proof, clean(&proof.text), in_short(proof)))
        .collect();
    let widest = |all: &mut dyn Iterator<Item = usize>| all.max().unwrap_or(0);
    let behind = widest(&mut rows.iter().map(|(_, _, short)| width(short)));
    let behind = behind.min(doc.width / 3);
    let room = doc.width.saturating_sub(MARK + GAP.len() + behind);
    let texts = widest(&mut rows.iter().map(|(_, text, _)| width(text))).min(room);
    for (proof, text, short) in rows {
        let [row, details] = parts(work, &proof.criterion);
        doc.part(row);
        let style = if proof.holds() && !proof.needs_look() {
            theme.dim()
        } else {
            theme.word(sign(proof).1)
        };
        doc.line(vec![
            mark(proof, theme),
            Span::raw(pad(&fit(&text, texts), texts)),
            Span::raw(GAP),
            Span::styled(fit(&short, behind), style),
        ]);
        if proof.opens.is_none() {
            doc.link(vec![(MARK..MARK + texts, Link::Part(details))]);
        }
    }
}

/// What shows it, or why nothing does, in a few words. The rest is below.
fn in_short(proof: &SeenProof) -> String {
    let target = match &proof.target {
        Some(Target::Test { name, .. }) => format!("test \"{}\"", clean(name)),
        Some(Target::Change { .. }) => "the change".into(),
        Some(Target::Check { name }) => format!("check \"{}\"", clean(name)),
        None => "a test".into(),
    };
    let text = match &proof.state {
        ProofState::Holds { .. } if proof.is_disputed() => "disputed",
        ProofState::Holds { .. } if proof.needs_look() => "needs a look",
        ProofState::Holds { .. } => return target,
        ProofState::Old => "for an older commit",
        ProofState::Missing(Why::NotMet) => "not met",
        ProofState::Missing(Why::Failed) => "failed",
        ProofState::Missing(_) => "not proven",
    };
    text.into()
}

/// Never only a color.
fn sign(proof: &SeenProof) -> (&'static str, Tone) {
    match &proof.state {
        ProofState::Missing(Why::NotMet | Why::Failed) => (signs::FAILED, Tone::Bad),
        ProofState::Missing(_) | ProofState::Old => (signs::UNSURE, Tone::Quiet),
        ProofState::Holds { .. } if proof.needs_look() => (signs::LOOK, Tone::Ask),
        ProofState::Holds { .. } => (signs::DONE, Tone::Good),
    }
}

pub fn mark(proof: &SeenProof, theme: Theme) -> Span<'static> {
    let (sign, tone) = sign(proof);
    Span::styled(format!("{sign} "), theme.sign(tone))
}

fn draw_proof(doc: &mut Doc, proof: &SeenProof) {
    let lead = mark(proof, doc.theme);
    doc.wrapped(lead, &proof.text, Style::new());
    let said = |doc: &mut Doc, text: &str, style| doc.wrapped(Span::raw(INDENT), text, style);
    let style = if proof.holds() {
        Style::new()
    } else {
        doc.theme.word(sign(proof).1)
    };
    said(doc, &state(proof), style);
    if let Some(doubt) = &proof.doubt {
        said(doc, doubt, Style::new());
    }
    if let Some(words) = &proof.words {
        doc.quoted(INDENT.len(), words);
    }
    if let Some(check) = &proof.check {
        draw_check(doc, check);
    }
    // Whoever still has to do something about one sees it first.
    let mut disputes: Vec<&SeenDispute> = proof.disputes.iter().collect();
    disputes.sort_by_key(|dispute| Reverse(!dispute.is_settled));
    for dispute in disputes {
        let (title, style) = if dispute.is_settled {
            ("Was disputed:", Style::new())
        } else {
            ("Disputed:", doc.theme.warning())
        };
        said(doc, title, style);
        doc.quoted(INDENT.len(), &dispute.words);
        said(doc, &dispute.how, Style::new());
        if let Some(reason) = &dispute.reason {
            doc.quoted(INDENT.len(), reason);
        }
    }
    if proof.opens.is_none() {
        said(doc, NOTHING_TO_OPEN, doc.theme.dim());
    }
}

/// What was planned before the build, and how the proof differs from that.
fn draw_check(doc: &mut Doc, check: &SeenCheck) {
    let said = |doc: &mut Doc, text: &str, style| doc.wrapped(Span::raw(INDENT), text, style);
    let (way, by, fit) = match check {
        SeenCheck::Missing => {
            let text = "This criterion has no agreed check.";
            return said(doc, text, Style::new());
        }
        SeenCheck::Open => {
            let text = "The check for this criterion isn't agreed yet.";
            return said(doc, text, Style::new());
        }
        SeenCheck::Without => {
            let text = "You went on without a check for this criterion.";
            return said(doc, text, Style::new());
        }
        SeenCheck::Planned { way, by, fit } => (way, *by, *fit),
    };
    let agreed = if by.is_agreed() { "agreed" } else { "planned" };
    let warning = doc.theme.warning();
    let other = |what| format!("Not as {agreed}: the reviewing agent names another {what}.");
    match (way, fit) {
        (SeenWay::Look { .. }, _) => said(doc, LOOK_YOURSELF, warning),
        (_, Some(Fit::OtherKind)) => said(doc, &other("kind of proof"), warning),
        (_, Some(Fit::OtherRun)) => said(doc, &other("run"), warning),
        (_, Some(Fit::NotCompared)) => said(doc, NOT_COMPARED, warning),
        (_, Some(Fit::OtherFile)) => {
            let text = format!("The test is in another file than {agreed}.");
            said(doc, &text, Style::new());
        }
        (_, Some(Fit::Fits) | None) => {}
    }
    let who = match by {
        CheckBy::Agents => "This was agreed before the build.",
        CheckBy::User => "You chose this check.",
        CheckBy::AfterAnswer => {
            "An agent named this check after your answer. No other agent read it before the build."
        }
        CheckBy::AfterObjection => {
            "An agent named this check after an objection. No other agent read it before the build."
        }
    };
    let (what, words) = match way {
        SeenWay::Test { shows, .. } => ("A test has to show this:", shows),
        SeenWay::Run { name } => ("This run has to pass:", name),
        SeenWay::Look { at } => ("Look at this in the app:", at),
    };
    said(doc, &format!("{who} {what}"), Style::new());
    doc.quoted(INDENT.len(), words);
    // An agent wrote it, and it can be long and go on in words.
    if let SeenWay::Test {
        path: Some(path), ..
    } = way
    {
        said(doc, "In this file:", Style::new());
        doc.quoted(INDENT.len(), path);
    }
}

/// What shows it, or why nothing does.
fn state(proof: &SeenProof) -> String {
    let target = proof.target.as_ref();
    let what = target.map(|target| name(target, None));
    let what = what.as_deref();
    let why = match &proof.state {
        ProofState::Holds { where_seen } => {
            return match (where_seen, target) {
                (Seen::Test { line, by }, Some(target)) => {
                    let place = match by {
                        RunBy::Us => "on this computer".into(),
                        RunBy::Ci(job) => format!("in the CI job \"{}\"", clean(&job.check)),
                    };
                    format!("{} passed {place}.", capital(&name(target, Some(*line))))
                }
                (Seen::Change, _) => format!("The pull request changes {}.", what.unwrap_or("it")),
                (Seen::Check(job), _) => format!("The check \"{}\" passed.", clean(&job.check)),
                (Seen::Test { .. }, None) => "A test passed.".into(),
            };
        }
        ProofState::Old => {
            let what = what.map(|what| format!(" It names {what}."));
            let what = what.unwrap_or_default();
            return format!("The review of this criterion was for an older commit.{what}");
        }
        ProofState::Missing(why) => *why,
    };
    let names = what.map(|what| format!(", and names {what}"));
    let names = names.unwrap_or_default();
    let what = what.unwrap_or("its proof");
    let is_change = matches!(target, Some(Target::Change { .. }));
    match why {
        Why::NotReviewed => {
            "No review has looked at this text yet. It is new, or somebody has changed it.".into()
        }
        Why::NotMet => format!("The reviewing agent says that it isn't met{names}."),
        Why::Unsure => {
            format!("The reviewing agent can't tell whether it is met{names}.")
        }
        Why::NoTarget => {
            "The reviewing agent says that it is met, but names nothing that shows it.".into()
        }
        Why::NotThere if is_change => format!("The pull request doesn't change {what}."),
        // It can have a name that nobody could match.
        Why::NotThere if matches!(target, Some(Target::Test { .. })) => {
            format!("cruisectl can't find {what} at this commit.")
        }
        Why::NotThere => format!("The commit doesn't have {what}."),
        Why::Skipped => format!("{} was skipped.", capital(what)),
        Why::Failed => format!("{} failed.", capital(what)),
        Why::NotSeen => format!("Nobody has seen {what} pass on this commit."),
        Why::SeveralTests => {
            format!("Several tests can be {what}, so nobody can tell which one passed.")
        }
        Why::NotRead if is_change => {
            format!("cruisectl can't tell whether the pull request changes {what}.")
        }
        Why::NotRead if target.is_none() => "cruisectl can't tell whether it has a proof.".into(),
        Why::NotRead => format!("cruisectl can't tell whether {what} passed."),
    }
}

/// The names are from an agent, so they stand between quotes.
fn name(target: &Target, line: Option<u32>) -> String {
    match target {
        Target::Test { path, name } => {
            let line = line.map_or_else(String::new, |line| format!(":{line}"));
            format!("the test \"{}\" in {}{line}", clean(name), clean(path))
        }
        Target::Change { path, line } => format!("line {line} of {}", clean(path)),
        Target::Check { name } => format!("the check \"{}\"", clean(name)),
    }
}

impl Detail {
    /// What is here about them is from before.
    pub(in crate::ui) fn read_proofs_again(&mut self, work: WorkId) {
        self.looks.read_again(&domain::Subject::Proofs(work));
    }

    /// The criterion under the cursor, with what is known about its proof.
    pub(super) fn criterion_at_cursor(&self, s: &Snapshot) -> Option<Proven> {
        if self.tab != Tab::Overview {
            return None;
        }
        let row = self.row(s)?;
        let works = works(&Subject::find(&self.item, s)?);
        works.into_iter().find_map(|work| {
            let mut proofs = self.looks.proofs(work.id)?.criteria.iter().flatten();
            let proof =
                proofs.find(|proof| parts(work.id, &proof.criterion).contains(&row.part))?;
            Some(Proven {
                work: work.id,
                proof: proof.clone(),
            })
        })
    }

    /// Whether the user can say how the criterion under the cursor gets checked. `None` if
    /// there is no criterion.
    pub(in crate::ui) fn may_set_check(&self, s: &Snapshot) -> Option<bool> {
        let proven = self.criterion_at_cursor(s)?;
        Some(check::work_of(&proven, s).is_some())
    }

    /// Whether the user can go to a criterion here, to say how it gets checked.
    pub(in crate::ui) fn has_checks_to_set(&self, s: &Snapshot) -> bool {
        let subject = Subject::find(&self.item, s).filter(|_| self.tab == Tab::Overview);
        let works = subject.as_ref().map(works).unwrap_or_default();
        works.into_iter().any(|work| {
            let page = self.looks.proofs(work.id);
            let criteria = page.and_then(|page| page.criteria.as_ref());
            !work.phase.is_over() && criteria.is_some_and(|all| !all.is_empty())
        })
    }
}
