//! Questions that need a yes or a no.

use std::cell::{Cell, OnceCell};
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Padding, Paragraph};
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use super::deeds::Asked;
use super::dialogs::{SKIP, STILL_FIRST};
use super::hints::{Hint, place};
use super::keys::is_plain;
use super::new_story::Yes;
use super::pasted::Texts;
use super::posts::PostYes;
use super::put_aside::AsideWish;
use super::shown::Shown;
use super::sprints;
use super::stopping::Unsaved;
use super::{Leaving, unheard};
use crate::domain::work::{UserWish, WorkId, WorkRequest};
use crate::domain::{Action, Doubt, Errand, Person, PostRequest};
use crate::ui::forms::tell_session::Giving;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::saving::NewFile;
use crate::ui::screens::half_merge::MergeWish;
use crate::ui::text::{clean, wrap_changed, wrap_quoted};
use crate::ui::theme::Theme;

const NO_TEXT: &str = "This needs your OK. Go ahead?";
const WIDTH: u16 = 60;
/// Columns for the border and the padding.
const SIDES: u16 = 4;
/// Columns for text.
pub(super) const INNER: usize = (WIDTH - SIDES) as usize;
/// Rows for the border, a blank line and the answers.
pub(in crate::ui) const AROUND: u16 = 4;

/// What a yes leads to.
#[derive(Debug, Clone)]
pub(super) enum Answer {
    /// Send this action again, confirmed.
    Act(u64, Action),
    /// Move the story after its pull request was merged. The engine may still ask.
    Move(Box<Action>),
    /// The same for something on GitHub.
    Deed(Box<Asked>),
    /// This many working agents stop with the engine, as the question says.
    Shutdown(Running),
    /// Only as long as nothing runs in the engine.
    Restart,
    /// The same for an engine with another protocol. It can't say what agents do in it by
    /// themselves, only that this runs.
    Replace,
    /// About the new story that is open.
    Story(Yes),
    /// About the comment that is open.
    Post(PostYes),
    Sprint(sprints::Yes),
    /// Give this text to the programs that the question names.
    Paste(Texts),
    /// Give these notes to the agent in this terminal, with the doubt about it that the
    /// question names.
    Give(Box<Giving>, Option<&'static str>),
    /// Let this session copy, from now on without a question. The text is the
    /// first one.
    Copy(Uuid, String),
    /// Open this address in the browser.
    Link(String),
    /// End this session, of which the user knows what isn't saved.
    Stop(Uuid, Unsaved),
    /// Put this command for the terminal into the clipboard.
    Command(String),
    /// Close the program, though a text is on its way.
    Leave(Leaving),
    /// Write this file in the place of the one that is there.
    ReplaceFile(Box<NewFile>),
    /// Go on with this login on GitHub, and send this.
    OtherLogin(Box<(Person, Errand)>),
    /// Forget the text of the open form for GitHub, and close it.
    DropText,
    /// The same for an answer to an agent, which nobody keeps.
    DropWords,
    /// Tell this to a work of an agent.
    Tell(Box<WorkRequest>),
    /// Do this with work that was put aside.
    Aside(Box<AsideWish>),
    /// End a merge that waits in a work folder.
    EndMerge(Box<MergeWish>),
    /// This is on GitHub. A no says that it isn't.
    Seen(Box<Doubt>),
}

/// A text that the engine keeps until the user has closed the question that shows it,
/// by its ID.
#[derive(Debug, Clone, Copy)]
pub(super) enum ToShow {
    /// What a change of a story has replaced.
    Replaced(Uuid),
    /// That others may see a comment than the user was told.
    Readers(Uuid),
}

#[derive(Debug)]
pub(super) struct Question {
    /// Each paragraph starts on its own line.
    paragraphs: Vec<String>,
    /// The text in rows that fit into the box, kept from the first frame on: with
    /// 57 KB, a frame takes 3.6 ms instead of 21.7 ms in a debug build.
    rows: OnceCell<Vec<String>>,
    pub yes: Answer,
    /// What to tell the user after a no.
    pub after_no: Option<&'static str>,
    /// What only this question shows.
    pub notice: Option<ToShow>,
    /// Whether a yes has to wait until the end of the text was on the screen.
    needs_reading: bool,
    /// The first visible row of the text.
    offset: usize,
    /// The last possible offset, or `None` before the first drawing.
    last_offset: Cell<Option<usize>>,
    /// Whether the end of the text was drawn.
    read: Cell<bool>,
    /// Why the last key or click did nothing.
    unheard: Option<Unheard>,
    shown: Shown,
}

/// A paragraph in rows that fit into the box. An empty one is a blank row.
pub(super) fn rows_of(paragraph: &str) -> Vec<String> {
    let rows = wrap_changed(paragraph, INNER);
    let rows = rows.unwrap_or_else(|| wrap_quoted(paragraph, INNER));
    if rows.is_empty() {
        vec![String::new()]
    } else {
        rows
    }
}

#[derive(Debug)]
enum Unheard {
    TooSoon {
        /// What the user can do about it.
        why: String,
        /// Whether it counts only after the end of the text. Then nobody has to press
        /// it again before that.
        needs_reading: bool,
    },
    /// It isn't one of those that count now. Only a drawing knows which ones do.
    Other,
}

impl Question {
    pub fn new(paragraphs: Vec<String>, yes: Answer) -> Self {
        Self {
            paragraphs,
            rows: OnceCell::new(),
            yes,
            after_no: None,
            notice: None,
            needs_reading: true,
            offset: 0,
            last_offset: Cell::new(None),
            read: Cell::new(false),
            unheard: None,
            shown: Shown::default(),
        }
    }

