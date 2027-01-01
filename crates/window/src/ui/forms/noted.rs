//! The user's notes on lines, as a list from which they take some along to the agent.

use std::cell::Cell;
use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use uuid::Uuid;

use super::FormStep;
use super::fields::one_row;
use crate::domain::work::Noted;
use crate::domain::{
    Changes, GivenNote, LinesSince, NotedBranch, NotesOf, PrId, ReviewDraft, Sha, Subject,
};
use crate::protocol::DraftRequest;
use crate::ui::hits::Target;
use crate::ui::screens::View;
use crate::ui::screens::detail::shorten::fit_path;
use crate::ui::signs::CURSOR;
use crate::ui::text::{fit, width};

/// Beside a text of the user.
const MOST_ROWS: usize = 4;
const UNREAD: &str = "Your notes on lines can't be read, so they stay here.";
/// So many columns of a note are always there, so that no two rows look the same.
const START: usize = 24;

#[derive(Debug, Default)]
pub struct NoteList {
    /// `None` if there can't be any yet, and until a work folder has told its branch.
    of: Option<NotesOf>,
    /// Its newest commit, or what the files of the work folder are now, as far as is known.
    head: Option<Sha>,
    state: State,
    /// The same at the lines where they are now. A line can come back, so each look starts from
    /// where the engine has them.
    placed: Option<Box<ReviewDraft>>,
    /// The newest that is known of them, to find the lines again.
    changes: Option<Box<Changes>>,
    /// What the user has said about some of them. The others go along if they fit.
    choices: HashMap<Uuid, bool>,
    cursor: usize,
    top: Cell<usize>,
    /// If it is for an agent in a terminal: it also has those that one got, and all the room.
    terminal: Option<Uuid>,
}

struct Entry {
    one: Noted,
    /// What is known about a note that an agent got already.
    given: Option<String>,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Asked,
    Unread,
    Here(Option<Box<ReviewDraft>>),
}

impl NoteList {
    pub fn new(pr: Option<&PrId>, head: Option<&Sha>) -> Self {
        Self {
            of: pr.cloned().map(Into::into),
            head: head.cloned(),
            state: if pr.is_some() {
                State::Asked
            } else {
                State::Here(None)
            },
            ..Self::default()
        }
    }

    /// For an agent that works by itself and has no pull request yet. Its branch is known.
    pub fn in_folder(branch: NotedBranch) -> Self {
        Self {
            of: Some(NotesOf::Folder(branch)),
            ..Self::default()
        }
    }

    /// With those that an agent in a terminal got already.
    pub fn for_terminal(session: Uuid, pr: &PrId, head: Option<&Sha>) -> Self {
        Self {
            terminal: Some(session),
            ..Self::new(Some(pr), head)
        }
    }

    /// The same for a work folder. [`Self::is_new_folder`] says when to ask for them.
    pub fn for_terminal_in_folder(session: Uuid) -> Self {
        Self {
            terminal: Some(session),
            ..Self::default()
        }
    }

    /// Whether the notes have to be read because the folder is at this branch now.
    pub fn is_new_folder(&mut self, branch: NotedBranch) -> bool {
        let of = Some(NotesOf::Folder(branch));
        if self.of == of {
            return false;
        }
        self.of = of;
        self.state = State::Asked;
        true
    }

    pub fn of(&self) -> Option<&NotesOf> {
        self.of.as_ref()
    }

    pub fn request(&self) -> Option<DraftRequest> {
        self.of.clone().map(DraftRequest::Read)
    }

    /// Asks for them once more. Returns nothing if there can't be any.
    pub fn read_again(&mut self) -> Option<DraftRequest> {
        let request = self.request()?;
        self.state = State::Asked;
        Some(request)
    }

    pub fn is_awaited(&self) -> bool {
        matches!(self.state, State::Asked)
    }

    /// What came from the engine. If the notes are about an older commit, the changes have to
    /// tell where they belong now.
    pub fn take(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        self.state = match answer {
            Ok(draft) => State::Here(draft.cloned().map(Box::new)),
            Err(_) => State::Unread,
        };
        self.find_places();
        self.cursor = self.cursor.min(self.all().len().saturating_sub(1));
        let must_look = !self.is_placed() || self.has_older_given();
        match &self.of {
            Some(NotesOf::Pr(pr)) if must_look => FormStep::Look(Subject::Changes(pr.clone())),
            // The form looks at a work folder all the time.
            _ => FormStep::Stay,
        }
    }

