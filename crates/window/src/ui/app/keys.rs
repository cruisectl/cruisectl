//! Where a key press goes: the prompt, a question, the help or the screen.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use jiff::Timestamp;

use super::dialogs::Dialog;
use super::{App, Effect, Note, Unseen, posts};
use crate::ui::command::vim::{self, VimWord};
use crate::ui::command::{self, Cmd};
use crate::ui::forms::SEND;
use crate::ui::key::{Key, as_everywhere, display};
use crate::ui::keymap::Press;
use crate::ui::screens::prompt::{Kind, Prompt, Typed};

/// Restarts a stopped engine if the action "Run again or go on" has no key and nobody else
/// has this one.
const RESTART_KEY: char = 'r';
/// Does the same everywhere, also where letters are text.
const RESTART_ANYWHERE: &str = "Ctrl+r";

/// Where the terminal or Zellij keeps `Ctrl+s` for itself, `F2` sends as well. It isn't
/// `Alt+Enter`, because tmux makes that of an `Esc` with an `Enter` soon after it.
fn sending(event: KeyEvent) -> KeyEvent {
    if event.code != KeyCode::F(2) || !event.modifiers.is_empty() {
        return event;
    }
    KeyEvent {
        code: SEND.code,
        modifiers: SEND.modifiers,
        ..event
    }
}

