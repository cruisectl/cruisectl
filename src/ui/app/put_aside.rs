//! What can be done with work that was put aside: look into it, put it back, or delete it.

use super::dialogs::Dialog;
use super::questions::{Answer, Question};
use super::{App, Effect};
use crate::domain::Subject;
use crate::domain::put_aside::{
    AsideDeletion, AsideEntry, AsideKind, AsideMark, OnlyAside, PutBack, RescuedWork,
};
use crate::protocol::{ToEngine, ToUi};
use crate::ui::screens::Screen;
use crate::ui::screens::put_aside::{name, page, what_is_only_there};
use crate::ui::screens::words::count;
use crate::ui::text::clean;
use crate::ui::{Cmd, ScreenId};

const NOTHING_HERE: &str = "no saved work is chosen";
const PUTS_BACK: &str = "Putting it back...";
const LOOKS: &str = "Looking at what would be lost with it, also on GitHub...";
const DELETES: &str = "Deleting it...";
const STILL_AT_IT: &str = "cruisectl is still at the last thing that you wanted to do with this. \
    Wait for its answer.";
const PUT_BACK_UNKNOWN: &str = "The engine stopped before it answered, so the work may be back in \
    its place already. Look at :saved again.";
const DELETION_UNKNOWN: &str = "The engine stopped before it answered, so the work may be deleted \
    already. Look at :saved again.";

/// Something that the user wants done with one of them, after their yes.
#[derive(Debug, Clone)]
pub(super) struct AsideWish {
    entry: AsideEntry,
    what: AsideDeed,
}

#[derive(Debug, Clone)]
enum AsideDeed {
    PutBack,
    /// Without a mark, the engine only says what would be lost.
    Delete(Option<AsideMark>),
}

#[cfg(test)]
impl AsideWish {
    pub(super) fn sample(deletes: bool) -> Self {
        let entries = crate::domain::samples::aside_list().entries;
        let what = if deletes {
            AsideDeed::Delete(None)
        } else {
            AsideDeed::PutBack
        };
        Self {
            entry: entries[0].clone(),
            what,
        }
    }
}

impl AsideWish {
    pub(super) fn deletes(&self) -> bool {
        matches!(self.what, AsideDeed::Delete(_))
    }
}

/// What the engine hasn't answered yet, with the numbers.
#[derive(Debug, Default)]
pub(super) struct AsideWishes(Vec<(u64, AsideWish)>);

impl AsideWishes {
    fn take(&mut self, ask: u64) -> Option<AsideWish> {
        let place = self.0.iter().position(|(number, _)| *number == ask)?;
        Some(self.0.remove(place).1)
    }
}

impl App {
    /// The open list, if no story lies on top of it.
    fn list_of_put_aside(&self) -> Option<&dyn Screen> {
        if self.detail.is_some() {
            return None;
        }
        let page = self.pages.get(self.open)?;
        (page.id == ScreenId::PutAside).then_some(&*page.screen)
    }

    pub(super) fn name_in_put_aside(&self, cmd: Cmd) -> Option<&'static str> {
        self.list_of_put_aside()?.name_of(cmd)
    }

    /// Why nothing under the cursor is for the command.
    pub(super) fn not_in_put_aside(&self, cmd: Cmd) -> Option<&'static str> {
        let is_it = matches!(cmd, Cmd::Stop | Cmd::Rerun) && self.list_of_put_aside().is_some();
        is_it.then_some(NOTHING_HERE)
    }

    /// `None` if the command isn't about an entry of this list.
    pub(super) fn run_on_put_aside(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let entry = self.list_of_put_aside()?.put_aside()?;
        match cmd {
            Cmd::Open => {
                self.show_on_top(page::open(entry));
                Some(Vec::new())
            }
            Cmd::Rerun => {
                let lines = ask_to_put_back(&entry);
                let what = AsideDeed::PutBack;
                let wish = Answer::Aside(Box::new(AsideWish { entry, what }));
                let question = Question::new(lines, wish);
                self.front.dialogs.push_front(Dialog::Question(question));
                Some(Vec::new())
            }
            // The engine says what would be lost, and that comes with the question.
            Cmd::Stop => {
                let what = AsideDeed::Delete(None);
                Some(self.ask_about_aside(AsideWish { entry, what }))
            }
            _ => None,
        }
    }

    /// Without an engine nothing is sent, and the user hears why.
    pub(super) fn ask_about_aside(&mut self, wish: AsideWish) -> Vec<Effect> {
        if !self.front.finds_engine() {
            return Vec::new();
        }
        let id = wish.entry.id.clone();
        if self
            .saved_work
            .0
            .iter()
            .any(|(_, asked)| asked.entry.id == id)
        {
            self.front.messages.inform(STILL_AT_IT);
            return Vec::new();
        }
        let ask = self.front.next_ask();
        let (text, message) = match &wish.what {
            AsideDeed::PutBack => (PUTS_BACK, ToEngine::PutBack { ask, id }),
            AsideDeed::Delete(agreed) => {
                let text = if agreed.is_some() { DELETES } else { LOOKS };
                let agreed = agreed.clone();
                (text, ToEngine::DeleteAside { ask, id, agreed })
            }
        };
        self.front.messages.inform(text);
        self.saved_work.0.push((ask, wish));
        vec![Effect::Send(message)]
    }

    /// What became of saved work, or of a merge that waits in a work folder.
    pub(super) fn on_saved_work(&mut self, message: ToUi) {
        match message {
            ToUi::PutBack { ask, answer } => self.on_put_back(ask, answer),
            ToUi::DeleteAside { ask, answer } => self.on_aside_deletion(ask, answer),
            ToUi::EndMerge { ask, answer } => self.on_merge_end(ask, answer),
            message => self.on_session(message),
        }
    }

    fn on_put_back(&mut self, ask: u64, answer: Result<Box<PutBack>, String>) {
        if self.saved_work.take(ask).is_none() {
            return;
        }
        self.front.messages.take_back(PUTS_BACK);
        self.looks.read_again(&Subject::PutAside);
        match answer {
            Ok(back) => self.front.messages.inform(&where_it_is(&back)),
            Err(why) => self.front.messages.fail(&why),
        }
    }

    fn on_aside_deletion(&mut self, ask: u64, answer: Result<Box<AsideDeletion>, String>) {
        let Some(wish) = self.saved_work.take(ask) else {
            return;
        };
        self.front.messages.take_back(LOOKS);
        self.front.messages.take_back(DELETES);
        self.looks.read_again(&Subject::PutAside);
        match answer.map(|deletion| *deletion) {
            Ok(AsideDeletion::Asks { only, mark }) => {
                let is_again = matches!(wish.what, AsideDeed::Delete(Some(_)));
                let lines = ask_to_delete(&wish.entry, &only, is_again);
                let what = AsideDeed::Delete(Some(mark));
                let wish = AsideWish { what, ..wish };
                let question = Question::new(lines, Answer::Aside(Box::new(wish)));
                self.front.ask_later(question);
            }
            Ok(AsideDeletion::Deleted { rest: None }) => {
                self.front
                    .messages
                    .inform(&format!("Deleted {}.", name(&wish.entry)));
            }
            Ok(AsideDeletion::Deleted { rest: Some(rest) }) => self.front.messages.fail(&format!(
                "Deleted {}, but not all of it. The rest is in {}, and cruisectl tries again when \
                 the engine starts.",
                name(&wish.entry),
                rest
            )),
            Err(why) => self.front.messages.fail(&why),
        }
    }

    /// Nobody answers any more. The next engine is asked for the list anyway.
    pub(super) fn lose_aside_wishes(&mut self) {
        for (_, wish) in std::mem::take(&mut self.saved_work).0 {
            match wish.what {
                AsideDeed::PutBack => self.front.messages.fail(PUT_BACK_UNKNOWN),
                AsideDeed::Delete(Some(_)) => self.front.messages.fail(DELETION_UNKNOWN),
                // It only looked.
                AsideDeed::Delete(None) => self.front.messages.take_back(LOOKS),
            }
        }
    }
}

