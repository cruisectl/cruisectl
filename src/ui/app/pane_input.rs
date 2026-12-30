//! What the user does in an open terminal: keys, commands, pasting and the mouse.

use std::cell::Cell;

use crossterm::event::{KeyEvent, MouseEvent, MouseEventKind};
use jiff::Timestamp;
use ratatui::layout::Position;

use super::panes::Panes;
use super::questions::{Answer, Question};
use super::shown::was_before;
use super::{App, Effect, Engine};
use crate::clean::show_hidden;
use crate::protocol::{Signal, ToEngine};
use crate::ui::Cmd;
use crate::ui::layout::PaneId;
use crate::ui::pane::mouse::Pointed;
use crate::ui::pane::{Pane, Wish};
use crate::ui::screens::notice;
use crate::ui::text::clean;
use uuid::Uuid;

const NOTHING_TO_COPY: &str = "There is nothing to copy here.";
pub(super) const NO_STORY: &str = "There is no story to open.";
const NO_UNDO_HERE: &str = "Go back to the list first to undo a change in Jira.";

pub(super) fn sent(told: Vec<ToEngine>) -> Vec<Effect> {
    told.into_iter().map(Effect::Send).collect()
}

impl App {
    /// While typing, a key that leads nowhere isn't taken for a command either:
    /// it was meant for the program. Only the ways out work.
    pub(super) fn type_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        let is_dead = self.is_pane_dead();
        let is_exact = self.panes.outer.has_exact_keys;
        // Nobody may get a key that can't be seen by now.
        self.panes.check_together(&mut self.front.messages);
        if !is_dead {
            let told = self
                .panes
                .with_recipients(|pane| pane.on_key(event, is_exact, now));
            self.panes.follow_typing();
            return sent(told);
        }
        let Some(pane) = self.panes.open_mut() else {
            return Vec::new();
        };
        pane.on_dead_key(event, is_exact, now);
        let state = (pane.has_ended(), pane.is_typing());
        self.panes.follow_typing();
        match state {
            (true, true) => self.say_dead(),
            (true, false) => self.leave_dead_pane(),
            _ => {}
        }
        Vec::new()
    }

    /// The program gets the end of each key that it saw, also after the user has
    /// left it.
    pub(super) fn on_key_up(&mut self, event: KeyEvent) -> Vec<Effect> {
        if self.front.engine != Engine::Connected {
            return Vec::new();
        }
        let is_exact = self.panes.outer.has_exact_keys;
        let panes = self.panes.terminals();
        sent(panes.flat_map(|x| x.on_release(event, is_exact)).collect())
    }

    /// The way out a second time goes to the program.
    pub(super) fn send_way_out(&mut self, event: KeyEvent, now: Timestamp) -> Option<Vec<Effect>> {
        let is_free = !self.is_covered() && self.front.dialogs.is_empty() && !self.is_pane_dead();
        let is_exact = self.panes.outer.has_exact_keys;
        self.panes.open()?;
        if !is_free {
            self.panes.forget_way_out();
            return None;
        }
        self.panes.check_together(&mut self.front.messages);
        let is_taken = Cell::new(false);
        let told = self.panes.with_recipients(|pane| {
            let told = pane.takes_back(event, is_exact, now);
            is_taken.set(is_taken.get() || told.is_some());
            told.unwrap_or_default()
        });
        self.panes.follow_typing();
        is_taken.get().then(|| sent(told))
    }

    /// After a yes about a terminal.
    pub(super) fn settle_for_pane(&mut self, answer: Answer) -> Vec<Effect> {
        match answer {
            Answer::Paste(texts) => self.paste_confirmed(&texts),
            Answer::Give(giving, told) => self.give_notes(&giving, told),
            Answer::Copy(session, text) => {
                self.panes.may_copy.insert(session, true);
                self.front
                    .messages
                    .inform(&format!("Copied {}.", amount(&text)));
                vec![Effect::Copy(text)]
            }
            Answer::Link(address) => {
                self.front
                    .messages
                    .inform("Opening the link in the browser.");
                vec![Effect::Browse(address)]
            }
            Answer::Stop(session, _) => self.stop_session(session),
            Answer::Command(command) => self.copy_command(command),
            Answer::Act(..)
            | Answer::Move(_)
            | Answer::Deed(_)
            | Answer::Shutdown(_)
            | Answer::Restart
            | Answer::Replace
            | Answer::Story(_)
            | Answer::Post(_)
            | Answer::Sprint(_)
            | Answer::Leave(_)
            | Answer::ReplaceFile(_)
            | Answer::WriteAnew
            | Answer::OtherLogin(_)
            | Answer::DropText
            | Answer::DropWords
            | Answer::SplitAnew(_)
            | Answer::Tell(_)
            | Answer::Aside(_)
            | Answer::TellAsItIs(_)
            | Answer::StartAsItIs(_)
            | Answer::EndMerge(_)
            | Answer::Seen(_)
            | Answer::Known => Vec::new(),
        }
    }

    /// Commands for a session: the open one, or the one in the list or on a page. `None` if it
    /// is a command for the screen.
    pub(super) fn run_on_session(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let session = self.current_session();
        let is_open = self.panes.open().is_some();
        match (cmd, session) {
            (Cmd::Stop, Some(_)) => return Some(self.ask_to_stop()),
            (Cmd::Rerun, Some(_)) => return Some(self.go_on_with(session)),
            (Cmd::SendToTeam, Some(_)) => return Some(self.begin_push(session)),
            (Cmd::Story, Some(session)) => self.show_story(session),
            (Cmd::Stop, None) if self.has_list_of_sessions() => return Some(self.ask_to_stop()),
            (Cmd::Rerun, None) if self.has_list_of_sessions() => {
                return Some(self.go_on_with(None));
            }
            (Cmd::SendToTeam, None) if self.has_list_of_sessions() => {
                return Some(self.begin_push(None));
            }
            (Cmd::Story, None) if self.has_list_of_sessions() => {
                self.front.messages.inform(NO_STORY);
            }
            _ if is_open => return Some(self.run_in_pane(cmd)),
            (Cmd::Answer, _) if self.is_at_session() => return Some(self.tell_session()),
            (Cmd::Open | Cmd::Type, Some(session)) => self.open_pane(session, cmd == Cmd::Type),
            _ => return None,
        }
        Some(Vec::new())
    }

    /// While typing, only `Esc` leads out.
    pub(super) fn dead(&self) -> String {
        let key = if self.is_typing() {
            "Esc".into()
        } else {
            self.way_to(Cmd::Back)
        };
        format!("Nothing runs here any more. Press {key} to go back.")
    }

    pub(super) fn say_dead(&mut self) {
        let text = self.dead();
        self.front.messages.inform(&text);
    }

    /// Commands for the open terminal while keys are for us.
    pub(super) fn run_in_pane(&mut self, cmd: Cmd) -> Vec<Effect> {
        match cmd {
            Cmd::Type | Cmd::Open if self.is_pane_dead() => self.say_dead(),
            Cmd::Type | Cmd::Open => {
                if let Some(pane) = self.panes.open_mut() {
                    pane.begin_typing();
                }
                self.panes.check_together(&mut self.front.messages);
                self.panes.follow_typing();
            }
            Cmd::Undo => self.front.messages.inform(&self.says(NO_UNDO_HERE)),
            Cmd::Reload => return self.reset_terminal(),
            _ => {
                let pane = self.panes.open_mut();
                let wish = pane.map(|pane| pane.on_cmd(cmd));
                return wish.map_or(Vec::new(), |wish| self.grant(wish, cmd));
            }
        }
        Vec::new()
    }

    fn reset_terminal(&mut self) -> Vec<Effect> {
        if self.is_pane_dead() {
            self.say_dead();
            return Vec::new();
        }
        let Some(session) = self.current_session() else {
            return Vec::new();
        };
        self.front.messages.inform("The terminal was reset.");
        vec![Effect::Send(ToEngine::ResetTerminal { session })]
    }

    fn grant(&mut self, wish: Wish, cmd: Cmd) -> Vec<Effect> {
        match wish {
            Wish::Say("") => {}
            Wish::Say(text) => self.front.messages.inform(text),
            Wish::Copy(text) if text.trim().is_empty() => {
                self.front.messages.inform(NOTHING_TO_COPY);
            }
            Wish::Copy(text) => {
                self.front
                    .messages
                    .inform(&format!("Copied {}.", amount(&text)));
                return vec![Effect::Copy(text)];
            }
            Wish::Link(address) => {
                let question = Question::link(address);
                self.front.dialogs.extend(question.map(Into::into));
            }
            Wish::Close => self.leave_program(),
            Wish::Nothing => {
                if let Some(text) = notice(cmd, false) {
                    self.front.messages.inform(&text);
                }
            }
        }
        Vec::new()
    }

    /// `None` if the event is for something else than a terminal. A drag goes on
    /// where it began.
    pub(super) fn on_pane_mouse(
        &mut self,
        event: MouseEvent,
        now: Timestamp,
    ) -> Option<Vec<Effect>> {
        let place = Position::new(event.column, event.row);
        let is_down = matches!(event.kind, MouseEventKind::Down(_));
        if let MouseEventKind::Down(button) = event.kind {
            self.panes.terminals().for_each(|pane| pane.let_go(button));
        }
        let is_covered = self.is_covered() || self.dialog().is_some() || self.too_small.get();
        let holder = self.panes.visible().into_iter().find(|pane| {
            let terminal = self.panes.terminal_in(*pane);
            terminal.is_some_and(|x| x.has_pointer(event.kind))
        });
        let focused = self.panes.place_of(self.panes.focused());
        let here = focused.filter(|x| x.inner.contains(place) && !self.is_behind_message(place));
        let here = here.map(|x| x.pane);
        let pane = holder.or(here).filter(|_| !is_covered)?;
        self.panes.terminal_in(pane)?;
        // The terminal may not have been there yet.
        let is_early = is_down && was_before(now, self.drawn_at.get());
        if is_early && !self.takes_early(place, now, false) {
            return Some(Vec::new());
        }
        if is_down {
            self.last_click = None;
            self.front.note = None;
            self.forget_keys();
            self.front.messages.drop_seen();
            self.front.messages.on_input(false, now);
            if self.prompt.is_some() {
                self.leave_prompt();
            }
        }
        self.point_in_pane(pane, event, self.is_pane_dead())
    }

    pub(super) fn point_in_pane(
        &mut self,
        pane: PaneId,
        event: MouseEvent,
        is_dead: bool,
    ) -> Option<Vec<Effect>> {
        let area = self.panes.place_of(pane)?.inner;
        let pointed = self.panes.terminal_in_mut(pane)?.on_mouse(event, area);
        // Selecting text ends typing.
        self.panes.follow_typing();
        match pointed {
            Pointed::Sent(_) if is_dead => Some(Vec::new()),
            Pointed::Sent(told) => Some(sent(told)),
            Pointed::Wish(wish) => Some(self.grant(wish, Cmd::Type)),
            Pointed::Nothing => None,
        }
    }

    pub(super) fn on_signal(&mut self, session: Uuid, signal: Signal) {
        // A new shell isn't in the snapshot yet.
        let named = self.panes.session_name(session).map(|(name, _)| name);
        let name = named.unwrap_or_else(|| "the program".into());
        let own = self.panes.own_name(session);
        match signal {
            // The user sees the program already.
            Signal::Bell => {}
            Signal::Attention(text) => {
                self.tell_of_program(&format!("{name}: {}", clean(&text)), &own);
            }
            Signal::CopyTooLong => {
                let text = format!("A text of {name} is too long to copy.");
                self.tell_of_program(&text, &own);
            }
            Signal::Copy(text) => match self.panes.may_copy.get(&session) {
                Some(true) => {
                    let text_size = amount(&text);
                    let note = format!("Copied {text_size} for {name}.");
                    self.front.messages.report(&note, &own);
                    self.front.messages.on_tick(self.drawn_at.get());
                    self.panes.to_copy = Some(text);
                }
                Some(false) => {
                    let text = format!("Copied nothing, as you didn't allow it to {name}.");
                    self.tell_of_program(&text, &own);
                }
                None => self.ask_to_copy(session, &name, text),
            },
        }
    }

    /// `name` is the part of the text that can be shorter.
    fn tell_of_program(&mut self, text: &str, name: &str) {
        self.front.messages.pass_on(text, name);
        self.front.messages.on_tick(self.drawn_at.get());
    }

    /// One question at a time: another text must not take the place of the one
    /// that the user has read.
    fn ask_to_copy(&mut self, session: Uuid, name: &str, text: String) {
        let is_asked = |id| self.front.dialogs.iter().any(|x| x.is_about_copy_of(id));
        if !is_asked(session) {
            let question = Question::copy(session, name, text);
            self.front.ask_later(question);
        }
    }
}

