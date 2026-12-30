//! Comments and logged time: the form, what the engine says about it, and those
//! that Jira doesn't have yet.

mod answers;
mod dropping;
mod hours;
mod prefilled;
mod saving;
mod unsent;

pub(super) use self::answers::find_engine;
pub(super) use self::hours::{ReportHours, unsaved_hours};
pub(super) use self::saving::on_edited as on_edited_post;
pub(super) use self::unsent::show_unsent;
pub(in crate::ui) use self::unsent::{heading as unsent_heading, stage as unsent_stage};

use std::collections::HashSet;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use uuid::Uuid;

use self::hours::HoursForm;
use self::saving::Saves;
use super::dialogs::Dialog;
use super::hints::{Hint, place};
use super::kept::{GONE, Rest, rest_of_post, wait_for_save};
use super::questions::{Answer, Question};
use super::right_click::CHANGED;
use super::shown::Shown;
use super::{App, Around, Effect, Engine, Front, around};
use crate::domain::{
    ItemRef, JiraAccount, PostKind, PostNotice, PostRequest, RichComment, Snapshot, StoryKey,
    StoryService, TypedPost,
};
use crate::protocol::ToEngine;
use crate::ui::Cmd;
use crate::ui::browser::page_of_comment;
use crate::ui::hits::{Hits, Target};
use crate::ui::screens::new_story::draw_frame;
use crate::ui::screens::post::{PostSheet, PostWish, title};
use crate::ui::text::clean;
use crate::ui::theme::Theme;
use crate::ui::unsaved::{is_unsaved, off_the_board};

const LOADING: &str = "Asking Jira...";
const KEPT: &str = "Kept as a draft. It's in the story, and in :unsent.";
const NOT_KEPT: &str = "The engine isn't running, so the last words aren't saved. Restart it \
                        with Ctrl+r, or throw the text away with Ctrl+x.";
const ON_ITS_WAY: &str = "This is still on its way to Jira. See :unsent.";
/// What to do about a text that only the engine's memory has.
const TRY_AGAIN: &str = "Not saved. Open it in :unsent to try again";
const BRING_BACK: &str = "u takes back the last change, and Ctrl+r brings back what u took.";
const STAYS: &str = "Nothing was thrown away.";
const NO_STORY: &str = "Only stories can be commented so far. Open one, or go to one in a list.";
const NO_COMMENT: &str = "Go to a comment in the text of the story first.";
const NO_CRITERION: &str =
    "Go to a criterion first to change its check, or to a comment to edit it.";
const NOT_YOURS: &str = "You can only edit your own comments. Answer this one instead.";

/// The box in which a comment is written.
#[derive(Debug)]
pub(super) struct Posting {
    /// Whose comment it is. It never goes to another account.
    account: Option<JiraAccount>,
    heading: String,
    /// `None` until Jira has said what there is.
    sheet: Option<PostSheet>,
    /// The question whose answer the user has to wait for.
    waits_for: Option<u64>,
    saves: Saves,
    /// Whether there is something new to save, and whether there ever was.
    is_dirty: bool,
    is_typed: bool,
    /// Whether the text is in the user's editor.
    is_lent: bool,
    /// The words of an AI that the form begins with.
    prefilled: Option<String>,
    /// If it was opened in the report.
    hours: Option<HoursForm>,
    shown: Shown,
}

/// What the app knows about them.
#[derive(Debug, Default)]
pub(super) struct Posts {
    /// What the engine hasn't answered.
    asked: Vec<Asked>,
    /// Those that the user has heard of, and whether each was one to check.
    told: HashSet<(Uuid, bool)>,
    /// Those that were in a snapshot already.
    seen: HashSet<Uuid>,
}

/// A question that the engine hasn't answered.
#[derive(Debug)]
struct Asked {
    ask: u64,
    /// By now, the user can see another one.
    account: Option<JiraAccount>,
    what: What,
    /// The draft that it saves or sends.
    draft: Option<Uuid>,
    /// The drafts of which it opens one.
    opens: Vec<Uuid>,
    /// What to say once the text is saved, if its form has closed meanwhile.
    kept: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    Page,
    Keep,
    /// Sends one for this story.
    Send(StoryKey),
    Drop,
}

