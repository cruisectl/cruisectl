//! The slides for the demo of a sprint: which stories get one, and in which order.
//!
//! The stories are read once. The board goes on, so a story that was opened again meanwhile
//! loses its slide here before anybody saves it.

mod rows;

use std::cell::RefCell;
use std::collections::HashMap;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span as Words};
use ratatui::widgets::Paragraph;

use super::list::{Entry, ListState};
use super::looks::Looks;
use super::report::when;
use super::table::{Column, Group, Table};
use super::words::notice;
use super::{Screen, View};
use crate::domain::report::ReportOf;
use crate::domain::slides::{
    Deck, DemoMaterial, SentSlides, Slide, SlideChoice, SlideText, StoryState, deck, suggest,
};
use crate::domain::{Action, ItemRef, Snapshot, StoryKey, Subject, is_done};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{Pane, RowId, Spot};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, fit, width, wrap};
use rows::{Part, Row};

const COMING: &str = "Reading the stories. This can take half a minute.";
/// Nobody has asked for them yet, such as without the engine.
pub const NOT_HERE: &str = "The slides aren't here yet.";
const HAS_GAPS: &str = "Not everything could be read.";
const FINISHED_SINCE: &str =
    "Some stories were finished since this was read. Read it again to see them here.";
const ENDED_SINCE: &str = "The sprint has ended since this was read. Read it again to see what \
    was finished by then.";
const NOTHING_FINISHED: &str = "No story is finished yet, so there is nothing to save.";
const NOTHING_CHOSEN: &str = "Pick a story first, with {select}.";
const COLUMNS: [Column; 5] = [
    Column::Right,
    Column::Name,
    Column::Title,
    Column::Reason,
    Column::Extra,
];

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(SlidesScreen {
        list: ListState::new(),
        notice: None,
        of: None,
        usual: Vec::new(),
        choice: RefCell::default(),
        seen: RefCell::new(None),
        in_editor: None,
        at_ai: None,
    })
}

pub struct SlidesScreen {
    list: ListState<RowId>,
    notice: Option<String>,
    /// `None` until the user opens it.
    of: Option<ReportOf>,
    /// What it was about without any days from the user. A sprint can have ended since.
    usual: Vec<UsualSlides>,
    /// Follows what is read, which only a frame gets to see.
    choice: RefCell<SlideChoice>,
    /// From the last frame, since commands come without it.
    seen: RefCell<Option<SeenStories>>,
    /// The slide whose text the user changes now.
    in_editor: Option<InEditor>,
    /// Those whose texts an AI writes now. There is one request at a time.
    at_ai: Option<SentSlides>,
}

struct UsualSlides {
    of: ReportOf,
    name: String,
    /// The first data of the board that knew the sprint to be over.
    ended: Option<Timestamp>,
}

struct InEditor {
    slide: Slide,
    /// It can be read anew before the user is ready.
    material: DemoMaterial,
}

struct SeenStories {
    read: DemoMaterial,
    read_at: Timestamp,
    /// Opened again since then, as the board says.
    reopened: Vec<StoryKey>,
    has_finished: bool,
    /// What was read, with what the board knows better.
    now: DemoMaterial,
}

impl SlidesScreen {
    pub fn of(&self) -> Option<&ReportOf> {
        self.of.as_ref()
    }

    pub fn open(&mut self, of: ReportOf) {
        if self.of.as_ref() == Some(&of) {
            return;
        }
        self.choice.get_mut().turn_to(&of);
        self.of = Some(of);
        self.seen.take();
        let filter = self.list.filter().to_string();
        self.list = ListState::new();
        self.list.set_filter(&filter);
    }

    /// The user gets this without any days: a sprint with this name, or the last days.
    pub fn note_usual(&mut self, of: &ReportOf, name: &str) {
        if self.usual.iter().any(|usual| usual.of == *of) {
            return;
        }
        let is_days = |of: &ReportOf| matches!(of, ReportOf::Days(_));
        let mut all = self.usual.iter_mut();
        if let Some(before) = all.find(|usual| is_days(&usual.of) && is_days(of)) {
            self.choice.get_mut().go_on(&before.of, of);
            if let Some(sent) = &mut self.at_ai {
                sent.go_on(&before.of, of);
            }
            before.of = of.clone();
            return;
        }
        self.usual.push(UsualSlides {
            of: of.clone(),
            name: name.into(),
            ended: None,
        });
    }

