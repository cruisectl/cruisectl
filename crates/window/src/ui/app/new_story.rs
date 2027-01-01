//! Writing a new story or a change of one: the form, what the engine says about it, and the
//! stories that Jira doesn't have yet.

mod ai;
mod answers;
mod edit;
mod improve;
mod saving;
mod unsaved;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use uuid::Uuid;

pub(super) use self::ai::AiStories;
pub(super) use self::edit::{NOT_HERE, tell_replaced};
use self::saving::{Carried, Keeping, Offer};
use super::dialogs::Dialog;
use super::front::{Around, Front, around};
use super::hints::{Hint, place};
use super::kept::{GONE, Rest, rest_of_edit, rest_of_story, wait_for_save};
use super::questions::Question;
use super::shown::Shown;
use super::{App, Effect, Engine};
use crate::domain::noticed::NoticedPart;
use crate::domain::{AiRequest, JiraAccount, Snapshot, StoryKey, StoryPage, StoryRequest, Subject};
use crate::protocol::ToEngine;
use crate::ui::browser::address;
use crate::ui::hits::Hits;
use crate::ui::screens::new_story::{Form, Wish, draw_frame};
use crate::ui::screens::repos::ReposScreen;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

const LOADING: &str = "Asking Jira what a new story needs...";
const WAITING: &str = "One moment...";
const KEPT: &str = "Kept as a draft. It's in :backlog, or on the board in its sprint.";
const KEPT_IN_LIST: &str = "Kept as a draft. It's in :backlog.";
const NOT_KEPT: &str = "The engine isn't running, so the last words aren't saved. Restart it \
                        with Ctrl+r, or throw the story away with Ctrl+x.";
const ON_ITS_WAY: &str = "This story is on its way to Jira.";
/// Short enough for a small window.
const UNKNOWN: &str = "It's unclear whether the story was created. Look at the board first.";

/// What the window knows about stories that Jira doesn't have yet, and about changes of others.
#[derive(Debug, Default)]
pub(super) struct NewStories {
    /// What the engine hasn't answered.
    asked: Vec<Asked>,
    pub ai: AiStories,
    /// How many drafts of other accounts the user has heard of.
    elsewhere: usize,
}

/// [`NewStories`] with what they need of the window, for one command.
pub(super) struct StoryPart<'a> {
    mine: &'a mut NewStories,
    around: Around<'a>,
    /// Whether the engine still saves a comment whose form has closed. It has the same message
    /// as a story.
    is_saving_post: bool,
}

/// What comes next after a key or a click. Only the window can do some of it.
#[derive(Debug)]
pub(super) enum StoryNext {
    Do(Vec<Effect>),
    AskAi(Option<JiraAccount>, Box<AiRequest>),
    RestartEngine,
    /// Open this address, which the engine gave for the story with this name.
    Browse {
        name: String,
        url: String,
    },
}

/// The box in which a story is written.
#[derive(Debug)]
pub(super) struct Writing {
    /// Whose story it is. It never goes to another account.
    account: Option<JiraAccount>,
    /// The story of Jira that is edited, `None` for a new one.
    edits: Option<StoryKey>,
    /// `None` until Jira has said what it wants.
    form: Option<Form>,
    /// The repo or project and the work type that the form began with. Others alone make no
    /// draft.
    first_place: Option<(String, String)>,
    /// The question whose answer the user has to wait for.
    waits_for: Option<u64>,
    /// The last save on its way.
    keeping: Option<Keeping>,
    kept_at: Option<Timestamp>,
    /// The versions of the draft that this window knows, the newest last.
    seen: Vec<Uuid>,
    carried: Vec<Carried>,
    /// What agents noticed that this story is about.
    noticed: Option<NoticedPart>,
    offer: Option<Offer>,
    /// Whether there is something new to save, and whether there ever was.
    is_dirty: bool,
    is_typed: bool,
    /// Whether the user knows what is wrong with the text.
    is_agreed: bool,
    shown: Shown,
}