    /// The same question in other words.
    pub fn say(&mut self, paragraphs: Vec<String>) {
        if self.paragraphs != paragraphs {
            self.paragraphs = paragraphs;
            self.rows = OnceCell::new();
        }
    }

    pub fn needs_reading(self, needs_reading: bool) -> Self {
        Self {
            needs_reading,
            ..self
        }
    }

    pub fn after_no(self, text: &'static str) -> Self {
        Self {
            after_no: Some(text),
            ..self
        }
    }

    pub fn action(text: &str, id: u64, action: Action) -> Self {
        let paragraphs: Vec<_> = text.trim().lines().map(clean).collect();
        let blank = paragraphs.iter().all(|line| line.trim().is_empty());
        let paragraphs = if blank {
            vec![NO_TEXT.into()]
        } else {
            paragraphs
        };
        let is_undo = matches!(action, Action::Undo { .. });
        Self {
            after_no: is_undo.then_some(STILL_FIRST),
            ..Self::new(paragraphs, Answer::Act(id, action))
        }
    }

    pub fn leave(why: &str, leaving: Leaving) -> Self {
        let what = match leaving {
            Leaving::ForGood => "Quit",
            Leaving::ForSetup => "Open the setup",
        };
        let text = format!("{why} {what} anyway?");
        Self::new(vec![text], Answer::Leave(leaving))
    }

    /// A file with this name is there already.
    /// `behind` is the file that a link of this name leads to. That one gets the text, and
    /// the link stays.
    pub fn replace_file(file: NewFile, behind: Option<PathBuf>) -> Self {
        let path = file.path.to_string_lossy();
        let paragraphs = match &behind {
            None => vec![format!("{path} is there already."), "Replace it?".into()],
            Some(behind) => {
                let behind = behind.to_string_lossy();
                let is_link = format!("{path} is a link to {behind}.");
                vec![is_link, "Replace that file?".into()]
            }
        };
        let yes = Answer::ReplaceFile(Box::new(NewFile {
            replaces: true,
            path: behind.unwrap_or(file.path),
            ..file
        }));
        Self::new(paragraphs, yes).after_no("The file stays as it was.")
    }

    /// About the new story that is open.
    pub fn story(text: &str, yes: Yes) -> Self {
        let paragraphs = text.lines().map(clean).collect();
        Self::new(paragraphs, Answer::Story(yes))
    }

    pub fn with_notice(self, notice: ToShow) -> Self {
        Self {
            notice: Some(notice),
            ..self
        }
    }

    /// About a sprint, with a paragraph for each text.
    pub fn sprint(text: &[String], yes: sprints::Yes) -> Self {
        let paragraphs = text.iter().map(|text| clean(text)).collect();
        Self::new(paragraphs, Answer::Sprint(yes))
    }

    /// `works` is what happens to the stories that agents do by themselves.
    pub fn shutdown(running: Running, works: Option<String>) -> Self {
        let mut paragraphs = running.will_end();
        paragraphs.extend(works.map(|works| clean(&works)));
        paragraphs.push("Stop the engine?".into());
        Self::new(paragraphs, Answer::Shutdown(running))
    }

    /// For an engine of another version in which nothing runs.
    pub fn restart(engine: &str) -> Self {
        let paragraphs = vec![difference(engine), "Restart it?".into()];
        Self::new(paragraphs, Answer::Restart)
            .after_no("Kept the engine. To restart it later, stop it with :shutdown.")
    }

