//! The list of all that holds up a story or a pull request, below the content.

use std::cell::Cell;
use std::collections::BTreeSet;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::dialogs::Dialog;
use super::hints::{Hint, place};
use super::shown::Shown;
use super::{App, Effect, Engine};
use crate::domain::stuck::{
    StuckBy, StuckDoubt, StuckPlace, StuckReason, StuckTurn, StuckUnread, WhyStuck,
};
use crate::domain::{ItemRef, PrId, Snapshot, StoryKey};
use crate::ports::no_connection;
use crate::ui::below;
use crate::ui::forms::start::list::scrolled;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::screens::detail::{home, pr_of_run};
use crate::ui::screens::story_of_session;
use crate::ui::screens::words::{
    AGENTS, GITHUB, age, misses, repo_name, run_mark, stuck_agent_mark,
};
use crate::ui::signs::{AT_WORK, CURSOR, LOOK, UNSURE, WAITS};
use crate::ui::text::{clean, fit, pad, width, wrap};
use crate::ui::theme::{Theme, Tone};
use crate::ui::unsaved::is_unsaved;

const NOTHING: &str = "Nothing holds it up.";
const UNCLEAR: &str = "but the check found the story unclear.";
const TOO_BIG: &str = "but the check found the story too big.";
const GONE_ISSUE: &str = "The issue isn't on this board. Look at it on GitHub.";
const NOT_ALL_READ: &str = "No reason found, but not everything could be read.";
/// The cursor and the sign, each with a gap behind.
const BEFORE: usize = 4;
const GAP: usize = 2;

/// What the question can be about.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum WhyItem {
    Story(StoryKey),
    Pr(PrId),
}

/// Why there is no list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum NoWhy {
    NoData,
    NoItem,
    Several,
    OtherSite,
}

impl NoWhy {
    fn sentence(self) -> &'static str {
        match self {
            Self::NoData => "The data isn't here yet.",
            Self::NoItem => "Go to a story or a pull request first.",
            Self::Several => "This works for one story at a time.",
            Self::OtherSite => "This agent works at another Jira site. Look at its story there.",
        }
    }
}

impl WhyItem {
    /// In at most so many columns, if it has to be cut at all.
    fn name(&self, most: usize) -> String {
        match self {
            Self::Story(key) => clean(&key.0),
            Self::Pr(id) => numbered(&clean(&id.repo), id.number, most),
        }
    }

    fn is_issue(&self) -> bool {
        matches!(self, Self::Story(key) if key.issue().is_some())
    }

    fn item(&self) -> ItemRef {
        match self {
            Self::Story(key) => ItemRef::Story(key.clone()),
            Self::Pr(id) => ItemRef::Pr(id.clone()),
        }
    }
}

#[derive(Debug)]
pub(super) struct WhyBox {
    item: WhyItem,
    why: WhyStuck,
    /// What stands before the number of each pull request.
    repos: Vec<(PrId, String)>,
    /// Among the reasons and what is unread behind them.
    cursor: usize,
    /// The first visible row of the last frame.
    top: Cell<usize>,
    shown: Shown,
}

/// What a key did to it.
pub(super) enum WhyStep {
    Nothing,
    Closed,
    /// The user wants to see the cause.
    Opens(WhyItem, Box<StuckReason>),
}

