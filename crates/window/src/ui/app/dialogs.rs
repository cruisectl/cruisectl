//! What the engine asks about an action, and the keys that answer it.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::address::Address;
use super::all_actions::{AllActions, Step};
use super::choices::{Choices, Reaction};
use super::deeds::OpenForm;
use super::ideas::Ideas;
use super::keys::is_plain;
use super::menu::{Menu, Picked};
use super::new_story::{NOT_HERE, Writing, Yes, tell_replaced};
use super::pasted::Texts;
use super::posts::{self, Posting};
use super::questions::{Answer, Question, ToShow};
use super::review_hints::Advice;
use super::sprints::SprintBox;
use super::start_agent::Starting;
use super::typed::TypedWord;
use super::why::WhyBox;
use super::{App, Effect, around};
use crate::domain::{Action, Consent, PostRequest, StoryRequest};
use crate::protocol::{ActionOutcome, ToEngine};
use crate::ui::below;
use crate::ui::hits::Hits;
use crate::ui::theme::Theme;

pub(super) const UNCHANGED: &str = "Nothing was changed.";
/// After a cancelled undo, which would hide the older ones for good.
pub(super) const STILL_FIRST: &str =
    "Nothing was changed. The next undo asks this again, and u there skips it.";
/// Leaves out the undo that a question is about.
pub(super) const SKIP: char = 'u';
pub(super) const NOT_FOR_THIS_ACCOUNT: &str = "The Jira account changed, so nothing was changed.";
const NO_CHOICE: &str = "Jira needs an answer, but didn't say which. Move the story in Jira.";

/// A box over the screen. Only its keys work until it is answered.
#[derive(Debug)]
pub(super) enum Dialog {
    /// Needs a yes or a no.
    Question(Question),
    Choices(Choices),
    /// Only to be read.
    Address(Address),
    /// What can be done with an item.
    Menu(Menu),
    /// Everything that can be done, to search in.
    All(Box<AllActions>),
    /// What holds up a story or a pull request.
    Why(Box<WhyBox>),
    /// A new story that is being written.
    Story(Box<Writing>),
    /// A comment that is being written, or time.
    Post(Box<Posting>),
    /// What an AI suggests.
    Ideas(Box<Ideas>),
    /// What a sprint needs before it is created, starts or ends.
    Sprint(Box<SprintBox>),
    /// How an agent starts for a story.
    Agent(Box<Starting>),
    /// What the user fills in for GitHub.
    Form(Box<OpenForm>),
    /// Needs a certain word instead of a yes.
    Typed(Box<TypedWord>),
}

/// An action that the engine has not answered yet.
pub(super) struct Sent {
    id: u64,
    action: Action,
    /// The question that this answers, with the answers in it.
    question: Option<Dialog>,
    /// Whether it was for another account than the one of now.
    is_foreign: bool,
}

impl Sent {
    pub fn new(id: u64, action: Action) -> Self {
        Self {
            id,
            action,
            question: None,
            is_foreign: false,
        }
    }

    pub fn forget_account(&mut self) {
        self.question = None;
        self.is_foreign = true;
    }
}

impl From<Question> for Dialog {
    fn from(question: Question) -> Self {
        Self::Question(question)
    }
}

impl Dialog {
    pub fn draw(
        &self,
        frame: &mut Frame,
        body: Rect,
        theme: Theme,
        now: Timestamp,
        waiting: usize,
        hits: &Hits,
    ) {
        match self {
            Self::Question(question) => question.draw(frame, body, theme, now, waiting, hits),
            Self::Choices(choices) => choices.draw(frame, body, theme, now, waiting, hits),
            Self::Address(address) => address.draw(frame, body, theme, now, waiting, hits),
            Self::Menu(menu) => menu.draw(frame, body, theme, now, hits),
            Self::All(all) => all.draw(frame, body, theme, now, hits),
            Self::Why(why) => why.draw(frame, body, theme, now, hits),
            Self::Story(writing) => writing.draw(frame, body, theme, now, waiting, hits),
            Self::Post(posting) => posting.draw(frame, body, theme, now, hits),
            Self::Ideas(ideas) => ideas.draw(frame, body, theme, now, hits),
            Self::Sprint(sprint) => sprint.draw(frame, body, theme, now, hits),
            Self::Agent(starting) => starting.draw(frame, body, theme, now, hits),
            Self::Typed(typed) => typed.draw(frame, body, theme, now, hits),
            // It shows data as a screen does, so the frame draws it like one.
            Self::Form(_) => {}
        }
    }