    /// Notices which sprints have ended. One can also be opened again.
    pub fn follow_sprints(&mut self, snapshot: &Snapshot) {
        // They were too much to send, so this says nothing about them.
        if snapshot.is_cut && snapshot.sprints.is_empty() {
            return;
        }
        for usual in &mut self.usual {
            if let ReportOf::Sprint(id, _) = usual.of {
                let ended = usual.ended.or(snapshot.synced_at);
                usual.ended = ended.filter(|_| !is_active(id, snapshot));
            }
        }
    }

    /// What this page was about before `now` became usual, the last one first. An older one
    /// counts only if the user has chosen something for it.
    pub fn before(&self, now: &ReportOf, zone: &TimeZone) -> Vec<(String, ReportOf)> {
        let is_other = |usual: &&UsualSlides| match (&usual.of, now) {
            // They only go on.
            (ReportOf::Days(_), ReportOf::Days(_)) => false,
            (of, now) => of != now,
        };
        let others = self.usual.iter().rev().filter(is_other).enumerate();
        let choice = self.choice.borrow();
        let others = others.filter(|(index, usual)| *index == 0 || choice.is_own_for(&usual.of));
        let named = others.map(|(_, usual)| {
            let name = days_of(&usual.of, zone).unwrap_or_else(|| usual.name.clone());
            let ended = usual.ended.map_or("", |_| " (has ended)");
            (format!("{name}{ended}"), usual.of.clone())
        });
        named.collect()
    }

    /// Whether the sprint ended after this.
    fn has_ended_since(&self, read_at: Timestamp) -> bool {
        let mut all = self.usual.iter();
        let usual = all.find(|usual| self.of.as_ref() == Some(&usual.of));
        let ended = usual.and_then(|usual| usual.ended);
        ended.is_some_and(|ended| ended > read_at)
    }

    /// Also the texts of the user: the same key can be another story now.
    pub fn forget(&mut self) {
        self.of = None;
        self.usual.clear();
        self.seen.take();
        self.choice.take();
        self.in_editor = None;
        self.at_ai = None;
    }

    /// What was read isn't for this login, but the user's own choice and texts are.
    pub fn drop_read(&mut self) {
        self.seen.take();
    }

    pub fn is_here(&self) -> bool {
        self.seen.borrow().is_some()
    }

    /// Whether there is something to save.
    pub fn has_slides(&self) -> bool {
        self.is_here() && self.nothing_to_give().is_none()
    }

    pub fn deck(&self) -> Option<Deck> {
        let seen = self.seen.borrow();
        let now = &seen.as_ref()?.now;
        Some(deck(now, self.choice.borrow().slides(now)))
    }

