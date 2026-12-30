//! The way forward again: what the user has gone back from, as in Neovim and in a browser.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use super::{App, WayBack, shorten};
use crate::domain::ItemRef;
use crate::ui::Cmd;
use crate::ui::app::panes::LIST;
use crate::ui::hits::Target;
use crate::ui::key::display;
use crate::ui::keymap::Press;
use crate::ui::layout::PaneId;
use crate::ui::pane::Pane;
use crate::ui::screens::detail::Detail;

const NOTHING_BACK: &str = "There is nothing to go back to. {menu} shows what you can do.";
const NOTHING_AHEAD: &str = "There is nothing to go forward to. This works after a step back.";
const NO_PROGRAM: &str = "That terminal isn't there any more.";

const CTRL_I: &str = "Ctrl+i";

/// What each step back has left, the last one at the end.
#[derive(Default)]
pub(super) struct WayAhead {
    steps: Vec<StepAhead>,
    /// Where the last step back led to. From anywhere else, the steps lead nowhere.
    from: Option<Stand>,
}

enum StepAhead {
    /// One lay on top of the other, the lowest first. A click can close several at once.
    Stories(Vec<Detail>),
    /// The program of this session or shell, in a pane.
    Program(Uuid),
    /// Its index in the pages.
    Screen(usize),
}

/// Where the user is.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Stand {
    page: usize,
    item: Option<ItemRef>,
    /// The one with the focus, and the program in it.
    pane: Option<(PaneId, Option<Uuid>)>,
}

impl WayAhead {
    pub fn stories_mut(&mut self) -> impl Iterator<Item = &mut Detail> {
        self.steps.iter_mut().flat_map(|step| match step {
            StepAhead::Stories(stories) => stories.as_mut_slice(),
            StepAhead::Program(_) | StepAhead::Screen(_) => &mut [],
        })
    }
}

impl WayBack {
    /// Whoever goes somewhere else can't go forward any more.
    pub fn end_way_forward(&mut self) {
        self.ahead = WayAhead::default();
    }
}

impl App {
    /// `false` if the command is for something else.
    pub(in crate::ui::app) fn run_on_way(&mut self, cmd: Cmd) -> bool {
        let (has_moved, nothing) = match cmd {
            Cmd::WayBack => (self.go_one_back(), NOTHING_BACK),
            Cmd::WayForward => (self.go_one_forward(), NOTHING_AHEAD),
            _ => return false,
        };
        if !has_moved {
            let offer = self.offer_in(nothing);
            let text = self.with_keys(nothing.into());
            self.front.messages.inform_with(&text, offer);
        }
        true
    }

    /// Unlike `Esc`, it doesn't end a filter, a selection or a search first. They are there
    /// again after a step forward.
    fn go_one_back(&mut self) -> bool {
        if self.help.take().is_some() || self.close_on_top() {
            return true;
        }
        if self.panes.awaits_story() {
            self.await_no_story();
        } else if self.detail.is_some() {
            self.go_back();
        } else if self.panes.open().is_some() {
            self.leave_program();
        } else if self.leads_back() {
            self.go_back_to_screen();
        } else {
            return false;
        }
        true
    }

    /// Whether anything is there to go back to.
    pub(in crate::ui::app) fn leads_back(&self) -> bool {
        self.is_covered()
            || self.panes.awaits_story()
            || self.detail.is_some()
            || self.panes.open().is_some()
            || self.step_before().is_some()
    }

    /// Whether the last step was one back.
    pub(in crate::ui::app) fn leads_forward(&self) -> bool {
        let ahead = &self.way.ahead;
        !ahead.steps.is_empty() && ahead.from.as_ref() == Some(&self.stand())
    }

    /// Whether this is a `Tab` that the user may have pressed as `Ctrl+i`, to go forward.
    pub(in crate::ui::app) fn can_be_ctrl_i(&self, event: KeyEvent) -> bool {
        let ctrl_i = KeyEvent::new(KeyCode::Char('i'), KeyModifiers::CONTROL);
        event.code == KeyCode::Tab
            && !self.panes.outer.has_exact_keys
            && self.press(&[], event) == Press::Run(Cmd::NextTab)
            && self.press(&[], ctrl_i) == Press::Run(Cmd::WayForward)
            && self.leads_forward()
    }

