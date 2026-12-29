//! What a page over the whole window has to do. It is only read, so all keys of the program work
//! there. The app has the moves, the search and the way back, and each page only what is its own.

use std::fmt::Debug;

use ratatui::Frame;
use ratatui::layout::Rect;

use super::View;
use super::failure::page::Reader;
use super::half_merge::MergeWish;
use crate::domain::{Content, Subject};
use crate::ui::Cmd;

/// What a page wants after a command of its own.
#[derive(Debug)]
pub enum TopStep {
    Stay,
    /// End the merge that waits in a work folder. The page stays, and shows what is there then.
    EndMerge(Box<MergeWish>),
}

/// Something that only one page can do.
#[derive(Debug, Clone, Copy)]
pub struct OwnCmd {
    pub cmd: Cmd,
    /// What to call it.
    pub name: &'static str,
    /// Its key does nothing now, because of this. It never means what it means behind the page.
    pub refusal: Option<OwnRefusal>,
}

/// Why a command of a page does nothing now.
#[derive(Debug, Clone, Copy)]
pub struct OwnRefusal {
    pub says: &'static str,
    /// The same in a few words.
    pub in_menu: &'static str,
}

/// It does no I/O. `view.looks` has only what it asked for with
/// [`looks_at`](Self::looks_at), and the app says below it that this is on its way, or why it
/// couldn't be read.
pub trait TopPage: Debug {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View);

    /// The text on it, with the cursor and the search.
    fn reader(&self) -> &Reader;

    fn reader_mut(&mut self) -> &mut Reader;

    /// What it shows now. It is read again as long as the page is open.
    fn looks_at(&self) -> Subject;

    fn on_look(&mut self, _content: &Content) {}

    /// Whether it says itself why something isn't there or is old. The row below it has no
    /// room for a long reason.
    fn says_problem(&self) -> bool {
        false
    }

    /// What only this page can do.
    fn own(&self) -> Vec<OwnCmd> {
        Vec::new()
    }

    /// Does something of [`own`](Self::own) that isn't refused.
    fn on_own(&mut self, _cmd: Cmd) -> TopStep {
        TopStep::Stay
    }

    /// Whether something of the page lies in front of its start.
    fn has_step_back(&self) -> bool {
        false
    }

    fn step_back(&mut self) {}
}
