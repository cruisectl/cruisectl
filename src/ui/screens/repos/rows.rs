//! The rows for repos and for the points of one, and the words for how they stand.

use jiff::Timestamp;
use ratatui::text::Span;

use crate::domain::Subject;
use crate::domain::repo_check::{RepoNeed, RepoPage, RepoPoint, RepoPointState, RepoRuns};
use crate::domain::work::TestsEnd;
use crate::ui::hits::Spot;
use crate::ui::screens::list::Entry;
use crate::ui::screens::looks::Looks;
use crate::ui::screens::words::{LOADING, age, count};
use crate::ui::signs::{AT_WORK, DONE, FAILED, LOOK, UNSURE, WAITS};
use crate::ui::text::clean;
use crate::ui::theme::{Theme, Tone};

/// How something stands: a sign, words and what they mean for the user.
#[derive(Clone)]
pub struct Standing {
    pub sign: &'static str,
    pub words: String,
    pub tone: Tone,
}

impl Standing {
    pub fn new(sign: &'static str, words: impl Into<String>, tone: Tone) -> Self {
        let words = words.into();
        Self { sign, words, tone }
    }
}

/// A repo in the list.
pub struct Row {
    name: String,
    all: Standing,
    tests: Option<(Standing, Option<Timestamp>)>,
}

impl Row {
    /// Only to find it again.
    pub fn named(name: &str) -> Self {
        Self {
            name: name.into(),
            all: Standing::new("", "", Tone::Quiet),
            tests: None,
        }
    }

    pub fn of(name: &str, looks: &Looks) -> Self {
        let at = Subject::Repo(name.into());
        let (all, tests) = match (looks.repo(name), looks.problem(&at)) {
            (Some(page), None) => (summary(page), Some(tests_of(page))),
            // An old page doesn't say how it is now.
            (_, Some(why)) => (Standing::new(UNSURE, "Not checked", Tone::Ask), {
                Some((Standing::new("", why, Tone::Quiet), None))
            }),
            (None, None) => (Standing::new(WAITS, LOADING, Tone::Quiet), None),
        };
        Self {
            name: name.into(),
            all,
            tests,
        }
    }

    pub fn cells(&self, now: Timestamp, theme: Theme) -> Vec<Span<'static>> {
        let tests = self.tests.as_ref();
        let run = tests.map_or(Span::default(), |(run, _)| {
            Span::styled(run.words.clone(), theme.word(run.tone))
        });
        let since = tests.and_then(|(_, since)| *since);
        let since = since.map_or(String::new(), |since| age(now, since));
        vec![
            Span::styled(self.all.sign, theme.sign(self.all.tone)),
            Span::raw(clean(&self.name)),
            Span::styled(self.all.words.clone(), theme.word(self.all.tone)),
            run,
            Span::styled(since, theme.dim()),
        ]
    }
}

impl Entry for Row {
    type Id = String;

    fn id(&self) -> String {
        self.name.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Repo(self.name.clone())
    }

    fn texts(&self) -> Vec<&str> {
        vec![&self.name]
    }
}

/// For whoever starts an agent there. `None` without a gap, which doesn't mean that all is fine.
pub fn gaps(page: &RepoPage) -> Option<String> {
    let has_gap = page.points.iter().any(|x| x.state == RepoPointState::Gap);
    has_gap.then(|| format!("{}. :repos says what to do.", summary(page).words))
}

/// What nobody could read is never left out: it can hide another gap.
fn summary(page: &RepoPage) -> Standing {
    let number = |is_it: fn(&RepoPointState) -> bool| {
        let states = page.points.iter().map(|point| &point.state);
        states.filter(|state| is_it(state)).count()
    };
    let gaps = number(|state| *state == RepoPointState::Gap);
    let unread = number(|state| matches!(state, RepoPointState::NotRead(_)));
    let hints = number(|state| *state == RepoPointState::Hint);
    let is_untried = number(|state| *state == RepoPointState::NotRun) > 0;
    let mut parts = Vec::new();
    if gaps > 0 {
        parts.push(count(gaps, "gap", "gaps"));
    }
    if unread > 0 {
        parts.push(format!("{unread} not read"));
    }
    let words = parts.join(", ");
    match () {
        () if gaps > 0 => Standing::new(LOOK, words, Tone::Ask),
        () if unread > 0 => Standing::new(UNSURE, words, Tone::Quiet),
        () if is_untried => Standing::new(WAITS, "Not tested", Tone::Quiet),
        () if hints > 0 => {
            let words = format!("Ready, {}", count(hints, "hint", "hints"));
            Standing::new(DONE, words, Tone::Good)
        }
        () => Standing::new(DONE, "Ready", Tone::Good),
    }
}

