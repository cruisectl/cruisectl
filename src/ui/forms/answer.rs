//! What the user tells an agent that builds a story by itself.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use super::fields::{EDIT, Fields};
use super::noted::NoteList;
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep};
use crate::domain::folder_changes::FolderOwner;
use crate::domain::work::{MessageIs, Noted, UserWish, WorkId, WorkRequest, WorkView};
use crate::domain::{BAR, Content, NotedBranch, NotesOf, ReviewDraft, Snapshot, Subject, quoted};
use crate::protocol::DraftRequest;
use crate::ui::app::hints::Hint;
use crate::ui::screens::View;
use crate::ui::screens::words::POINT;
use crate::ui::text::{clean, wrap_quoted};

const MOST: usize = 10_000;
const NOT_READ: &str = "Wait until your notes are here.";
const OTHER_NOTES: &str = "Your notes have changed meanwhile. Look at them again.";
const OTHER_TEXT: &str = "Your text has changed meanwhile. Send it again.";
const OTHER_BOTH: &str =
    "The question and your notes have changed. Look at both, then send it again.";
const EMPTY: &str = "Write something first.";
const OTHER: &str = "The question is another one now. Read it, then send your answer again.";
const NO_QUESTION: &str = "It asks nothing now. Send this only if something should still change.";
const NOT_NOW: &str = "It takes no answer now. Ctrl+e opens your text in an editor, to copy it.";
/// The rows for the title, the problem, the row that sends it, the keys and a blank one.
const FIXED_ROWS: u16 = 5;
/// The name of the only field.
const TEXT: &str = "Text";
const SEND: &str = "Send";
/// However long the question is, the answer gets so many.
const ROWS_OF_TEXT: u16 = 4;
/// Unless notes on lines go along, which are always for the code.
const ABOUT_ANSWER: &str = "This text only tells the agent how to answer. Say what to change in \
    the code once this step is done.";
const TOO_LONG: &str = "An answer has at most 10,000 characters. Make it shorter.";

#[derive(Debug)]
struct AnswerForm {
    work: WorkId,
    /// Its work folder, if the notes are about that.
    folder: Option<Subject>,
    /// Since when the work was as the user has seen it.
    seen: Timestamp,
    /// Its name, which is safe to show.
    story: String,
    title: String,
    /// In lines. Those of others have a bar.
    about: Vec<String>,
    message_is: MessageIs,
    /// The first visible row of them, and the last one that can be the first.
    top: Cell<usize>,
    last_top: Cell<usize>,
    /// How many rows of them are visible.
    room: Cell<usize>,
    notes: NoteList,
    /// What it wanted to send before it read the notes again.
    sent_before: Option<Box<SentBefore>>,
    /// Only the text, and the row that sends it. While they rest, the notes have the keys.
    text: Fields,
    problem: Option<&'static str>,
    /// The engine has refused the answer, and nothing newer is known since.
    is_refused: bool,
    /// Whether the work takes an answer, as far as is known.
    is_open: bool,
}

#[derive(Debug)]
struct SentBefore {
    request: WorkRequest,
    notes: Vec<Noted>,
    /// What the user has to know of the work since then.
    news: Option<&'static str>,
}

/// Under which branch the user has notes on its files that it can get, as long as it has no pull
/// request. Without any, nobody has to wait for a look at the folder.
pub fn noted_folder(work: &WorkView, s: &Snapshot) -> Option<NotedBranch> {
    let branch = NotedBranch::new(&work.repo, &work.branch);
    let of = NotesOf::Folder(branch.clone());
    let has_notes = || s.reviews.iter().any(|draft| draft.of == of);
    let has_built = work.pr.is_none() && !work.phase.is_before_build();
    (has_built && has_notes()).then_some(branch)
}

pub fn open(work: &WorkView, s: &Snapshot) -> Box<dyn Form> {
    let story = clean(&s.story_of_work(work));
    let pr = s.prs.iter().find(|pr| Some(&pr.id) == work.pr.as_ref());
    let head = pr.map(|pr| &pr.head);
    let branch = noted_folder(work, s);
    let owner = Subject::FolderChanges(FolderOwner::Work(work.id));
    Box::new(AnswerForm {
        work: work.id,
        folder: branch.as_ref().map(|_| owner),
        seen: work.since,
        title: title(work, &story),
        story,
        about: question(work),
        message_is: work.message_is,
        top: Cell::default(),
        last_top: Cell::default(),
        room: Cell::new(1),
        notes: match branch {
            Some(branch) => NoteList::in_folder(branch),
            None => NoteList::new(work.pr.as_ref(), head),
        },
        sent_before: None,
        text: Fields::default()
            .long_or(TEXT, "", "Say what the agent should do.")
            .and_send(),
        problem: None,
        is_refused: false,
        is_open: true,
    })
}