    /// Where it lies below the content. `None` for a form, which takes the whole place.
    pub fn area(&self, window: Rect, body: Rect, bottom: Rect) -> Option<Rect> {
        let area = match self {
            Self::All(_) | Self::Why(_) => below::area(window, body, bottom),
            Self::Menu(_) | Self::Choices(_) | Self::Sprint(_) => {
                below::list(window, body, bottom, self.least(window.width))
            }
            Self::Question(_) | Self::Address(_) | Self::Ideas(_) | Self::Typed(_) => {
                below::all(window, body, bottom)
            }
            Self::Story(_) | Self::Post(_) | Self::Agent(_) | Self::Form(_) => return None,
        };
        let (width, most) = (area.width, area.height);
        let height = match self {
            Self::Question(question) => question.height(width, most),
            Self::Choices(choices) => choices.height(width, most),
            Self::Address(address) => address.height(width, most),
            Self::Menu(menu) => menu.height(most),
            Self::Why(why) => why.height(width),
            Self::Ideas(ideas) => ideas.height(width, most),
            Self::Sprint(sprint) => sprint.height(width, most),
            Self::Typed(typed) => typed.height(width, most),
            _ => most,
        };
        Some(below::lowest(area, height))
    }

    /// The rows without which nobody can answer it, for a list.
    fn least(&self, width: u16) -> u16 {
        match self {
            Self::Choices(choices) => choices.least(width),
            Self::Sprint(sprint) => sprint.least(width),
            Self::Menu(_) => Menu::LEAST,
            _ => 0,
        }
    }

    /// Another one is in front of it. Then the next key or click can still be meant for
    /// that one.
    pub fn step_back(&self) {
        match self {
            Self::Question(question) => question.step_back(),
            Self::Choices(choices) => choices.step_back(),
            Self::Typed(typed) => typed.step_back(),
            // Nobody confirms anything there, or it is a form.
            _ => {}
        }
    }

    /// Whether it was there long enough for a click to be meant for it.
    pub fn takes_answers(&self, now: Timestamp) -> bool {
        match self {
            Self::Question(question) => question.takes_clicks(now),
            Self::Choices(choices) => choices.takes_answers(now),
            Self::Address(address) => address.takes_answers(now),
            Self::Menu(menu) => menu.takes_answers(now),
            Self::All(all) => all.takes_answers(now),
            Self::Why(why) => why.takes_answers(now),
            Self::Story(writing) => writing.takes_answers(now),
            Self::Post(posting) => posting.takes_answers(now),
            Self::Ideas(ideas) => ideas.takes_answers(now),
            Self::Sprint(sprint) => sprint.takes_answers(now),
            Self::Agent(starting) => starting.takes_answers(now),
            Self::Form(form) => form.takes_answers(now),
            Self::Typed(typed) => typed.takes_answers(now),
        }
    }

    /// For a click or the wheel, wherever that was. Before a question takes answers, it was
    /// still meant for something else, and so may be the next key.
    pub fn on_mouse(&self, now: Timestamp) {
        if self.takes_answers(now) {
            return;
        }
        match self {
            Self::Question(question) => question.wait_again(now),
            Self::Choices(choices) => choices.wait_again(now),
            Self::Sprint(sprint) => sprint.wait_again(now),
            // Whoever sees these has opened them, or has to type a word first.
            Self::Typed(_)
            | Self::Address(_)
            | Self::Menu(_)
            | Self::All(_)
            | Self::Why(_)
            | Self::Story(_)
            | Self::Post(_)
            | Self::Ideas(_)
            | Self::Agent(_)
            | Self::Form(_) => {}
        }
    }

