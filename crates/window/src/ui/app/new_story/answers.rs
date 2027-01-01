//! What the engine says about new stories, and what if it says nothing any more.

use uuid::Uuid;

use super::ai::Request;
use super::edit::tell_replaced;
use super::{
    App, Asked, Dialog, Form, NOT_HERE, Rest, StoryPart, UNKNOWN, What, Writing, Yes, edit,
    rest_of_draft,
};
use crate::domain::report::ToldPage;
use crate::domain::slides::SlidesByAi;
use crate::domain::{Notice, StoryAnswer, StoryKey, StoryPage, Subject};
use crate::ui::app::dialogs::NOT_FOR_THIS_ACCOUNT;
use crate::ui::app::kept::{end_saving, say_kept, say_unknown_save};
use crate::ui::app::questions::{Question, ToShow};
use crate::ui::text::{clean, fit};

/// Columns for a title in a message.
pub(super) const NAME: usize = 30;

/// What only the window can tell or show.
#[derive(Debug)]
pub(super) enum StoryNews {
    /// What an AI said is to be seen there.
    Said(Subject, String),
    /// The text of a report, by the ID under which it was asked for.
    Told(Option<Uuid>, ToldPage),
    Slides(SlidesByAi),
    AiEnded {
        text: String,
        is_ok: bool,
        /// How many stories it has made.
        made: usize,
    },
    /// The list of what agents noticed can be another one now.
    Noticed,
}

/// A question with its answer.
struct Answered {
    asked: Asked,
    /// What an AI was asked for.
    ai: Option<Request>,
    /// Whether the open form waited for it.
    is_awaited: bool,
}

impl App {
    pub(in crate::ui::app) fn on_story_answer(&mut self, ask: u64, answer: StoryAnswer) {
        let Some(answered) = self.story_part().take_asked(ask) else {
            return;
        };
        let is_foreign = answered.asked.account != self.account();
        if is_foreign && asks_about_story(&answer, answered.ai.as_ref()) {
            self.front.messages.fail(NOT_FOR_THIS_ACCOUNT);
            return;
        }
        self.catch_up_with(&answered, &answer);
        match self.story_part().on_answer(answered, answer) {
            Some(StoryNews::Said(at, text)) => self.on_said(&at, &text),
            Some(StoryNews::Told(id, told)) => self.on_told(id, told),
            Some(StoryNews::Slides(written)) => self.on_slides_written(written),
            Some(StoryNews::AiEnded { text, is_ok, made }) => self.on_ai_ended(&text, is_ok, made),
            Some(StoryNews::Noticed) => self.read_noticed_again(),
            None => {}
        }
    }

    /// What every answer can change, whatever it says. After a failure too: Jira can have some
    /// of a change, and another window can have changed what an AI said.
    fn catch_up_with(&mut self, answered: &Answered, answer: &StoryAnswer) {
        let asked = &answered.asked;
        if asked.what == What::Send
            && let Some(key) = &asked.edits
        {
            self.read_changed(Some(key));
        }
        let at = match &asked.what {
            What::Said(at) => Some(at.clone()),
            _ => answered.ai.as_ref().and_then(Request::shown_at),
        };
        if let Some(at) = at {
            self.read_in_all(&at);
        }
        self.settle_split(asked.ask, answer);
    }

    pub(in crate::ui::app) fn lose_story_answers(&mut self) {
        for text in self.story_part().lose_answers() {
            let text = self.with_keys(text.into());
            self.front.messages.fail(&text);
        }
    }
}

