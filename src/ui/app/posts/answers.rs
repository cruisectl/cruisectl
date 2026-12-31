//! What the engine says about comments, and what if it says nothing any more.

use uuid::Uuid;

use super::prefilled::with_whole_text;
use super::saving::offer_left;
use super::{
    App, Around, Asked, Engine, Front, KEPT, PostSheet, PostYes, Posts, Question, ReportHours,
    Rest, TRY_AGAIN, What, around, close_form, open_form_mut, where_it_is,
};
use crate::domain::{PostAnswer, PostKind, PostNotice, PostPage};
use crate::ui::app::dialogs::Dialog;
use crate::ui::app::kept::{end_saving, rest_of_post, say_kept, say_unknown_save};
use crate::ui::app::new_story;
use crate::ui::app::questions::ToShow;

const UNKNOWN: &str = "It's unclear whether Jira has your comment. cruisectl looks for it once \
                       the engine runs again.";

/// The engine keeps it until a window with that account has shown it.
const NOT_HERE: &str = "Check who sees your comment: see :unsent in its own account.";
const NOT_DROPPED: &str = "Not thrown away: see :unsent in its own account.";

impl App {
    pub(in crate::ui::app) fn on_post_answer(&mut self, ask: u64, answer: PostAnswer) {
        let asked = self.posts.asked.iter().find(|asked| asked.ask == ask);
        if let Some(What::Send(key)) = asked.map(|asked| asked.what.clone()) {
            // Also after a failure: Jira can have it.
            self.read_changed(Some(&key));
        }
        let is_saving_story = self.asked.iter().any(new_story::Asked::is_saving);
        let mut hours = ReportHours::of(&mut self.pages, &self.looks);
        let mut around = around!(self);
        self.posts
            .on_answer(ask, answer, is_saving_story, &mut hours, &mut around);
    }
}

impl Posts {
    /// `is_saving_story` is whether the engine still saves the text of a closed new story.
    /// It has the same message as a comment.
    fn on_answer(
        &mut self,
        ask: u64,
        answer: PostAnswer,
        is_saving_story: bool,
        hours: &mut ReportHours,
        around: &mut Around,
    ) {
        let Some(at) = self.asked.iter().position(|asked| asked.ask == ask) else {
            return;
        };
        let asked = self.asked.remove(at);
        let is_saving = is_saving_story || self.is_saving();
        let is_foreign = asked.account != around.account();
        let is_awaited = open_form_mut(around.front)
            .is_some_and(|posting| posting.waits_for.take_if(|x| *x == ask).is_some());
        hours.follow(&asked, Some(&answer), around);
        match answer {
            PostAnswer::Page(page) if is_awaited => show(*page, hours, around.front),
            // The user has closed the form meanwhile.
            PostAnswer::Page(_) => {}
            PostAnswer::Kept { id, version, moved } => {
                on_kept(&asked, (id, version), moved, is_saving, around);
            }
            PostAnswer::Ask {
                question,
                agree,
                audience,
                ..
            } if is_awaited => {
                let posting = open_form_mut(around.front);
                let mut kind = PostKind::Comment;
                if let Some(sheet) = posting.and_then(|posting| posting.sheet.as_mut()) {
                    sheet.now_seen_by(audience);
                    kind = sheet.page().kind.clone();
                }
                let question = with_whole_text(question, around.front);
                let question = Question::post(&question, PostYes::Send(agree, kind));
                ask_user(question, around.front);
            }
            PostAnswer::WouldLose { .. } if is_foreign => around.front.messages.fail(NOT_DROPPED),
            PostAnswer::WouldLose { question, yes } => {
                let question = Question::post(&question, PostYes::Drop(yes));
                around.front.ask_later(question);
            }
            PostAnswer::Ask { .. } => around.front.messages.inform(KEPT),
            PostAnswer::NotSent { id, why } => {
                self.on_unsent(&asked, id, &why, is_awaited, is_saving, around);
            }
            PostAnswer::Done(text) => {
                // An older try that Jira has is what the user wanted too.
                end(is_awaited, around.front);
                around.front.messages.inform(&text);
            }
            PostAnswer::Careful(notice) => {
                end(is_awaited, around.front);
                around.front.messages.forget_news();
                if is_foreign {
                    around.front.messages.fail(NOT_HERE);
                } else {
                    tell_who_sees(*notice, around.front);
                }
            }
            PostAnswer::Failed(why) => {
                end(is_awaited, around.front);
                around.front.messages.forget_news();
                around.front.messages.fail(&why);
            }
        }
    }

    /// Whether a later question has all words of this one. Then only its answer
    /// counts. `id` is the draft in the answer to this one, which can be a copy that
    /// no other question is about.
    fn is_asked_again(&self, asked: &Asked, id: Uuid) -> bool {
        let is_later = |x: &Asked| x.draft == Some(id) && x.ask > asked.ask;
        self.asked.iter().any(is_later)
    }

