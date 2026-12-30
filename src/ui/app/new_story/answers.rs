//! What the engine says about new stories, and what if it says nothing any more.

use uuid::Uuid;

use super::ai::Request;
use super::{App, Asked, Dialog, Engine, Form, NOT_HERE, Rest, UNKNOWN, What, Writing, Yes, edit};
use crate::domain::{Notice, StoryAnswer, StoryKey, StoryPage, Subject};
use crate::ui::app::dialogs::NOT_FOR_THIS_ACCOUNT;
use crate::ui::app::kept::{end_saving, say_kept, say_unknown_save};
use crate::ui::app::questions::{Question, ToShow};
use crate::ui::text::{clean, fit};

/// Columns for a title in a message.
pub(super) const NAME: usize = 30;

impl App {
    pub(in crate::ui::app) fn on_story_answer(&mut self, ask: u64, answer: StoryAnswer) {
        let at = self.asked.iter().position(|asked| asked.ask == ask);
        let Some(asked) = at.map(|at| self.asked.remove(at)) else {
            return;
        };
        let is_awaited = self
            .writing()
            .is_some_and(|writing| writing.waits_for.take_if(|x| *x == ask).is_some());
        let ai = self.take_request(ask);
        if self.is_foreign(&asked) && asks_about_story(&answer, ai.as_ref()) {
            self.front.messages.fail(NOT_FOR_THIS_ACCOUNT);
            return;
        }
        self.catch_up_with(&asked, ai.as_ref(), &answer);
        match (answer, asked.what.clone()) {
            (StoryAnswer::Page(page), _) if is_awaited => self.show_page(*page),
            (StoryAnswer::Partly { page, replaced }, _) => {
                self.on_partly(*page, replaced, is_awaited, &asked);
            }
            (StoryAnswer::Done(text), What::Said(Subject::Split(_))) => {
                self.front.messages.inform(&text);
            }
            // The user has closed the form meanwhile, or the box with the ideas has
            // said it already.
            (StoryAnswer::Page(_), _) | (StoryAnswer::Done(_), What::Idea | What::Said(_)) => {}
            (kept @ StoryAnswer::Kept { .. }, _) => self.on_kept(&asked, kept),
            (StoryAnswer::NeedsAgreement(problems), _) if is_awaited => {
                let text = format!("{}\nCreate the story anyway?", problems.join("\n"));
                self.ask_about_form(Question::story(&text, Yes::Agree));
            }
            (StoryAnswer::NeedsConfirmation(text), _) if is_awaited => {
                let edits = asked.edits.is_some();
                self.ask_about_form(Question::story(&text, Yes::Confirm { edits }));
            }
            (StoryAnswer::NeedsConfirmation(text), What::Anyway(id)) => {
                self.front
                    .ask_later(Question::story(&text, Yes::CreateAnyway(id)));
            }
            (
                StoryAnswer::WouldLose { question, yes }
                | StoryAnswer::HasChanged { question, yes },
                _,
            ) => {
                self.front.messages.forget_news();
                self.front
                    .ask_later(Question::story(&question, Yes::Send(yes)));
            }
            (StoryAnswer::NeedsConfirmation(text), What::Back(id)) => {
                self.front.messages.forget_news();
                self.front
                    .ask_later(Question::story(&text, Yes::TakeBack(id)));
            }
            (
                answer @ (StoryAnswer::NeedsAiConsent { .. }
                | StoryAnswer::NeedsChecks { .. }
                | StoryAnswer::Improved { .. }
                | StoryAnswer::Ideas(_)
                | StoryAnswer::Told(_)
                | StoryAnswer::Slides(_)
                | StoryAnswer::AiEnded(_)),
                _,
            ) => self.on_ai_answer(ai, answer),
            (StoryAnswer::Stays(why), what) => {
                if let What::Back(id) = what {
                    self.settle_made(id);
                }
                self.front.messages.forget_news();
                self.front.messages.fail(&why);
            }
            (StoryAnswer::Replaced(notice), _) => {
                self.end_send(&What::Send, is_awaited);
                self.front.messages.forget_news();
                self.tell_replaced_by(&asked, &notice);
            }
            (StoryAnswer::NeedsConfirmation(_), What::Send) if asked.edits.is_some() => {
                let text = format!(
                    "{} isn't saved: {} has a question. Edit it again.",
                    asked.name,
                    self.service().name()
                );
                self.front.messages.fail(&text);
            }
            (StoryAnswer::NeedsAgreement(_) | StoryAnswer::NeedsConfirmation(_), _) => {
                self.front.messages.inform(self.kept_draft());
            }
            (StoryAnswer::NotSent { id, why }, _) => {
                self.on_not_sent(id, &why, is_awaited, &asked);
            }
            (StoryAnswer::Done(text), what) => {
                self.end_send(&what, is_awaited);
                self.on_done(&what, ai.as_ref(), &text);
            }
            (StoryAnswer::Failed(why), What::Page) if is_awaited => self.on_no_page(why),
            (StoryAnswer::Failed(why), what) => {
                self.on_ai_failed(ai.as_ref());
                self.end_send(&what, is_awaited);
                self.front.messages.forget_news();
                self.front.messages.fail(&why);
            }
        }
    }

