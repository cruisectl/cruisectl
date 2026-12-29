//! Notes on lines for an agent in a terminal. They get there only after the user has seen the
//! whole message, and the user sends it there.

use super::dialogs::Dialog;
use super::pane_input::sent;
use super::pasting::with_hidden_shown;
use super::questions::{Answer, Question};
use super::{App, Effect, Engine, Note};
use crate::domain::work::Noted;
use crate::domain::{Session, SessionState, Wants, notes_in_words};
use crate::protocol::{DraftRequest, MAX_INPUT};
use crate::terminal::shown_paste;
use crate::ui::forms::tell_session::{self, Giving};
use crate::ui::screens::detail::NotTold;
use crate::ui::text::clean;

const ENDED: &str = "This agent has ended. Go on with it in :agents first.";
const ASKS: &str = "It waits for an answer in its terminal. Give that first, then try again.";
const NO_PR: &str = "Your notes belong to a pull request, and this story has no open one.";
const OTHER_REPO: &str = "This agent works in another repo than the open pull requests of this \
    story, so it gets no notes on them.";
/// Its program never says so, or it has been quiet for so long that it may have missed it.
const MAY_ASK: &str = "cruisectl can't see whether it is asking you something now. If it is, \
    answer that before you paste this.";
/// Claude Code has one, and the terminal doesn't tell when it is gone.
const MAY_HAVE_MENU: &str = "It has reached a usage limit. If its terminal shows a menu, close \
    that before you paste this.";
const GONE: &str = "This agent isn't there any more. Your notes are still on the list.";
const TOO_LONG: &str = "These notes are too long for one message. Leave some out.";
const NOT_SEEN: &str =
    "Its terminal wasn't on the screen yet, so nothing was pasted. Please try again.";
const NO_MARKS: &str = "It would take each line for Enter now, so nothing was pasted. Try again \
    once it waits for your text.";
const NOTHING_PASTED: &str = "Nothing was pasted. Your notes are still on the list.";
const PASTED: &str = "Pasted. If nothing stands before it, press Enter there to send it.";

/// Why a message can't go into this terminal now. An answer that it waits for could be chosen
/// by a pasted text.
fn why_not(session: &Session) -> Option<&'static str> {
    match &session.state {
        state if state.is_over() => Some(ENDED),
        SessionState::Waiting(why) => match why.wants {
            Wants::Permission | Wants::Answer | Wants::Login | Wants::Unknown => Some(ASKS),
            Wants::Turn | Wants::GoOn => None,
        },
        _ => None,
    }
}

/// What the user has to look for in this terminal, since cruisectl can't see it.
fn doubt_about(session: &Session) -> Option<&'static str> {
    match &session.state {
        SessionState::Running { .. } | SessionState::Stalled => Some(MAY_ASK),
        SessionState::Limited(_) => Some(MAY_HAVE_MENU),
        SessionState::Waiting(why) if why.wants == Wants::GoOn => Some(MAY_HAVE_MENU),
        SessionState::Working
        | SessionState::Waiting(_)
        | SessionState::Finished
        | SessionState::Failed(_)
        | SessionState::Ended(_) => None,
    }
}

/// The message as it goes into the terminal. A hidden sign has a name there, so that the user
/// has seen all of it, and only lines are left for the engine to ask about.
fn message(notes: &[Noted]) -> String {
    shown_paste(&notes_in_words(notes))
}

impl App {
    /// Whether the cursor is at an agent in a terminal, on the page of its story.
    pub(super) fn is_at_session(&self) -> bool {
        let s = self.snapshot.as_ref().filter(|_| !self.shows_no_item());
        let both = self.detail.as_ref().zip(s);
        both.is_some_and(|(detail, s)| detail.session(s).is_some())
    }

