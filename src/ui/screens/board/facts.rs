//! What matters about the pull requests and agents of a card.

use std::collections::HashMap;

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::Span;

use crate::domain::{
    Cleanliness, Flaw, ItemRef, Person, Pr, Review, RunIndex, Session, SessionState, Snapshot,
    Story, StoryKey, UnsavedStage, Verdict, WorkItem, WorkList, is_done,
};
use crate::ui::screens::View;
use crate::ui::screens::words::{age, session_mark, work_mark};
use crate::ui::signs;
use crate::ui::text::clean;
use crate::ui::theme::{Theme, Tone};
use crate::ui::unsaved::{behind, edit_mark, is_unsaved};

const CHECKS_FAILED: &str = "checks failed";
const PUTTING_BACK: &str = "being put back";

/// A short text on a card.
#[derive(Clone)]
pub(super) struct Fact {
    pub text: String,
    /// What says enough where the whole text would need several lines.
    pub narrow: Option<String>,
    pub style: Style,
    /// Such a fact is always shown.
    pub needs_attention: bool,
}

pub(super) struct Facts<'a> {
    /// The open pull requests of each story.
    prs: HashMap<&'a StoryKey, Vec<&'a Pr>>,
    snapshot: &'a Snapshot,
    work: &'a WorkList,
    runs: RunIndex<'a>,
    now: Timestamp,
    /// Whoever waits since before this has waited too long.
    too_long_ago: Timestamp,
}

impl<'a> Facts<'a> {
    pub fn new(view: &View<'a>) -> Self {
        let snapshot = view.snapshot;
        let mut prs: HashMap<_, Vec<_>> = HashMap::new();
        for pr in snapshot.prs.iter().filter(|pr| pr.is_open()) {
            if let Some(key) = &pr.story {
                prs.entry(key).or_default().push(pr);
            }
        }
        Self {
            prs,
            snapshot,
            work: view.work,
            now: view.now,
            too_long_ago: view.too_long_ago(),
            runs: RunIndex::new(snapshot),
        }
    }

    /// The numbers of the open pull requests, such as `#88`.
    pub fn numbers(&self, story: &Story) -> Option<String> {
        let numbers: Vec<String> = self
            .open_prs(&story.key)
            .map(|pr| format!("#{}", pr.id.number))
            .collect();
        Some(numbers.join(" ")).filter(|text| !text.is_empty())
    }

    pub fn is_me(&self, person: &Person) -> bool {
        self.snapshot.is_me(person)
    }