    fn on_done(&mut self, what: &What, ai: Option<&Request>, text: &str) {
        if let What::Back(id) = what {
            self.settle_made(*id);
        }
        match ai.and_then(Request::shown_at) {
            Some(at) => self.on_said(&at, text),
            None => self.front.messages.inform(text),
        }
    }

    /// What every answer can change, whatever it says.
    fn catch_up_with(&mut self, asked: &Asked, ai: Option<&Request>, answer: &StoryAnswer) {
        self.read_after_edit(asked);
        self.read_what_was_said(asked, ai);
        self.settle_split(asked.ask, answer);
    }

    /// Also after a failure: another window can have changed it.
    fn read_what_was_said(&mut self, asked: &Asked, ai: Option<&Request>) {
        let at = match &asked.what {
            What::Said(at) => Some(at.clone()),
            _ => ai.and_then(Request::shown_at),
        };
        if let Some(at) = at {
            self.read_in_all(&at);
        }
    }

    /// Also after a failure: Jira can have some of the change.
    fn read_after_edit(&mut self, asked: &Asked) {
        if asked.what == What::Send
            && let Some(key) = &asked.edits
        {
            self.read_changed(Some(key));
        }
    }

    fn on_no_page(&mut self, why: String) {
        let form = self.writing().and_then(|writing| writing.form.as_mut());
        match form {
            Some(form) => form.problem = Some(why),
            None => {
                self.close_writing();
                // The note that it was to be made of can be gone.
                self.read_noticed_again();
                self.front.messages.fail(&why);
            }
        }
    }

    pub(super) fn ask_about_form(&mut self, question: Question) {
        self.front
            .ask_before(question, |dialog| matches!(dialog, Dialog::Story(_)));
    }

    /// Jira has some of a change, or something of others was replaced.
    fn on_partly(
        &mut self,
        page: StoryPage,
        replaced: Option<Notice>,
        is_awaited: bool,
        asked: &Asked,
    ) {
        if is_awaited {
            self.show_page(page);
            if replaced.is_some() && self.is_foreign(asked) {
                self.front.messages.fail(NOT_HERE);
            } else if let Some(notice) = replaced {
                let text = format!(
                    "{}\nWhat isn't saved yet is still in the form.",
                    notice.text
                );
                let question =
                    Question::story(&text, Yes::GoOn).with_notice(ToShow::Replaced(notice.id));
                self.ask_about_form(question);
            }
            return;
        }
        if let Some(note) = page.notes.first() {
            self.front.messages.forget_news();
            self.front
                .messages
                .fail(&format!("{note} ({})", asked.name));
        }
        if let Some(notice) = replaced {
            self.tell_replaced_by(asked, &notice);
        }
    }

