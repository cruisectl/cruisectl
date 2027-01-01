//! The texts of forms. None gets lost before it's certain that GitHub has it.

use std::mem;

use jiff::Timestamp;

use super::{Asked, DeedPart, OpenForm};
use crate::domain::{
    Deed, DeedId, Errand, ItemRef, KeptText, Person, ReviewDraft, Snapshot, TextRef,
};
use crate::protocol::DraftRequest;
use crate::ui::app::dialogs::Dialog;
use crate::ui::app::questions::Question;
use crate::ui::app::{App, Effect, Leaving};
use crate::ui::forms::Form;
use crate::ui::screens::detail::Detail;

const BACK: &str = "Your last text is back. It may not be on GitHub.";
/// GitHub never gets this one.
const REASON_BACK: &str = "Your last text is back.";
const NOT_DONE: &str = "This wasn't done, so you can go on with it here. The log says why.";
const UNCLEAR: &str = "Nobody knows whether this worked. Look at it on GitHub before you send it \
    again.";
const CHANGED_AGAIN: &str = "The login changed again, so nothing was sent.";
const NOT_LISTED: &str = "It isn't in the lists yet. Try again in a moment.";
const STOPPED: &str = "The engine stopped before it answered.";

/// A deed that GitHub has taken but not done.
#[derive(Debug)]
pub struct Taken {
    id: DeedId,
    since: Timestamp,
}

enum End {
    Made,
    NotMade,
    Unclear,
}

impl Taken {
    /// How it ended, if the engine says so. An older snapshot can still have an older
    /// state, and one that lacks the deed says nothing.
    fn end(&self, snapshot: &Snapshot) -> Option<End> {
        let is_it = |id: &DeedId, since: Timestamp| *id == self.id && since >= self.since;
        let mut ended = snapshot.ended.iter();
        if let Some(ended) = ended.find(|ended| is_it(&ended.id, ended.since)) {
            return Some(if ended.is_made {
                End::Made
            } else {
                End::NotMade
            });
        }
        let mut doubts = snapshot.doubts.iter();
        let is_unclear = doubts.any(|doubt| is_it(&doubt.id, doubt.since) && !doubt.is_taken);
        is_unclear.then_some(End::Unclear)
    }
}