    /// Whose turn it is, and else how the work stands.
    pub fn sign(&self, story: &Story, theme: Theme) -> Span<'static> {
        let (sign, tone) = self.turn(story, theme);
        Span::styled(format!("{sign} "), theme.sign(tone))
    }

    fn turn(&self, story: &Story, theme: Theme) -> (&'static str, Tone) {
        let key = &story.key;
        if let Some(unsaved) = behind(key, self.snapshot) {
            return match unsaved.stage {
                UnsavedStage::AiWrites(_) => (signs::AT_WORK, Tone::Busy),
                UnsavedStage::Writing | UnsavedStage::Saving | UnsavedStage::Created(_) => {
                    (signs::WAITS, Tone::Quiet)
                }
                UnsavedStage::AiStopped(_)
                | UnsavedStage::Unclear
                | UnsavedStage::NotFound
                | UnsavedStage::Refused(_) => (signs::LOOK, Tone::Ask),
            };
        }
        let has = |items: &[WorkItem]| items.iter().any(|item| self.is_about(key, &item.item));
        let session = self.newest_session(key);
        let of_session = session.map(|x| session_mark(&x.state, theme).symbol);
        let works = self.snapshot.works.iter().flatten();
        let of_works = works
            .filter(|work| work.story == *key && self.snapshot.is_same_site(work.account.as_ref()));
        let mut agents = of_works
            .map(|work| work_mark(work, theme).symbol)
            .chain(of_session);
        let answer = self.answer(key);
        let is_broken =
            self.checks_failed(key) || matches!(answer, Some(Cleanliness::NotClean { .. }));
        if has(&self.work.needs_you) {
            let said: Vec<_> = agents.collect();
            return if said.contains(&signs::ASKS) {
                (signs::ASKS, Tone::Ask)
            } else if is_broken || said.contains(&signs::FAILED) {
                (signs::FAILED, Tone::Bad)
            } else {
                (signs::LOOK, Tone::Ask)
            };
        }
        if edit_mark(story, self.snapshot).is_some() {
            (signs::LOOK, Tone::Ask)
        } else if has(&self.work.agents_working) || agents.any(|sign| sign == signs::AT_WORK) {
            (signs::AT_WORK, Tone::Busy)
        } else if is_broken {
            (signs::FAILED, Tone::Bad)
        } else if is_done(self.snapshot, story) {
            (signs::DONE, Tone::Good)
        } else if matches!(answer, Some(Cleanliness::Unknown(_))) && self.waiting_for(key).is_none()
        {
            (signs::UNSURE, Tone::Quiet)
        } else {
            (signs::WAITS, Tone::Quiet)
        }
    }

    /// The status, then the most important first.
    pub fn about(&self, story: &Story, theme: Theme) -> Vec<Fact> {
        let key = &story.key;
        let fact = |text: String, style, needs_attention| Fact {
            text: clean(&text),
            narrow: None,
            style,
            needs_attention,
        };
        let reasons = self.reasons(key);
        // With a reason to act, it is not the others who are waited for.
        let waiting = self.waiting_for(key).filter(|_| reasons.is_empty());
        let answer = self.answer(key).map(|clean| (clean.short(), clean));
        let is_said = |text: &str| {
            let answer = answer.as_ref().map(|(answer, _)| answer.as_str());
            answer.is_some_and(|answer| answer.ends_with(&format!(": {text}")))
        };
        let late = self
            .waits_since(key)
            .filter(|since| *since < self.too_long_ago);
        let late = late.map(|since| format!("waits too long: {}", age(self.now, since)));
        let failed = self.checks_failed(key) && !is_said(CHECKS_FAILED);
        let failed = failed.then(|| CHECKS_FAILED.into());
        let status = self.status(story).map(String::from);
        let status = status.map(|text| fact(text, theme.dim(), true));
        let reasons = reasons.into_iter().filter(|work| !is_said(&work.reason));
        let reasons = reasons.map(|work| Fact {
            narrow: Some(clean(&work.reason)),
            ..fact(
                self.with_age(&work.reason, work.since),
                theme.warning(),
                true,
            )
        });
        let half_undone = self.snapshot.putting_back.contains(key);
        let half_undone = half_undone.then(|| fact(PUTTING_BACK.into(), Style::new(), true));
        let edit = edit_mark(story, self.snapshot);
        let edit = edit.map(|text| fact(text.into(), theme.warning(), true));
        let answer = answer.as_ref().map(|(text, clean)| {
            let style = match clean {
                Cleanliness::Clean(_) => Style::new(),
                Cleanliness::NotClean { .. } => theme.danger(),
                Cleanliness::Unknown(_) => theme.dim(),
            };
            // What is wrong matters more than that something is.
            let narrow = match clean {
                Cleanliness::NotClean { flaws, .. } => flaws.first().map(Flaw::short),
                Cleanliness::Unknown(_) => Some("not proven"),
                Cleanliness::Clean(_) => None,
            };
            Fact {
                narrow: narrow.map(String::from),
                ..fact(text.clone(), style, true)
            }
        });
        let mut about: Vec<Fact> = status
            .into_iter()
            .chain(edit)
            .chain(half_undone)
            .chain(reasons)
            .chain(late.map(|text| fact(text, Style::new(), true)))
            .chain(answer)
            .chain(failed.map(|text| fact(text, theme.danger(), true)))
            .chain(
                self.working_agent(key)
                    .map(|text| fact(text, Style::new(), false)),
            )
            .chain(waiting.map(|text| fact(text, theme.dim(), false)))
            .collect();
        if about.is_empty() {
            let mut next = self.work.todo.iter();
            let next = next.find(|item| self.is_about(key, &item.item));
            let next = next.filter(|item| !item.reason.is_empty());
            about.extend(next.map(|item| fact(item.reason.clone(), theme.dim(), false)));
        }
        about
    }

    /// The name of the status, if the column does not already say it.
    fn status(&self, story: &'a Story) -> Option<&'a str> {
        let column = self.snapshot.column_of(story);
        let column = column.and_then(|index| self.snapshot.columns.get(index));
        let is_clear = column.is_some_and(|column| column.statuses.len() < 2);
        (!is_clear || is_unsaved(&story.key)).then_some(story.status.name.as_str())
    }

    fn open_prs(&self, key: &StoryKey) -> impl Iterator<Item = &'a Pr> {
        self.prs.get(key).into_iter().flatten().copied()
    }

    /// Whether it is the story, one of its open pull requests or one of their runs.
    fn is_about(&self, key: &StoryKey, item: &ItemRef) -> bool {
        match item {
            ItemRef::Story(other) => other == key,
            ItemRef::Pr(id) => self.open_prs(key).any(|pr| pr.id == *id),
            // Its story isn't on the board.
            ItemRef::Work(_) => false,
            ItemRef::Run(id) => self
                .open_prs(key)
                .any(|pr| self.runs.runs_of(pr).any(|run| run.id == *id)),
        }
    }

    /// Why it needs me, in the words of My work and each only once.
    fn reasons(&self, key: &StoryKey) -> Vec<&'a WorkItem> {
        let mut reasons: Vec<&WorkItem> = Vec::new();
        let needs_you = self.work.needs_you.iter();
        for work in needs_you.filter(|work| self.is_about(key, &work.item)) {
            if reasons.iter().all(|other| other.reason != work.reason) {
                reasons.push(work);
            }
        }
        reasons
    }

    /// Such as `your check, 35m`.
    fn with_age(&self, reason: &str, since: Timestamp) -> String {
        match age(self.now, since).as_str() {
            // Also one without a time of its own, which is said to be in the future.
            "now" => reason.into(),
            age => format!("{reason}, {age}"),
        }
    }

    fn newest_session(&self, key: &StoryKey) -> Option<&'a Session> {
        let sessions = self.snapshot.sessions.iter();
        sessions
            .filter(|x| x.story == *key && self.snapshot.is_of_site(x))
            .max_by_key(|session| session.since)
    }

    /// The agent, if the newest session of the story is at work.
    fn working_agent(&self, key: &StoryKey) -> Option<String> {
        let newest = self.newest_session(key)?;
        match &newest.state {
            SessionState::Working => Some(format!("{} works", newest.agent)),
            SessionState::Running { .. } => Some(format!("{} runs", newest.agent)),
            _ if newest.state.is_under_way() => Some(format!("{} waits", newest.agent)),
            _ => None,
        }
    }

    fn waiting_for(&self, key: &StoryKey) -> Option<String> {
        let reviews = self.open_prs(key).flat_map(|pr| &pr.reviewers);
        let mut asked: Vec<&Review> = Vec::new();
        for review in reviews.filter(|review| review.verdict == Verdict::Waiting) {
            if asked
                .iter()
                .all(|other| other.person.id != review.person.id)
            {
                asked.push(review);
            }
        }
        let names: Vec<String> = asked.iter().map(|review| review.name()).collect();
        (!names.is_empty()).then(|| format!("waiting for {}", names.join(", ")))
    }

    /// Since when somebody could have reviewed or answered.
    fn waits_since(&self, key: &StoryKey) -> Option<Timestamp> {
        self.open_prs(key).flat_map(Pr::waits).min()
    }

    /// Whether the story is clean, which is only as good as its worst open pull
    /// request. The most important reason counts among equal ones.
    fn answer(&self, key: &StoryKey) -> Option<&'a Cleanliness> {
        let rank = |clean: &Cleanliness| match clean {
            Cleanliness::NotClean { flaws, gaps } => {
                (0, flaws.first().cloned(), gaps.first().cloned())
            }
            Cleanliness::Unknown(gaps) => (1, None, gaps.first().cloned()),
            Cleanliness::Clean(_) => (2, None, None),
        };
        self.open_prs(key)
            .map(|pr| &pr.clean)
            .min_by_key(|clean| rank(clean))
    }

    fn checks_failed(&self, key: &StoryKey) -> bool {
        self.open_prs(key).any(|pr| self.runs.has_failed_checks(pr))
    }
}