    /// Questions say why a click on one of their answers did nothing yet.
    pub fn on_early_click(&mut self) {
        match self {
            Self::Question(question) => question.on_early_click(),
            Self::Choices(choices) => choices.on_early_click(),
            Self::Sprint(sprint) => sprint.on_early_click(),
            Self::Typed(typed) => typed.on_early_click(),
            Self::Address(_)
            | Self::Menu(_)
            | Self::All(_)
            | Self::Why(_)
            | Self::Story(_)
            | Self::Post(_)
            | Self::Ideas(_)
            | Self::Agent(_)
            | Self::Form(_) => {}
        }
    }

    pub fn is_restart(&self) -> bool {
        matches!(self, Self::Question(question) if question.is_restart())
    }

    /// Whether it still has to be answered or read. A form that a question lies on top of
    /// is no question of its own.
    pub fn is_question(&self) -> bool {
        match self {
            Self::Question(_) | Self::Choices(_) | Self::Address(_) | Self::Typed(_) => true,
            Self::Menu(_)
            | Self::All(_)
            | Self::Story(_)
            | Self::Post(_)
            | Self::Ideas(_)
            | Self::Sprint(_)
            | Self::Agent(_)
            | Self::Why(_)
            | Self::Form(_) => false,
        }
    }

    /// Whether there is something to fill in and to send.
    pub fn is_form(&self) -> bool {
        matches!(
            self,
            Self::Story(_) | Self::Post(_) | Self::Sprint(_) | Self::Agent(_) | Self::Form(_)
        )
    }

    /// Whether it asks about a text that the user has just pasted.
    pub fn is_about_paste(&self) -> bool {
        self.pasted().is_some()
    }