    /// Why nothing can be saved or copied.
    pub fn nothing_to_give(&self) -> Option<&'static str> {
        let Some(deck) = self.deck() else {
            return Some(NOT_HERE);
        };
        if !deck.slides.is_empty() {
            None
        } else if deck.also.is_empty() {
            Some(NOTHING_FINISHED)
        } else {
            Some(NOTHING_CHOSEN)
        }
    }

    /// The keys of the stories whose text is in no file.
    pub fn unsaved(&self) -> Vec<String> {
        let choice = self.choice.borrow();
        choice.unsaved().into_iter().map(String::from).collect()
    }

    pub fn saved(&mut self, slides: &[Slide]) {
        self.choice.get_mut().saved(slides);
    }

    /// The page of the story under the cursor. It comes from outside.
    pub fn link(&self) -> Option<String> {
        self.at_cursor()?.story?.link
    }

    /// The text of the slide under the cursor for the editor, or why there is none.
    pub fn edit(&mut self) -> Result<String, String> {
        let row = self.at_cursor();
        let Some(row) = row else {
            return Err(if self.is_here() {
                "Go to a slide first.".into()
            } else {
                NOT_HERE.into()
            });
        };
        let Some(story) = row.story.as_ref().filter(|_| row.part == Part::Slides) else {
            return Err(why_no_slide(&row));
        };
        let seen = self.seen.borrow();
        let Some(seen) = seen.as_ref() else {
            return Err(NOT_HERE.into());
        };
        let slide = self.choice.borrow().slide(story, &seen.now);
        let text = slide.to_text();
        let material = seen.now.clone();
        self.in_editor = Some(InEditor { slide, material });
        Ok(text)
    }

    /// Without a text, the editor failed. `false` if no slide was in it.
    pub fn on_edited(&mut self, text: Option<&str>) -> bool {
        let Some(InEditor { slide, material }) = self.in_editor.take() else {
            return false;
        };
        let seen = self.seen.borrow();
        if let Some(text) = text {
            let now = seen.as_ref().map_or(&material, |seen| &seen.now);
            let choice = self.choice.get_mut();
            let edited = slide.with_text(text);
            // An AI has written it while the editor was open, and the user has changed nothing.
            let is_old = edited.has_same_text(&slide)
                && !choice.slide(&slide.story, now).has_same_text(&slide);
            if !is_old {
                choice.edit(edited, now);
            }
        }
        true
    }

    /// The stories with a slide whose text the user has written.
    pub fn with_own_text(&self) -> Vec<StoryKey> {
        let slides = self.deck().map(|deck| deck.slides).unwrap_or_default();
        let mut own = self.choice.borrow().of_user();
        own.retain(|key| slides.iter().any(|slide| slide.story.key == *key));
        own
    }

    /// The goal and the stories whose slides an AI should write.
    pub fn send_to_ai(&mut self, also_own: bool) -> Option<(Option<String>, Vec<StoryKey>)> {
        let mut slides = self.deck()?.slides;
        if !also_own {
            let own = self.with_own_text();
            slides.retain(|slide| !own.contains(&slide.story.key));
        }
        let seen = self.seen.borrow();
        let now = &seen.as_ref()?.now;
        let keys = slides.iter().map(|slide| slide.story.key.clone()).collect();
        let sent = self.choice.borrow().send(slides, now);
        self.at_ai = Some(sent);
        Some((now.goal.clone(), keys))
    }

    /// The stories that have their new text, and those that the user has changed meanwhile.
    /// `None` if these slides are gone.
    pub fn on_texts(&mut self, texts: Vec<SlideText>) -> Option<(Vec<StoryKey>, Vec<StoryKey>)> {
        let sent = self.at_ai.take()?;
        let mut kept: Vec<StoryKey> = texts.iter().map(|text| text.key.clone()).collect();
        let seen = self.seen.borrow();
        let now = seen.as_ref().map_or(&sent.material, |seen| &seen.now);
        let placed = self.choice.get_mut().place_texts(&sent, texts, now);
        kept.retain(|key| !placed.contains(key));
        Some((placed, kept))
    }

    fn groups(&self) -> Option<Vec<Group<Row>>> {
        let seen = self.seen.borrow();
        let seen = seen.as_ref()?;
        let choice = self.choice.borrow();
        let deck = deck(&seen.now, choice.slides(&seen.now));
        Some(rows::groups(&deck, &choice, &seen.now))
    }

    fn update(&self) {
        let groups = self.groups().unwrap_or_default();
        self.list.update(groups.iter().flat_map(|x| &x.entries));
    }

    fn at_cursor(&self) -> Option<Row> {
        let groups = self.groups()?;
        self.list.update(groups.iter().flat_map(|x| &x.entries));
        let current = self.list.current()?;
        let mut rows = groups.into_iter().flat_map(|group| group.entries);
        rows.find(|row| row.id() == current)
    }

    fn part_at_cursor(&self) -> Option<Part> {
        Some(self.at_cursor()?.part)
    }

    fn toggle(&mut self) -> Option<String> {
        let Some(row) = self.at_cursor() else {
            return (!self.is_here()).then(|| NOT_HERE.into());
        };
        let Some(story) = row
            .story
            .as_ref()
            .filter(|_| matches!(row.part, Part::Slides | Part::Also | Part::Dropped))
        else {
            return Some(why_no_slide(&row));
        };
        let choice = self.choice.get_mut();
        choice.toggle(story);
        let key = clean(&story.key.0);
        Some(if row.part == Part::Also {
            format!("{key} is the last slide now.")
        } else if choice.is_changed(&story.key) {
            format!("{key} has no slide now. Your text stays.")
        } else {
            format!("{key} has no slide now.")
        })
    }

    /// Among the slides that there are. Those that wait to be finished again don't count.
    fn shift(&mut self, steps: isize) -> Option<String> {
        let Some(row) = self.at_cursor() else {
            return (!self.is_here()).then(|| NOT_HERE.into());
        };
        let Some(story) = row.story.as_ref().filter(|_| row.part == Part::Slides) else {
            return Some(why_no_slide(&row));
        };
        let slides = self.deck().map(|deck| deck.slides).unwrap_or_default();
        let place = slides.iter().position(|slide| slide.story.key == story.key);
        let to = place.and_then(|place| place.checked_add_signed(steps));
        let Some(beside) = to.and_then(|to| slides.get(to)) else {
            let which = if steps > 0 { "last" } else { "first" };
            return Some(format!("This is the {which} slide."));
        };
        let choice = self.choice.get_mut();
        // The next one of all can be one without a slide.
        while choice.move_by(&story.key, steps) {
            let order = choice.is_before(&story.key, &beside.story.key);
            if order == (steps < 0) {
                break;
            }
        }
        None
    }

    /// Why `Enter` did nothing.
    fn why_closed(&self) -> Option<String> {
        let story = self.at_cursor()?.story?;
        let key = clean(&story.key.0);
        let page = story.link.map(|_| " Press {browser} for its page.");
        let page = page.unwrap_or_default();
        Some(format!("{key} isn't on the board.{page}"))
    }

    /// Keeps what was read for as long as it stays the same, with what the board knows now.
    fn take(&self, material: Option<(&DemoMaterial, Timestamp)>, view: &View) {
        let mut seen = self.seen.borrow_mut();
        let Some((read, read_at)) = material else {
            *seen = None;
            return;
        };
        let is_new = |seen: &SeenStories| seen.read_at != read_at || seen.read != *read;
        let is_new = seen.as_ref().is_none_or(is_new);
        let (reopened, has_finished) = since(read, read_at, self.of.as_ref(), view.snapshot);
        let is_same =
            |seen: &SeenStories| seen.reopened == reopened && seen.has_finished == has_finished;
        if !is_new && seen.as_ref().is_some_and(is_same) {
            return;
        }
        let mut now = read.clone();
        if now.title.trim().is_empty() {
            now.title = self.of.as_ref().map_or(String::new(), |of| {
                days_of(of, view.time_zone).unwrap_or_default()
            });
        }
        for candidate in &mut now.stories {
            if reopened.contains(&candidate.story.key) {
                candidate.state = StoryState::Open;
            }
        }
        if is_new {
            self.choice.borrow_mut().follow(&now);
        }
        *seen = Some(SeenStories {
            read: read.clone(),
            read_at,
            reopened,
            has_finished,
            now,
        });
    }

    /// What stands above the list: what it is about, and what to know about all of it.
    fn head(&self, at: &Subject, view: &View, columns: usize) -> Option<Vec<Line<'static>>> {
        let seen = self.seen.borrow();
        let seen = seen.as_ref()?;
        let theme = view.theme;
        let right = when(view.looks, at, view);
        let room = columns.saturating_sub(width(&right) + 2);
        let name = fit(&clean(&seen.now.title), room);
        let gap = room.saturating_sub(width(&name)) + 2;
        let mut lines = vec![Line::from(vec![
            Words::styled(name, theme.title()),
            Words::raw(" ".repeat(gap)),
            Words::styled(right, theme.dim()),
        ])];
        let mut say = |text: &str, style| {
            let rows = wrap(text, columns).into_iter();
            lines.extend(rows.map(|row| Line::styled(row, style)));
        };
        if let Some(goal) = &seen.now.goal {
            say(&fit(&clean(goal), columns), theme.dim());
        }
        if let Some((text, style)) = view.looks.state(at, view.now, theme) {
            say(&text, style);
        }
        if !seen.now.unread.is_empty() {
            say(&format!("{LOOK} {HAS_GAPS}"), theme.warning());
        }
        if self.has_ended_since(seen.read_at) {
            say(ENDED_SINCE, theme.here());
        }
        if seen.has_finished {
            say(FINISHED_SINCE, theme.here());
        }
        if let Some(note) = suggest(&seen.now).note {
            say(&note, theme.dim());
        }
        lines.push(Line::default());
        Some(lines)
    }
}