impl App {
    /// `now` is when the key was pressed.
    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        if event.kind == KeyEventKind::Release {
            return self.on_key_up(event);
        }
        self.note_seen(now);
        self.front.note = None;
        self.deeds.made = None;
        self.last_click = None;
        let is_after_ctrl_o = std::mem::take(&mut self.way.is_after_ctrl_o);
        // Esc is for the drag then, and for nothing else.
        if event.code == KeyCode::Esc && self.cancel_drag() {
            return Vec::new();
        }
        let held = self.story_in_hand();
        self.end_drag();
        if self.too_small.get() {
            self.forget_keys();
            self.panes.forget_way_out();
            return self.on_unseen_key(as_everywhere(event));
        }
        self.unseen = Unseen::default();
        let has_read_failure = self.front.messages.drop_seen();
        // The button is still down. What the key itself has to say replaces this.
        if let Some(key) = held {
            self.say_stays(&key);
        }
        let goes_on = self.is_on_way_to_news();
        self.front.messages.on_input(goes_on, now);
        if self.is_typing() {
            let effects = match self.side_while_typing(event) {
                Some(side) => {
                    self.go_to_pane(side);
                    Vec::new()
                }
                None => self.type_key(event, now),
            };
            if !self.is_typing() {
                self.front.messages.engine.leave_program(now);
            }
            return effects;
        }
        if let Some(effects) = self.send_way_out(event, now) {
            return effects;
        }
        let exact = event;
        let event = as_everywhere(event);
        if self.is_free_ctrl_c(event) {
            self.forget_keys();
            self.front.note = Some(Note::HowToQuit);
            return Vec::new();
        }
        if self.can_restart() && self.is_restart_anywhere(event) {
            self.forget_keys();
            return self.on_restart_key();
        }
        if let Some(prompt) = &mut self.prompt {
            let typed = prompt.on_key(event);
            return self.on_typed(typed);
        }
        if !self.front.dialogs.is_empty() {
            self.forget_keys();
            return self.on_dialog_key(sending(event), now);
        }
        // Who puts a failure away with Esc doesn't want to leave the screen.
        let is_back = self.press(&[], event) == Press::Run(Cmd::Back);
        if has_read_failure && is_back && self.leads_to_screen() {
            self.forget_keys();
            return Vec::new();
        }
        // Some terminals tell Ctrl+i from Tab, so there it can have a meaning of its own.
        let has_own = self.press(&self.pending, exact) != Press::Nothing;
        let event = if has_own { exact } else { event };
        if is_after_ctrl_o && self.can_be_ctrl_i(event) {
            self.say_what_ctrl_i_is();
            return Vec::new();
        }
        let ctrl_o = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL);
        let goes_back = self.press(&self.pending, event) == Press::Run(Cmd::WayBack);
        let effects = self.on_bound_key(event, now);
        self.way.is_after_ctrl_o = goes_back && Key::from_event(event) == Key::from_event(ctrl_o);
        effects
    }

    fn on_bound_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        let restarts = self.can_restart() && self.is_restart_key(event);
        // The message line promises this key, whatever else it may mean.
        if restarts && self.keys_for(Cmd::Rerun).is_none() {
            return self.on_restart_key();
        }
        if self.takes_digit(event) {
            return Vec::new();
        }
        let pending = std::mem::take(&mut self.pending);
        let press = self.press(&pending, event);
        if press == Press::Nothing {
            self.count = None;
        }
        match press {
            Press::Run(cmd) => {
                let cmd = self.with_chosen_tab(cmd, !pending.is_empty(), now);
                self.run_counted(cmd)
            }
            Press::Wait(keys) => {
                if pending.is_empty() {
                    self.forget_old_tab(now);
                }
                self.pending = keys;
                Vec::new()
            }
            // The same promise, for a key after half a sequence.
            Press::Nothing if restarts => self.on_restart_key(),
            Press::Nothing => Vec::new(),
        }
    }

    /// In a window without room nothing can be seen, so nothing may happen,
    /// except that `:q` and `:qa` quit.
    fn on_unseen_key(&mut self, event: KeyEvent) -> Vec<Effect> {
        let Some(prompt) = &mut self.unseen.prompt else {
            let pending = std::mem::take(&mut self.unseen.pending);
            match self.press(&pending, event) {
                Press::Run(Cmd::CommandPrompt) => {
                    self.unseen.prompt = Some(Prompt::new(Kind::Command, &[]));
                }
                Press::Wait(keys) => self.unseen.pending = keys,
                Press::Run(Cmd::Close) => self.front.note = Some(Note::HowToQuit),
                Press::Nothing if is_ctrl_c(event) => {
                    self.front.note = Some(Note::HowToQuit);
                }
                _ => {}
            }
            return Vec::new();
        };
        if is_ctrl_c(event) {
            self.front.note = Some(Note::HowToQuit);
            return Vec::new();
        }
        let typed = prompt.on_key(event);
        if typed == Typed::Changed {
            return Vec::new();
        }
        let prompt = self.unseen.prompt.take();
        let text = prompt.as_ref().map_or("", |prompt| prompt.text());
        let saves = saves_before(text);
        if typed == Typed::Submitted && saves && self.has_page_to_save() {
            self.front.note = Some(Note::HowToQuit);
            return Vec::new();
        }
        if typed == Typed::Submitted && (saves || leaves(text)) {
            let is_at_risk = self.deeds.has_text_at_risk(&self.front)
                || self.unsaved_pages().iter().any(Option::is_some);
            if is_at_risk && !std::mem::replace(&mut self.unseen.was_warned, true) {
                self.front.note = Some(Note::QuitAgain);
                return Vec::new();
            }
            return self.quit();
        }
        Vec::new()
    }

    /// Whether this is Ctrl+C where the user gave it no meaning. In the prompt
    /// and in questions no key has a meaning of its own.
    fn is_free_ctrl_c(&self, event: KeyEvent) -> bool {
        let bound = self.prompt.is_none()
            && self.front.dialogs.is_empty()
            && [self.pending.as_slice(), &[]]
                .iter()
                .any(|pending| self.press(pending, event) != Press::Nothing);
        let ends_typing = self.prompt.is_none() && posts::has_use_for_ctrl_c(&self.front);
        is_ctrl_c(event) && !bound && !ends_typing
    }

    /// The user can give this key another meaning on the screens, but not in the
    /// prompt and in questions.
    fn is_restart_anywhere(&self, event: KeyEvent) -> bool {
        let is_it = event.code == KeyCode::Char('r') && event.modifiers == KeyModifiers::CONTROL;
        is_it && (self.takes_all_keys() || self.press(&[], event) == Press::Nothing)
    }

    /// Whether the keys of the screens don't work now.
    fn takes_all_keys(&self) -> bool {
        self.prompt.is_some() || !self.front.dialogs.is_empty()
    }

    fn is_restart_key(&self, event: KeyEvent) -> bool {
        match self.keys_for(Cmd::Rerun) {
            Some(_) => self.press(&[], event) == Press::Run(Cmd::Rerun),
            None => is_plain(event, RESTART_KEY) && self.press(&[], event) == Press::Nothing,
        }
    }

    pub(super) fn press(&self, pending: &[Key], event: KeyEvent) -> Press {
        Key::from_event(event).map_or(Press::Nothing, |key| self.keymap.press(pending, key))
    }

    /// Pasted text counts only where text is typed.
    pub fn on_paste(&mut self, text: &str) -> Vec<Effect> {
        self.panes.forget_way_out();
        if self.too_small.get() {
            return Vec::new();
        }
        if self.is_typing() {
            return self.paste_into_pane(text);
        }
        if let Some(prompt) = &mut self.prompt {
            prompt.insert(text);
            self.on_typed(Typed::Changed);
            return Vec::new();
        }
        match self.front.dialogs.front_mut() {
            Some(Dialog::Choices(choices)) => choices.on_paste(text),
            Some(Dialog::Sprint(sprint)) => sprint.on_paste(text),
            Some(Dialog::Ideas(ideas)) => ideas.on_paste(text),
            Some(Dialog::Form(form)) => form.on_paste(text),
            Some(Dialog::Agent(_)) => self.agent_part().on_paste(text),
            Some(Dialog::Typed(typed)) => typed.on_paste(text),
            Some(Dialog::All(all)) => all.on_paste(text),
            Some(Dialog::Story(_)) => {
                let next = self.story_part().on_form(|form| form.on_paste(text));
                self.go_on_with_story(next);
            }
            Some(Dialog::Post(_)) => {
                self.on_sheet(|sheet| sheet.on_paste(text));
            }
            None if self.panes.open().is_some() => self.say_how_to_paste(),
            _ => {}
        }
        Vec::new()
    }

    /// The first keys that run the command, as shown to the user.
    pub(super) fn keys_for(&self, cmd: Cmd) -> Option<String> {
        let mut bindings = self.keymap.bindings().iter();
        let binding = bindings.find(|binding| binding.action.cmd == cmd)?;
        binding.keys.first().map(|keys| display(keys))
    }

    /// `None` if the user has given all keys for it to something else.
    pub(super) fn restart_key(&self) -> Option<String> {
        if self.takes_all_keys() {
            return Some(RESTART_ANYWHERE.into());
        }
        let is_free = |event| self.press(&[], event) == Press::Nothing;
        let plain = KeyEvent::from(KeyCode::Char(RESTART_KEY));
        let anywhere = KeyEvent::new(plain.code, KeyModifiers::CONTROL);
        let plain = is_free(plain).then(|| RESTART_KEY.to_string());
        let anywhere = || is_free(anywhere).then(|| RESTART_ANYWHERE.into());
        self.keys_for(Cmd::Rerun).or(plain).or_else(anywhere)
    }

    /// The same for a sentence.
    pub(super) fn way_to_restart(&self) -> String {
        self.restart_key()
            .unwrap_or_else(|| self.way_to(Cmd::Rerun))
    }

    pub(super) fn on_typed(&mut self, typed: Typed) -> Vec<Effect> {
        let prompt = match typed {
            Typed::Changed => {
                self.apply_filter();
                return Vec::new();
            }
            Typed::Submitted => self.prompt.take(),
            Typed::Cancelled => {
                let filtered = self.prompt.take().is_some_and(|p| p.kind == Kind::Filter);
                if filtered {
                    self.set_filter("");
                }
                None
            }
        };
        if let Some(prompt) = &prompt {
            self.remember(prompt);
        }
        match prompt {
            Some(prompt) if prompt.kind == Kind::Command => {
                let is_shutdown = command::parse(prompt.text()) == Ok(Cmd::Shutdown);
                if is_shutdown && prompt.is_clicked {
                    return self.shut_down(true);
                }
                match command::improve(prompt.text()) {
                    Some(note) => self.improve_story(note, prompt.story.as_ref()),
                    None => self.run_typed(prompt.text()),
                }
            }
            Some(prompt) => {
                self.set_filter(prompt.text());
                if let Some(pane) = self.panes.open_mut() {
                    pane.keep_search();
                }
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// For the arrow keys of the next prompts.
    fn remember(&mut self, prompt: &Prompt) {
        let typed = match prompt.kind {
            Kind::Command => &mut self.typed_commands,
            Kind::Filter => &mut self.typed_filters,
        };
        let text = prompt.text();
        if !text.trim().is_empty() && typed.last().is_none_or(|last| last != text) {
            typed.push(text.into());
        }
    }

    fn apply_filter(&mut self) {
        let filter = self.prompt.as_ref().filter(|p| p.kind == Kind::Filter);
        if let Some(text) = filter.map(|prompt| prompt.text().to_string()) {
            self.set_filter(&text);
        }
    }

    pub(super) fn set_filter(&mut self, text: &str) {
        if let Some(top) = &mut self.on_top {
            return top.set_search(text);
        }
        if let Some(pane) = self.panes.open_mut() {
            return pane.set_search(text);
        }
        match (&mut self.detail, &self.snapshot) {
            (Some(detail), Some(snapshot)) => detail.set_search(text, snapshot),
            _ => {
                if let Some(page) = self.pages.get_mut(self.open) {
                    page.screen.set_filter(text);
                }
            }
        }
    }
}

pub(super) fn is_plain(event: KeyEvent, c: char) -> bool {
    event.code == KeyCode::Char(c) && event.modifiers == KeyModifiers::NONE
}

fn leaves(command: &str) -> bool {
    matches!(command::parse(command), Ok(Cmd::Close | Cmd::Quit))
}

/// Whether this is `:wq` or the like.
fn saves_before(command: &str) -> bool {
    matches!(vim::read(command), Some(VimWord::SaveAnd(_)))
}

fn is_ctrl_c(event: KeyEvent) -> bool {
    event.code == KeyCode::Char('c') && event.modifiers == KeyModifiers::CONTROL
}