enum Row<'a> {
    Reason(&'a StuckReason),
    Unread(&'a StuckUnread),
}

impl Row<'_> {
    /// What it is about. By the time of a click or of new data its place and its state can
    /// be other ones.
    fn topic(&self) -> String {
        match self {
            Self::Reason(reason) => reason.topic(),
            Self::Unread(StuckUnread::Paused(pause)) => format!("pause {:?}", pause.service),
            Self::Unread(unread) => format!("{unread:?}"),
        }
    }

    /// Two checks can have the same name, but each has its own run.
    fn id(&self) -> String {
        match self {
            Self::Reason(reason) => format!("{} {:?}", reason.topic(), reason.opens),
            Self::Unread(_) => self.topic(),
        }
    }

    fn sign(&self, theme: Theme) -> Span<'static> {
        let Self::Reason(reason) = self else {
            return Span::styled(UNSURE, theme.sign(Tone::Quiet));
        };
        let (sign, tone) = match (&reason.why, &reason.turn) {
            (
                StuckBy::Check {
                    state: Some(state), ..
                },
                _,
            ) => {
                let mark = run_mark(*state, theme);
                return Span::styled(mark.symbol, mark.style);
            }
            (StuckBy::Agent { stands, .. }, _) => {
                let mark = stuck_agent_mark(stands, theme);
                return Span::styled(mark.symbol, mark.style);
            }
            (_, StuckTurn::You) => (LOOK, Tone::Ask),
            (_, StuckTurn::Agent(_)) => (AT_WORK, Tone::Busy),
            (_, StuckTurn::Person(_) | StuckTurn::Somebody | StuckTurn::Nobody) => {
                (WAITS, Tone::Quiet)
            }
        };
        Span::styled(sign, theme.sign(tone))
    }

    fn pr(&self) -> Option<&PrId> {
        match self {
            Self::Reason(reason) => reason.pr.as_ref(),
            Self::Unread(StuckUnread::OfPr(pr, _)) => Some(pr),
            Self::Unread(_) => None,
        }
    }

    fn since(&self, now: Timestamp) -> String {
        match self {
            Self::Reason(reason) => reason.since.map(|since| age(now, since)),
            Self::Unread(_) => None,
        }
        .unwrap_or_default()
    }
}

/// For the texts in a window of this width, which keeps a column free on both sides.
fn text_columns(width: u16) -> usize {
    usize::from(width).saturating_sub(2 + BEFORE)
}

/// How much of these columns a repo may take from a reason that needs them too.
fn most_beside(columns: usize) -> usize {
    columns / 4
}

/// The repo gives way to other texts, the number never does.
fn numbered(repo: &str, number: u32, most: usize) -> String {
    let number = format!("#{number}");
    let room = most.saturating_sub(width(&number));
    fit(repo, room) + &number
}

/// What stands before the number of the pull requests of these rows: the repo if there are
/// several, and with its owner if two of them have the same name.
fn repos(why: &WhyStuck) -> Vec<(PrId, String)> {
    let rows = rows(why);
    let prs: BTreeSet<&PrId> = rows.iter().filter_map(Row::pr).collect();
    let all: BTreeSet<&str> = prs.iter().map(|pr| &*pr.repo).collect();
    let names: BTreeSet<&str> = all.iter().map(|repo| repo_name(repo)).collect();
    let called = |pr: &&PrId| {
        let repo = match (all.len(), names.len()) {
            (0 | 1, _) => "",
            (all, names) if all == names => repo_name(&pr.repo),
            _ => &pr.repo,
        };
        ((*pr).clone(), clean(repo))
    };
    prs.iter().map(called).collect()
}

fn rows(why: &WhyStuck) -> Vec<Row<'_>> {
    let reasons = why.reasons.iter().map(Row::Reason);
    let unread = why.unread.iter().map(Row::Unread);
    reasons.chain(unread).collect()
}

/// How wide the columns on the right are.
struct Widths {
    number: usize,
    since: usize,
}

impl WhyBox {
    fn new(item: WhyItem, why: WhyStuck) -> Self {
        Self {
            item,
            repos: repos(&why),
            why,
            cursor: 0,
            top: Cell::new(0),
            shown: Shown::default(),
        }
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    fn rows(&self) -> Vec<Row<'_>> {
        rows(&self.why)
    }

    fn number(&self, row: &Row, most: usize) -> String {
        let its = |(id, _): &&(PrId, String)| Some(id) == row.pr();
        let known = self.repos.iter().find(its);
        known.map_or_else(String::new, |(id, repo)| numbered(repo, id.number, most))
    }