/// Which stories were opened again since they were read, and whether others were finished.
/// Only a board that is newer can say so.
fn since(
    read: &DemoMaterial,
    read_at: Timestamp,
    of: Option<&ReportOf>,
    snapshot: &Snapshot,
) -> (Vec<StoryKey>, bool) {
    if snapshot.synced_at.is_none_or(|synced| synced <= read_at) {
        return (Vec::new(), false);
    }
    let on_board = snapshot.stories.iter();
    let on_board = on_board.filter(|story| snapshot.column_of(story).is_some());
    let states: HashMap<&StoryKey, bool> = on_board
        .map(|story| (&story.key, is_done(snapshot, story)))
        .collect();
    // What is finished after its end isn't finished in it, and Jira may still refuse a change.
    // To read the stories again wouldn't help then.
    let is_over = match of {
        Some(ReportOf::Sprint(id, _)) => !is_active(*id, snapshot),
        Some(ReportOf::Days(_)) | None => false,
    };
    let is_settled = |key: &StoryKey| !snapshot.pending.contains(key);
    let mut reopened = Vec::new();
    let mut has_finished = false;
    for candidate in &read.stories {
        let key = &candidate.story.key;
        match (candidate.state, states.get(key)) {
            (StoryState::Done, Some(false)) => reopened.push(key.clone()),
            (StoryState::Open | StoryState::Unknown, Some(true)) => {
                has_finished |= !is_over && is_settled(key);
            }
            _ => {}
        }
    }
    (reopened, has_finished)
}