/// What the user said yes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PostYes {
    /// Send it. This is the number of the question, and what it is about.
    Send(Uuid, PostKind),
    ThrowAway,
    /// Throw it away, with all that the question named.
    Drop(Box<PostRequest>),
    /// Take these hours out of the report.
    TakeOut(Uuid),
    /// What the user's editor left.
    UseText,
    /// Look in the browser who sees it.
    Look(Box<PostNotice>),
}

impl Posting {
    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    pub fn draw(&self, frame: &mut Frame, body: Rect, theme: Theme, now: Timestamp, hits: &Hits) {
        self.shown.note(now);
        if let Some(sheet) = &self.sheet {
            return sheet.draw(frame, body, theme, hits);
        }
        let inside = draw_frame(frame, body, theme, &self.heading);
        let service = StoryService::of(self.account.as_ref());
        frame.render_widget(service.says(LOADING), inside);
        let close = [Hint::new("Esc", "Close", Target::key(KeyCode::Esc))];
        if let Some(row) = inside.rows().next_back() {
            let line: Line = close.iter().flat_map(|hint| hint.draw(theme)).collect();
            frame.render_widget(line, row);
            place(hits, row, &close);
        }
    }

    /// Nobody will answer any more. `false` if there is nothing to go on with.
    pub fn lose_engine(&mut self) -> bool {
        self.waits_for = None;
        self.saves.lose_answers();
        self.is_dirty = self.is_typed;
        let sheet = self.sheet.as_mut();
        sheet.map(|sheet| sheet.is_alone = true).is_some()
    }

    /// Whether letters go into the text of a comment.
    pub fn is_typing(&self) -> bool {
        self.sheet.as_ref().is_some_and(PostSheet::is_typing)
    }

    fn typed(&mut self) -> Option<TypedPost> {
        let sheet = self.sheet.as_ref()?;
        Some(TypedPost {
            id: sheet.id,
            key: sheet.page().key.clone(),
            kind: sheet.page().kind.clone(),
            input: sheet.input(),
            typing: self.saves.typing(),
        })
    }
}

impl App {
    /// Begins a comment or a log entry, for the key and for the command.
    pub(super) fn write_post(&mut self, cmd: Cmd) -> Vec<Effect> {
        if cmd == Cmd::LogTime && self.open_report().is_some() {
            let hours = ReportHours::of(&mut self.pages, &self.looks);
            let entered = self.posts.enter_hours(&hours, &mut around!(self));
            return entered.unwrap_or_else(|why| {
                self.inform_with_keys(&why);
                Vec::new()
            });
        }
        let Some(key) = self.story_to_comment() else {
            self.front.messages.inform(NO_STORY);
            return Vec::new();
        };
        match self.kind_of_post(cmd) {
            Ok(kind) => self.posts.start(key, kind, &mut around!(self)),
            Err(why) => {
                self.front.messages.inform(&why);
                Vec::new()
            }
        }
    }

    /// The open story, or the one under the cursor.
    pub(super) fn story_to_comment(&self) -> Option<StoryKey> {
        if let Some(detail) = &self.detail {
            return detail.reading().map(|reading| reading.key().clone());
        }
        let page = self.pages.get(self.open)?;
        match page.screen.current(self.snapshot.as_ref()?)? {
            ItemRef::Story(key) if is_unsaved(&key) => off_the_board(&key),
            ItemRef::Story(key) => Some(key),
            _ => None,
        }
    }