    /// The one on the right, unless the title or the text names it already.
    fn number_beside(&self, row: &Row, most: usize) -> String {
        match (row, &self.item) {
            (Row::Reason(_), WhyItem::Story(_)) => self.number(row, most),
            _ => String::new(),
        }
    }

    /// For its line, which has so many columns for it.
    fn short(&self, row: &Row, columns: usize) -> String {
        match row {
            Row::Reason(reason) => reason.headline(),
            Row::Unread(StuckUnread::OfPr(_, gap)) => {
                let gap = format!(": {gap}");
                let left = columns.saturating_sub(width(&gap));
                self.number(row, left.max(most_beside(columns))) + &gap
            }
            Row::Unread(StuckUnread::Story) if self.item.is_issue() => GONE_ISSUE.into(),
            Row::Unread(unread) => unread.to_string(),
        }
    }

    /// For the text below, which has as many lines of so many columns as it needs.
    fn whole(&self, row: &Row, columns: usize) -> String {
        let Row::Reason(reason) = row else {
            return self.short(row, usize::MAX);
        };
        let number = self.number_beside(row, usize::MAX);
        if width(&number) > most_beside(columns) {
            // It can be cut in its line.
            return format!("{number}: {reason}");
        }
        reason.to_string()
    }

    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> WhyStep {
        let last = self.rows().len().saturating_sub(1);
        self.cursor = match event.code {
            KeyCode::Esc => return WhyStep::Closed,
            KeyCode::Enter => return self.open(now),
            KeyCode::Down | KeyCode::Char('j') => (self.cursor + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.cursor.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => 0,
            KeyCode::End | KeyCode::Char('G') => last,
            _ => self.cursor,
        };
        WhyStep::Nothing
    }

    fn open(&self, now: Timestamp) -> WhyStep {
        match self.why.reasons.get(self.cursor) {
            Some(reason) if self.takes_answers(now) => {
                WhyStep::Opens(self.item.clone(), Box::new(reason.clone()))
            }
            _ => WhyStep::Nothing,
        }
    }

    /// Chooses the row with this ID. `false` if it isn't there any more.
    pub fn select(&mut self, id: &str) -> bool {
        self.choose(|row| row.id() == id)
    }

    fn choose(&mut self, is_it: impl Fn(&Row) -> bool) -> bool {
        let at = self.rows().iter().position(is_it);
        self.cursor = at.unwrap_or(self.cursor);
        at.is_some()
    }

    /// Takes the newest answer. What was chosen stays so, wherever it is now.
    fn renew(&mut self, why: WhyStuck) {
        let rows = self.rows();
        let chosen = rows.get(self.cursor).map(|row| (row.id(), row.topic()));
        self.repos = repos(&why);
        self.why = why;
        let Some((id, topic)) = chosen else {
            return;
        };
        if self.select(&id) {
            return;
        }
        if !self.choose(|row| row.topic() == topic) {
            self.cursor = 0;
        }
        // A key on its way was meant for the one before.
        self.shown = Shown::default();
    }

    /// How high it is drawn at this width, whatever is chosen, so that it doesn't jump.
    pub fn height(&self, width: u16) -> u16 {
        let columns = text_columns(width);
        let rows = self.rows();
        let texts = rows
            .iter()
            .map(|row| wrap(&self.whole(row, columns), columns).len());
        let text = texts.max().map_or(0, |highest| highest + 1);
        // The title above, and an empty row and the keys below.
        let height = 1 + self.note_rows() + rows.len() + text + 2;
        u16::try_from(height).unwrap_or(u16::MAX)
    }

    fn note(&self) -> Option<String> {
        let doubt = |but: &str| {
            let is_issue = self.item.is_issue();
            let places = if is_issue {
                "on GitHub"
            } else {
                "in Jira or GitHub"
            };
            Some(format!("No reason {places}, {but}"))
        };
        match (&self.why.reasons[..], &self.why.unread[..], self.why.doubt) {
            ([], [], None) => Some(NOTHING.into()),
            ([], [], Some(StuckDoubt::Unclear)) => doubt(UNCLEAR),
            ([], [], Some(StuckDoubt::TooBig)) => doubt(TOO_BIG),
            ([], _, _) => Some(NOT_ALL_READ.into()),
            _ => None,
        }
    }

    /// With an empty row before what follows.
    fn note_rows(&self) -> usize {
        self.note()
            .map_or(0, |_| 1 + usize::from(!self.why.unread.is_empty()))
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: Theme, now: Timestamp, hits: &Hits) {
        self.shown.note(now);
        let (before, behind) = if self.why.reasons.is_empty() {
            ("What holds up ", "")
        } else {
            ("Why ", " is stuck")
        };
        let most = below::title_columns(area.width).saturating_sub(width(before) + width(behind));
        let title = format!("{before}{}{behind}", self.item.name(most));
        let inside = below::draw(frame, area, &title, theme.here());
        hits.add(area, Target::Pane(Pane::Dialog));
        let rows = self.rows();
        let chosen = rows.get(self.cursor);
        let columns = text_columns(area.width);
        let whole = chosen.map(|row| wrap(&self.whole(row, columns), columns));
        let whole = whole.unwrap_or_default();
        let length = |rows: usize| Constraint::Length(u16::try_from(rows).unwrap_or(u16::MAX));
        let parts = [
            length(self.note_rows()),
            Constraint::Fill(1),
            length(whole.len() + 1),
            length(1),
        ];
        let [above, list, text, keys] = Layout::vertical(parts).areas(inside);
        if let Some(note) = self.note() {
            let indent = " ".repeat(BEFORE);
            frame.render_widget(Line::raw(format!("{indent}{note}")), above);
        }
        // The text stands directly below a short list.
        let listed = u16::try_from(rows.len()).unwrap_or(u16::MAX);
        let up = list.height.saturating_sub(listed);
        let text = Rect {
            y: text.y - up,
            ..text
        };
        self.draw_rows(frame, list, &rows, theme, now, hits);
        for (line, row) in whole.into_iter().zip(text.rows().skip(1)) {
            let indent = " ".repeat(BEFORE);
            frame.render_widget(Line::raw(indent + &line), row);
        }
        let hints = self.hints();
        place(hits, keys, &hints);
        let line: Line = hints.iter().flat_map(|hint| hint.draw(theme)).collect();
        frame.render_widget(line, keys);
    }

    fn draw_rows(
        &self,
        frame: &mut Frame,
        area: Rect,
        rows: &[Row],
        theme: Theme,
        now: Timestamp,
        hits: &Hits,
    ) {
        let widest = |text: &dyn Fn(&Row) -> String| rows.iter().map(|row| width(&text(row))).max();
        let since = widest(&|row| row.since(now)).unwrap_or(0);
        let reason = |row: &Row| match row {
            Row::Reason(reason) => reason.headline(),
            Row::Unread(_) => String::new(),
        };
        let columns = usize::from(area.width).saturating_sub(BEFORE);
        let left = columns.saturating_sub(widest(&reason).unwrap_or(0) + since + 2 * GAP);
        let most = left.max(most_beside(columns));
        let widths = Widths {
            number: widest(&|row| self.number_beside(row, most)).unwrap_or(0),
            since,
        };
        let top = scrolled(&self.top, self.cursor, rows.len(), area.height);
        for ((at, row), area) in rows.iter().enumerate().skip(top).zip(area.rows()) {
            let has_cursor = at == self.cursor;
            frame.render_widget(
                self.line(row, has_cursor, &widths, area.width, theme, now),
                area,
            );
            hits.add(area, Target::Choice(row.id()));
            if has_cursor {
                hits.choose(area);
            }
        }
    }

    fn line(
        &self,
        row: &Row,
        has_cursor: bool,
        widths: &Widths,
        columns: u16,
        theme: Theme,
        now: Timestamp,
    ) -> Line<'static> {
        let right = [
            (self.number_beside(row, widths.number), widths.number),
            (row.since(now), widths.since),
        ];
        let right = right.into_iter().filter(|(_, columns)| *columns > 0);
        let right: String = right
            .map(|(text, columns)| {
                let missing = columns.saturating_sub(width(&text));
                " ".repeat(GAP + missing) + &text
            })
            .collect();
        let room = usize::from(columns).saturating_sub(BEFORE + width(&right));
        let style = if has_cursor {
            theme.selected()
        } else {
            Style::new()
        };
        let mark = if has_cursor {
            Span::styled(CURSOR, theme.here())
        } else {
            Span::raw(" ")
        };
        Line::from(vec![
            mark,
            Span::raw(" "),
            row.sign(theme),
            Span::raw(" "),
            Span::styled(pad(&fit(&self.short(row, room), room), room), style),
            Span::styled(right, theme.dim()),
        ])
    }