/// A question about a new story that the engine hasn't answered.
#[derive(Debug)]
pub(super) struct Asked {
    ask: u64,
    /// Whose data the answer is about.
    account: Option<JiraAccount>,
    what: What,
    /// How the user knows the story.
    name: String,
    /// The new story that it saves or sends, or the change.
    draft: Option<Uuid>,
    /// The story of Jira that it is about, `None` for a new one.
    edits: Option<StoryKey>,
    /// What to say once the text is saved, if its form has closed meanwhile.
    kept: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    Page,
    Keep,
    Send,
    /// Sends this story again.
    Anyway(Uuid),
    /// Rejects a suggestion, or takes that back.
    Idea,
    /// Lets an AI write, or check a story.
    Ai,
    /// Deletes the story that an AI wrote from this draft.
    Back(Uuid),
    /// Puts away a part of what an AI said about a pull request, or brings it back.
    Said(Subject),
    Other,
}

/// What the user said yes to.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Yes {
    /// Send it in spite of these problems.
    Agree,
    /// The whole team may see it. `edits` if it is a change of a story that is there.
    Confirm {
        edits: bool,
    },
    ThrowAway,
    /// Send this story again, and the whole team may see it.
    CreateAnyway(Uuid),
    /// Send this request, which has all that the question named. It throws a story away, or
    /// calls a newer one ready.
    Send(Box<StoryRequest>),
    /// What the user's editor left.
    UseText,
    /// Edit this story once more.
    EditAgain(StoryKey),
    /// Go on with the form that is open. There is no other answer.
    GoOn,
    /// The texts of this request may go to the AI program.
    LetAi(u64),
    /// The program may check all these stories, which costs something each time.
    CheckStories(u64),
    /// Delete the story that was made from this draft.
    TakeBack(Uuid),
    /// Send this change of an AI, which the question shows, with the account that it's for.
    SaveImproved(Option<JiraAccount>, Box<StoryPage>),
}

impl Writing {
    fn new(
        account: Option<JiraAccount>,
        edits: Option<StoryKey>,
        ask: u64,
        is_typed: bool,
    ) -> Self {
        Self {
            account,
            edits,
            form: None,
            first_place: None,
            waits_for: Some(ask),
            keeping: None,
            seen: Vec::new(),
            carried: Vec::new(),
            noticed: None,
            offer: None,
            kept_at: None,
            is_dirty: false,
            is_typed,
            is_agreed: false,
            shown: Shown::default(),
        }
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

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
        if let Some(form) = &self.form {
            form.draw(frame, body, theme, waiting, hits);
        } else {
            let (title, text) = self.while_loading();
            let inside = draw_frame(frame, body, theme, &title);
            frame.render_widget(text, inside);
            let close = [Hint::key("Esc", "Close", KeyCode::Esc)];
            if let Some(row) = inside.rows().next_back() {
                let line: Line = close.iter().flat_map(|hint| hint.draw(theme)).collect();
                frame.render_widget(line, row);
                place(hits, row, &close);
            }
        }
    }

    fn change(&mut self) {
        self.is_dirty = true;
        self.is_typed = true;
        self.is_agreed = false;
    }

    /// Nobody will answer any more. `false` if there is nothing to go on with.
    pub fn lose_engine(&mut self) -> bool {
        self.waits_for = None;
        self.lose_answers();
        self.is_dirty = self.is_typed;
        let form = self.form.as_mut();
        form.map(|form| form.is_alone = true).is_some()
    }
}

impl StoryNext {
    fn nothing() -> Self {
        Self::Do(Vec::new())
    }
}

impl NewStories {
    /// Whether the engine still saves the text of a closed form.
    pub fn is_saving(&self) -> bool {
        self.asked.iter().any(|asked| asked.kept.is_some())
    }

    /// Another account has other drafts.
    pub fn forget_elsewhere(&mut self) {
        self.elsewhere = 0;
    }
}

