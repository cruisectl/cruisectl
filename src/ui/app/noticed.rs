//! What the user does with what agents noticed outside of their stories.

use super::dialogs::Dialog;
use super::questions::{Answer, Question};
use super::{App, Effect};
use crate::domain::Subject;
use crate::domain::noticed::NoticedId;
use crate::domain::work::WorkRequest;
use crate::ui::screens::Screen;
use crate::ui::{Cmd, ScreenId};

const NOTHING_HERE: &str = "There is nothing to put away here.";

impl App {
    /// The open list, if no story lies on top of it.
    pub(super) fn list_of_noticed(&self) -> Option<&dyn Screen> {
        if self.detail.is_some() {
            return None;
        }
        let page = self.pages.get(self.open)?;
        (page.id == ScreenId::Noticed).then_some(&*page.screen)
    }

    /// Those under the cursor, for a new story.
    pub(super) fn noticed_here(&self) -> Vec<NoticedId> {
        let list = self.list_of_noticed();
        list.map_or_else(Vec::new, Screen::noticed)
    }

    pub(super) fn name_in_noticed(&self, cmd: Cmd) -> Option<&'static str> {
        self.list_of_noticed()?.name_of(cmd)
    }

    /// Why nothing under the cursor is for the command.
    pub(super) fn not_in_noticed(&self, cmd: Cmd) -> Option<&'static str> {
        let is_it = cmd == Cmd::Stop && self.list_of_noticed().is_some();
        is_it.then_some("there is nothing to put away")
    }

    /// `None` if the command isn't about this list. It deletes something for good, so the user
    /// is asked first.
    pub(super) fn run_on_noticed(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        if cmd != Cmd::Stop {
            return None;
        }
        match self.list_of_noticed()?.put_away() {
            Some(away) => {
                let request = WorkRequest::PutAway(away.what);
                let question = Question::new(away.question, Answer::Tell(Box::new(request)));
                self.front.dialogs.push_front(Dialog::Question(question));
            }
            None => self.front.messages.inform(NOTHING_HERE),
        }
        Some(Vec::new())
    }

    /// The engine has another list now, or nobody knows.
    pub(super) fn read_noticed_again(&mut self) {
        self.looks.read_again(&Subject::Noticed);
    }
}
