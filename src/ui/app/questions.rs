//! Questions that need a yes or a no.

mod names;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use uuid::Uuid;

use names::NOT_NOW;

use super::deeds::Asked;
use super::dialogs::{SKIP, STILL_FIRST};
use super::hints::{Hint, place};
use super::keys::is_plain;
use super::new_story::Yes;
use super::pasted::Texts;
use super::posts::PostYes;
use super::put_aside::AsideWish;
use super::shown::{FIRST_REPEAT, Shown, TOO_SOON};
use super::sprints;
use super::stopping::Unsaved;
use super::{Leaving, unheard};
use crate::domain::work::{UserWish, WorkId, WorkRequest};
use crate::domain::{Action, Doubt, Errand, Person, PostRequest, ProposedPart};
use crate::ui::below;
use crate::ui::forms::tell_session::Giving;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::saving::NewFile;
use crate::ui::screens::half_merge::MergeWish;
use crate::ui::signs::{ASKS, CURSOR};
use crate::ui::text::{clean, pad, width, wrap_changed, wrap_quoted};
use crate::ui::theme::Theme;

/// Keeps an engine that this program can do nothing with.
const QUIT: char = 'q';
const AS_IT_IS: &str = "Send it to the agent anyway? A password, a token or a key seems to stand in \
    what you wrote. The text goes out as it is.";
/// Behind the one before.
const NOTES_TOO: &str =
    "One is also in your notes on lines. The agent gets (hidden) in its place there.";
const HIDDEN_IN_NOTES: &str = "Send your notes anyway? A password, a token or a key seems to stand in \
    them. The agent gets (hidden) in its place.";
const NOT_SENT: &str = "Nothing was sent. Your text is still here.";
const NOT_STARTED: &str = "No agent has started. Your words are still here.";
const NO_TEXT: &str = "This needs your OK. Go ahead?";
/// Columns for the sign before the text and the cursor before an answer.
pub(super) const SIGNS: usize = 2;
/// The rows for the title, the word about a key and the keys.
const FIXED: usize = 3;

/// Where a secret seems to be in the words of the user for an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SecretsIn {
    /// It goes out as it is.
    Text,
    /// Only the mark goes out for it.
    Notes,
    Both,
}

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
    /// Let an AI write the text with this ID anew, though the user has changed it.
    WriteAnew,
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
    /// Tell a work this text from the open form, though it seems to show a secret.
    TellAsItIs(Box<WorkRequest>),
    /// Start the agent of the open form with words that seem to show one. The user may have
    /// agreed to a fresh Git folder before, and why it needs one.
    StartAsItIs(Option<String>),
    /// Start the agent of the open form without a sandbox, after this warning.
    StartUnguarded(String),
    /// End a merge that waits in a work folder.
    EndMerge(Box<MergeWish>),
    /// Ask an AI anew how to split the pull request in front. These parts of the user go then.
    SplitAnew(Vec<ProposedPart>),
    /// This is on GitHub. A no says that it isn't.
    Seen(Box<Doubt>),
    /// Nothing more. The text is only to be read, but no other key may take it away.
    Known,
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
    /// The text in rows for a window of this width, kept from the first frame on: with
    /// 57 KB, a frame takes 3.6 ms instead of 21.7 ms in a debug build.
    rows: RefCell<Option<(u16, Vec<String>)>>,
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
    /// Until when `Down` belongs to the text that it has moved to its end.
    rests_until: Option<Timestamp>,
    /// The key of the answer that the user has moved to.
    cursor: Cell<Option<KeyCode>>,
    /// Whether the last key moved the text and not the cursor.
    is_reading: bool,
    /// Where the answers were drawn, and since when they are there. A message below
    /// pushes them up.
    place: Cell<Option<Rect>>,
    in_place: Shown,
    /// Why the last key or click did nothing.
    unheard: Option<Unheard>,
    shown: Shown,
}

/// One of the answers, with the key that gives it at once.
struct Reply {
    key: String,
    code: KeyCode,
    what: &'static str,
}

impl Reply {
    fn letter(key: char, what: &'static str) -> Self {
        Self {
            key: key.into(),
            code: KeyCode::Char(key),
            what,
        }
    }

    fn hint(&self) -> Hint {
        Hint::key(self.key.as_str(), self.what, self.code)
    }
}

/// How many rows of the text are shown, and whether a blank one stands above the keys.
struct Room {
    text: usize,
    has_gap: bool,
}