impl App {
    pub(super) fn story_part(&mut self) -> StoryPart<'_> {
        StoryPart {
            is_saving_post: self.posts.is_saving(),
            mine: &mut self.new_stories,
            around: around!(self),
        }
    }

    pub(super) fn go_on_with_story(&mut self, next: StoryNext) -> Vec<Effect> {
        match next {
            StoryNext::Do(effects) => effects,
            StoryNext::AskAi(account, request) => self.send_to_ai(account, *request),
            StoryNext::RestartEngine if self.can_restart() => self.on_restart_key(),
            StoryNext::RestartEngine => Vec::new(),
            // It is only opened if it is on the user's site.
            StoryNext::Browse { name, url } => self.browse(&name, |site| address(&url, site)),
        }
    }

    /// Starts a new story, for the key and for `:new`.
    pub(super) fn write_story(&mut self) -> Vec<Effect> {
        let noticed = self.noticed_here();
        let guide = self.open_repos().and_then(ReposScreen::lacks_guide);
        let request = if let Some(repo) = guide {
            StoryRequest::ForGuide { repo }
        } else if noticed.is_empty() {
            StoryRequest::Start { sprint: None }
        } else {
            StoryRequest::FromNoticed { noticed }
        };
        self.story_part().open_form(request, false, "The new story")
    }
}