    /// The text is still there: in the form, or as a draft.
    fn on_unsent(
        &self,
        asked: &Asked,
        id: Uuid,
        why: &str,
        is_awaited: bool,
        is_saving: bool,
        around: &mut Around,
    ) {
        let posting = open_form_mut(around.front).and_then(|posting| {
            let has_failed = posting.saves.has_failed(asked.ask);
            (has_failed || is_awaited).then_some(posting)
        });
        let Some(posting) = posting else {
            if asked.what == What::Keep && self.is_asked_again(asked, id) {
                return;
            }
            let is_kept = asked.kept.is_some();
            let rest = rest_of_post(around.snapshot, asked.account.as_ref(), id);
            let what = match asked.what {
                What::Keep if is_kept && rest == Rest::InMemory => TRY_AGAIN,
                What::Keep => "Not saved",
                _ => "Not sent",
            };
            let messages = &mut around.front.messages;
            end_saving(is_saving, messages);
            messages.fail(&format!("{what}: {why}"));
            return;
        };
        // The next save may work.
        posting.is_dirty = posting.is_typed;
        if let Some(sheet) = &mut posting.sheet {
            sheet.id = id;
            sheet.note_saved(false);
            sheet.problem = Some(why.into());
        }
    }

    pub(in crate::ui::app) fn lose_answers(
        &mut self,
        hours: &mut ReportHours,
        around: &mut Around,
    ) {
        let mut asked = self.asked.iter();
        let is_unknown = asked.any(|asked| matches!(asked.what, What::Send(_)));
        let is_unsaved = self.is_saving();
        for asked in std::mem::take(&mut self.asked) {
            hours.follow(&asked, None, around);
        }
        if is_unsaved {
            say_unknown_save(&mut around.front.messages);
        }
        if is_unknown {
            let text = around.says(UNKNOWN);
            around.front.messages.fail(&text);
        }
    }
}

/// Nothing is left to do in the form that waits for this answer.
fn end(is_awaited: bool, front: &mut Front) {
    if is_awaited {
        close_form(front);
    }
}

pub(super) fn ask_user(question: Question, front: &mut Front) {
    front.ask_before(question, |dialog| matches!(dialog, Dialog::Post(_)));
}

/// Asks, so that nothing hides it. The engine keeps it until the user answers.
fn tell_who_sees(notice: PostNotice, front: &mut Front) {
    let text = format!("{}\nOpen the story in your browser?", notice.text);
    let to_show = ToShow::Readers(notice.id);
    let question = Question::post(&text, PostYes::Look(Box::new(notice)));
    let question = question.with_notice(to_show);
    front.ask_later(question);
}

fn show(mut page: PostPage, hours: &ReportHours, front: &mut Front) {
    let found = page.found.take();
    let form = open_form_mut(front).and_then(|posting| posting.hours.take());
    let form = hours.of_page(form, &mut page);
    if let Some(posting) = open_form_mut(front) {
        posting.saves.begin(page.version);
        posting.is_typed = page.is_kept;
        posting.prefill(&mut page);
        let mut sheet = PostSheet::new(page);
        sheet.has_report = form.as_ref().is_some_and(|form| form.can_stay_here);
        posting.hours = form;
        posting.sheet = Some(sheet);
    }
    if let Some(found) = found {
        offer_left(found, front);
    }
}

/// The draft has this ID and this version now.
fn on_kept(
    asked: &Asked,
    (id, version): (Uuid, Uuid),
    moved: Option<String>,
    is_saving: bool,
    around: &mut Around,
) {
    let is_foreign = asked.account != around.account();
    let posting = open_form_mut(around.front).and_then(|posting| {
        posting
            .saves
            .note_kept(asked.ask, version)
            .then_some(posting)
    });
    match posting.and_then(|posting| posting.sheet.as_mut()) {
        Some(sheet) => {
            sheet.id = id;
            sheet.note_saved(moved.is_none());
            sheet.tell(moved);
        }
        // The form was closed meanwhile.
        None => {
            let rest = rest_of_post(around.snapshot, asked.account.as_ref(), id);
            let kept = asked.kept.as_ref().map(|kept| match rest {
                // Another window was faster with the same text.
                Rest::OnItsWay | Rest::InJira => where_it_is(rest, around.service()),
                _ => kept.clone(),
            });
            let messages = &mut around.front.messages;
            let (kept, moved) = (kept.as_deref(), moved.as_deref());
            say_kept(kept, moved, is_foreign, is_saving, messages);
        }
    }
}

pub(in crate::ui::app) fn find_engine(front: &mut Front) {
    let is_connected = front.engine == Engine::Connected;
    let posting = open_form_mut(front);
    if let Some(sheet) = posting.and_then(|posting| posting.sheet.as_mut()) {
        sheet.is_alone = !is_connected;
        if is_connected {
            sheet.problem = None;
        }
    }
}
