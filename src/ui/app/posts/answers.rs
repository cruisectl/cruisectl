//! What the engine says about comments, and what if it says nothing any more.

use uuid::Uuid;

use super::{
    App, Asked, Engine, KEPT, PostSheet, PostYes, Question, Rest, TRY_AGAIN, What, where_it_is,
};
use crate::domain::{PostAnswer, PostKind, PostNotice, PostPage};
use crate::ui::app::dialogs::Dialog;
use crate::ui::app::questions::ToShow;

const UNKNOWN: &str = "It's unclear whether Jira has your comment. cruisectl looks for it once \
                       the engine runs again.";

/// The engine keeps it until a window with that account has shown it.
const NOT_HERE: &str = "Check who sees your comment: see :unsent in its own account.";
const NOT_DROPPED: &str = "Not thrown away: see :unsent in its own account.";

impl App {
    pub(in crate::ui::app) fn on_post_answer(&mut self, ask: u64, answer: PostAnswer) {
        let mut asked = self.posts.asked.iter();
        let Some(at) = asked.position(|asked| asked.ask == ask) else {
            return;
        };
        let asked = self.posts.asked.remove(at);
        let Asked { account, what, .. } = &asked;
        let is_foreign = *account != self.account();
        let is_awaited = self
            .posting()
            .is_some_and(|posting| posting.waits_for.take_if(|x| *x == ask).is_some());
        if let What::Send(key) = what {
            // Also after a failure: Jira can have it.
            self.read_changed(Some(key));
        }
        self.follow_hours(&asked, Some(&answer));
        match answer {
            PostAnswer::Page(page) if is_awaited => self.show_post(*page),
            // The user has closed the form meanwhile.
            PostAnswer::Page(_) => {}
            PostAnswer::Kept { id, version, moved } => {
                self.on_kept_post(&asked, (id, version), moved);
            }
            PostAnswer::Ask {
                question,
                agree,
                audience,
                ..
            } if is_awaited => {
                let posting = self.posting();
                let mut kind = PostKind::Comment;
                if let Some(sheet) = posting.and_then(|posting| posting.sheet.as_mut()) {
                    sheet.now_seen_by(audience);
                    kind = sheet.page().kind.clone();
                }
                let question = self.with_whole_text(question);
                let question = Question::post(&question, PostYes::Send(agree, kind));
                self.ask_about_post(question);
            }
            PostAnswer::WouldLose { .. } if is_foreign => self.front.messages.fail(NOT_DROPPED),
            PostAnswer::WouldLose { question, yes } => {
                let question = Question::post(&question, PostYes::Drop(yes));
                self.front.ask_later(question);
            }
            PostAnswer::Ask { .. } => self.front.messages.inform(KEPT),
            PostAnswer::NotSent { id, why } => self.on_unsent(&asked, id, &why, is_awaited),
            PostAnswer::Done(text) => {
                // An older try that Jira has is what the user wanted too.
                self.end_post(is_awaited);
                self.front.messages.inform(&text);
            }
            PostAnswer::Careful(notice) => {
                self.end_post(is_awaited);
                self.front.messages.forget_news();
                if is_foreign {
                    self.front.messages.fail(NOT_HERE);
                } else {
                    self.tell_who_sees(*notice);
                }
            }
            PostAnswer::Failed(why) => {
                self.end_post(is_awaited);
                self.front.messages.forget_news();
                self.front.messages.fail(&why);
            }
        }
    }

    /// Nothing is left to do in the form that waits for this answer.
    fn end_post(&mut self, is_awaited: bool) {
        if is_awaited {
            self.close_posting();
        }
    }

    pub(super) fn ask_about_post(&mut self, question: Question) {
        self.front
            .ask_before(question, |dialog| matches!(dialog, Dialog::Post(_)));
    }

    /// Asks, so that nothing hides it. The engine keeps it until the user answers.
    fn tell_who_sees(&mut self, notice: PostNotice) {
        let text = format!("{}\nOpen the story in your browser?", notice.text);
        let to_show = ToShow::Readers(notice.id);
        let question = Question::post(&text, PostYes::Look(Box::new(notice)));
        let question = question.with_notice(to_show);
        self.front.ask_later(question);
    }

    fn show_post(&mut self, mut page: PostPage) {
        let found = page.found.take();
        let hours = self.hours_of_page(&mut page);
        if let Some(posting) = self.posting() {
            posting.saves.begin(page.version);
            posting.is_typed = page.is_kept;
            posting.prefill(&mut page);
            let mut sheet = PostSheet::new(page);
            sheet.has_report = hours.as_ref().is_some_and(|hours| hours.can_stay_here);
            posting.hours = hours;
            posting.sheet = Some(sheet);
        }
        if let Some(found) = found {
            self.offer_left(found);
        }
    }

    /// The draft has this ID and this version now.
    fn on_kept_post(&mut self, asked: &Asked, (id, version): (Uuid, Uuid), moved: Option<String>) {
        let is_foreign = asked.account != self.account();
        let posting = self.posting();
        let posting = posting.and_then(|posting| {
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
                let rest = self.rest_of_post(asked.account.as_ref(), id);
                let kept = asked.kept.as_ref().map(|kept| match rest {
                    // Another window was faster with the same text.
                    Rest::OnItsWay | Rest::InJira => where_it_is(rest, self.service()),
                    _ => kept.clone(),
                });
                self.say_kept(kept.as_deref(), moved.as_deref(), is_foreign);
            }
        }
    }

    /// Whether a later question has all words of this one. Then only its answer
    /// counts. `id` is the draft in the answer to this one, which can be a copy that
    /// no other question is about.
    fn is_post_asked_again(&self, asked: &Asked, id: Uuid) -> bool {
        let is_later = |x: &Asked| x.draft == Some(id) && x.ask > asked.ask;
        self.posts.asked.iter().any(is_later)
    }

    /// The text is still there: in the form, or as a draft.
    fn on_unsent(&mut self, asked: &Asked, id: Uuid, why: &str, is_awaited: bool) {
        let posting = self.posting();
        let posting = posting.and_then(|posting| {
            let has_failed = posting.saves.has_failed(asked.ask);
            (has_failed || is_awaited).then_some(posting)
        });
        let Some(posting) = posting else {
            if asked.what == What::Keep && self.is_post_asked_again(asked, id) {
                return;
            }
            let is_kept = asked.kept.is_some();
            let rest = self.rest_of_post(asked.account.as_ref(), id);
            let what = match asked.what {
                What::Keep if is_kept && rest == Rest::InMemory => TRY_AGAIN,
                What::Keep => "Not saved",
                _ => "Not sent",
            };
            self.end_saving();
            self.front.messages.fail(&format!("{what}: {why}"));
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

    pub(in crate::ui::app) fn lose_post_answers(&mut self) {
        let mut asked = self.posts.asked.iter();
        let is_unknown = asked.any(|asked| matches!(asked.what, What::Send(_)));
        let is_unsaved = self.posts.is_saving();
        for asked in std::mem::take(&mut self.posts.asked) {
            self.follow_hours(&asked, None);
        }
        if is_unsaved {
            self.say_unknown_save();
        }
        if is_unknown {
            self.front.messages.fail(&self.says(UNKNOWN));
        }
    }

    pub(in crate::ui::app) fn find_engine_for_post(&mut self) {
        let is_connected = self.front.engine == Engine::Connected;
        if let Some(sheet) = self.posting().and_then(|posting| posting.sheet.as_mut()) {
            sheet.is_alone = !is_connected;
            if is_connected {
                sheet.problem = None;
            }
        }
    }
}