impl StoryPart<'_> {
    fn open_form(&mut self, request: StoryRequest, is_typed: bool, name: &str) -> Vec<Effect> {
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        let account = self.around.account();
        let edits = match &request {
            StoryRequest::Edit { key } => Some(key.clone()),
            _ => None,
        };
        let effect = self.ask(account.clone(), request, What::Page, name);
        let writing = Writing::new(account, edits, self.around.front.last_ask, is_typed);
        self.around
            .front
            .dialogs
            .push_front(Dialog::Story(Box::new(writing)));
        vec![effect]
    }

    /// Whether the engine still saves the text of a closed form, or of a comment.
    fn is_saving(&self) -> bool {
        self.mine.is_saving() || self.is_saving_post
    }

    fn ask(
        &mut self,
        account: Option<JiraAccount>,
        request: StoryRequest,
        what: What,
        name: &str,
    ) -> Effect {
        let ask = self.around.front.next_ask();
        let (draft, edits) = match &request {
            StoryRequest::Edit { key } => (None, Some(key.clone())),
            StoryRequest::Keep { id, typing, .. } | StoryRequest::Send { id, typing, .. } => {
                (Some(*id), typing.edits.clone())
            }
            _ => (None, None),
        };
        self.mine.asked.push(Asked {
            draft,
            edits,
            ask,
            account: account.clone(),
            what,
            name: clean(name),
            kept: None,
        });
        Effect::Send(ToEngine::NewStory {
            ask,
            account,
            request: Box::new(request),
        })
    }

    fn writing(&mut self) -> Option<&mut Writing> {
        open_form_mut(self.around.front)
    }

    fn close_writing(&mut self) {
        self.around
            .front
            .dialogs
            .retain(|dialog| !matches!(dialog, Dialog::Story(_)));
    }

    pub fn on_key(&mut self, event: KeyEvent) -> StoryNext {
        let Some(writing) = self.writing().filter(|writing| writing.shown.was_drawn()) else {
            return StoryNext::nothing();
        };
        let form = writing.form.as_mut();
        let Some(form) = form.filter(|_| writing.waits_for.is_none()) else {
            if event.code == KeyCode::Esc {
                return StoryNext::Do(self.stop_waiting());
            }
            return StoryNext::nothing();
        };
        let wish = form.on_key(event);
        self.on_wish(wish)
    }

    /// Closes the form although an answer is on its way.
    fn stop_waiting(&mut self) -> Vec<Effect> {
        // The words before another work type may not be on disk yet.
        let saved = self.keep_now();
        if saved.is_some() {
            self.close_kept(Rest::OnDisk);
        } else {
            self.close_writing();
        }
        saved.into_iter().collect()
    }

    /// Closes the form. If the engine still saves the text, its answer counts, and
    /// else `rest` does.
    fn close_kept(&mut self, rest: Rest) {
        let kept = self.kept_text();
        let key = self.edited_key();
        let last = self.writing().and_then(|writing| writing.keeping);
        self.close_writing();
        let mut asked = self.mine.asked.iter_mut();
        let asked = asked.find(|asked| last.is_some_and(|last| last.ask == asked.ask));
        let text = match (asked, rest) {
            (Some(asked), _) => wait_for_save(kept, &mut asked.kept),
            (None, _) => self.where_it_is(rest, key.as_deref(), &kept),
        };
        self.around.front.messages.inform(&text);
    }

    /// What to say when a new story stays as a draft.
    fn kept_draft(&self) -> &'static str {
        let board = self.around.snapshot.map(|s| s.board).unwrap_or_default();
        if board.has_sprints() {
            KEPT
        } else {
            KEPT_IN_LIST
        }
    }

    /// A click on a part of the form.
    pub fn on_form(&mut self, click: impl FnOnce(&mut Form) -> Wish) -> StoryNext {
        let writing = self.writing().filter(|writing| writing.waits_for.is_none());
        let wish = writing.and_then(|writing| Some(click(writing.form.as_mut()?)));
        self.on_wish(wish.unwrap_or(Wish::Nothing))
    }

    fn on_wish(&mut self, wish: Wish) -> StoryNext {
        StoryNext::Do(match wish {
            Wish::Restart => return StoryNext::RestartEngine,
            Wish::Browse(url) => {
                let name = self.edited_key().unwrap_or_default();
                return StoryNext::Browse { name, url };
            }
            Wish::Nothing => Vec::new(),
            Wish::Keep => {
                self.has_typed();
                Vec::new()
            }
            Wish::Kind(kind) => self.change_place(None, Some(kind)),
            Wish::Project(project) => self.change_place(Some(project), None),
            Wish::Edit(field) => self.edit(field),
            Wish::Send => self.send_story(false),
            Wish::Close => self.leave_story(),
            Wish::Drop if self.is_untouched() => self.throw_away(),
            Wish::Drop => {
                let text = self.drop_question();
                let question = Question::story(&text, Yes::ThrowAway);
                self.around.front.dialogs.push_front(question.into());
                Vec::new()
            }
        })
    }

    /// What to say about a text whose form is closed: a new story, or a change of the
    /// story with this key. `kept` is for one that waits.
    fn where_it_is(&self, rest: Rest, key: Option<&str>, kept: &str) -> String {
        match (rest, key) {
            (Rest::OnItsWay, Some(key)) => edit::on_its_way(self.around.service(), key),
            (Rest::OnItsWay, None) => self.around.says(ON_ITS_WAY),
            (Rest::InJira | Rest::Gone, Some(key)) => edit::no_change(key),
            (Rest::InJira | Rest::Gone, None) => self.around.says(GONE),
            (Rest::OnDisk | Rest::InMemory | Rest::Unknown, _) => kept.into(),
        }
    }

    fn has_typed(&mut self) {
        if let Some(writing) = open_form_mut(self.around.front) {
            writing.change();
            if let Some(form) = &mut writing.form {
                form.compare(self.around.snapshot);
            }
        }
    }

    /// Asks for the form of another repo or another work type.
    fn change_place(&mut self, project: Option<String>, kind: Option<String>) -> Vec<Effect> {
        if self.around.front.engine != Engine::Connected {
            self.say_alone();
            return Vec::new();
        }
        let Some((account, id, mut input)) = self.typed() else {
            return Vec::new();
        };
        let kind = kind.unwrap_or_else(|| input.kind.clone());
        input.project = project.unwrap_or(input.project);
        let Some(typing) = self.writing().map(Writing::typing) else {
            return Vec::new();
        };
        let request = StoryRequest::Kind {
            id,
            typing,
            input,
            kind,
        };
        let effect = self.ask(account, request, What::Page, "The new story");
        let ask = self.around.front.last_ask;
        if let Some(writing) = self.writing() {
            writing.waits_for = Some(ask);
        }
        vec![effect]
    }

    fn typed(&mut self) -> Option<(Option<JiraAccount>, Uuid, crate::domain::StoryInput)> {
        let writing = self.writing()?;
        let form = writing.form.as_ref()?;
        Some((writing.account.clone(), form.id, form.input()))
    }

    fn say_alone(&mut self) {
        if let Some(form) = self.writing().and_then(|writing| writing.form.as_mut()) {
            let text = if form.is_edit() {
                edit::NOT_KEPT
            } else {
                NOT_KEPT
            };
            form.problem = Some(text.into());
        }
    }

    /// Closes the form. What was typed stays as a draft.
    fn leave_story(&mut self) -> Vec<Effect> {
        let is_connected = self.around.front.engine == Engine::Connected;
        let rest = rest_of_open(self.around.front, self.around.snapshot);
        let Some(writing) = self.writing() else {
            return Vec::new();
        };
        let is_known = writing.is_dirty || writing.keeping.is_some();
        if writing.is_typed && !is_known {
            writing.is_dirty = rest.needs_save();
        }
        if writing.is_dirty && !is_connected {
            self.say_alone();
            return Vec::new();
        }
        if !writing.is_typed {
            return self.throw_away();
        }
        let mistake = writing.form.as_ref().and_then(Form::mistake);
        let saved = self.keep_now();
        self.close_kept(rest);
        if let Some(mistake) = mistake {
            self.around
                .front
                .messages
                .fail(&format!("One thing wasn't kept: {mistake}"));
        }
        saved.into_iter().collect()
    }

    fn throw_away(&mut self) -> Vec<Effect> {
        let name = self.edited_key().unwrap_or("The story".into());
        let typed = self.typed();
        let seen = self.writing().map(|writing| writing.seen.clone());
        self.close_writing();
        let connected = self.around.front.engine == Engine::Connected;
        let Some((account, id, _)) = typed.filter(|_| connected) else {
            return Vec::new();
        };
        vec![self.ask(
            account,
            StoryRequest::Drop {
                id,
                seen,
                known: None,
                texts: Vec::new(),
            },
            What::Other,
            &name,
        )]
    }

    pub fn on_yes(&mut self, yes: Yes) -> StoryNext {
        self.around.front.dialogs.pop_front();
        StoryNext::Do(match yes {
            Yes::ThrowAway => self.throw_away(),
            Yes::Agree => {
                if let Some(writing) = self.writing() {
                    writing.is_agreed = true;
                }
                self.send_story(false)
            }
            Yes::Confirm { .. } => self.send_story(true),
            Yes::CreateAnyway(id) => self.create_anyway(id, true),
            Yes::Send(request) => self.drop_known(*request),
            Yes::LetAi(ask) | Yes::CheckStories(ask) => return self.on_ai_allowed(ask),
            Yes::TakeBack(id) => self.ask_back(id, true),
            Yes::EditAgain(key) => self.edit_story(&key),
            Yes::GoOn => Vec::new(),
            Yes::SaveImproved(account, page) => self.save_improved(account, page),
            Yes::UseText => {
                self.use_offer();
                Vec::new()
            }
        })
    }
}

