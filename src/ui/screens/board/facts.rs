//! What matters about the pull requests and agents of a card.

use std::collections::HashMap;

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::Span;

use crate::domain::work::WorkView;
use crate::domain::{
    Cleanliness, Flaw, IN_PROGRESS, ItemRef, Person, Pr, Review, RunIndex, Session, SessionState,
    Snapshot, Story, StoryKey, UnsavedStage, Verdict, WorkItem, WorkList, is_done,
};
use crate::ui::screens::View;
use crate::ui::screens::words::{CLOSED_ISSUE, age, session_mark, work_mark};
use crate::ui::signs;
use crate::ui::text::clean;
use crate::ui::theme::{Theme, Tone};
use crate::ui::unsaved::{behind, edit_mark, edit_needs_you, is_unsaved};

const CHECKS_FAILED: &str = "checks failed";
const PUTTING_BACK: &str = "being put back";

/// A short text on a card.
#[derive(Clone)]
pub(super) struct Fact {
    pub text: String,
    /// What says enough where there is less room, the longest first.
    pub narrow: Vec<String>,
    pub style: Style,
    /// Such a fact is always shown.
    pub needs_attention: bool,
    /// Whether it is a reason why it's the turn of the user.
    pub needs_you: bool,
}

impl Fact {
    /// Whether there was something shorter to say.
    pub fn shorten(&mut self) -> bool {
        if self.narrow.is_empty() {
            return false;
        }
        self.text = self.narrow.remove(0);
        true
    }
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
        let session = self.newest_session(key);
        let of_session = session.map(|x| session_mark(&x.state, theme).symbol);
        let of_works = self.works(key).map(|work| work_mark(work, theme).symbol);
        let agents: Vec<_> = of_works.chain(of_session).collect();
        let answer = self.answer(key);
        let is_broken =
            self.checks_failed(key) || matches!(answer, Some(Cleanliness::NotClean { .. }));
        if !self.reasons(key).is_empty() {
            // What a colleague has to repair would hide that it's the user's turn.
            let is_mine = || self.is_mine(story);
            return if agents.contains(&signs::ASKS) {
                (signs::ASKS, Tone::Ask)
            } else if agents.contains(&signs::FAILED) || (is_broken && is_mine()) {
                (signs::FAILED, Tone::Bad)
            } else {
                (signs::LOOK, Tone::Ask)
            };
        }
        if edit_needs_you(story, self.snapshot) {
            (signs::LOOK, Tone::Ask)
        } else if agents.contains(&signs::AT_WORK) {
            (signs::AT_WORK, Tone::Busy)
        } else if is_broken {
            (signs::FAILED, Tone::Bad)
        } else if agents.contains(&signs::UNSURE) {
            (signs::UNSURE, Tone::Quiet)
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
            narrow: Vec::new(),
            style,
            needs_attention,
            needs_you: false,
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
            .filter(|since| *since < self.too_long_ago)
            // The reason says it already.
            .filter(|since| reasons.iter().all(|work| work.since != *since));
        let late = late.map(|since| format!("late: {}", age(self.now, since)));
        let failed = self.checks_failed(key) && !is_said(CHECKS_FAILED);
        let failed = failed.then(|| CHECKS_FAILED.into());
        let status = self.status(story).map(String::from);
        let status = status.map(|text| fact(text, theme.dim(), true));
        let reasons = reasons.into_iter().filter(|work| !is_said(&work.reason));
        let reasons = reasons.map(|work| Fact {
            // Nothing else says that it has waited too long.
            narrow: if work.since < self.too_long_ago {
                Vec::new()
            } else {
                vec![clean(&work.reason)]
            },
            needs_you: true,
            ..fact(
                self.with_age(&work.reason, work.since),
                theme.warning(),
                true,
            )
        });
        let closed = self.snapshot.hides_closed(story);
        let closed = closed.then(|| fact(CLOSED_ISSUE.into(), Style::new(), true));
        let half_undone = self.snapshot.putting_back.contains(key);
        let half_undone = half_undone.then(|| fact(PUTTING_BACK.into(), Style::new(), true));
        let edit = edit_mark(story, self.snapshot);
        let tone = if edit_needs_you(story, self.snapshot) {
            Tone::Ask
        } else {
            Tone::Quiet
        };
        let edit = edit.map(|text| fact(text.into(), theme.word(tone), true));
        let answer = answer.as_ref().map(|(text, clean)| {
            let style = match clean {
                Cleanliness::Clean(_) => Style::new(),
                Cleanliness::NotClean { .. } => theme.danger(),
                Cleanliness::Unknown(_) => theme.dim(),
            };
            // What is wrong matters more than that something is.
            let narrow = match clean {
                Cleanliness::NotClean { flaws, .. } => {
                    let flaw = flaws.first().map(Flaw::short);
                    flaw.map(String::from).into_iter().collect()
                }
                Cleanliness::Unknown(_) => vec![clean.shorter(), "not proven".into()],
                Cleanliness::Clean(_) => Vec::new(),
            };
            Fact {
                narrow,
                ..fact(text.clone(), style, true)
            }
        });
        let mut about: Vec<Fact> = status
            .into_iter()
            .chain(closed)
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
            .chain(self.work_under_way(key, theme).map(|(text, word)| Fact {
                narrow: vec![word.into()],
                ..fact(text, Style::new(), false)
            }))
            .chain(waiting.map(|text| fact(text, theme.dim(), false)))
            .collect();
        if about.is_empty() {
            let mut next = self.work.todo.iter();
            let next = next.find(|item| self.is_about(key, &item.item));
            // For most cards the column says that they are in progress.
            let next = next.filter(|item| !["", IN_PROGRESS].contains(&item.reason.as_str()));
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

    /// Such as `your check, 35m`. Nothing can follow a whole sentence.
    fn with_age(&self, reason: &str, since: Timestamp) -> String {
        match age(self.now, since).as_str() {
            _ if reason.ends_with('.') => reason.into(),
            // Also one without a time of its own, which is said to be in the future.
            "now" => reason.into(),
            age => format!("{reason}, {age}"),
        }
    }

    /// Whether the user can repair what failed: the story or a pull request is theirs.
    fn is_mine(&self, story: &Story) -> bool {
        let mut authors = self.open_prs(&story.key).map(|pr| &pr.author);
        story.assignee.as_ref().is_some_and(|x| self.is_me(x)) || authors.any(|x| self.is_me(x))
    }

    /// What agents do for the story by themselves.
    fn works(&self, key: &StoryKey) -> impl Iterator<Item = &'a WorkView> {
        let works = self.snapshot.works.iter().flatten();
        works.filter(|work| work.story == *key && self.snapshot.is_same_site(work.account.as_ref()))
    }

    /// What an agent does by itself or waits for, in the words of My work, and in one word.
    fn work_under_way(&self, key: &StoryKey, theme: Theme) -> Option<(String, &'static str)> {
        // Of a change that was split, the rest only waits for the part that an agent has.
        let is_open = |work: &&WorkView| !work.phase.is_over();
        let has_open_part = |work: &WorkView| {
            let mut others = self.works(key).filter(is_open);
            others.any(|other| work.waits_for(other))
        };
        let mut open = self.works(key).filter(is_open);
        let work = open.find(|work| !has_open_part(work))?;
        let groups = [&self.work.agents_working, &self.work.waiting];
        let mut items = groups.into_iter().flatten();
        let item = items.find(|item| self.is_about(key, &item.item) && item.since == work.since)?;
        Some((item.reason.clone(), work_mark(work, theme).word))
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
            SessionState::Running { quiet_since: None } => Some(format!("{} runs", newest.agent)),
            SessionState::Running { .. } => Some(format!("{} is quiet", newest.agent)),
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