impl DeedPart<'_> {
    /// Fills in the newest text that was written in such a form and may not be on
    /// GitHub. Another form can have it already.
    pub fn with_kept_text(&mut self, mut form: Box<dyn Form>, me: Option<String>) -> OpenForm {
        let is_free = |text: &&KeptText| {
            let mut others = self.mine.aside.iter();
            others.all(|other| !other.text.names(text.id))
        };
        let texts = kept_texts(self.around.snapshot);
        let mut texts = texts.iter().filter(is_free);
        let kept = texts.find(|text| form.on_kept(&text.deed));
        let kept = kept.map(|kept| (kept.id, kept.deed.clone()));
        let form = OpenForm::new(form, me);
        match kept {
            Some((id, deed)) => {
                let is_reason = is_reason(&deed);
                self.around
                    .front
                    .messages
                    .inform(if is_reason { REASON_BACK } else { BACK });
                OpenForm {
                    text: id.into(),
                    named: Some(deed),
                    ..form
                }
            }
            None => form,
        }
    }

    /// The user leaves the open form. What they wrote goes only after a yes.
    pub fn leave(&mut self) {
        let unkept = self
            .around
            .front
            .form()
            .filter(|form| form.form.has_unkept_text());
        if let Some(form) = unkept {
            let question = Question::drop_unkept(form.form.asks_to_leave());
            self.around.front.dialogs.push_front(question.into());
            return;
        }
        let texts = kept_texts(self.around.snapshot);
        let has_text = self.around.front.form().is_some_and(|form| {
            form.form.holds().is_some() || texts.iter().any(|text| form.text.names(text.id))
        });
        if has_text {
            self.around
                .front
                .dialogs
                .push_front(Question::drop_text().into());
        } else {
            self.around.front.close_form();
        }
    }

    /// The user goes on with it later. The form stays if nobody can keep its text.
    pub fn keep_text(&mut self) -> Vec<Effect> {
        let Some(form) = self.around.front.form() else {
            return Vec::new();
        };
        let me = form.me.clone();
        let held = form.form.holds().map(|deed| (form.name(&deed), deed));
        let texts = kept_texts(self.around.snapshot);
        let is_kept = |text: &TextRef, deed: &Deed| {
            let mut texts = texts.iter();
            texts.any(|kept| kept.id == text.id && kept.deed == *deed)
        };
        let Some((text, deed)) = held.filter(|(text, deed)| !is_kept(text, deed)) else {
            self.around.front.close_form();
            return Vec::new();
        };
        let deed = Box::new(deed);
        let Some((_, effect)) =
            self.around
                .front
                .ask_draft(DraftRequest::KeepText { text, me, deed })
        else {
            return Vec::new();
        };
        self.around.front.close_form();
        vec![effect]
    }

    /// The user doesn't want it any more.
    pub fn drop_text(&mut self) -> Vec<Effect> {
        let named = self.around.front.form().filter(|form| form.named.is_some());
        let text = named.map(|form| form.text.clone());
        self.around.front.close_form();
        let asked = text.and_then(|text| self.around.front.ask_draft(DraftRequest::DropText(text)));
        asked.map(|(_, effect)| effect).into_iter().collect()
    }

    pub fn ask_for_notes(&mut self, request: DraftRequest) -> Vec<Effect> {
        let Some((ask, effect)) = self.around.front.ask_draft(request) else {
            if let Some(form) = self.around.front.form() {
                form.next = Some(form.form.on_draft(Err(STOPPED)));
            }
            return Vec::new();
        };
        if let Some(form) = self.around.front.form() {
            form.draft_ask = Some(ask);
        }
        vec![effect]
    }

    pub fn on_draft(&mut self, ask: u64, answer: &Result<Option<Box<ReviewDraft>>, String>) {
        if let Err(why) = answer {
            self.around.front.messages.fail(why);
        }
        if let Some(form) = self
            .around
            .front
            .form()
            .filter(|form| form.draft_ask == Some(ask))
        {
            form.draft_ask = None;
            let answer = answer.as_ref().map(Option::as_deref);
            form.next = Some(form.form.on_draft(answer.map_err(String::as_str)));
        }
    }

    /// Sends what the open form decided. If the login changed since it was opened,
    /// the user decides first whether that is all right.
    pub fn send_from_form(&mut self, errand: Errand) -> Vec<Effect> {
        let Some(form) = self.around.front.form() else {
            return Vec::new();
        };
        let errand = Errand {
            text: errand.deed.has_text().then(|| form.name(&errand.deed)),
            ..errand
        };
        let me = form.me.clone();
        let now = self
            .around
            .snapshot
            .as_ref()
            .and_then(|s| s.github_me.clone());
        if let Some(now) = now.filter(|now| me.as_ref() != Some(&now.id)) {
            let question = Question::other_login(now, errand);
            self.around.front.dialogs.push_front(question.into());
            return Vec::new();
        }
        let effects = self.send_new(me, errand);
        let id = (!effects.is_empty()).then_some(self.around.front.last_id);
        if let Some(form) = self.around.front.form() {
            form.waits_for = id;
        }
        effects
    }

    /// The user has said yes to this login. If it is another one by now, the yes
    /// was not about that.
    pub fn go_on_as(&mut self, me: &Person, errand: Errand) -> Vec<Effect> {
        let now = self
            .around
            .snapshot
            .as_ref()
            .and_then(|s| s.github_me.as_ref());
        if now.is_none_or(|now| now.id != me.id) {
            self.around.front.messages.inform(CHANGED_AGAIN);
            return Vec::new();
        }
        if let Some(form) = self.around.front.form() {
            form.me = Some(me.id.clone());
        }
        self.send_from_form(errand)
    }

    /// GitHub has the deed but can still refuse it, so its form only goes aside.
    pub fn keep_taken(&mut self, asked: &Asked, since: Timestamp) {
        let is_its = |form: &OpenForm| form.waits_for == Some(asked.id);
        let of_dialog =
            |dialog: &Dialog| matches!(dialog, Dialog::Form(form) if is_its(form.as_ref()));
        let place = self.around.front.dialogs.iter().position(of_dialog);
        if let Some(Dialog::Form(form)) =
            place.and_then(|place| self.around.front.dialogs.remove(place))
        {
            self.mine.aside.push(*form);
        }
        if let Some(form) = self.mine.aside.iter_mut().find(|form| is_its(form)) {
            form.waits_for = None;
            form.sent = Some(asked.errand.deed.clone());
            form.taken = Some(Taken {
                id: DeedId::of(asked.me.as_deref(), &asked.errand.deed),
                since,
            });
        }
    }

    /// Goes by a new snapshot: the texts from before, and how the deeds aside have ended.
    pub fn follow(&mut self) {
        let Some(snapshot) = self.around.snapshot else {
            return;
        };
        // What a cut one lacks can still be there.
        if !snapshot.is_cut && !mem::replace(&mut self.mine.told_texts, true) {
            let has_reason = snapshot.texts.iter().any(|text| is_reason(&text.deed));
            match snapshot.texts.len() {
                0 => {}
                1 if has_reason => self
                    .around
                    .front
                    .messages
                    .inform("One of your texts is kept. Go on where you wrote it."),
                many if has_reason => self.around.front.messages.inform(&format!(
                    "{many} of your texts are kept. Go on where you wrote them."
                )),
                1 => self.around.front.messages.inform(
                    "One of your texts may not be on GitHub. Go on where you wrote it, or see \
                     the log.",
                ),
                many => self.around.front.messages.inform(&format!(
                    "{many} of your texts may not be on GitHub. Go on where you wrote them."
                )),
            }
        }
        let end = |form: &OpenForm| form.taken.as_ref()?.end(snapshot);
        let ends: Vec<Option<End>> = self.mine.aside.iter().map(end).collect();
        for (form, end) in mem::take(&mut self.mine.aside).into_iter().zip(ends) {
            match end {
                None => self.mine.aside.push(form),
                Some(End::Made) => self.finish_aside(&form),
                Some(End::NotMade) => {
                    self.come_back(form);
                    self.around.front.messages.fail(NOT_DONE);
                }
                Some(End::Unclear) => {
                    self.come_back(form);
                    self.around.front.messages.fail(UNCLEAR);
                }
            }
        }
    }

    /// Nobody will say what became of the deeds on their way. The texts stay.
    pub fn lose(&mut self) {
        self.mine.asked.clear();
        if let Some(form) = self.around.front.form() {
            form.waits_for = None;
            form.looks.forget_question();
            form.split_ask = None;
            if form.draft_ask.take().is_some() {
                form.next = Some(form.form.on_draft(Err(STOPPED)));
            }
        }
        // The next engine still knows what GitHub has taken.
        let lost = |form: &mut OpenForm| form.taken.is_none();
        let lost: Vec<OpenForm> = self.mine.aside.extract_if(.., lost).collect();
        for form in lost {
            self.come_back(form);
        }
    }
}