/// How much text it is, for a message.
pub(super) fn amount(text: &str) -> String {
    match (text.lines().count(), text.chars().count()) {
        (0 | 1, 1) => "1 character".into(),
        (0 | 1, characters) => format!("{characters} characters"),
        (lines, _) => format!("{lines} lines"),
    }
}

/// The lines of a text as the user may judge them, and whether any sign in it is
/// hidden.
pub(super) fn judged(text: &str) -> (Vec<String>, bool) {
    let shown = show_hidden(text);
    let is_odd = shown != text;
    (shown.lines().map(clean).collect(), is_odd)
}

impl Panes {
    /// Does this for all that get the keys. A shell that is starting has no ID,
    /// so it can only be alone.
    pub(super) fn with_recipients(
        &mut self,
        act: impl Fn(&mut Pane) -> Vec<ToEngine>,
    ) -> Vec<ToEngine> {
        let recipients = self.recipients();
        if recipients.is_empty() {
            return self.open_mut().map_or(Vec::new(), act);
        }
        let mut told = Vec::new();
        for session in recipients {
            told.extend(self.of(session).map(&act).unwrap_or_default());
        }
        told
    }

    /// The user did something else than leaving.
    pub(super) fn forget_way_out(&mut self) {
        self.terminals().for_each(Pane::forget_way_out);
    }
}