    /// For an engine with another protocol. `works` is what happens to agents that work by
    /// themselves.
    pub fn replace(engine: &str, running: &Running, works: Option<String>) -> Self {
        let mut paragraphs = vec![difference(engine)];
        paragraphs.extend(running.will_end());
        paragraphs.extend(works);
        paragraphs.push("Restart it?".into());
        Self::new(paragraphs, Answer::Replace)
    }

    pub fn is_restart(&self) -> bool {
        matches!(self.yes, Answer::Restart | Answer::Replace)
    }

    /// Whether the key leaves the engine alone and closes the program, which can't do
    /// anything with it.
    pub fn keeps_and_quits(&self, event: KeyEvent, now: Timestamp) -> bool {
        let can_quit = matches!(self.yes, Answer::Replace);
        can_quit && event.code == KeyCode::Enter && self.takes_answers(now)
    }

    /// The story that stays after a no.
    pub fn kept_story(&self) -> Option<Uuid> {
        match self.yes {
            Answer::Story(Yes::TakeBack(id)) => Some(id),
            _ => None,
        }
    }

    /// Whether it shows a change that an AI has written. The engine keeps that on disk.
    pub fn is_about_improved(&self) -> bool {
        matches!(self.yes, Answer::Story(Yes::SaveImproved(..)))
    }

    /// The comment that stays after a no.
    pub fn kept_post(&self) -> Option<Uuid> {
        match &self.yes {
            Answer::Post(PostYes::Drop(request)) => match **request {
                PostRequest::Drop { id, .. } => Some(id),
                _ => None,
            },
            _ => None,
        }
    }

    /// The work that a yes takes off the lists.
    pub fn forgets(&self) -> Option<WorkId> {
        match self.tells()? {
            WorkRequest::Tell {
                work,
                what: UserWish::Forget { .. },
                ..
            } => Some(*work),
            _ => None,
        }
    }

    fn tells(&self) -> Option<&WorkRequest> {
        match &self.yes {
            Answer::Tell(request) => Some(request),
            _ => None,
        }
    }

    /// Whether it asks a work for the same in the same words.
    pub fn is_same(&self, other: &Self) -> bool {
        self.paragraphs == other.paragraphs && self.tells() == other.tells()
    }

    /// As if it was never shown.
    pub fn again(self) -> Self {
        Self {
            after_no: self.after_no,
            notice: self.notice,
            needs_reading: self.needs_reading,
            ..Self::new(self.paragraphs, self.yes)
        }
    }

    /// It says something else now, so it has to be read again.
    pub fn show_again(&mut self) {
        self.offset = 0;
        self.last_offset.set(None);
        self.read.set(false);
        self.unheard = None;
        self.shown = Shown::default();
    }

    pub fn was_drawn(&self) -> bool {
        self.shown.was_drawn()
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    pub fn takes_yes(&self, now: Timestamp) -> bool {
        self.was_read() && self.takes_answers(now)
    }

    /// After any answer to a question with a notice, the engine forgets that text
    /// for good. So a no has to wait there like a yes.
    pub fn takes_no(&self, now: Timestamp) -> bool {
        self.notice.is_none() || self.takes_yes(now)
    }

    /// The number of the undo that it is about.
    pub fn undo(&self) -> Option<u64> {
        match self.yes {
            Answer::Act(id, Action::Undo { .. }) => Some(id),
            _ => None,
        }
    }

    pub fn was_read(&self) -> bool {
        self.read.get() || !self.needs_reading
    }

    /// Any key that is no answer, or none yet: it scrolls, or the question says why it
    /// did nothing.
    pub fn on_other_key(&mut self, event: KeyEvent, now: Timestamp) {
        let scrolls = self.last_offset.get().is_some_and(|last| last > 0);
        match event.code {
            KeyCode::Down if scrolls => self.scroll_down(),
            KeyCode::Up if scrolls => self.scroll_up(),
            _ if scrolls && is_plain(event, 'j') => self.scroll_down(),
            _ if scrolls && is_plain(event, 'k') => self.scroll_up(),
            _ => self.unheard = Some(self.why_not(event, now)),
        }
    }

    pub fn on_early_click(&mut self) {
        self.unheard = Some(Unheard::TooSoon {
            why: unheard::CLICK.into(),
            needs_reading: false,
        });
    }

    /// It only scrolls. Nobody means an answer with it.
    pub fn on_wheel(&mut self, is_down: bool) {
        match self.last_offset.get() {
            None | Some(0) => {}
            Some(_) if is_down => self.scroll_down(),
            Some(_) => self.scroll_up(),
        }
    }

    fn why_not(&self, event: KeyEvent, now: Timestamp) -> Unheard {
        let is_yes = is_plain(event, 'y');
        // Esc is a no, though only n is shown.
        let is_no = is_plain(event, 'n') || event.code == KeyCode::Esc;
        let is_skip = self.undo().is_some() && is_plain(event, SKIP);
        let is_answer = is_yes || is_no || is_skip;
        if !is_answer || self.takes_answers(now) {
            return Unheard::Other;
        }
        Unheard::TooSoon {
            why: unheard::too_soon(event),
            needs_reading: is_yes || is_no && self.notice.is_some(),
        }
    }

    fn read_first(&self) -> &'static str {
        if self.notice.is_some() {
            "Read to the end, then you can answer."
        } else {
            "Read to the end, then you can say yes."
        }
    }