    /// Whether the user sees another account by now.
    fn is_foreign(&self, asked: &Asked) -> bool {
        asked.account != self.account()
    }

    fn tell_replaced_by(&mut self, asked: &Asked, notice: &Notice) {
        if self.is_foreign(asked) {
            self.front.messages.fail(NOT_HERE);
        } else {
            self.tell_replaced(notice, &StoryKey(asked.name.clone()));
        }
    }

    fn end_send(&mut self, what: &What, is_awaited: bool) {
        if *what == What::Send && is_awaited {
            self.close_writing();
        }
        // The story can be made of a note, which is off the list then.
        if matches!(what, What::Send | What::Anyway(_)) {
            self.read_noticed_again();
        }
    }

    pub(super) fn show_page(&mut self, mut page: StoryPage) {
        let found = page.found.take();
        let snapshot = self.snapshot.take();
        if let Some(writing) = self.writing() {
            writing.seen = vec![page.version];
            if let Some(edit) = &page.edit {
                // Its story may have another key by now.
                writing.edits = Some(edit.key.clone());
            }
            writing.is_typed |= page.edit.as_ref().is_some_and(|edit| edit.is_changed);
            writing.is_typed |= page.is_kept;
            writing.noticed.clone_from(&page.noticed);
            writing.form = Some(match writing.form.take() {
                Some(form) => {
                    // The engine has it only in memory so far.
                    writing.is_dirty = writing.is_typed;
                    form.with_page(page, snapshot.as_ref())
                }
                None => {
                    let input = &page.input;
                    writing.first_place = Some((input.project.clone(), input.kind.clone()));
                    Form::new(page, snapshot.as_ref())
                }
            });
        }
        self.snapshot = snapshot;
        if let Some(found) = found {
            self.offer_found(found);
        }
    }

    /// The draft has this ID and this version now.
    fn on_kept(&mut self, asked: &Asked, answer: StoryAnswer) {
        let StoryAnswer::Kept {
            id,
            version,
            remarks,
            moved,
        } = answer
        else {
            return;
        };
        let is_foreign = self.is_foreign(asked);
        let writing = self.writing();
        let kept = writing.and_then(|writing| {
            let kept = writing
                .keeping
                .take_if(|keeping| keeping.ask == asked.ask)?;
            Some((writing, kept))
        });
        let Some((writing, kept)) = kept else {
            // The form was closed meanwhile.
            let edits = asked.edits.as_ref();
            let rest = self.rest_of_draft(asked.account.as_ref(), edits, id);
            let key = edits.map(|key| clean(&key.0));
            let kept = asked.kept.as_deref();
            let kept = kept.map(|kept| self.where_it_is(rest, key.as_deref(), kept));
            let (kept, moved, is_saving) = (kept.as_deref(), moved.as_deref(), self.is_saving());
            say_kept(kept, moved, is_foreign, is_saving, &mut self.front.messages);
            return;
        };
        writing.note_kept(kept, version);
        writing.is_agreed = writing.is_agreed && moved.is_none();
        if let Some(form) = &mut writing.form {
            form.id = id;
            form.remarks = remarks;
            form.tell(moved);
        }
    }