    pub fn look(&mut self, changes: &Changes) {
        self.head = Some(changes.head.clone());
        self.changes = Some(Box::new(changes.clone()));
        self.find_places();
    }

    fn find_places(&mut self) {
        self.placed = match (&self.state, &self.changes) {
            (State::Here(Some(draft)), Some(changes)) => {
                Some(Box::new((**draft).clone().moved_to(changes)))
            }
            _ => None,
        };
    }

    fn draft(&self) -> Option<&ReviewDraft> {
        match &self.state {
            State::Here(draft) => self.placed.as_deref().or(draft.as_deref()),
            State::Asked | State::Unread => None,
        }
    }

    /// Whether the notes are about the newest commit.
    fn is_placed(&self) -> bool {
        self.draft()
            .is_none_or(|draft| Some(&draft.head) == self.head.as_ref())
    }

    /// Only the newest changes can tell what became of their lines.
    fn has_older_given(&self) -> bool {
        let given = self.draft().map_or(&[][..], |draft| &draft.given);
        self.terminal.is_some() && given.iter().any(|given| given.commit != self.head)
    }

    /// The newest first.
    fn given(&self) -> Vec<Entry> {
        let given = self.draft().filter(|_| self.terminal.is_some());
        let given = given.map_or(&[][..], |draft| &draft.given);
        let entry = |given: &GivenNote| {
            let is_here = given.commit.is_some() && given.commit == self.head;
            let changes = self.changes.as_ref().filter(|_| !is_here);
            let since = changes.and_then(|changes| given.since(changes));
            let lines = match since {
                None => "",
                Some(LinesSince::Same(_)) => ", lines the same",
                Some(LinesSince::MayHaveChanged) => ", lines may have changed",
                Some(LinesSince::NotInChange) => ", lines not in the change",
                Some(LinesSince::FileNotInChange) => ", file not in the change",
            };
            let is_its = given.session == self.terminal;
            let to = if is_its { "" } else { " to an earlier session" };
            let one = match (since, changes) {
                // It goes with the place that its lines have now.
                (Some(LinesSince::Same(note)), Some(changes)) => Noted {
                    note: *note,
                    commit: Some(changes.head.clone()),
                    may_not_fit: false,
                    is_wanted: false,
                },
                _ => Noted {
                    note: given.note.clone(),
                    commit: given.commit.clone(),
                    may_not_fit: !is_here,
                    is_wanted: false,
                },
            };
            Entry {
                one,
                given: Some(format!(" (given{to}{lines})")),
            }
        };
        given.iter().rev().map(entry).collect()
    }

    /// Those with a line first, and at the end those that an agent got already.
    fn all(&self) -> Vec<Entry> {
        let new = self.new_ones().into_iter();
        let new = new.map(|one| Entry { one, given: None });
        new.chain(self.given()).collect()
    }

    fn new_ones(&self) -> Vec<Noted> {
        let Some(draft) = self.draft() else {
            return Vec::new();
        };
        let is_placed = self.is_placed();
        let lines = draft.lines.iter().map(|note| Noted {
            note: note.clone(),
            commit: Some(draft.head.clone()),
            may_not_fit: !is_placed,
            is_wanted: false,
        });
        let lost = draft.lost.iter().map(|note| Noted {
            note: note.clone(),
            commit: None,
            may_not_fit: true,
            is_wanted: false,
        });
        lines.chain(lost).collect()
    }

    fn goes(&self, entry: &Entry) -> bool {
        let choice = self.choices.get(&entry.one.note.id);
        let is_new = entry.given.is_none() && !entry.one.may_not_fit;
        choice.copied().unwrap_or(is_new)
    }

    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    /// Those that go along.
    pub fn chosen(&self) -> Vec<Noted> {
        let chosen = self.all().into_iter().filter(|entry| self.goes(entry));
        chosen.map(|entry| entry.one).collect()
    }