    fn hints(&self) -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        let has_more = self.rows().len() > 1;
        let has_cause = self.cursor < self.why.reasons.len();
        let hints = [
            (has_more, key("j", "Down", KeyCode::Char('j'))),
            (has_more, key("k", "Up", KeyCode::Char('k'))),
            (has_cause, key("Enter", "Open it", KeyCode::Enter)),
            (true, key("Esc", "Close", KeyCode::Esc)),
        ];
        let hints = hints.into_iter().filter(|(is_useful, _)| *is_useful);
        hints.map(|(_, hint)| hint).collect()
    }
}

/// For a work, its story, also if that has no page here. Anything else stays.
fn story_of_work(item: ItemRef, s: &Snapshot) -> Result<ItemRef, NoWhy> {
    let ItemRef::Work(id) = item else {
        return Ok(item);
    };
    let mut works = s.works.iter().flatten();
    let work = works.find(|work| work.id == id).ok_or(NoWhy::NoItem)?;
    if s.is_same_site(work.account.as_ref()) {
        Ok(ItemRef::Story(work.story.clone()))
    } else {
        Err(NoWhy::OtherSite)
    }
}

impl App {
    /// What the user has in front of them, or under the cursor of a list. Runs and agents
    /// stand for what they work on.
    pub(super) fn why_item(&self) -> Result<WhyItem, NoWhy> {
        let s = self.snapshot.as_ref().ok_or(NoWhy::NoData)?;
        if self.detail.is_none() && self.subject().is_several() {
            return Err(NoWhy::Several);
        }
        let item = if let Some(id) = self.current_session() {
            let session = self.agent(id).ok_or(NoWhy::NoItem)?;
            story_of_session(session, s).ok_or(NoWhy::OtherSite)?
        } else {
            let place = self.form_place().item.filter(|_| !self.shows_no_item());
            match place.ok_or(NoWhy::NoItem)? {
                ItemRef::Run(id) => ItemRef::Pr(pr_of_run(id, s).ok_or(NoWhy::NoItem)?),
                work @ ItemRef::Work(_) => story_of_work(home(&work, s), s)?,
                item => item,
            }
        };
        match item {
            ItemRef::Story(key) if !is_unsaved(&key) => Ok(WhyItem::Story(key)),
            ItemRef::Pr(id) => Ok(WhyItem::Pr(id)),
            _ => Err(NoWhy::NoItem),
        }
    }