    pub fn scroll_down(&mut self) {
        self.unheard = None;
        let last = self.last_offset.get().unwrap_or(0);
        self.offset = (self.offset + 1).min(last);
    }

    pub fn scroll_up(&mut self) {
        self.unheard = None;
        // The window may have grown since the last key.
        let last = self.last_offset.get().unwrap_or(0);
        self.offset = self.offset.min(last).saturating_sub(1);
    }

    /// Draws a box in the middle of `body`. `waiting` more questions follow.
    pub fn draw(
        &self,
        frame: &mut Frame,
        body: Rect,
        theme: Theme,
        now: Timestamp,
        waiting: usize,
        hits: &Hits,
    ) {
        self.shown.note(now);
        let rows = self.rows.get_or_init(|| self.wrapped());
        let room = body.height - AROUND;
        let shown_rows = u16::try_from(rows.len()).map_or(room, |rows| rows.min(room));
        let visible = usize::from(shown_rows);
        let last = rows.len() - visible;
        let offset = self.offset.min(last);
        self.last_offset.set(Some(last));
        if offset == last {
            self.read.set(true);
        }
        let shown = rows[offset..offset + visible].iter();
        let mut lines: Vec<Line> = shown.map(|row| Line::raw(row.as_str())).collect();
        let is_read = self.was_read();
        lines.push(match &self.unheard {
            None if !is_read => Line::styled(self.read_first(), theme.dim()),
            None => Line::default(),
            Some(
                Unheard::Other
                | Unheard::TooSoon {
                    needs_reading: true,
                    ..
                },
            ) if !is_read => unheard::row(Some(self.read_first()), theme),
            Some(Unheard::TooSoon { why, .. }) => unheard::row(Some(why), theme),
            Some(Unheard::Other) => {
                unheard::row(Some(&unheard::others(&self.answers(false))), theme)
            }
        });
        let answers = self.answers(last > 0);
        lines.push(answers.iter().flat_map(|hint| hint.draw(theme)).collect());
        let row = lines.len() - 1;

        let title = match waiting {
            0 => "Please confirm".to_string(),
            more => format!("Please confirm ({more} more)"),
        };
        let inside = draw_box(frame, body, theme, &title, "", lines);
        hits.add(inside, Target::Pane(Pane::Dialog));
        hits.choose(inside);
        if let Some(row) = inside.rows().nth(row) {
            place(hits, row, &answers);
        }
    }

    /// With the blank lines.
    fn wrapped(&self) -> Vec<String> {
        self.paragraphs.iter().flat_map(|it| rows_of(it)).collect()
    }