fn is_active(id: u64, snapshot: &Snapshot) -> bool {
    let mut sprints = snapshot.sprints.iter();
    sprints.any(|sprint| sprint.active && sprint.id == id)
}

/// The days that the user asked for. A sprint has a name of its own.
fn days_of(of: &ReportOf, zone: &TimeZone) -> Option<String> {
    let ReportOf::Days(period) = of else {
        return None;
    };
    let day = |at: Timestamp| zone.to_datetime(at).date();
    let first = day(period.starts());
    let last = day(period
        .ends()
        .checked_sub(SignedDuration::from_nanos(1))
        .ok()?);
    let long = last.strftime("%-d %B %Y").to_string();
    if first == last {
        return Some(long);
    }
    let same_year = first.year() == last.year();
    let first = first.strftime(if same_year { "%-d %B" } else { "%-d %B %Y" });
    Some(format!("{first} to {long}"))
}

/// `{select}` is the key for it.
fn why_no_slide(row: &Row) -> String {
    let Some(story) = &row.story else {
        return "This row is no story.".into();
    };
    let key = clean(&story.key.0);
    match row.part {
        Part::Unknown => {
            format!("{key} doesn't count as finished. The top of the list says why.")
        }
        Part::Next => format!("{key} isn't finished, so it gets no slide."),
        Part::Dropped => format!("{key} doesn't count as finished now, so it gets no slide."),
        _ => format!("{key} has no slide. Press {{select}} to give it one."),
    }
}