fn open_form_mut(front: &mut Front) -> Option<&mut Writing> {
    front.dialogs.iter_mut().find_map(|dialog| match dialog {
        Dialog::Story(writing) => Some(&mut **writing),
        _ => None,
    })
}

/// Says something about the text of a new story, if the engine had all of it.
pub(super) fn tell_saved(text: &str, front: &mut Front) {
    let is_saved = |writing: &&mut Writing| {
        let is_asked = writing.waits_for.is_some() || writing.keeping.is_some();
        writing.edits.is_none() && writing.is_typed && !writing.is_dirty && !is_asked
    };
    let writing = open_form_mut(front).filter(is_saved);
    if let Some(form) = writing.and_then(|writing| writing.form.as_mut()) {
        form.problem = Some(text.into());
    }
}

/// Where the text of the open form is, as far as the window knows.
pub(super) fn rest_of_open(front: &Front, snapshot: Option<&Snapshot>) -> Rest {
    let open = front.dialogs.iter().find_map(|dialog| match dialog {
        Dialog::Story(writing) => Some((writing, writing.form.as_ref()?)),
        _ => None,
    });
    open.map_or(Rest::Unknown, |(writing, form)| {
        let account = writing.account.as_ref();
        rest_of_draft(snapshot, account, writing.edits.as_ref(), form.id)
    })
}

/// Where the text of a new story is, or that of a change of the story `edits`.
fn rest_of_draft(
    snapshot: Option<&Snapshot>,
    account: Option<&JiraAccount>,
    edits: Option<&StoryKey>,
    id: Uuid,
) -> Rest {
    match edits {
        Some(key) => rest_of_edit(snapshot, account, key),
        None => rest_of_story(snapshot, account, id),
    }
}

/// The form of a story works again, or waits for the engine.
pub(super) fn find_engine(front: &mut Front) {
    let is_connected = front.engine == Engine::Connected;
    if let Some(form) = open_form_mut(front).and_then(|writing| writing.form.as_mut()) {
        form.is_alone = !is_connected;
        if is_connected {
            form.problem = None;
        }
    }
}