    fn toggle(&mut self, entry: &Entry) {
        let goes = self.goes(entry);
        self.choices.insert(entry.one.note.id, !goes);
    }

    /// The one at the cursor, if an agent got it already.
    pub fn given_at_cursor(&self) -> Option<Uuid> {
        let all = self.all();
        let entry = all.get(self.cursor).filter(|entry| entry.given.is_some());
        entry.map(|entry| entry.one.note.id)
    }

    /// When an agent got those that it has.
    pub fn given_at(&self) -> HashMap<Uuid, Timestamp> {
        let given = self.draft().map_or(&[][..], |draft| &draft.given);
        given.iter().map(|one| (one.note.id, one.at)).collect()
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        let all = self.all();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.cursor = (self.cursor + 1).min(all.len().saturating_sub(1));
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(one) = all.get(self.cursor) {
                    self.toggle(one);
                }
            }
            _ => {}
        }
    }

    pub fn on_choice(&mut self, id: &str) {
        let all = self.all();
        if let Some(at) = all
            .iter()
            .position(|entry| entry.one.note.id.to_string() == id)
        {
            self.cursor = at;
            self.toggle(&all[at]);
        }
    }

    /// What the key at the cursor does.
    pub fn verb(&self) -> &'static str {
        let all = self.all();
        match all.get(self.cursor) {
            Some(one) if self.goes(one) => "Leave out",
            _ => "Take along",
        }
    }

    /// How many rows it takes, with a blank one below.
    pub fn height(&self) -> usize {
        match (&self.state, self.all().len()) {
            (State::Unread, _) => 2,
            (_, 0) => 0,
            (_, count) if self.terminal.is_some() => count + 2,
            (_, count) => count.min(MOST_ROWS) + 2,
        }
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, has_focus: bool, view: &View) {
        let columns = usize::from(area.width);
        let mut rows = area.rows();
        let mut next = |line: Line<'static>| {
            let row = rows.next()?;
            frame.render_widget(line, row);
            Some(row)
        };
        if matches!(self.state, State::Unread) {
            next(Line::styled(fit(UNREAD, columns), view.theme.warning()));
            return;
        }
        let all = self.all();
        if all.is_empty() {
            return;
        }
        let count = all.iter().filter(|one| self.goes(one)).count();
        let title = format!("Your notes on lines, {count} of {} go along:", all.len());
        next(Line::styled(fit(&title, columns), view.theme.dim()));
        let most = if self.terminal.is_some() {
            usize::from(area.height).saturating_sub(1).max(1)
        } else {
            MOST_ROWS
        };
        let first = self.top.get().min(self.cursor);
        let first = first.max((self.cursor + 1).saturating_sub(most));
        self.top.set(first);
        for (at, one) in all.iter().enumerate().skip(first).take(most) {
            let is_chosen = has_focus && at == self.cursor;
            let text = self.row(one, columns.saturating_sub(1));
            let line = if is_chosen {
                let text = Span::styled(text, view.theme.selected());
                Line::from(vec![Span::styled(CURSOR, view.theme.key()), text])
            } else {
                Line::raw(format!(" {text}"))
            };
            let Some(row) = next(line) else { return };
            view.hits
                .add(row, Target::Choice(one.one.note.id.to_string()));
            if is_chosen {
                view.hits.choose(row);
            }
        }
    }

    fn row(&self, entry: &Entry, columns: usize) -> String {
        let one = &entry.one;
        let mark = if self.goes(entry) { "[x]" } else { "[ ]" };
        let room = columns.saturating_sub(mark.len() + 1);
        let body = one_row(&one.note.body, room);
        let doubt = entry.given.as_deref().unwrap_or_else(|| one.doubt());
        let place = one.note.place();
        let (path, line) = place.rsplit_once(':').unwrap_or((&place, ""));
        // The end of a path tells more than its start.
        let others = width(line) + width(doubt) + 2 + width(&body).min(START);
        let path = fit_path(path, room.saturating_sub(others));
        let text = format!("{path}:{line}{doubt} {body}");
        format!("{mark} {}", fit(&text, room))
    }
}