    /// The text is still there: in the form, or as a draft.
    fn on_not_sent(&mut self, id: Uuid, why: &str, is_awaited: bool, asked: &Asked) {
        let (ask, what) = (asked.ask, asked.what.clone());
        let writing = self.writing();
        let has_failed =
            |writing: &Writing| writing.keeping.is_some_and(|keeping| keeping.ask == ask);
        let writing = writing.filter(|writing| is_awaited || has_failed(writing));
        if let Some(writing) = writing {
            writing.keeping = writing.keeping.filter(|keeping| keeping.ask != ask);
            // The next save may work.
            writing.is_dirty = writing.is_typed;
            if let Some(form) = &mut writing.form {
                form.id = id;
                form.problem = Some(why.into());
            }
            return;
        }
        if what == What::Keep && self.is_asked_again(asked, id) {
            return;
        }
        // The news first: a long title would push it out of a small window.
        let name = match asked.name.as_str() {
            "" => String::new(),
            name => format!(" ({})", fit(name, NAME)),
        };
        let text = match what {
            What::Keep => match self.how_to_try_again(asked, id) {
                Some(next) => format!("Not saved. {next} to try again: {why}"),
                None => format!("Not saved: {why}{name}"),
            },
            _ if asked.edits.is_some() => format!("{}: {why}{name}", self.says("Not in Jira")),
            // An earlier try may have worked, so it says only what is known.
            What::Anyway(_) => why.into(),
            _ => format!("Not created: {why}{name}"),
        };
        end_saving(self.is_saving(), &mut self.front.messages);
        self.front.messages.fail(&text);
    }

    /// Whether a later question has all words of this one. Then only its answer
    /// counts. `id` is the draft in the answer to this one, which can be a copy that
    /// no other question is about.
    fn is_asked_again(&self, asked: &Asked, id: Uuid) -> bool {
        let is_later = |x: &Asked| x.draft == Some(id) && x.ask > asked.ask;
        self.asked.iter().any(is_later)
    }

    /// Where a closed form's text still is, if only the engine's memory has it.
    fn how_to_try_again(&self, asked: &Asked, id: Uuid) -> Option<String> {
        asked.kept.as_ref()?;
        let edits = asked.edits.as_ref();
        let rest = self.rest_of_draft(asked.account.as_ref(), edits, id);
        (rest == Rest::InMemory).then(|| match edits {
            Some(key) => format!("Edit {}", clean(&key.0)),
            None => "Open it in :backlog".into(),
        })
    }

    /// The forms stay without an engine, with a word about what is unknown.
    pub(in crate::ui::app) fn lose_story_answers(&mut self) {
        let mut asked = self.asked.iter();
        let sent = asked.find(|x| matches!(x.what, What::Send | What::Anyway(_)));
        let unknown = sent.map(|x| {
            if x.edits.is_some() {
                edit::UNKNOWN
            } else {
                UNKNOWN
            }
        });
        let is_unsaved = self.asked.iter().any(Asked::is_saving);
        self.asked.clear();
        self.front.dialogs.retain_mut(|dialog| match dialog {
            Dialog::Story(writing) => writing.lose_engine(),
            Dialog::Post(posting) => posting.lose_engine(),
            Dialog::Ideas(_) | Dialog::Form(_) | Dialog::Agent(_) => true,
            Dialog::Question(question) => question.is_about_improved() || question.is_only_read(),
            _ => false,
        });
        if is_unsaved {
            say_unknown_save(&mut self.front.messages);
        }
        if let Some(unknown) = unknown {
            self.front.messages.fail(unknown);
        }
        self.lose_ai();
    }

    pub(in crate::ui::app) fn find_engine(&mut self) {
        let is_connected = self.front.engine == Engine::Connected;
        if let Some(form) = self.writing().and_then(|writing| writing.form.as_mut()) {
            form.is_alone = !is_connected;
            if is_connected {
                form.problem = None;
            }
        }
    }
}

/// Whether it asks about a story of the account that it was for. With another one, the user
/// sees other stories, perhaps with the same keys.
fn asks_about_story(answer: &StoryAnswer, ai: Option<&Request>) -> bool {
    match answer {
        StoryAnswer::WouldLose { .. }
        | StoryAnswer::HasChanged { .. }
        | StoryAnswer::NeedsChecks { .. }
        | StoryAnswer::Told(_)
        | StoryAnswer::Slides(_)
        | StoryAnswer::Improved { .. } => true,
        StoryAnswer::NeedsAiConsent { .. } => ai.is_some_and(Request::is_about_story),
        _ => false,
    }
}