    /// The error says why this isn't possible here.
    fn kind_of_post(&self, cmd: Cmd) -> Result<PostKind, String> {
        let reading = self.detail.as_ref().and_then(|detail| detail.reading());
        let closed = reading.and_then(|x| x.details()).map(|x| &x.closed);
        let why = match cmd {
            Cmd::LogTime => closed.and_then(|closed| closed.time.clone()),
            _ => closed.and_then(|closed| closed.comments.clone()),
        };
        if let Some(why) = why {
            return Err(why);
        }
        match cmd {
            Cmd::LogTime => Ok(PostKind::Time),
            Cmd::Answer | Cmd::EditComment => {
                let comment = self.comment_at_cursor().ok_or_else(|| {
                    if cmd == Cmd::EditComment && self.has_checks_to_set() {
                        NO_CRITERION
                    } else {
                        NO_COMMENT
                    }
                })?;
                let id = comment.id.clone();
                let is_mine = self
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| s.me.id == comment.author.id);
                match cmd {
                    Cmd::Answer => Ok(PostKind::Reply(id)),
                    _ if is_mine => Ok(PostKind::Edit(id)),
                    _ => Err(NOT_YOURS.into()),
                }
            }
            _ => Ok(PostKind::Comment),
        }
    }

    pub(super) fn comment_at_cursor(&self) -> Option<&RichComment> {
        self.detail.as_ref()?.comment(self.snapshot.as_ref()?)
    }

    pub(super) fn on_post_key(&mut self, event: KeyEvent) -> Vec<Effect> {
        let Some(posting) = open_form(&self.front).filter(|posting| posting.shown.was_drawn())
        else {
            return Vec::new();
        };
        if posting.waits_for.is_some() || posting.sheet.is_none() {
            if event.code == KeyCode::Esc {
                return self.posts.stop_waiting(&mut around!(self));
            }
            return Vec::new();
        }
        self.on_sheet(|sheet| sheet.on_key(event))
    }

    /// Does something with the form, unless the user has to wait.
    pub(super) fn on_sheet(
        &mut self,
        change: impl FnOnce(&mut PostSheet) -> PostWish,
    ) -> Vec<Effect> {
        let posting = open_form_mut(&mut self.front).filter(|posting| posting.waits_for.is_none());
        let wish = posting.and_then(|posting| Some(change(posting.sheet.as_mut()?)));
        match wish.unwrap_or(PostWish::Nothing) {
            PostWish::Restart if self.can_restart() => self.on_restart_key(),
            wish => {
                let mut hours = ReportHours::of(&mut self.pages, &self.looks);
                self.posts.on_wish(wish, &mut hours, &mut around!(self))
            }
        }
    }

    pub(super) fn on_post_yes(&mut self, yes: PostYes) -> Vec<Effect> {
        self.front.dialogs.pop_front();
        let mut hours = ReportHours::of(&mut self.pages, &self.looks);
        match yes {
            PostYes::Send(number, _) => {
                let agreed = Some(number);
                self.posts.send(agreed, &mut hours, &mut around!(self))
            }
            PostYes::ThrowAway => self.posts.throw_away(&mut around!(self)),
            PostYes::TakeOut(id) => {
                hours.take_out(id);
                self.posts.throw_away(&mut around!(self))
            }
            PostYes::Drop(request) => self.posts.drop_known(*request, &mut around!(self)),
            PostYes::UseText => {
                saving::use_left_text(&mut self.front);
                Vec::new()
            }
            PostYes::Look(notice) => {
                let comment = notice.comment.as_deref();
                self.browse(&clean(&notice.key.0), |site| {
                    page_of_comment(&notice.key, comment, site)
                })
            }
        }
    }
}

/// The form for a comment, if there is one.
fn open_form(front: &Front) -> Option<&Posting> {
    front.dialogs.iter().find_map(|dialog| match dialog {
        Dialog::Post(posting) => Some(&**posting),
        _ => None,
    })
}

fn open_form_mut(front: &mut Front) -> Option<&mut Posting> {
    front.dialogs.iter_mut().find_map(|dialog| match dialog {
        Dialog::Post(posting) => Some(&mut **posting),
        _ => None,
    })
}

fn close_form(front: &mut Front) {
    front
        .dialogs
        .retain(|dialog| !matches!(dialog, Dialog::Post(_)));
}

/// Whether `Ctrl+c` ends typing in the comment in front, as in Vim.
pub(super) fn has_use_for_ctrl_c(front: &Front) -> bool {
    let Some(Dialog::Post(posting)) = front.dialogs.front() else {
        return false;
    };
    let sheet = posting.sheet.as_ref();
    let sheet = sheet.filter(|_| posting.waits_for.is_none());
    sheet.is_some_and(PostSheet::has_use_for_ctrl_c)
}

fn has_typed(front: &mut Front) {
    if let Some(posting) = open_form_mut(front) {
        posting.is_dirty = true;
        posting.is_typed = true;
    }
}

fn say_alone(front: &mut Front) {
    if let Some(sheet) = open_form_mut(front).and_then(|posting| posting.sheet.as_mut()) {
        sheet.problem = Some(NOT_KEPT.into());
    }
}

/// Says something about the text of the form, if the engine had all of it.
pub(super) fn tell_saved(text: &str, front: &mut Front) {
    let is_saved = |posting: &&mut Posting| {
        let is_asked = posting.waits_for.is_some() || posting.saves.last().is_some();
        posting.is_typed && !posting.is_dirty && !is_asked
    };
    let posting = open_form_mut(front).filter(is_saved);
    if let Some(sheet) = posting.and_then(|posting| posting.sheet.as_mut()) {
        sheet.problem = Some(text.into());
    }
}