impl StoryPart<'_> {
    fn take_asked(&mut self, ask: u64) -> Option<Answered> {
        let at = self.mine.asked.iter().position(|asked| asked.ask == ask)?;
        let writing = self.writing();
        let is_awaited =
            writing.is_some_and(|writing| writing.waits_for.take_if(|x| *x == ask).is_some());
        Some(Answered {
            asked: self.mine.asked.remove(at),
            ai: self.mine.ai.take(ask),
            is_awaited,
        })
    }

    fn on_answer(&mut self, answered: Answered, answer: StoryAnswer) -> Option<StoryNews> {
        let Answered {
            asked,
            ai,
            is_awaited,
        } = answered;
        match (answer, asked.what.clone()) {
            (StoryAnswer::Page(page), _) if is_awaited => self.show_page(*page),
            (StoryAnswer::Partly { page, replaced }, _) => {
                self.on_partly(*page, replaced, is_awaited, &asked);
            }
            (StoryAnswer::Done(text), What::Said(Subject::Split(_))) => {
                self.around.front.messages.inform(&text);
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
                self.around
                    .front
                    .ask_later(Question::story(&text, Yes::CreateAnyway(id)));
            }
            (
                StoryAnswer::WouldLose { question, yes }
                | StoryAnswer::HasChanged { question, yes },
                _,
            ) => {
                self.around.front.messages.forget_news();
                self.around
                    .front
                    .ask_later(Question::story(&question, Yes::Send(yes)));
            }
            (StoryAnswer::NeedsConfirmation(text), What::Back(id)) => {
                self.around.front.messages.forget_news();
                self.around
                    .front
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
            ) => return self.on_ai_answer(ai, answer),
            (StoryAnswer::Stays(why), what) => {
                if let What::Back(id) = what {
                    self.mine.ai.settle_made(id);
                }
                self.around.front.messages.forget_news();
                self.around.front.messages.fail(&why);
            }
            (StoryAnswer::Replaced(notice), _) => {
                self.around.front.messages.forget_news();
                self.tell_replaced_by(&asked, &notice);
                return self.end_send(&What::Send, is_awaited);
            }
            (StoryAnswer::NeedsConfirmation(_), What::Send) if asked.edits.is_some() => {
                let text = format!(
                    "{} isn't saved: {} has a question. Edit it again.",
                    asked.name,
                    self.around.service().name()
                );
                self.around.front.messages.fail(&text);
            }
            (StoryAnswer::NeedsAgreement(_) | StoryAnswer::NeedsConfirmation(_), _) => {
                self.around.front.messages.inform(self.kept_draft());
            }
            (StoryAnswer::NotSent { id, why }, _) => {
                self.on_not_sent(id, &why, is_awaited, &asked);
            }
            (StoryAnswer::Done(text), what) => {
                let news = self.end_send(&what, is_awaited);
                if let What::Back(id) = what {
                    self.mine.ai.settle_made(id);
                }
                if let Some(at) = ai.as_ref().and_then(Request::shown_at) {
                    return Some(StoryNews::Said(at, text));
                }
                self.around.front.messages.inform(&text);
                return news;
            }
            (StoryAnswer::Failed(why), What::Page) if is_awaited => return self.on_no_page(why),
            (StoryAnswer::Failed(why), what) => {
                self.on_ai_failed(ai.as_ref());
                self.around.front.messages.forget_news();
                self.around.front.messages.fail(&why);
                return self.end_send(&what, is_awaited);
            }
        }
        None
    }

    fn on_no_page(&mut self, why: String) -> Option<StoryNews> {
        let form = self.writing().and_then(|writing| writing.form.as_mut());
        match form {
            Some(form) => {
                form.problem = Some(why);
                None
            }
            None => {
                self.close_writing();
                self.around.front.messages.fail(&why);
                // The note that it was to be made of can be gone.
                Some(StoryNews::Noticed)
            }
        }
    }

    pub(super) fn ask_about_form(&mut self, question: Question) {
        self.around
            .front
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
                self.around.front.messages.fail(NOT_HERE);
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
            self.around.front.messages.forget_news();
            self.around
                .front
                .messages
                .fail(&format!("{note} ({})", asked.name));
        }
        if let Some(notice) = replaced {
            self.tell_replaced_by(asked, &notice);
        }
    }

    /// Whether the user sees another account by now.
    fn is_foreign(&self, asked: &Asked) -> bool {
        asked.account != self.around.account()
    }

    fn tell_replaced_by(&mut self, asked: &Asked, notice: &Notice) {
        if self.is_foreign(asked) {
            self.around.front.messages.fail(NOT_HERE);
        } else {
            let key = StoryKey(asked.name.clone());
            tell_replaced(notice, &key, self.around.front);
        }
    }

    fn end_send(&mut self, what: &What, is_awaited: bool) -> Option<StoryNews> {
        if *what == What::Send && is_awaited {
            self.close_writing();
        }
        // The story can be made of a note, which is off the list then.
        matches!(what, What::Send | What::Anyway(_)).then_some(StoryNews::Noticed)
    }

    pub(super) fn show_page(&mut self, mut page: StoryPage) {
        let found = page.found.take();
        let snapshot = self.around.snapshot;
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
                    form.with_page(page, snapshot)
                }
                None => {
                    let input = &page.input;
                    writing.first_place = Some((input.project.clone(), input.kind.clone()));
                    Form::new(page, snapshot)
                }
            });
        }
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
            let rest = rest_of_draft(self.around.snapshot, asked.account.as_ref(), edits, id);
            let key = edits.map(|key| clean(&key.0));
            let kept = asked.kept.as_deref();
            let kept = kept.map(|kept| self.where_it_is(rest, key.as_deref(), kept));
            let (kept, moved, is_saving) = (kept.as_deref(), moved.as_deref(), self.is_saving());
            say_kept(
                kept,
                moved,
                is_foreign,
                is_saving,
                &mut self.around.front.messages,
            );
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
            _ if asked.edits.is_some() => {
                format!("{}: {why}{name}", self.around.says("Not in Jira"))
            }
            // An earlier try may have worked, so it says only what is known.
            What::Anyway(_) => why.into(),
            _ => format!("Not created: {why}{name}"),
        };
        end_saving(self.is_saving(), &mut self.around.front.messages);
        self.around.front.messages.fail(&text);
    }

    /// Whether a later question has all words of this one. Then only its answer
    /// counts. `id` is the draft in the answer to this one, which can be a copy that
    /// no other question is about.
    fn is_asked_again(&self, asked: &Asked, id: Uuid) -> bool {
        let is_later = |x: &Asked| x.draft == Some(id) && x.ask > asked.ask;
        self.mine.asked.iter().any(is_later)
    }

    /// Where a closed form's text still is, if only the engine's memory has it.
    fn how_to_try_again(&self, asked: &Asked, id: Uuid) -> Option<String> {
        asked.kept.as_ref()?;
        let edits = asked.edits.as_ref();
        let rest = rest_of_draft(self.around.snapshot, asked.account.as_ref(), edits, id);
        (rest == Rest::InMemory).then(|| match edits {
            Some(key) => format!("Edit {}", clean(&key.0)),
            None => "Open it in :backlog".into(),
        })
    }

    /// The forms stay without an engine, with a word about what is unknown. Gives back what
    /// else to say, which can name an action as `{action}`.
    fn lose_answers(&mut self) -> Vec<&'static str> {
        let mut asked = self.mine.asked.iter();
        let sent = asked.find(|x| matches!(x.what, What::Send | What::Anyway(_)));
        let unknown = sent.map(|x| {
            if x.edits.is_some() {
                edit::UNKNOWN
            } else {
                UNKNOWN
            }
        });
        let is_unsaved = self.mine.is_saving();
        self.mine.asked.clear();
        self.around.front.dialogs.retain_mut(|dialog| match dialog {
            Dialog::Story(writing) => writing.lose_engine(),
            Dialog::Post(posting) => posting.lose_engine(),
            Dialog::Ideas(_) | Dialog::Form(_) | Dialog::Agent(_) => true,
            Dialog::Question(question) => question.is_about_improved() || question.is_only_read(),
            _ => false,
        });
        if is_unsaved {
            say_unknown_save(&mut self.around.front.messages);
        }
        if let Some(unknown) = unknown {
            self.around.front.messages.fail(unknown);
        }
        self.lose_ai()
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