/// The same branch can be there more than once.
fn which(entry: &AsideEntry) -> String {
    format!("This is about {}.", clean(&entry.path))
}

/// What happens after a yes, for each kind.
fn ask_to_put_back(entry: &AsideEntry) -> Vec<String> {
    let texts: &[&str] = match entry.id.kind {
        AsideKind::WorkFolder => &[
            "The whole work folder goes back to its place. If there is another one by now, nothing \
             changes.",
            "If an agent has committed something in it, the next agent there takes that over.",
        ],
        AsideKind::AgentGit => &[
            "The agent gets these commits back. What it has committed since then is put aside for \
             them, and is in this list then.",
            "If an agent works by itself there later, it takes over these commits too, though \
             nobody has looked at them.",
            "If the work folder is gone, the commits come into a new one, and they stay in this \
             list too.",
        ],
        AsideKind::LeftByAgent => &[
            "The commits come into a new work folder. They are on no branch there, so you decide \
             what to do with them. The Git folder of the agent stays in this list.",
        ],
    };
    let head = [
        format!("Put back {}?", name(entry)),
        String::new(),
        which(entry),
    ];
    let texts = texts.iter().map(|text| (*text).to_owned());
    head.into_iter().chain(texts).collect()
}

/// All that would be gone, by its name as far as there is room.
fn ask_to_delete(entry: &AsideEntry, only: &OnlyAside, is_again: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if is_again {
        let text = "It isn't deleted yet: what would be lost has changed since you were asked, in it or on \
                    GitHub.";
        lines.extend([text.into(), String::new()]);
    }
    lines.extend([format!("Delete {} for good?", name(entry)), String::new()]);
    lines.extend([which(entry), String::new()]);
    lines.extend(what_is_only_there(only));
    lines.extend([String::new(), "Nothing can bring it back.".into()]);
    lines
}

/// Where the user finds it now, and what they have to do themselves. The message line cleans it.
fn where_it_is(back: &PutBack) -> String {
    match back {
        PutBack::WorkFolder(path) => format!("The work folder is back in {path}."),
        PutBack::AgentGit(path) => {
            format!("The agent has its commits again, for the work folder {path}.")
        }
        PutBack::NewFolder(rescued) => in_new_folder(rescued),
    }
}

fn in_new_folder(rescued: &RescuedWork) -> String {
    let mut text = format!(
        "There is a new work folder with {}: {}. They are on no branch. \"git log \
         --glob=refs/agent/kept\" shows them there.",
        count(rescued.commits.total, "commit", "commits"),
        rescued.path
    );
    let left = [
        (rescued.staged.total, "staged file", "staged files"),
        (rescued.repos.total, "other repo", "other repos"),
    ];
    let left = left.into_iter().filter(|(number, ..)| *number > 0);
    let left: Vec<_> = left
        .map(|(number, one, many)| count(number, one, many))
        .collect();
    if !left.is_empty() {
        let left = left.join(" and ");
        text =
            format!("{text} Not in it: {left}. Those are only in what was put aside, which stays.");
    }
    text
}