/// Where the text of the open form is.
pub(super) fn rest_of_open(front: &Front, snapshot: Option<&Snapshot>) -> Rest {
    let open = open_form(front).and_then(|posting| {
        let sheet = posting.sheet.as_ref()?;
        Some((posting.account.as_ref(), sheet.id))
    });
    open.map_or(Rest::Unknown, |(account, id)| {
        rest_of_post(snapshot, account, id)
    })
}

/// After a no to throwing a comment away. Its form is closed already.
pub(super) fn say_where_it_is(id: Uuid, around: &mut Around) {
    let rest = rest_of_post(around.snapshot, around.account().as_ref(), id);
    let text = where_it_is(rest, around.service());
    around.front.messages.inform(&text);
}

impl Posts {
    /// Whether the engine still saves the text of a closed form.
    pub fn is_saving(&self) -> bool {
        self.asked.iter().any(|asked| asked.kept.is_some())
    }

    /// Opens the form for a new one.
    fn start(&mut self, key: StoryKey, kind: PostKind, around: &mut Around) -> Vec<Effect> {
        let heading = title(&key.0, &kind);
        self.open(PostRequest::Start { key, kind }, &heading, around)
    }

    fn open(&mut self, request: PostRequest, heading: &str, around: &mut Around) -> Vec<Effect> {
        if !around.front.finds_engine() {
            return Vec::new();
        }
        let account = around.account();
        let effect = self.ask(account.clone(), request, What::Page, around);
        let posting = Posting {
            account,
            heading: clean(heading),
            sheet: None,
            waits_for: Some(around.front.last_ask),
            saves: Saves::default(),
            is_dirty: false,
            is_typed: false,
            is_lent: false,
            prefilled: None,
            hours: None,
            shown: Shown::default(),
        };
        around
            .front
            .dialogs
            .push_front(Dialog::Post(Box::new(posting)));
        vec![effect]
    }

    fn ask(
        &mut self,
        account: Option<JiraAccount>,
        request: PostRequest,
        what: What,
        around: &mut Around,
    ) -> Effect {
        let ask = around.front.next_ask();
        let draft = match &request {
            PostRequest::Keep(post) | PostRequest::Send { post, .. } => Some(post.id),
            _ => None,
        };
        let opens = match &request {
            PostRequest::Open { id } => vec![*id],
            // The engine goes on with an old one, if there is one.
            PostRequest::Start { key, kind } => {
                let posts = around.snapshot.iter().flat_map(|s| &s.posts);
                let same = posts.filter(|post| post.key == *key && post.kind == *kind);
                same.map(|post| post.id).collect()
            }
            _ => Vec::new(),
        };
        self.asked.push(Asked {
            draft,
            opens,
            ask,
            account: account.clone(),
            what,
            kept: None,
        });
        Effect::Send(ToEngine::Post {
            ask,
            account,
            request: Box::new(request),
        })
    }

    /// Closes the form although an answer is on its way.
    fn stop_waiting(&mut self, around: &mut Around) -> Vec<Effect> {
        let saved = self.keep_now(around);
        let is_typed = open_form(around.front).is_some_and(|posting| posting.is_typed);
        if saved.is_some() {
            self.close_kept(Rest::OnDisk, around);
        } else {
            close_form(around.front);
            if is_typed {
                let text = around.says(ON_ITS_WAY);
                around.front.messages.inform(&text);
            }
        }
        saved.into_iter().collect()
    }

    fn on_wish(
        &mut self,
        wish: PostWish,
        hours: &mut ReportHours,
        around: &mut Around,
    ) -> Vec<Effect> {
        match wish {
            // The caller has restarted the engine, if that was possible.
            PostWish::Nothing | PostWish::Restart => {}
            PostWish::Keep => has_typed(around.front),
            PostWish::Edit => return self.edit(around),
            PostWish::Save => return self.save(around),
            PostWish::Send => return self.send(None, hours, around),
            PostWish::OnlyHere => return self.keep_hours_here(hours, around),
            PostWish::Close => return self.close(around),
            PostWish::Drop => {
                let question = hours.question_to_take_out(around.front);
                if question.is_none() && dropping::is_empty(around.front) {
                    return self.throw_away(around);
                }
                let question = question.unwrap_or_else(|| {
                    let text = dropping::question(hours, around);
                    Question::post(&text, PostYes::ThrowAway)
                });
                around.front.dialogs.push_front(question.into());
            }
        }
        Vec::new()
    }

