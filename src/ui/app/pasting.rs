//! Pasting into terminals: one, or all that get the keys.

use uuid::Uuid;

use super::dialogs::Dialog;
use super::names::NEW_SHELL;
use super::pane_input::sent;
use super::panes::Panes;
use super::pasted::Texts;
use super::questions::Question;
use super::{App, Effect, Engine};
use crate::protocol::MAX_INPUT;
use crate::terminal::{Modes, Paste, encode_paste, shown_paste};
use crate::ui::Cmd;
use crate::ui::hits::Target;
use crate::ui::text::clean;

const TOO_LONG: &str = "This text is too long to paste. Put it into a file instead.";
const NOT_PASTED: &str = "A text was not pasted. Please paste it again.";
const NOT_IN_LIST: &str = "a session that is not in the list";

/// A text as it would be pasted, in lines, and whether it has signs that nobody can see. These
/// have a name such as `<U+202E>` there.
pub(super) fn with_hidden_shown(text: &str) -> (Vec<String>, bool) {
    let shown = shown_paste(text);
    let lines = shown.lines().map(clean).collect();
    (lines, shown.contains("<U+"))
}

impl App {
    pub(super) fn paste_into_pane(&mut self, text: &str) -> Vec<Effect> {
        if self.is_pane_dead() {
            self.say_dead();
            return Vec::new();
        }
        if text.len() > MAX_INPUT {
            self.front.messages.fail(TOO_LONG);
            return Vec::new();
        }
        self.panes.check_together(&mut self.front.messages);
        let recipients = self.panes.recipients();
        let mut asks = false;
        for modes in self.panes.modes_of(&recipients) {
            match encode_paste(text, modes) {
                Paste::Ready(_) => {}
                Paste::AskFirst(_) => asks = true,
                Paste::TooLong => {
                    self.front.messages.fail(TOO_LONG);
                    return Vec::new();
                }
            }
        }
        if asks {
            self.ask_to_paste(Texts::new(text, recipients), 0);
            return Vec::new();
        }
        let number = self.panes.pasted.add(text, recipients);
        sent(
            self.panes
                .with_recipients(|pane| pane.paste(number, text.into(), false)),
        )
    }

    /// The user has just pasted, so this comes before other questions, but
    /// after those about texts from before. It gets no place before `first`.
    fn ask_to_paste(&mut self, texts: Texts, first: usize) {
        let names = self.panes.names_for(&texts);
        let dialogs = self.front.dialogs.iter();
        let place = dialogs.take_while(|x| x.is_about_paste()).count();
        let question = Question::paste(texts, &names);
        self.front.dialogs.insert(place.max(first), question.into());
    }

    /// The program has changed what it wants since the text was on its way. If
    /// several ask about the same text, there is one question for all.
    pub(super) fn on_ask_paste(&mut self, session: Uuid, number: u64) {
        let in_view = self.panes.in_view();
        let is_seen = in_view.iter().any(|(id, _)| *id == session);
        let mut texts = match self.panes.pasted.take(number, session) {
            Some(texts) if is_seen => texts,
            Some(texts) => return self.front.messages.fail(&texts.not_there(NOT_PASTED)),
            None if is_seen => return self.front.messages.fail(NOT_PASTED),
            // A question about something else comes too late to matter.
            None => return,
        };
        let is_it = |x: &Dialog| x.pasted().is_some_and(|x| x.number == Some(number));
        if let Some(place) = self.front.dialogs.iter().position(is_it) {
            let old = self.front.dialogs.remove(place);
            let old = old.as_ref().and_then(Dialog::pasted);
            texts.sessions = old.map_or(Vec::new(), |old| old.sessions.clone());
        }
        if !texts.sessions.contains(&session) {
            texts.sessions.push(session);
        }
        // The user can have opened something since. While they type into a program, all that
        // is open waits anyway.
        let is_busy = self.dialog().is_some();
        self.ask_to_paste(texts, usize::from(is_busy));
    }

    /// Only for those that the question has named, and that are still there.
    pub(super) fn paste_confirmed(&mut self, texts: &Texts) -> Vec<Effect> {
        if self.front.engine != Engine::Connected {
            let text = texts.not_there(&self.dead());
            self.front.messages.inform(&text);
            return Vec::new();
        }
        let text = &texts.text;
        if texts.sessions.is_empty() {
            let starting = self.panes.open_mut();
            let told = starting.map(|pane| pane.paste(0, text.clone(), true));
            return sent(told.unwrap_or_default());
        }
        let in_view = self.panes.in_view();
        let (there, gone): (Vec<Uuid>, Vec<Uuid>) = texts.sessions.iter().partition(|id| {
            let runs = self.panes.of(**id).is_some_and(|x| !x.has_ended());
            runs && in_view.iter().any(|(other, _)| other == *id)
        });
        if let Some(id) = gone.first() {
            let name = self.panes.name_of(*id);
            let text = format!("{name} is out of view or has ended, so it got no text.");
            self.front.messages.fail(&texts.not_there(&text));
        }
        let mut told = Vec::new();
        for session in there {
            let pane = self.panes.of(session);
            told.extend(
                pane.map(|x| x.paste(0, text.clone(), true))
                    .unwrap_or_default(),
            );
        }
        sent(told)
    }

    pub(super) fn say_how_to_paste(&mut self) {
        let Some(keys) = self.keys_for(Cmd::Type) else {
            return;
        };
        let text = format!("Press {keys} to type in the terminal, and then paste again.");
        let offer = Some(Target::Cmd(Cmd::Type));
        self.front.messages.inform_with(&text, offer);
    }
}

impl Panes {
    /// Of a shell that is starting, too.
    fn modes_of(&mut self, recipients: &[Uuid]) -> Vec<Modes> {
        if recipients.is_empty() {
            let own = self.open().map(|pane| pane.view().modes);
            return own.into_iter().collect();
        }
        let modes = recipients.iter();
        let modes = modes.filter_map(|id| Some(self.of(*id)?.view().modes));
        modes.collect()
    }

    /// Who the question has to name: everybody, unless there is only one pane.
    pub(super) fn names_for(&self, texts: &Texts) -> Vec<String> {
        if self.is_alone() {
            return Vec::new();
        }
        if texts.sessions.is_empty() {
            return vec![NEW_SHELL.into()];
        }
        let sessions = texts.sessions.iter();
        let name = |id: &Uuid| self.current_name(*id);
        sessions
            .map(|id| name(id).unwrap_or_else(|| NOT_IN_LIST.into()))
            .collect()
    }
}