    pub fn pasted(&self) -> Option<&Texts> {
        match self {
            Self::Question(question) => match &question.yes {
                Answer::Paste(texts) => Some(texts),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn is_about_copy_of(&self, session: Uuid) -> bool {
        let is_it = |yes: &Answer| matches!(yes, Answer::Copy(id, _) if *id == session);
        matches!(self, Self::Question(question) if is_it(&question.yes))
    }

    /// Whether a yes lets this request go to an AI program.
    pub fn lets_ai(&self, ask: u64) -> bool {
        let is_it = |yes: &Answer| matches!(yes, Answer::Story(Yes::LetAi(asked) | Yes::CheckStories(asked)) if *asked == ask);
        matches!(self, Self::Question(question) if is_it(&question.yes))
    }

    /// Whether it is about a report or slides, or has them in it.
    pub fn is_about_report(&self) -> bool {
        match self {
            Self::Question(question) => {
                matches!(question.yes, Answer::ReplaceFile(_) | Answer::WriteAnew)
            }
            Self::Menu(menu) => menu.is_about_report(),
            _ => false,
        }
    }

    pub fn is_about_story(&self) -> bool {
        match self {
            Self::Question(question) => {
                matches!(
                    question.yes,
                    Answer::Act(..)
                        | Answer::Move(_)
                        | Answer::Story(_)
                        | Answer::Post(_)
                        | Answer::Sprint(_)
                        | Answer::StartAsItIs(_)
                )
            }
            // It knows its account, and nobody wants to lose a text. The others are
            // about GitHub.
            Self::Story(_) | Self::Post(_) | Self::Form(_) | Self::Typed(_) => false,
            Self::Choices(_)
            | Self::Address(_)
            | Self::Menu(_)
            | Self::All(_)
            | Self::Why(_)
            | Self::Ideas(_)
            | Self::Sprint(_)
            | Self::Agent(_) => true,
        }
    }

    /// The same question once more, which keeps the answers.
    fn again(self) -> Self {
        match self {
            Self::Question(question) => Self::Question(question.again()),
            Self::Choices(choices) => Self::Choices(choices.again()),
            other => other,
        }
    }
}

impl App {
    pub(super) fn on_outcome(&mut self, id: u64, outcome: ActionOutcome) {
        let Some(index) = self.sent.iter().position(|sent| sent.id == id) else {
            return self.on_work_outcome(id, outcome);
        };
        let Sent {
            action,
            question,
            is_foreign,
            ..
        } = self.sent.remove(index);
        if matches!(action, Action::Undo { .. }) {
            // The number of the change doesn't say which story it was.
            self.read_changed(None);
        }
        match outcome {
            ActionOutcome::Done(text) if text.is_empty() => {}
            ActionOutcome::Done(text) => {
                let offer = self.offer_after(id);
                let agent = self.offer_agent(&action).filter(|_| !is_foreign);
                self.front.messages.inform_with(&text, offer);
                if let Some(story) = agent {
                    self.front.messages.offer_agent(story);
                }
            }
            ActionOutcome::Replaced { .. } if is_foreign => self.front.messages.fail(NOT_HERE),
            ActionOutcome::Replaced { key, notice } => {
                tell_replaced(&notice, &key, &mut self.front);
            }
            // Some of the stories may have moved.
            ActionOutcome::Failed(text) => {
                let offer = self.offer_after(id);
                self.front.messages.fail_with(&text, offer);
            }
            ActionOutcome::Busy(text) => {
                self.front.messages.fail(&text);
                self.front.dialogs.extend(question.map(Dialog::again));
            }
            // Only a deed gets the others.
            ActionOutcome::Made { text, .. }
            | ActionOutcome::Taken { text, .. }
            | ActionOutcome::NeedsTyped { question: text, .. } => self.front.messages.fail(&text),
            ActionOutcome::Choose { .. }
            | ActionOutcome::NeedsFields(_)
            | ActionOutcome::NeedsConfirmation(_)
                if is_foreign =>
            {
                self.front.messages.fail(&self.says(NOT_FOR_THIS_ACCOUNT));
            }
            ActionOutcome::Choose { question, options } => {
                self.ask_to_choose(Choices::way(id, action, &question, options));
            }
            ActionOutcome::NeedsFields(fields) => {
                self.ask_to_choose(Choices::fields(id, action, fields));
            }
            ActionOutcome::NeedsConfirmation(text) => {
                let question = Question::action(&text, id, action);
                self.front.ask_later(question);
            }
        }
    }

    fn ask_to_choose(&mut self, choices: Option<Choices>) {
        match choices {
            Some(choices) => self.front.dialogs.push_back(Dialog::Choices(choices)),
            None => self.front.messages.fail(NO_CHOICE),
        }
    }

    pub(super) fn on_dialog_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        match self.front.dialogs.front_mut() {
            Some(Dialog::Question(_)) => self.on_answer(event, now),
            Some(Dialog::Choices(choices)) => {
                let reaction = choices.on_key(event, now);
                self.on_reaction(reaction)
            }
            Some(Dialog::Address(_)) => {
                if event.code == KeyCode::Esc {
                    self.front.dialogs.pop_front();
                }
                Vec::new()
            }
            Some(Dialog::Menu(menu)) => match menu.on_key(event, now) {
                Picked::Nothing => Vec::new(),
                Picked::Closed => {
                    self.front.dialogs.pop_front();
                    Vec::new()
                }
                Picked::Target(target, subject) => {
                    self.front.dialogs.pop_front();
                    self.on_chosen(target, &subject)
                }
            },
            Some(Dialog::All(all)) => match all.on_key(event, now) {
                Step::Nothing => Vec::new(),
                Step::Closed => {
                    self.front.dialogs.pop_front();
                    Vec::new()
                }
                Step::Chosen(chosen) => {
                    self.front.dialogs.pop_front();
                    self.on_action(*chosen)
                }
            },
            Some(Dialog::Why(why)) => {
                let step = why.on_key(event, now);
                self.on_why_step(step)
            }
            Some(Dialog::Story(_)) => {
                let next = self.story_part().on_key(event);
                self.go_on_with_story(next)
            }
            Some(Dialog::Post(_)) => self.on_post_key(event),
            Some(Dialog::Ideas(ideas)) => {
                let wish = ideas.on_key(event, now);
                let next = self.story_part().on_ideas_wish(wish);
                self.go_on_with_story(next)
            }
            Some(Dialog::Sprint(_)) => self.sprints.on_key(event, now, &mut around!(self)),
            Some(Dialog::Agent(_)) => self.agent_part().on_key(event, now),
            Some(Dialog::Form(_)) => self.on_form_key(event, now),
            Some(Dialog::Typed(_)) => self.deed_part().on_typed_key(event, now),
            None => Vec::new(),
        }
    }

    fn on_reaction(&mut self, reaction: Reaction) -> Vec<Effect> {
        match reaction {
            Reaction::Open => Vec::new(),
            Reaction::Cancelled { is_undo } => {
                self.front.dialogs.pop_front();
                self.front
                    .messages
                    .inform(if is_undo { STILL_FIRST } else { UNCHANGED });
                Vec::new()
            }
            Reaction::Skipped(id) => self.skip_undo(id),
            Reaction::Answered(id, action) => self.act_again(id, action, false),
        }
    }

    /// `Enter` gives the answer under the cursor. Every key except the answers and those for
    /// moving only gets a word why. Nothing
    /// counts before the question was drawn. A yes or a skip has to wait for a
    /// moment, and a yes also for the end of the text. A no counts at once, unless
    /// it closes a text of somebody else that is shown only here.
    fn on_answer(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        let Some(Dialog::Question(question)) = self.front.dialogs.front_mut() else {
            return Vec::new();
        };
        let pressed = event;
        if !question.was_drawn() {
            question.on_other_key(pressed, now);
            return Vec::new();
        }
        // It gives the answer under the cursor, so that one has to be on the screen first.
        if pressed.code == KeyCode::Enter && !question.takes_answers(now) {
            question.on_other_key(pressed, now);
            return Vec::new();
        }
        let event = question.meant(pressed);
        if let Some(id) = question.undo().filter(|_| is_plain(event, SKIP)) {
            if question.takes_answers(now) {
                return self.skip_undo(id);
            }
            question.on_other_key(pressed, now);
            return Vec::new();
        }
        if question.keeps_and_quits(event, now) {
            return self.ask_to_quit();
        }
        if let Some(doubt) = question.is_not_there(event, now) {
            return self.deed_part().settle_doubt(doubt, false);
        }
        let yes = is_plain(event, 'y') && question.takes_yes(now);
        let can_say_no = !matches!(question.yes, Answer::Seen(_) | Answer::Known);
        let can_leave = !matches!(question.yes, Answer::Known);
        let is_no = can_say_no && is_plain(event, 'n') || can_leave && event.code == KeyCode::Esc;
        let no = is_no && question.takes_no(now);
        if !(yes || no) {
            question.on_other_key(pressed, now);
            return Vec::new();
        }
        let shown = question.notice;
        if yes {
            let answer = question.yes.clone();
            // First, or the story would come with the same text again.
            let shown = shown.map(|notice| self.say_shown(notice));
            let settled = self.settle(answer);
            return shown.into_iter().chain(settled).collect();
        }
        if let Answer::Copy(session, _) = question.yes {
            self.panes.may_copy.insert(session, false);
        }
        let refused = match &question.yes {
            Answer::Deed(asked) => Some(asked.id),
            _ => None,
        };
        let keeps_text = matches!(question.yes, Answer::DropText);
        let kept = question.kept_story();
        let kept_post = question.kept_post();
        if let Some(text) = question.after_no {
            self.front.messages.inform(text);
        }
        self.front.dialogs.pop_front();
        if let Some(id) = kept {
            self.new_stories.ai.settle_made(id);
        }
        if let Some(id) = kept_post {
            posts::say_where_it_is(id, &mut around!(self));
        }
        if let Some(id) = refused {
            self.deed_part().reopen(id);
        }
        if keeps_text {
            return self.deed_part().keep_text();
        }
        let shown = shown.map(|notice| self.say_shown(notice));
        shown.into_iter().collect()
    }

    /// The user has closed the question with this, so the engine needn't keep it any
    /// more. Nobody waits for the answer.
    fn say_shown(&mut self, notice: ToShow) -> Effect {
        let (ask, account) = (self.front.next_ask(), self.account());
        Effect::Send(match notice {
            ToShow::Replaced(notice) => ToEngine::NewStory {
                ask,
                account,
                request: Box::new(StoryRequest::Shown { notice }),
            },
            ToShow::Readers(id) => ToEngine::Post {
                ask,
                account,
                request: Box::new(PostRequest::Shown { id }),
            },
        })
    }

    fn settle(&mut self, answer: Answer) -> Vec<Effect> {
        match answer {
            Answer::Act(id, action) => self.act_again(id, action, true),
            Answer::Move(action) => {
                self.front.dialogs.pop_front();
                self.dispatch(vec![Effect::act(*action)])
            }
            Answer::Deed(asked) => {
                self.front.dialogs.pop_front();
                self.deed_part().send(*asked, Consent::Yes)
            }
            Answer::Leave(leaving) => self.leave(leaving),
            Answer::ReplaceFile(file) => {
                self.front.dialogs.pop_front();
                vec![self.reports.write(*file, &mut self.front)]
            }
            Answer::WriteAnew => {
                self.front.dialogs.pop_front();
                let wish = self.report().write_text();
                self.grant_told(wish)
            }
            Answer::OtherLogin(both) => {
                self.front.dialogs.pop_front();
                let (now, errand) = *both;
                self.deed_part().go_on_as(&now, errand)
            }
            Answer::DropText => {
                self.front.dialogs.pop_front();
                self.deed_part().drop_text()
            }
            Answer::SplitAnew(parts) => {
                self.front.dialogs.pop_front();
                self.run_advice_without(Advice::Split, Some(parts))
            }
            Answer::DropWords => {
                self.front.dialogs.pop_front();
                self.front.close_form();
                Vec::new()
            }
            Answer::Tell(request) => {
                self.front.dialogs.pop_front();
                self.work_wishes.ask(*request, &mut around!(self))
            }
            Answer::Aside(wish) => {
                self.front.dialogs.pop_front();
                self.saved_work.ask(*wish, &mut self.front)
            }
            Answer::TellAsItIs(request) => {
                self.front.dialogs.pop_front();
                self.work_wishes
                    .tell_from_form(*request, true, &mut around!(self))
            }
            Answer::StartAsItIs(fresh) => {
                self.front.dialogs.pop_front();
                let now = self.drawn_at.get();
                self.agent_part().start(fresh, true, now)
            }
            Answer::EndMerge(wish) => {
                self.front.dialogs.pop_front();
                self.merges.end(*wish, &mut self.front)
            }
            Answer::Seen(doubt) => self.deed_part().settle_doubt(*doubt, true),
            Answer::Known => {
                self.front.dialogs.pop_front();
                Vec::new()
            }
            // By now it would stop more than the user has read.
            Answer::Shutdown(named) if self.sessions_to_lose().has_more_than(&named) => {
                self.front.dialogs.pop_front();
                self.ask_for_shutdown();
                Vec::new()
            }
            Answer::Restart => match self.not_yet() {
                None => self.restart_engine(),
                // An agent may have begun meanwhile.
                Some(why) => {
                    self.front.dialogs.pop_front();
                    self.offer_later(why);
                    Vec::new()
                }
            },
            Answer::Shutdown(_) => {
                self.front.dialogs.pop_front();
                vec![Effect::Send(ToEngine::Shutdown)]
            }
            Answer::Replace => self.restart_engine(),
            Answer::Story(yes) => {
                let next = self.story_part().on_yes(yes);
                self.go_on_with_story(next)
            }
            Answer::Post(yes) => self.on_post_yes(yes),
            Answer::Sprint(yes) => self.sprints.on_yes(yes, &mut around!(self)),
            answer => {
                self.front.dialogs.pop_front();
                self.settle_for_pane(answer)
            }
        }
    }

    /// With the same number, so that the engine knows which question this
    /// answers. Only a yes confirms: a choice says nothing about whose story it is.
    /// The question is kept for the case that the story is busy.
    fn act_again(&mut self, id: u64, action: Action, confirmed: bool) -> Vec<Effect> {
        self.sent.push(Sent {
            question: self.front.dialogs.pop_front(),
            ..Sent::new(id, action.clone())
        });
        vec![Effect::Send(ToEngine::Act {
            id,
            account: self.account(),
            action,
            confirmed,
        })]
    }

    /// What the engine asks then is about the undo before it. It knows from `id`
    /// which one that is, so nothing has to name the change.
    fn skip_undo(&mut self, id: u64) -> Vec<Effect> {
        self.sent.push(Sent {
            question: self.front.dialogs.pop_front(),
            ..Sent::new(id, Action::undo(0))
        });
        vec![Effect::Send(ToEngine::Act {
            id,
            account: self.account(),
            action: Action::SkipUndo,
            confirmed: false,
        })]
    }
}