/// How the tests stand on the main branch, and since when.
fn tests_of(page: &RepoPage) -> (Standing, Option<Timestamp>) {
    let RepoRuns { now, last, problem } = &page.runs;
    let now = now.as_ref();
    if let Some(now) = now.filter(|now| now.repo.eq_ignore_ascii_case(&page.repo)) {
        return (
            Standing::new(AT_WORK, "Tests run", Tone::Busy),
            Some(now.since),
        );
    }
    let Some(last) = last else {
        let words = match problem {
            Some(_) => "No result",
            None => "Never tested",
        };
        return (Standing::new(WAITS, words, Tone::Quiet), None);
    };
    let words = match (&last.setup, &last.tests) {
        (_, Some(tests)) => ended(
            tests.seen.how,
            ["Tests passed", "Tests failed", "Tests ended early"],
        ),
        (Some(setup), None) => ended(
            setup.seen.how,
            ["Tests didn't run", "Setup failed", "Setup ended early"],
        ),
        (None, None) => Standing::new(UNSURE, "Tests didn't run", Tone::Quiet),
    };
    (words, Some(last.at))
}

fn ended(how: TestsEnd, [passed, failed, early]: [&str; 3]) -> Standing {
    match how {
        TestsEnd::Passed => Standing::new(DONE, passed, Tone::Good),
        TestsEnd::Code(_) | TestsEnd::TimeUp | TestsEnd::NotRun => {
            Standing::new(FAILED, failed, Tone::Bad)
        }
        TestsEnd::Signal => Standing::new(UNSURE, early, Tone::Quiet),
    }
}

/// One of the things that a repo should have.
pub struct PointRow {
    what: RepoNeed,
    state: Standing,
}

pub fn points(page: &RepoPage) -> Vec<PointRow> {
    let row = |point: &RepoPoint| PointRow {
        what: point.what,
        state: state_of(point, page),
    };
    page.points.iter().map(row).collect()
}

impl PointRow {
    pub fn cells(&self, theme: Theme) -> Vec<Span<'static>> {
        vec![
            Span::styled(self.state.sign, theme.sign(self.state.tone)),
            Span::raw(name_of(self.what)),
            Span::styled(self.state.words.clone(), theme.word(self.state.tone)),
        ]
    }
}

impl Entry for PointRow {
    type Id = RepoNeed;

    fn id(&self) -> RepoNeed {
        self.what
    }

    fn spot(&self) -> Spot {
        Spot::RepoPoint(self.what)
    }

    fn texts(&self) -> Vec<&str> {
        vec![name_of(self.what), &self.state.words]
    }
}

pub fn name_of(what: RepoNeed) -> &'static str {
    match what {
        RepoNeed::Sandbox => "Sandbox",
        RepoNeed::Guide => "Guide for agents",
        RepoNeed::Setup => "Setup command",
        RepoNeed::Tests => "Test command",
        RepoNeed::MainRun => "Tests on the main branch",
        RepoNeed::RequiredChecks => "Required checks",
        RepoNeed::Protection => "Protected main branch",
    }
}

fn state_of(point: &RepoPoint, page: &RepoPage) -> Standing {
    if point.what == RepoNeed::MainRun {
        let (tests, _) = tests_of(page);
        if tests.sign == AT_WORK {
            return tests;
        }
    }
    match &point.state {
        RepoPointState::Fine => Standing::new(DONE, "Fine", Tone::Good),
        RepoPointState::Gap => Standing::new(LOOK, "Gap", Tone::Ask),
        RepoPointState::Hint => Standing::new(WAITS, "Hint", Tone::Quiet),
        RepoPointState::NotRead(_) => Standing::new(UNSURE, "Not read", Tone::Quiet),
        RepoPointState::NotRun => Standing::new(WAITS, "Never tested", Tone::Quiet),
    }
}