    /// The keys that work now.
    fn answers(&self, scrolls: bool) -> Vec<Hint> {
        let is_seen = matches!(self.yes, Answer::Seen(_));
        let (yes, no) = if is_seen {
            ("It is there", "It isn't there")
        } else {
            ("Yes", "No")
        };
        let hints = [
            (self.was_read(), 'y', yes),
            (self.notice.is_none() || self.was_read(), 'n', no),
            (self.undo().is_some(), SKIP, "Skip"),
            (scrolls, 'j', "Read on"),
            (scrolls, 'k', "Back up"),
        ];
        let shown = hints.into_iter().filter(|(works, ..)| *works);
        let hint = |(_, key, what)| {
            let target = Target::key(KeyCode::Char(key));
            Hint::new(key, what, target)
        };
        let more = match self.yes {
            Answer::Seen(_) => Some(("Esc", "Not now", KeyCode::Esc)),
            Answer::Replace => Some(("Enter", "Keep it and quit", KeyCode::Enter)),
            _ => None,
        };
        let more = more.map(|(key, what, code)| Hint::new(key, what, Target::key(code)));
        shown.map(hint).chain(more).collect()
    }
}

fn difference(engine: &str) -> String {
    let mine = env!("CARGO_PKG_VERSION");
    if engine == mine {
        format!("The engine is another build of {mine}.")
    } else {
        let engine = clean(engine);
        format!("The engine is version {engine}, but this is {mine}.")
    }
}

/// A box in the middle of `body`, with `foot` in its lower border. Returns the
/// area of the lines.
pub(in crate::ui) fn draw_box(
    frame: &mut Frame,
    body: Rect,
    theme: Theme,
    title: &str,
    foot: &str,
    lines: Vec<Line>,
) -> Rect {
    let rows = u16::try_from(lines.len() + 2).unwrap_or(u16::MAX);
    let height = Constraint::Length(body.height.min(rows));
    let area = body.centered(Constraint::Length(WIDTH), height);
    let mut block = Block::bordered()
        .title(Span::styled(format!(" {title} "), theme.title()))
        .border_style(theme.warning())
        .padding(Padding::horizontal(1));
    if !foot.is_empty() {
        block = block.title_bottom(Line::raw(format!(" {foot} ")).right_aligned());
    }
    let inside = block.inner(area);
    clear_half_characters(frame.buffer_mut(), area);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
    inside
}

/// What ends with the engine.
#[derive(Debug, Clone)]
pub(super) enum Running {
    /// All that an engine tells before its first snapshot.
    Count(usize),
    Names(Vec<String>),
}

impl Running {
    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    fn count(&self) -> usize {
        match self {
            Self::Count(count) => *count,
            Self::Names(names) => names.len(),
        }
    }

    /// Whether something runs that is not among the others.
    pub fn has_more_than(&self, others: &Self) -> bool {
        let is_new = match (self, others) {
            (Self::Names(names), Self::Names(others)) => names.iter().any(|x| !others.contains(x)),
            _ => false,
        };
        is_new || self.count() > others.count()
    }

    fn will_end(&self) -> Vec<String> {
        let names = match self {
            Self::Count(_) => String::new(),
            Self::Names(names) => format!(": {}", clean(&names.join(", "))),
        };
        match self.count() {
            0 => Vec::new(),
            1 => vec![format!("1 session is running and will end{names}.")],
            many => vec![format!("{many} sessions are running and will end{names}.")],
        }
    }
}

/// Removes wide characters that would reach into the area from the left.
fn clear_half_characters(buffer: &mut Buffer, area: Rect) {
    let Some(x) = area.x.checked_sub(1) else {
        return;
    };
    for y in area.top()..area.bottom() {
        if let Some(cell) = buffer.cell_mut((x, y)).filter(|c| c.symbol().width() > 1) {
            cell.set_symbol(" ");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_never_covers_half_a_character() {
        let mut buffer = Buffer::with_lines(["a日本b"]);

        // The box starts in the middle of the first wide character.
        clear_half_characters(&mut buffer, Rect::new(2, 0, 3, 1));

        assert_eq!(buffer[(0, 0)].symbol(), "a");
        assert_eq!(buffer[(1, 0)].symbol(), " ");
        assert_eq!(buffer[(3, 0)].symbol(), "本");
    }

    /// Otherwise the end of the new words counts as read, although nobody saw how
    /// they begin.
    #[test]
    fn new_words_begin_at_the_top_whatever_came_before_they_were_drawn() {
        let lines = |count| vec!["A line about this.".to_string(); count];
        let draw = |question: &Question| {
            let backend = ratatui::backend::TestBackend::new(80, 20);
            let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
            let draw = |frame: &mut Frame| {
                let hits = Hits::default();
                question.draw(
                    frame,
                    frame.area(),
                    Theme::default(),
                    Timestamp::UNIX_EPOCH,
                    0,
                    &hits,
                );
            };
            terminal.draw(draw).expect("a drawing");
        };
        let mut question = Question::new(lines(60), Answer::Leave(Leaving::ForGood));
        draw(&question);
        question.say(lines(20));
        question.show_again();
        for _ in 0..30 {
            question.on_other_key(KeyCode::Down.into(), Timestamp::UNIX_EPOCH);
            question.on_wheel(true);
        }
        draw(&question);
        assert!(!question.was_read());
    }
}