fn title(work: &WorkView, story: &str) -> String {
    let agent = work.agent.as_deref().map_or("the agent".into(), clean);
    match work.hold {
        Some(_) => format!("Answer {agent} about {story}"),
        None => format!("Tell {agent} what to change in {story}"),
    }
}

/// All of what a work asks, in lines that are safe to show. Those that an agent or another
/// program wrote have a bar, or they could pass for words of ours.
pub fn question(work: &WorkView) -> Vec<String> {
    let Some(hold) = &work.hold else {
        return Vec::new();
    };
    let details = hold.details().into_iter();
    let details = details.map(|text| format!("{POINT}{}", clean(&text)));
    [clean(&hold.to_string())]
        .into_iter()
        .chain(details)
        .chain(marked(&hold.unsaid()))
        .collect()
}

/// These texts of others in lines, each behind a bar.
pub fn marked(texts: &[String]) -> Vec<String> {
    let lines = |text: &String| {
        let text = quoted(text);
        text.lines().map(clean_line).collect::<Vec<_>>()
    };
    texts.iter().flat_map(lines).collect()
}

/// The bar of a blank line ends with a space.
fn clean_line(line: &str) -> String {
    let text = line.strip_prefix(BAR).unwrap_or(line);
    format!("{BAR}{}", clean(text))
}

impl AnswerForm {
    /// Shows what the work asks now, and forgets the old question. The answer stays.
    fn renew(&mut self, work: Option<&WorkView>) {
        let open = work.filter(|work| work.can_be_told());
        self.is_open = open.is_some();
        self.text.let_send(self.is_open);
        self.about = open.map(question).unwrap_or_default();
        self.top.set(0);
        if let Some(work) = open {
            self.seen = work.since;
            self.title = title(work, &self.story);
            self.message_is = work.message_is;
            self.is_refused = false;
        }
        let news = Some(match open.map(|work| &work.hold) {
            Some(Some(_)) => OTHER,
            Some(None) => NO_QUESTION,
            None => NOT_NOW,
        });
        self.problem = news;
        if let Some(before) = &mut self.sent_before {
            before.news = news;
        }
    }

    /// The rows of the question that are visible. The rest is one key away.
    fn visible(&self, area: Rect) -> Vec<String> {
        let columns = usize::from(area.width);
        let is_about_answer = self.is_open && self.message_is == MessageIs::AboutAnswer;
        let is_only_text = self.notes.chosen().is_empty();
        let hint = (is_about_answer && is_only_text).then_some(ABOUT_ANSWER);
        let lines = self.about.iter().map(String::as_str).chain(hint);
        let rows = lines.flat_map(|line| wrap_quoted(line, columns));
        let rows: Vec<String> = rows.collect();
        let room = area.height.saturating_sub(FIXED_ROWS + ROWS_OF_TEXT);
        let room = usize::from(room).saturating_sub(self.notes.height());
        let room = room.max(1);
        self.room.set(room);
        self.last_top.set(rows.len().saturating_sub(room));
        self.top.set(self.top.get().min(self.last_top.get()));
        rows.into_iter().skip(self.top.get()).take(room).collect()
    }

    fn hints(&self) -> Vec<Hint> {
        let top = self.top.get();
        let below = top < self.last_top.get();
        let first = [
            self.text.send_hint(SEND),
            below.then(|| hint("PgDn", "Read on", KeyCode::PageDown)),
            (top > 0).then(|| hint("PgUp", "Back", KeyCode::PageUp)),
            self.text
                .is_resting()
                .then(|| hint("Space", self.notes.verb(), KeyCode::Char(' '))),
        ];
        let first = first.into_iter().flatten();
        let last = hint("Esc", "Cancel", KeyCode::Esc);
        first.chain(self.text.hints()).chain([last]).collect()
    }

    fn send(&mut self) -> FormStep {
        if !self.is_open {
            self.problem = Some(NOT_NOW);
            return FormStep::Stay;
        }
        if self.notes.is_awaited() {
            self.problem = Some(NOT_READ);
            return FormStep::Stay;
        }
        let request = match self.request() {
            Ok(request) => request,
            Err(why) => {
                self.problem = Some(why);
                return FormStep::Stay;
            }
        };
        self.problem = None;
        // The engine has refused it. That can be because of a note that has changed.
        let notes = self.notes.chosen();
        if self.is_refused
            && let Some(again) = self.notes.read_again()
        {
            self.sent_before = Some(Box::new(SentBefore {
                request,
                notes,
                news: None,
            }));
            return FormStep::Draft(again);
        }
        FormStep::Tell(Box::new(request))
    }