/// The rows of a question in a window of this width. The first one has the sign.
pub(super) fn with_sign(rows: Vec<String>, is_first: bool, theme: Theme) -> Vec<Line<'static>> {
    let line = |(index, row)| {
        let sign = if is_first && index == 0 { ASKS } else { " " };
        let sign = Span::styled(format!("{sign} "), theme.warning());
        Line::from(vec![sign, Span::raw(row)])
    };
    rows.into_iter().enumerate().map(line).collect()
}

/// A paragraph in rows of these columns. An empty one is a blank row.
pub(super) fn rows_of(paragraph: &str, columns: usize) -> Vec<String> {
    let rows = wrap_changed(paragraph, columns);
    let rows = rows.unwrap_or_else(|| wrap_quoted(paragraph, columns));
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

fn too_soon(event: KeyEvent) -> Unheard {
    Unheard::TooSoon {
        why: unheard::too_soon(event),
        needs_reading: false,
    }
}

impl Question {
    pub fn new(paragraphs: Vec<String>, yes: Answer) -> Self {
        Self {
            paragraphs,
            rows: RefCell::default(),
            yes,
            after_no: None,
            notice: None,
            needs_reading: true,
            offset: 0,
            last_offset: Cell::new(None),
            read: Cell::new(false),
            rests_until: None,
            cursor: Cell::new(None),
            is_reading: false,
            place: Cell::new(None),
            in_place: Shown::default(),
            unheard: None,
            shown: Shown::default(),
        }
    }

    /// The same question in other words.
    pub fn say(&mut self, paragraphs: Vec<String>) {
        if self.paragraphs != paragraphs {
            self.paragraphs = paragraphs;
            self.rows = RefCell::default();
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

    /// About words of the user for an agent, in which a secret seems to be.
    pub fn with_secrets(place: SecretsIn, yes: Answer) -> Self {
        let texts = match place {
            SecretsIn::Text => vec![AS_IT_IS.into()],
            SecretsIn::Notes => vec![HIDDEN_IN_NOTES.into()],
            SecretsIn::Both => vec![AS_IT_IS.into(), NOTES_TOO.into()],
        };
        Self::new(texts, yes).after_no(NOT_SENT)
    }

    /// Before an agent starts without our sandbox. Each line of the warning is a paragraph.
    pub fn unguarded(warning: String) -> Self {
        let paragraphs = warning.lines().map(clean).collect();
        Self::new(paragraphs, Answer::StartUnguarded(warning)).after_no(NOT_STARTED)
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
        can_quit && is_plain(event, QUIT) && self.takes_answers(now)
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

    /// Whether it asks for nothing, so that it needs no engine either.
    pub fn is_only_read(&self) -> bool {
        matches!(self.yes, Answer::Known)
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
        self.rests_until = None;
        self.unheard = None;
        self.step_back();
    }

    /// Another one is in front of it. What was read stays read, but the next key can still
    /// be meant for that one.
    pub fn step_back(&self) {
        self.cursor.set(None);
        self.shown.forget();
    }

    pub fn was_drawn(&self) -> bool {
        self.shown.was_drawn()
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    /// Whether a click can be meant for the answer that is there now.
    pub fn takes_clicks(&self, now: Timestamp) -> bool {
        self.takes_answers(now) && self.in_place.takes_answers(now)
    }

    pub fn takes_yes(&self, now: Timestamp) -> bool {
        !self.yes.only_closes() && self.can_end(now)
    }

    fn can_end(&self, now: Timestamp) -> bool {
        self.was_read() && self.takes_answers(now)
    }

    /// After any answer to a question with a notice, the engine forgets that text
    /// for good. So a no has to wait there like a yes.
    pub fn takes_no(&self, now: Timestamp) -> bool {
        self.notice.is_none() || self.can_end(now)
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

    /// What `Enter` stands for: the key of the answer under the cursor. Others stay as
    /// they are.
    pub fn meant(&self, event: KeyEvent) -> KeyEvent {
        if event.code != KeyCode::Enter || !event.modifiers.is_empty() {
            return event;
        }
        let replies = self.replies();
        let chosen = replies.get(self.chosen(&replies));
        chosen.map_or(event, |reply| reply.code.into())
    }

    /// Any key that is no answer, or none yet: it moves, or the question says why it did
    /// nothing.
    pub fn on_other_key(&mut self, event: KeyEvent, now: Timestamp) {
        let is_down = event.code == KeyCode::Down || is_plain(event, 'j');
        let is_up = event.code == KeyCode::Up || is_plain(event, 'k');
        if !self.takes_answers(now) {
            let why = if is_down || is_up {
                too_soon(event)
            } else {
                self.why_not(event, now)
            };
            // Whoever goes on with what they did before never gets to an answer. Only `y` is
            // meant for this question more often: the others also undo, go to the next match
            // or go back.
            if !is_plain(event, 'y') {
                self.shown.wait_again(now);
            }
            self.unheard = Some(why);
        } else if is_down {
            self.move_down(event, now);
        } else if is_up {
            self.move_up();
        } else {
            self.unheard = Some(self.why_not(event, now));
        }
    }

    /// Reads on, and then goes to the next answer. A key that is held down stops at the end
    /// of the text, so that it doesn't choose a yes.
    fn move_down(&mut self, event: KeyEvent, now: Timestamp) {
        if self.offset < self.last_offset.get().unwrap_or(0) {
            self.rests_until = Some(now + FIRST_REPEAT);
            return self.scroll_down();
        }
        let rest = self.rests_until.map(|until| until.duration_since(now));
        // More than that is left only if the clock was set back.
        if rest.is_some_and(|rest| rest.is_positive() && rest <= FIRST_REPEAT) {
            self.rests_until = self.rests_until.max(Some(now + TOO_SOON));
            self.unheard = Some(too_soon(event));
            return;
        }
        let replies = self.replies();
        if let Some(next) = replies.get(self.chosen(&replies) + 1) {
            self.cursor.set(Some(next.code));
        }
        self.is_reading = false;
        self.unheard = None;
    }

    fn move_up(&mut self) {
        let replies = self.replies();
        match self.chosen(&replies).checked_sub(1) {
            Some(above) => {
                self.cursor.set(Some(replies[above].code));
                self.is_reading = false;
                self.unheard = None;
            }
            None => self.scroll_up(),
        }
    }

    pub fn wait_again(&self, now: Timestamp) {
        self.shown.wait_again(now);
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
        let meant = self.meant(event);
        let is_yes = is_plain(meant, 'y');
        // Esc is a no too.
        let is_no = is_plain(meant, 'n') || meant.code == KeyCode::Esc;
        if !self.is_answer(meant) || self.takes_answers(now) {
            return Unheard::Other;
        }
        Unheard::TooSoon {
            why: unheard::too_soon(event),
            needs_reading: is_yes || is_no && self.notice.is_some(),
        }
    }

    /// Whether it gives one of the answers, also of those that don't count yet.
    fn is_answer(&self, event: KeyEvent) -> bool {
        let is_it = |reply: &Reply| reply.code == event.code && event.modifiers.is_empty();
        event.code == KeyCode::Esc || self.all_replies().any(|(_, reply)| is_it(&reply))
    }

    fn read_first(&self) -> String {
        if self.is_only_read() {
            return "Read to the end, then you can close it.".into();
        }
        if self.notice.is_some() {
            return "Read to the end, then you can answer.".into();
        }
        format!("Read to the end, then you can choose “{}”.", self.yes.yes())
    }

    pub fn scroll_down(&mut self) {
        self.is_reading = true;
        self.unheard = None;
        let last = self.last_offset.get().unwrap_or(0);
        self.offset = (self.offset + 1).min(last);
    }

    pub fn scroll_up(&mut self) {
        self.is_reading = true;
        self.unheard = None;
        // The window may have grown since the last key.
        let last = self.last_offset.get().unwrap_or(0);
        self.offset = self.offset.min(last).saturating_sub(1);
    }

    /// The rows that it needs in a window of this width, of `most`.
    pub fn height(&self, width: u16, most: u16) -> u16 {
        self.wrap(width);
        let room = self.room(most);
        let lines = room.text + usize::from(room.has_gap) + self.all_replies().count();
        u16::try_from(lines + FIXED).unwrap_or(most).min(most)
    }

    fn room(&self, height: u16) -> Room {
        let rows = self.rows.borrow();
        let rows = rows.as_ref().map_or(0, |(_, rows)| rows.len());
        let taken = FIXED + self.all_replies().count();
        let room = usize::from(height).saturating_sub(taken);
        let has_gap = rows < room;
        Room {
            text: rows.min(room.max(1)),
            has_gap,
        }
    }

    /// Draws it into `area`, over the whole width. `waiting` more questions follow.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        theme: Theme,
        now: Timestamp,
        waiting: usize,
        hits: &Hits,
    ) {
        self.shown.note(now);
        self.wrap(area.width);
        let room = self.room(area.height);
        let rows = self.rows.borrow();
        let rows = rows.as_ref().map_or(&[][..], |(_, rows)| rows);
        let last = rows.len() - room.text;
        let offset = self.offset.min(last);
        self.last_offset.set(Some(last));
        if offset == last {
            self.read.set(true);
        }
        let shown = rows[offset..offset + room.text].to_vec();
        let mut lines = with_sign(shown, offset == 0, theme);
        lines.push(self.word(theme));

        let replies = self.replies();
        let chosen = self.chosen(&replies);
        let first = lines.len();
        let columns = below::columns(area.width);
        let is_chosen = |reply: &Reply| replies.get(chosen).is_some_and(|it| it.code == reply.code);
        // The place of those that have to wait stays free, so that nothing moves then.
        lines.extend(self.all_replies().map(|(counts, reply)| {
            let line = counts.then(|| line_of(&reply, is_chosen(&reply), columns, theme));
            line.unwrap_or_default()
        }));
        lines.extend(room.has_gap.then(Line::default));
        let hints = self.hints(offset, last, &replies);
        lines.push(hints.iter().flat_map(|hint| hint.draw(theme)).collect());
        let keys = lines.len() - 1;

        let title = match waiting {
            0 => "Please confirm".to_string(),
            more => format!("Please confirm ({more} more)"),
        };
        let inside = below::draw_lines(frame, area, &title, theme.warning(), lines);
        hits.add(area, Target::Pane(Pane::Dialog));
        hits.choose(inside);
        let mut rows = inside.rows().skip(first).peekable();
        let top = rows.peek().copied();
        if self.place.replace(top) != top {
            self.in_place.forget();
        }
        self.in_place.note(now);
        for ((_, reply), row) in self
            .all_replies()
            .zip(rows)
            .filter(|((counts, _), _)| *counts)
        {
            // The row between them is too large for a click that means nothing.
            let ends = [SIGNS + width(reply.what), width(&reply.key)];
            let gap = columns.saturating_sub(ends.iter().sum());
            let answer = || Some(Target::key(reply.code));
            hits.add_row(row, [(ends[0], answer()), (gap, None), (ends[1], answer())]);
            // A screen reader begins with the question, and reads the answers with the
            // arrows.
            if is_chosen(&reply) && self.cursor.get().is_some() && !self.is_reading {
                hits.choose(row);
            }
        }
        if let Some(row) = inside.rows().nth(keys) {
            place(hits, row, &hints);
        }
    }

    /// What stands between the text and the answers: why a key did nothing, or that there is
    /// more to read.
    fn word(&self, theme: Theme) -> Line<'static> {
        let is_read = self.was_read();
        match &self.unheard {
            None if !is_read => Line::styled(format!("  {}", self.read_first()), theme.dim()),
            None => Line::default(),
            Some(
                Unheard::Other
                | Unheard::TooSoon {
                    needs_reading: true,
                    ..
                },
            ) if !is_read => unheard::row(Some(&self.read_first()), theme),
            Some(Unheard::TooSoon { why, .. }) => unheard::row(Some(why), theme),
            Some(Unheard::Other) => {
                let enter = Hint::key("Enter", "", KeyCode::Enter);
                let keys = self
                    .replies()
                    .iter()
                    .map(Reply::hint)
                    .chain([enter])
                    .collect();
                let keys: Vec<Hint> = keys;
                unheard::row(Some(&unheard::others(&keys)), theme)
            }
        }
    }

    /// Wraps the text with its blank lines, unless that is done already.
    fn wrap(&self, width: u16) {
        let mut kept = self.rows.borrow_mut();
        if kept.as_ref().is_none_or(|(of, _)| *of != width) {
            let columns = below::columns(width).saturating_sub(SIGNS);
            let rows = self.paragraphs.iter().flat_map(|it| rows_of(it, columns));
            *kept = Some((width, rows.collect()));
        }
    }

    /// All answers, with whether they count already. The first one changes nothing.
    fn all_replies(&self) -> impl Iterator<Item = (bool, Reply)> {
        let (yes, no) = (self.yes.yes(), self.no());
        let can_say_no = self.notice.is_none() || self.was_read();
        let first = match self.yes {
            Answer::Seen(_) => Some(Reply {
                key: "Esc".into(),
                code: KeyCode::Esc,
                what: NOT_NOW,
            }),
            Answer::Replace => Some(Reply::letter(QUIT, "Keep it and quit")),
            _ => None,
        };
        let skip = self.undo().map(|_| Reply::letter(SKIP, "Skip"));
        let first = first.map(|reply| (true, reply));
        let yes = (self.was_read(), Reply::letter('y', yes));
        let no = (can_say_no, Reply::letter('n', no));
        let both = match self.yes {
            Answer::Seen(_) => [Some(yes), Some(no)],
            Answer::Known => [Some(yes), None],
            _ if self.yes.only_closes() => [Some(no), None],
            _ => [Some(no), Some(yes)],
        };
        first
            .into_iter()
            .chain(both.into_iter().flatten())
            .chain(skip.map(|reply| (true, reply)))
    }

    /// Those that count now.
    fn replies(&self) -> Vec<Reply> {
        let counts = self.all_replies().filter(|(counts, _)| *counts);
        counts.map(|(_, reply)| reply).collect()
    }

    /// Which one of these has the cursor.
    fn chosen(&self, replies: &[Reply]) -> usize {
        let is_it = |reply: &Reply| Some(reply.code) == self.cursor.get();
        replies.iter().position(is_it).unwrap_or(0)
    }

    /// The other keys that work now.
    fn hints(&self, offset: usize, last: usize, replies: &[Reply]) -> Vec<Hint> {
        let key = Hint::key;
        let can_scroll_up = offset > 0 && self.chosen(replies) == 0;
        let mut hints = match (offset < last, can_scroll_up) {
            (false, false) => vec![Hint::moves()],
            (reads_on, goes_back) => {
                let down = if reads_on { "Read on" } else { "Move" };
                let up = goes_back.then(|| key("Up", "Back up", KeyCode::Up));
                let down = key("Down", down, KeyCode::Down);
                [down].into_iter().chain(up).collect()
            }
        };
        if !replies.is_empty() {
            hints.push(key("Enter", "Choose", KeyCode::Enter));
            let no = match self.yes {
                Answer::Seen(_) => Some(NOT_NOW),
                Answer::Known => None,
                _ => Some(self.no()),
            };
            hints.extend(no.map(|no| key("Esc", no, KeyCode::Esc)));
        }
        hints
    }
}

fn line_of(reply: &Reply, is_chosen: bool, columns: usize, theme: Theme) -> Line<'static> {
    let room = columns.saturating_sub(SIGNS + 1 + width(&reply.key));
    let (sign, style) = if is_chosen {
        (CURSOR, theme.selected())
    } else {
        (" ", ratatui::style::Style::new())
    };
    Line::from(vec![
        Span::styled(sign, theme.here()),
        Span::raw(" "),
        Span::styled(pad(reply.what, room), style),
        Span::raw(" "),
        Span::styled(reply.key.clone(), theme.key()),
    ])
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

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;

    /// The screen with this question at this time, in a window of these columns.
    fn drawn(question: &Question, columns: u16, now: Timestamp) -> String {
        let backend = ratatui::backend::TestBackend::new(columns, 20);
        let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
        let draw = |frame: &mut Frame| {
            let hits = Hits::default();
            question.draw(frame, frame.area(), Theme::default(), now, 0, &hits);
        };
        terminal.draw(draw).expect("a drawing");
        terminal.backend().to_string()
    }

    /// Otherwise the end of the new words counts as read, although nobody saw how
    /// they begin.
    #[test]
    fn new_words_begin_at_the_top_whatever_came_before_they_were_drawn() {
        let lines = |count| vec!["A line about this.".to_string(); count];
        let start = Timestamp::UNIX_EPOCH;
        let mut question = Question::new(lines(60), Answer::Leave(Leaving::ForGood));
        drawn(&question, 80, start);
        question.say(lines(20));
        question.show_again();
        for _ in 0..30 {
            question.on_other_key(KeyCode::Down.into(), start);
            question.on_wheel(true);
        }
        drawn(&question, 80, start);
        assert!(!question.was_read());
    }

    /// The user has chosen a yes to something else.
    #[test]
    fn new_words_start_at_the_harmless_answer_again() {
        let words = |text: &str| vec![text.to_string()];
        let start = Timestamp::UNIX_EPOCH;
        let mut question = Question::new(words("Stop one?"), Answer::Leave(Leaving::ForGood));
        drawn(&question, 80, start);
        let later = start + SignedDuration::from_secs(1);
        question.on_other_key(KeyCode::Down.into(), later);
        assert!(drawn(&question, 80, later).contains("❯ Quit"));
        question.say(words("Stop two?"));
        question.show_again();
        assert!(drawn(&question, 80, start).contains("❯ Not now"));
    }

    #[test]
    fn a_narrower_window_cuts_nothing_from_the_text() {
        let text = format!("{}This is the end.", "A word and one more. ".repeat(3));
        let question = Question::new(vec![text], Answer::Leave(Leaving::ForGood));
        let start = Timestamp::UNIX_EPOCH;
        assert!(drawn(&question, 120, start).contains("end."));
        assert!(drawn(&question, 80, start).contains("end."));
    }
}