impl Screen for SlidesScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let Some(of) = &self.of else {
            return;
        };
        let at = Subject::Slides(of.clone());
        let looks: &Looks = view.looks;
        self.take(looks.material(&at).zip(looks.read_at(&at)), view);
        let columns = usize::from(area.width);
        let Some(head) = self.head(&at, view, columns) else {
            let failed = looks.has_failed(std::slice::from_ref(&at));
            let is_coming = looks.awaited() == Some(&at);
            let text = if is_coming { COMING } else { NOT_HERE };
            let (text, style) = looks
                .state(&at, view.now, view.theme)
                .filter(|_| failed)
                .unwrap_or((text.into(), view.theme.dim()));
            let rows = wrap(&text, columns).into_iter();
            let lines: Vec<Line> = rows.map(|row| Line::styled(row, style)).collect();
            frame.render_widget(Paragraph::new(lines), area);
            return;
        };
        let height = u16::try_from(head.len()).unwrap_or(u16::MAX);
        // The list keeps some room, however long a reason is.
        let height = height.min(area.height / 2);
        let [top, area] =
            Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
        frame.render_widget(Paragraph::new(head), top);
        let table = Table {
            list: &self.list,
            groups: &self.groups().unwrap_or_default(),
            columns: &COLUMNS,
            empty: None,
            wraps: true,
        };
        table.draw(frame, area, view, |row| row.cells(view.theme));
    }

    fn on_cmd(&mut self, cmd: Cmd, _: &Snapshot) -> Vec<Effect> {
        self.update();
        self.notice = match cmd {
            Cmd::Select => self.toggle(),
            Cmd::RankDown => self.shift(1),
            Cmd::RankUp => self.shift(-1),
            _ if self.list.on_cmd(cmd) => None,
            Cmd::Open => {
                let why = self.why_closed();
                why.or_else(|| notice(cmd, self.list.is_filtered()))
            }
            _ => notice(cmd, self.list.is_filtered()),
        };
        self.update();
        Vec::new()
    }

    fn plan(&self, _: Cmd, _: &Snapshot) -> Option<Action> {
        None
    }

    fn has_match(&self, _: &Snapshot) -> bool {
        self.update();
        self.list.has_match()
    }

    fn available(&self, _: &Snapshot) -> Vec<Cmd> {
        let row = self.at_cursor();
        let on_story: &[Cmd] = match row.as_ref().map(|row| row.part) {
            Some(Part::Slides) => &[Cmd::Select, Cmd::RankDown, Cmd::RankUp, Cmd::Edit],
            Some(Part::Also | Part::Dropped) => &[Cmd::Select],
            _ => &[],
        };
        let copy = self.has_slides().then_some(Cmd::Copy);
        let link = row.and_then(|row| row.story?.link).map(|_| Cmd::Browser);
        let again = self.of.as_ref().map(|_| Cmd::Reload);
        let on_story = on_story.iter().copied();
        on_story
            .chain(copy)
            .chain(self.list.hints())
            .chain(link)
            .chain(again)
            .collect()
    }

    fn select(&mut self, spot: &Spot, _: &Snapshot) -> bool {
        self.update();
        matches!(spot, Spot::Slide(id) if self.list.go_to(id))
    }

    fn wheel(&mut self, _: &Pane, lines: isize, _: &Snapshot) {
        self.list.turn_wheel(lines);
    }

    fn set_filter(&mut self, filter: &str) {
        self.list.set_filter(filter);
    }

    /// If the board has it.
    fn current(&self, snapshot: &Snapshot) -> Option<ItemRef> {
        let key = self.at_cursor()?.story?.key;
        let mut stories = snapshot.stories.iter();
        let is_there = stories.any(|story| story.key == key);
        is_there.then_some(ItemRef::Story(key))
    }

    fn looks_at(&self, _: &Snapshot) -> Vec<Subject> {
        self.of.clone().map(Subject::Slides).into_iter().collect()
    }

    fn slides(&self) -> Option<&SlidesScreen> {
        Some(self)
    }

    fn slides_mut(&mut self) -> Option<&mut SlidesScreen> {
        Some(self)
    }

    fn name_of(&self, cmd: Cmd) -> Option<&'static str> {
        Some(match cmd {
            Cmd::Select if self.part_at_cursor() != Some(Part::Also) => "No slide",
            Cmd::Select => "Give it a slide",
            Cmd::RankDown => "Move down",
            Cmd::RankUp => "Move up",
            Cmd::Edit => "Edit slide",
            Cmd::Copy => "Copy slides",
            Cmd::Reload => "Read it again",
            _ => return None,
        })
    }

    fn why_not(&self, cmd: Cmd) -> Option<&'static str> {
        Some(match cmd {
            Cmd::Slides(_) | Cmd::Copy | Cmd::Select | Cmd::RankDown | Cmd::RankUp | Cmd::Edit
                if !self.is_here() =>
            {
                "the slides aren't here yet"
            }
            Cmd::Slides(_) | Cmd::Copy => "no story has a slide",
            Cmd::Select => "only for a finished story",
            Cmd::RankDown | Cmd::RankUp | Cmd::Edit => "go to a slide first",
            Cmd::Browser => "this row has no page",
            _ => return None,
        })
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}