    fn request(&self) -> Result<WorkRequest, &'static str> {
        let text = self.text.text(TEXT).trim();
        let notes = self.notes.chosen();
        if text.is_empty() && notes.is_empty() {
            return Err(EMPTY);
        } else if text.chars().count() > MOST {
            return Err(TOO_LONG);
        }
        let text = text.into();
        Ok(WorkRequest::Tell {
            work: self.work,
            seen: self.seen,
            what: if notes.is_empty() {
                UserWish::SendBack(text)
            } else {
                UserWish::SendNotes { text, notes }
            },
        })
    }
}

impl Form for AnswerForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let about = self.visible(area);
        let page = Page {
            title: &self.title,
            about: &about,
            least_inside: LEAST_INSIDE,
            problem: self.problem,
            send: self.text.send_row(SEND),
            hints: &self.hints(),
        };
        let area = page.draw(frame, area, view);
        let height = u16::try_from(self.notes.height()).unwrap_or(u16::MAX);
        let parts = [Constraint::Length(height), Constraint::Fill(1)];
        let [notes, text] = Layout::vertical(parts).areas(area);
        self.notes.draw(frame, notes, self.text.is_resting(), view);
        self.text.draw(frame, text, view);
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.text.sends(key)
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        if self.text.sends(key) {
            return self.send();
        }
        if key == EDIT {
            return FormStep::Edit(self.text.text(TEXT).into());
        }
        if key.code == KeyCode::Esc {
            return FormStep::Close;
        }
        // A row stays, so that nobody loses the place.
        let page = self.room.get().saturating_sub(1).max(1);
        let top = self.top.get();
        match key.code {
            KeyCode::PageDown => self.top.set((top + page).min(self.last_top.get())),
            KeyCode::PageUp => self.top.set(top.saturating_sub(page)),
            KeyCode::Tab | KeyCode::BackTab if !self.notes.is_empty() => {
                self.text.on_tab_beside(key);
                return FormStep::Stay;
            }
            _ if self.text.is_resting() => {
                self.notes.on_key(key);
                self.problem = None;
                return FormStep::Stay;
            }
            _ => {}
        }
        let before = self.text.text(TEXT).len();
        self.text.on_key(key);
        if self.text.text(TEXT).len() != before {
            self.problem = None;
        }
        FormStep::Stay
    }

    /// The keys stay where they are, so that nobody types into nothing.
    fn on_choice(&mut self, id: &str, is_double: bool) -> FormStep {
        if !is_double {
            self.notes.on_choice(id);
            self.problem = None;
        }
        FormStep::Stay
    }

    fn first_draft(&self) -> Option<DraftRequest> {
        self.notes.request()
    }

    fn on_draft(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        let next = self.notes.take(answer);
        if self.text.is_resting() && self.notes.is_empty() {
            self.text.begin();
        }
        self.problem = None;
        let Some(before) = self.sent_before.take() else {
            return next;
        };
        // Only what the user has seen goes to the agent.
        let has_same_notes = self.notes.chosen() == before.notes;
        self.problem = Some(match before.news {
            Some(NOT_NOW) => NOT_NOW,
            Some(_) if !has_same_notes => OTHER_BOTH,
            Some(news) => news,
            None if !has_same_notes => OTHER_NOTES,
            None if self.request().is_ok_and(|now| now == before.request) => {
                self.problem = None;
                return FormStep::Tell(Box::new(before.request));
            }
            None => OTHER_TEXT,
        });
        // A closed form still waits for the work to take an answer.
        self.is_refused = !self.is_open;
        next
    }

    fn on_look(&mut self, content: &Content) {
        match content {
            Content::Changes(changes) => self.notes.look(changes),
            // On another branch, the lines say nothing about these notes.
            Content::FolderChanges(Some(found)) => {
                let of = NotesOf::Folder(found.noted_branch());
                if self.notes.of() == Some(&of) {
                    self.notes.look(&found.changes);
                }
            }
            _ => {}
        }
    }

    /// Only the files tell where the lines of the notes are by now.
    fn first_look(&self) -> Option<Subject> {
        self.folder.clone()
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.text.on_point(text, limit, column);
    }

    fn on_paste(&mut self, text: &str) {
        self.text.paste_long(text);
        self.problem = None;
    }

    fn on_text(&mut self, text: String) {
        self.text.edited(text);
        self.problem = None;
    }

    fn has_unkept_text(&self) -> bool {
        !self.text.text(TEXT).trim().is_empty()
    }

    fn on_refusal(&mut self) {
        self.is_refused = true;
    }

    fn on_works(&mut self, works: &[WorkView]) -> bool {
        let work = works.iter().find(|work| work.id == self.work);
        let is_as_seen = work.is_some_and(|work| work.since == self.seen && work.can_be_told());
        let is_still_closed = !self.is_open && !work.is_some_and(WorkView::can_be_told);
        if !self.is_refused || is_as_seen || is_still_closed {
            return false;
        }
        self.renew(work);
        true
    }

    fn waits_for(&self) -> &'static str {
        "Waiting for the engine."
    }
}