    fn why_stuck(&self, item: &WhyItem) -> Option<WhyStuck> {
        let s = self.snapshot.as_ref()?;
        let mut why = match item {
            WhyItem::Story(key) => WhyStuck::of_story(key, s),
            WhyItem::Pr(id) => WhyStuck::of_pr(id, s),
        };
        self.name_troubles(s, &mut why.unread);
        Some(why)
    }

    /// Says of the problems only what can hide a reason, and what the messages leave out.
    fn name_troubles(&self, s: &Snapshot, unread: &mut Vec<StuckUnread>) {
        // A mistake in the settings keeps nothing from being read, and neither do agents
        // that aren't there.
        let is_harmless =
            |problem: &&String| self.warnings.contains(problem) || misses(problem, AGENTS);
        let problems = s.problems.iter().filter(|problem| !is_harmless(problem));
        let (no_github, others): (Vec<_>, Vec<_>) =
            problems.partition(|problem| misses(problem, GITHUB));
        if others.is_empty() {
            unread.retain(|unread| *unread != StuckUnread::Trouble);
        }
        if let Some(problem) = no_github.first() {
            // To sync again would be of no use.
            unread.retain(|unread| *unread != StuckUnread::PrsOfStory);
            let advice = problem.split_once(&no_connection(GITHUB));
            let advice = advice.map(|(_, advice)| advice).unwrap_or_default();
            unread.insert(0, StuckUnread::NoGitHub(advice.into()));
        }
        if self.engine != Engine::Connected {
            unread.insert(0, StuckUnread::Engine);
        }
    }