    pub(super) fn tell_session(&mut self) -> Vec<Effect> {
        let both = self.detail.as_ref().zip(self.snapshot.as_ref());
        let found = both.and_then(|(detail, s)| {
            let session = detail.session(s)?;
            Some((session, detail.pr_to_tell(s, session)))
        });
        let form = match found {
            None => return Vec::new(),
            Some((session, pr)) => match (why_not(session), pr) {
                (Some(why), _) => Err(why),
                (None, Err(NotTold::NoPr)) => Err(NO_PR),
                (None, Err(NotTold::OtherRepo)) => Err(OTHER_REPO),
                (None, Ok(pr)) => Ok(tell_session::open(session, pr, &clean(&session.story.0))),
            },
        };
        match form {
            Ok(form) => self.show_form(form, None),
            Err(why) => {
                self.messages.inform(why);
                Vec::new()
            }
        }
    }

    /// Shows the terminal with the whole message in front of it.
    pub(super) fn ask_to_give(&mut self, giving: Giving) -> Vec<Effect> {
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        let text = message(&giving.notes);
        let session = self.agent(giving.session);
        let doubt = session.and_then(doubt_about);
        let refused = match session {
            None => Some(GONE),
            Some(_) if text.len() > MAX_INPUT => Some(TOO_LONG),
            Some(session) => why_not(session),
        };
        if let Some(why) = refused {
            self.messages.inform(why);
            return Vec::new();
        }
        let id = giving.session;
        let name = self.panes.session_name(id).map(|(name, _)| name);
        let name = clean(&name.unwrap_or_default());
        self.close_form();
        // Typing begins after the yes, since a question waits while the user types.
        self.open_pane(id, false);
        let (lines, has_hidden) = with_hidden_shown(&text);
        let mut first = format!(
            "Paste this into {name}? It goes behind what is typed there already, and the agent \
             gets it once you press Enter there."
        );
        if has_hidden {
            first.push_str(" Its hidden signs go there as <U+...>.");
        }
        if let Some(doubt) = doubt {
            first.push(' ');
            first.push_str(doubt);
        }
        let lines = [first, String::new()].into_iter().chain(lines);
        let question = Question::new(lines.collect(), Answer::Give(Box::new(giving), doubt));
        let question = question.after_no(NOTHING_PASTED);
        self.dialogs.push_front(Dialog::Question(question));
        Vec::new()
    }

    /// After a yes. What was true when the question came can be over by now. Without the
    /// engine, there is no question any more.
    pub(super) fn give_notes(
        &mut self,
        giving: &Giving,
        told: Option<&'static str>,
    ) -> Vec<Effect> {
        let id = giving.session;
        let refused = self.agent(id).map_or(Some(GONE), why_not);
        // The question has brought its pane into view, but the engine may not have answered yet.
        let pane = self.panes.of(id);
        let pane = pane.filter(|pane| pane.has_view() && !pane.awaits_view());
        let refused = refused.or(match &pane {
            None => Some(NOT_SEEN),
            Some(pane) if pane.has_ended() => Some(ENDED),
            Some(pane) if !pane.view().modes.paste_marks => Some(NO_MARKS),
            Some(_) => None,
        });
        if let Some(why) = refused {
            self.messages.fail(why);
            return Vec::new();
        }
        let doubt = self.agent(id).and_then(doubt_about);
        if doubt.is_some() && doubt != told {
            return self.ask_to_give(giving.clone());
        }
        let text = message(&giving.notes);
        let number = self.panes.pasted.add_notes(&text, id);
        let pane = self.panes.of(id);
        let told = pane.map(|pane| {
            pane.begin_typing();
            // If it takes lines for Enter by the time that they come, the engine asks.
            pane.paste(number, text, false)
        });
        self.panes.follow_typing();
        let request = DraftRequest::Give {
            of: giving.pr.clone().into(),
            session: id,
            notes: giving.notes.clone(),
        };
        self.messages.inform(PASTED);
        let mut effects = sent(told.unwrap_or_default());
        effects.extend(self.ask_draft(request).map(|(_, effect)| effect));
        effects
    }
}