impl App {
    pub(in crate::ui::app) fn open_made(&mut self, item: &ItemRef) {
        let opened = self.snapshot.as_ref().map(|s| Detail::open(item, s));
        let Some(Ok(detail)) = opened else {
            return self.front.messages.inform(NOT_LISTED);
        };
        self.uncover();
        if self.panes.open().is_some() {
            // The program there goes on without its pane.
            self.put_story(self.panes.focused(), detail);
        } else {
            self.open_item(item);
        }
    }

    pub(in crate::ui::app) fn ask_to_quit(&mut self) -> Vec<Effect> {
        self.ask_to_leave(Leaving::ForGood)
    }

    /// Asks only if something would be lost.
    pub(in crate::ui::app) fn ask_to_leave(&mut self, leaving: Leaving) -> Vec<Effect> {
        let why = self.what_would_be_lost();
        if why.is_empty() {
            return self.leave(leaving);
        }
        let question = Question::leave(&why.join(" "), leaving);
        self.front.dialogs.push_front(question.into());
        Vec::new()
    }

    /// All of it: whoever says yes to one thing doesn't know of another.
    fn what_would_be_lost(&self) -> Vec<String> {
        let text = self.deeds.has_text_at_risk(&self.front);
        let text = text.then(|| "Your text is still on its way.".into());
        let file = self.reports.saving > 0;
        let file = file.then(|| "A file is still being saved.".into());
        let unsaved = self.unsaved_pages();
        [text, file].into_iter().chain(unsaved).flatten().collect()
    }
}

/// Those that may not be on GitHub.
fn kept_texts(snapshot: Option<&Snapshot>) -> &[KeptText] {
    snapshot.map_or(&[], |snapshot| &snapshot.texts)
}

/// Why the user rejects a remark, which never goes to GitHub.
fn is_reason(deed: &Deed) -> bool {
    matches!(deed, Deed::Answer { .. })
}