    /// Whether the hints should name the list.
    pub(super) fn is_stuck_here(&self) -> bool {
        let why = self.why_item().ok().and_then(|item| self.why_stuck(&item));
        why.is_some_and(|why| !why.reasons.is_empty())
    }

    pub(super) fn open_why(&mut self) {
        let found = self.why_item().and_then(|item| {
            let why = self.why_stuck(&item).ok_or(NoWhy::NoData)?;
            Ok((why, item))
        });
        let (why, item) = match found {
            Ok(found) => found,
            Err(why_not) => return self.messages.inform(why_not.sentence()),
        };
        self.dialogs
            .push_front(Dialog::Why(Box::new(WhyBox::new(item, why))));
    }

    /// Call this after new data. Old reasons would lead to what isn't there any more.
    pub(super) fn follow_why(&mut self) {
        let is_it = |dialog: &Dialog| matches!(dialog, Dialog::Why(_));
        let Some(at) = self.dialogs.iter().position(is_it) else {
            return;
        };
        let item = match &self.dialogs[at] {
            Dialog::Why(open) => open.item.clone(),
            _ => return,
        };
        let new = self.why_stuck(&item);
        if let (Some(Dialog::Why(open)), Some(new)) = (self.dialogs.get_mut(at), new) {
            open.renew(new);
        }
    }

    pub(super) fn on_why_step(&mut self, step: WhyStep) -> Vec<Effect> {
        match step {
            WhyStep::Nothing => Vec::new(),
            WhyStep::Closed => {
                self.dialogs.pop_front();
                Vec::new()
            }
            WhyStep::Opens(item, reason) => {
                self.dialogs.pop_front();
                self.open_cause(&item, &reason)
            }
        }
    }

    fn open_cause(&mut self, item: &WhyItem, reason: &StuckReason) -> Vec<Effect> {
        let Some(s) = &self.snapshot else {
            return Vec::new();
        };
        // Only GitHub knows why. The address of a check can be anything.
        if let (StuckPlace::Web(_), StuckBy::Merge(_)) = (&reason.opens, &reason.why)
            && let Some(pr) = s.prs.iter().find(|pr| Some(&pr.id) == reason.pr.as_ref())
        {
            let (number, page) = (pr.id.number, crate::ui::browser::page_of_pr(pr, false));
            return self.open_pull_request(number, page);
        }
        let has_page = match item {
            WhyItem::Story(key) => s.stories.iter().any(|story| story.key == *key),
            WhyItem::Pr(_) => true,
        };
        if let StuckPlace::Session(id) = reason.opens
            && !has_page
        {
            self.open_pane(id, false);
            return Vec::new();
        }
        let at = match (&reason.opens, &reason.pr) {
            (StuckPlace::Work(id), _) => ItemRef::Work(*id),
            (StuckPlace::Story | StuckPlace::Session(_), _) | (_, None) => item.item(),
            (_, Some(pr)) => ItemRef::Pr(pr.clone()),
        };
        // The open page is already the one of the story.
        let at = home(&at, s);
        self.open_made(&at);
        if let (Some(detail), Some(s)) = (&mut self.detail, &self.snapshot) {
            detail.show_cause(reason, s);
        }
        Vec::new()
    }
}
