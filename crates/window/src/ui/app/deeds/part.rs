//! What a form and its deed go through: shown, sent, aside, done or open again.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use jiff::Timestamp;
use uuid::Uuid;

use super::form::{OpenForm, TRY_AGAIN};
use super::{Asked, DeedPart};
use crate::domain::{Consent, Content, Doubt, Errand, ItemRef, MadeItem};
use crate::protocol::{ActionOutcome, ToEngine};
use crate::ui::app::Effect;
use crate::ui::app::dialogs::{Dialog, UNCHANGED};
use crate::ui::app::questions::Question;
use crate::ui::app::shown::Shown;
use crate::ui::app::start_agent::looks_at_gaps;
use crate::ui::app::typed::{TypedWord, Word};
use crate::ui::forms::{Form, FormStep, SEND};
use crate::ui::hits::Target;

const ASIDE: &str = "This goes on. If it doesn't work, your text comes back.";
const NO_ANSWER: &str = "The engine asked something that this version doesn't know.";

/// What only the window can do after a key in a form.
pub enum FormNext {
    Step(FormStep),
    /// Read all of it again.
    Sync,
}

impl DeedPart<'_> {
    pub fn show(&mut self, form: Box<dyn Form>, me: Option<String>) -> Vec<Effect> {
        let form = self.with_kept_text(form, me);
        let request = form.form.first_draft();
        self.around
            .front
            .dialogs
            .push_front(Dialog::Form(Box::new(form)));
        let effects = request.map(|request| self.ask_for_notes(request));
        effects.unwrap_or_default()
    }

    /// `only_looks` says that what it waits for changes nothing, so that it can close.
    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp, only_looks: bool) -> FormNext {
        let is_held = event.kind == KeyEventKind::Repeat;
        // Some terminals also tell this, or that Num Lock is on. For a form, it is the same key.
        let event = KeyEvent::new(event.code, event.modifiers);
        let form = self.around.front.form();
        let Some(form) = form.filter(|form| form.shown.was_drawn()) else {
            return FormNext::Step(FormStep::Stay);
        };
        let is_close = event.code == KeyCode::Esc;
        if form.waits_for.is_some() {
            if is_close && only_looks {
                self.around.front.close_form();
            } else if is_close {
                self.put_aside();
            }
            return FormNext::Step(FormStep::Stay);
        }
        if form.split_ask.is_some() && is_close {
            self.around.front.close_form();
            return FormNext::Step(FormStep::Stay);
        }
        if event == TRY_AGAIN && form.has_failed() {
            form.looks.retry();
            return FormNext::Sync;
        }
        // What it asks can have changed right before, so the key was meant for something else.
        let is_answer = event == SEND || form.form.is_answer(event);
        if is_answer && (is_held || !form.takes_answers(now)) {
            return FormNext::Step(FormStep::Stay);
        }
        let step = form.step(|form| form.on_key(event));
        form.follow_question();
        FormNext::Step(step)
    }

    /// The form goes, but comes back if its deed wasn't done.
    fn put_aside(&mut self) {
        if let Some(Dialog::Form(form)) = self.around.front.dialogs.pop_front() {
            self.mine.aside.push(*form);
            self.around.front.messages.inform(ASIDE);
        }
    }

    /// Gives the answer back if it isn't for a form.
    pub fn take_look(
        &mut self,
        ask: u64,
        answer: Result<Box<Content>, String>,
    ) -> Option<Result<Box<Content>, String>> {
        let gaps = looks_at_gaps(self.around.front);
        if let Some(looks) = gaps.filter(|looks| looks.waits_for(ask)) {
            looks.answer(ask, answer);
            return None;
        }
        let form = self.around.front.form();
        let Some(form) = form.filter(|form| form.looks.waits_for(ask)) else {
            return Some(answer);
        };
        // It can be about what the form wanted before the last key.
        let awaited = form.looks.awaited();
        let is_wanted = awaited.is_some_and(|at| form.wanted.contains(at));
        if let Some(content) = answer.as_ref().ok().filter(|_| is_wanted) {
            form.form.on_look(content);
            if form.next.is_none() {
                form.next = form.form.draft_after_look().map(FormStep::Draft);
            }
            form.follow_question();
        }
        form.looks.answer(ask, answer);
        None
    }

    pub fn send_new(&mut self, me: Option<String>, errand: Errand) -> Vec<Effect> {
        let text = errand.deed.has_text().then(|| Uuid::new_v4().into());
        let errand = Errand {
            text: errand.text.or(text),
            ..errand
        };
        let id = self.around.front.last_id + 1;
        let asked = Asked {
            id,
            me,
            errand,
            is_agreed: false,
        };
        let effects = self.send(asked, Consent::None);
        if !effects.is_empty() {
            self.around.front.last_id = id;
        }
        effects
    }

    /// An answer keeps the number of its question, so that the engine knows which
    /// one it is. Without an engine nothing is sent, and the form is there again.
    pub fn send(&mut self, asked: Asked, consent: Consent) -> Vec<Effect> {
        if !self.around.front.finds_engine() {
            self.reopen(asked.id);
            return Vec::new();
        }
        let Asked { id, me, errand, .. } = asked.clone();
        let is_agreed = consent != Consent::None;
        self.mine.asked.push(Asked { is_agreed, ..asked });
        vec![Effect::Send(ToEngine::Do {
            id,
            me,
            errand: Box::new(errand),
            consent,
        })]
    }

    /// The user has looked for it on GitHub.
    pub fn settle_doubt(&mut self, doubt: Doubt, is_there: bool) -> Vec<Effect> {
        self.around.front.dialogs.pop_front();
        let Doubt { id, at, .. } = doubt;
        vec![Effect::Send(ToEngine::Settle { id, at, is_there })]
    }

    /// What became of a deed.
    pub fn on_outcome(&mut self, asked: Asked, outcome: ActionOutcome) {
        let id = asked.id;
        match outcome {
            ActionOutcome::Done(text) => {
                self.finish_form(id, &asked);
                if !text.is_empty() {
                    self.around.front.messages.inform(&text);
                }
            }
            ActionOutcome::Made {
                text,
                item,
                is_whole,
            } => {
                self.finish_form(id, &asked);
                self.tell_made(&text, item, is_whole);
            }
            ActionOutcome::Taken { text, since } => {
                self.keep_taken(&asked, since);
                self.around.front.messages.inform(&text);
            }
            ActionOutcome::NeedsConfirmation(text) => {
                self.ask_first(id, Question::deed(&text, asked).into());
            }
            ActionOutcome::NeedsTyped { question, .. } => {
                let typed = TypedWord::new(&question, asked);
                self.ask_first(id, Dialog::Typed(Box::new(typed)));
            }
            ActionOutcome::Failed(text) | ActionOutcome::Busy(text) => {
                self.reopen(id);
                self.around.front.messages.fail(&text);
            }
            // These are for stories.
            ActionOutcome::Choose { .. }
            | ActionOutcome::NeedsFields(_)
            | ActionOutcome::Replaced { .. } => {
                self.reopen(id);
                self.around.front.messages.fail(NO_ANSWER);
            }
        }
    }

    /// A click on the message opens what was made. Something new opens by itself.
    pub fn tell_made(&mut self, text: &str, item: Option<MadeItem>, is_whole: bool) {
        let (item, is_new) = match item {
            Some(MadeItem::Pr(pr)) => (Some(ItemRef::Pr(pr)), true),
            Some(MadeItem::Run { id, .. }) => (Some(ItemRef::Run(id)), true),
            // Who writes a comment has its pull request open.
            Some(MadeItem::Comment { pr, .. }) => (Some(ItemRef::Pr(pr)), false),
            None => (None, false),
        };
        self.mine.made = item.clone().filter(|_| is_new);
        let offer = item.map(Target::Item);
        if is_whole {
            self.around.front.messages.inform_with(text, offer);
        } else {
            self.around.front.messages.fail_with(text, offer);
        }
    }

    /// A question about the open form comes before it, and any other waits.
    fn ask_first(&mut self, id: u64, question: Dialog) {
        self.around.front.ask_before(
            question,
            |dialog| matches!(dialog, Dialog::Form(form) if form.waits_for == Some(id)),
        );
    }

    pub fn on_typed_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        let Some(Dialog::Typed(typed)) = self.around.front.dialogs.front_mut() else {
            return Vec::new();
        };
        let word = typed.on_key(event, now);
        if word == Word::Open {
            return Vec::new();
        }
        let asked = typed.asked().clone();
        self.around.front.dialogs.pop_front();
        match word {
            Word::Typed(text) => self.send(asked, Consent::Typed(text)),
            _ => {
                self.around.front.messages.inform(UNCHANGED);
                self.reopen(asked.id);
                Vec::new()
            }
        }
    }

    /// The engine has what this form told a work. Returns whether the form stays, because it
    /// still has something to ask.
    pub fn on_told(&mut self, id: u64) -> bool {
        let form = self.around.front.form();
        if let Some(form) = form.filter(|form| form.waits_for == Some(id))
            && form.form.on_told()
        {
            form.waits_for = None;
            return true;
        }
        self.drop_form(id);
        false
    }

    /// Its text was not taken. If that is because the work asks something else by now, the
    /// form has to show that, or the text could never be sent: see [`Self::follow_works`].
    pub fn on_refusal(&mut self, id: u64) {
        self.waiting(id).for_each(|form| form.form.on_refusal());
        self.reopen(id);
    }

    /// Tells the forms how the works are now.
    pub fn follow_works(&mut self) {
        let Some(works) = self.around.snapshot.and_then(|s| s.works.as_ref()) else {
            return;
        };
        for form in self.mine.forms(self.around.front) {
            if form.form.on_works(works) {
                form.shown = Shown::default();
                // What it has read was about something else.
                for at in &form.wanted {
                    form.looks.read_again(at);
                }
            }
        }
    }

    /// The form that waits for this number, wherever it is.
    pub fn waiting(&mut self, id: u64) -> impl Iterator<Item = &mut OpenForm> {
        let forms = self.mine.forms(self.around.front);
        forms.filter(move |form| form.waits_for == Some(id))
    }

    /// Nothing was done, or nobody knows, so the user can go on with the form.
    pub fn reopen(&mut self, id: u64) {
        let is_its = |form: &OpenForm| form.waits_for == Some(id);
        if let Some(index) = self.mine.aside.iter().position(is_its) {
            let form = self.mine.aside.remove(index);
            self.come_back(form);
        } else if let Some(form) = self.around.front.form().filter(|form| is_its(form)) {
            form.waits_for = None;
        }
    }

    /// As if it was never shown, and behind what is open now.
    pub fn come_back(&mut self, form: OpenForm) {
        let mut form = OpenForm {
            waits_for: None,
            taken: None,
            sent: None,
            shown: Shown::default(),
            ..form
        };
        // An answer that came meanwhile found nobody.
        form.looks.forget_question();
        self.around
            .front
            .dialogs
            .push_back(Dialog::Form(Box::new(form)));
    }

    pub fn drop_form(&mut self, id: u64) {
        let is_its = |form: &OpenForm| form.waits_for == Some(id);
        self.mine.aside.retain(|form| !is_its(form));
        self.around
            .front
            .dialogs
            .retain(|dialog| !matches!(dialog, Dialog::Form(form) if is_its(form)));
    }
}