    /// `agreed` is the number of the question that the user said yes to.
    fn send(
        &mut self,
        agreed: Option<Uuid>,
        hours: &mut ReportHours,
        around: &mut Around,
    ) -> Vec<Effect> {
        if around.front.engine != Engine::Connected {
            say_alone(around.front);
            return Vec::new();
        }
        let Some(posting) = open_form_mut(around.front) else {
            return Vec::new();
        };
        let (account, post) = (posting.account.clone(), posting.typed());
        let Some(post) = post else {
            return Vec::new();
        };
        let (what, id) = (What::Send(post.key.clone()), post.id);
        let effect = self.ask(account, PostRequest::Send { post, agreed }, what, around);
        let ask = around.front.last_ask;
        hours.send(ask, id, agreed.is_some(), around);
        if let Some(posting) = open_form_mut(around.front) {
            posting.waits_for = Some(ask);
            posting.saves.note_sent(ask);
            posting.is_dirty = false;
            posting.is_typed = true;
            if let Some(sheet) = &mut posting.sheet {
                sheet.problem = None;
            }
        }
        vec![effect]
    }

    /// Closes the form, but doesn't save nothing over the words that were there.
    fn close(&mut self, around: &mut Around) -> Vec<Effect> {
        let posting = open_form(around.front);
        let sheet = posting.and_then(|posting| posting.sheet.as_ref());
        let is_emptied = sheet.is_some_and(PostSheet::is_emptied);
        let is_comment = sheet.is_some_and(|sheet| sheet.page().kind != PostKind::Time);
        if around.front.engine != Engine::Connected || !is_comment {
            return self.leave(around);
        }
        if dropping::is_empty(around.front) && !is_emptied {
            return self.throw_away(around);
        }
        let is_typed = posting.is_some_and(|posting| posting.is_typed);
        if is_emptied && is_typed {
            let text = dropping::question_if_emptied(around);
            let question = Question::post(&text, PostYes::ThrowAway).after_no(BRING_BACK);
            around.front.dialogs.push_front(question.into());
            return Vec::new();
        }
        self.leave(around)
    }

    /// Closes the form. What was typed stays as a draft.
    fn leave(&mut self, around: &mut Around) -> Vec<Effect> {
        let is_connected = around.front.engine == Engine::Connected;
        let rest = rest_of_open(around.front, around.snapshot);
        let Some(posting) = open_form_mut(around.front) else {
            return Vec::new();
        };
        let is_known = posting.is_dirty || posting.saves.last().is_some();
        if posting.is_typed && !is_known {
            posting.is_dirty = rest.needs_save();
        }
        if posting.is_dirty && !is_connected {
            say_alone(around.front);
            return Vec::new();
        }
        if !posting.is_typed {
            return self.throw_away(around);
        }
        let saved = self.keep_now(around);
        self.close_kept(rest, around);
        saved.into_iter().collect()
    }

    /// Closes the form. If the engine still saves the text, its answer counts, and
    /// else `rest` does.
    fn close_kept(&mut self, rest: Rest, around: &mut Around) {
        let last = open_form(around.front).and_then(|posting| posting.saves.last());
        close_form(around.front);
        let mut asked = self.asked.iter_mut();
        let asked = asked.find(|asked| Some(asked.ask) == last);
        let text = match asked {
            Some(asked) => wait_for_save(KEPT.into(), &mut asked.kept),
            None => where_it_is(rest, around.service()),
        };
        around.front.messages.inform(&text);
    }
}

/// What to say about a text whose form is closed.
fn where_it_is(rest: Rest, service: StoryService) -> String {
    match rest {
        Rest::OnDisk => KEPT.into(),
        Rest::InMemory => format!("{TRY_AGAIN}."),
        Rest::OnItsWay => service.says(ON_ITS_WAY),
        Rest::InJira | Rest::Gone => service.says(GONE),
        Rest::Unknown => STAYS.into(),
    }
}

impl Question {
    /// About the comment that is open.
    pub(super) fn post(text: &str, yes: PostYes) -> Self {
        let paragraphs = text.lines().map(clean).collect();
        Self::new(paragraphs, Answer::Post(yes))
    }
}