    /// Otherwise `Tab` would open something else without a word, and end the way forward.
    pub(in crate::ui::app) fn say_what_ctrl_i_is(&mut self) {
        let mut bindings = self.keymap.bindings().iter();
        let keys = bindings.find(|binding| binding.action.cmd == Cmd::WayForward);
        let mut names = keys.iter().flat_map(|b| &b.keys).map(|keys| display(keys));
        let way = match names.find(|name| name != CTRL_I) {
            Some(name) => format!("{name} goes forward"),
            None => self.with_keys("{menu} leads forward".into()),
        };
        let text = format!("{CTRL_I} is Tab here: {way}, Tab again goes to the next tab.");
        self.front
            .messages
            .inform_with(&text, Some(Target::Cmd(Cmd::WayForward)));
    }

    fn go_one_forward(&mut self) -> bool {
        if !self.leads_forward() {
            return false;
        }
        self.help = None;
        // These steps are the ones that the user knows, so they don't end the way forward.
        let mut steps = std::mem::take(&mut self.way.ahead).steps;
        while let Some(step) = steps.pop() {
            if self.take_step(step) {
                break;
            }
        }
        let from = Some(self.stand());
        self.way.ahead = WayAhead { steps, from };
        true
    }

    /// `false` if what was there is gone, which the user is told.
    fn take_step(&mut self, step: StepAhead) -> bool {
        match step {
            StepAhead::Stories(stories) => self.open_again(stories),
            StepAhead::Program(session) => {
                let mut shells = self.snapshot.iter().flat_map(|s| &s.shells);
                let is_shell = shells.any(|shell| shell.id == session);
                if !is_shell && self.agent(session).is_none() {
                    self.front.messages.inform(NO_PROGRAM);
                    return false;
                }
                self.open_pane(session, false);
                true
            }
            StepAhead::Screen(page) => {
                self.leave_for(page);
                self.enter_screen(page);
                true
            }
        }
    }

    fn open_again(&mut self, stories: Vec<Detail>) -> bool {
        let mut is_open = false;
        for mut detail in stories {
            let snapshot = self.snapshot.as_ref();
            match snapshot.map(|snapshot| detail.follow(snapshot)) {
                Some(Ok(())) => {
                    self.put_on_top(detail);
                    is_open = true;
                }
                Some(Err(gone)) => self.front.messages.inform(&gone),
                None => {}
            }
        }
        is_open
    }

    /// Shows the list instead of the program, which goes on unless it had ended.
    pub(in crate::ui::app) fn leave_program(&mut self) {
        let was = self.stand();
        let session = self.panes.session_in(self.panes.focused());
        let ahead = std::mem::take(&mut self.way.ahead);
        if self.panes.open().is_none_or(Pane::has_ended) {
            self.leave_pane();
        } else {
            self.show_in_pane(LIST);
        }
        self.way.ahead = ahead;
        if let Some(session) = session {
            self.note_step_back(&was, StepAhead::Program(session));
        }
    }

    pub(super) fn has_closed(&mut self, was: &Stand, mut stories: Vec<Detail>) {
        stories.iter_mut().for_each(Detail::leave);
        if !stories.is_empty() {
            self.note_step_back(was, StepAhead::Stories(stories));
        }
    }

    pub(super) fn has_left_screen(&mut self, was: &Stand) {
        self.note_step_back(was, StepAhead::Screen(was.page));
    }

    /// `was` is where the user was before it.
    fn note_step_back(&mut self, was: &Stand, left: StepAhead) {
        if self.way.ahead.from.as_ref() != Some(was) {
            self.way.ahead.steps.clear();
        }
        self.way.ahead.steps.push(left);
        shorten(&mut self.way.ahead.steps);
        self.way.ahead.from = Some(self.stand());
    }

    pub(super) fn stand(&self) -> Stand {
        let pane = self.panes.is_shown.then(|| {
            let focused = self.panes.focused();
            (focused, self.panes.session_in(focused))
        });
        Stand {
            page: self.open,
            item: self.detail.as_ref().map(|detail| detail.place().0),
            pane,
        }
    }
}
