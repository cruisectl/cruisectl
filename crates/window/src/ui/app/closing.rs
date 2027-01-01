//! Closing one thing after the other, as `:q` does in Vim, and the other words of Vim.

use super::{App, Effect, Note};
use crate::ui::command::vim::VimWord;
use crate::ui::command::{Cmd, DaysCommand, PaneCmd, ReportCmd, ScreenId, SlidesCmd};

const NOTHING_TO_SAVE: &str =
    "There is nothing to save here. Drafts of stories and comments are kept.";
const SAVE_FIRST: &str = "Save with :w, then leave with :q.";

impl App {
    /// A single key never ends the program, it only says how.
    pub(super) fn close(&mut self) {
        if !self.closes_top() {
            self.front.note = Some(Note::HowToQuit);
        }
    }

    /// Who types `:q` on a bare screen wants to leave, as in Vim.
    pub(super) fn close_or_quit(&mut self) -> Vec<Effect> {
        if self.closes_top() {
            return Vec::new();
        }
        self.run(Cmd::Quit)
    }

    /// Closes the help, or else the page over all, the pane or the story. `false` on a bare
    /// screen: the one from before doesn't lie below it.
    fn closes_top(&mut self) -> bool {
        // Something has closed by itself, and nobody has seen yet what is on top now.
        if self.fell_back.get() {
            return true;
        }
        if self.help.take().is_some() || self.close_on_top() {
            return true;
        }
        let is_alone = self.panes.tabs.close(self.panes.focused()).is_none();
        if self.panes.is_shown && !is_alone {
            self.run_on_panes(PaneCmd::Close, None);
            return true;
        }
        if self.detail.is_some() {
            self.go_back();
            return true;
        }
        let has_more = self.panes.open().is_some() || self.panes.awaits_story();
        if has_more {
            self.run_on_panes(PaneCmd::Close, None);
        }
        has_more
    }

    /// Whether nothing lies on the panes that `:split` could be about.
    pub(super) fn is_among_panes(&self) -> bool {
        self.panes.is_shown && self.detail.is_none() && !self.is_covered()
    }

    pub(super) fn run_vim_word(&mut self, word: VimWord) -> Vec<Effect> {
        match word {
            VimWord::Line(line) => return self.go_to_line(line),
            VimWord::Down(lines) => return self.move_lines(Cmd::MoveDown, lines),
            VimWord::Up(lines) => return self.move_lines(Cmd::MoveUp, lines),
            VimWord::Save(name) => return self.save_page(name),
            // The file has no name yet, so nobody could save it without a question.
            VimWord::SaveAnd(_) if self.has_page_to_save() => {
                self.front.messages.inform(SAVE_FIRST);
            }
            VimWord::SaveAnd(Cmd::Close) => return self.close_or_quit(),
            VimWord::SaveAnd(cmd) => return self.run(cmd),
            VimWord::Close => self.close(),
            VimWord::EndFilter => self.set_filter(""),
            VimWord::Hint(text) => {
                let offer = self.offer_in(text);
                let text = self.with_keys(text.into());
                self.front.messages.inform_with(&text, offer);
            }
        }
        Vec::new()
    }

    /// Whether `:w` would save something. The help can lie on top of it.
    pub(super) fn has_page_to_save(&self) -> bool {
        let is_page = self.is_on(ScreenId::Report) || self.is_on(ScreenId::Slides);
        is_page && self.help.is_none()
    }

    /// Only these two pages are files once the user wants them to be.
    fn save_page(&mut self, name: Option<String>) -> Vec<Effect> {
        let name = name.map(|name| Ok(DaysCommand::Save(name)));
        let (on_report, on_slides) = (self.is_on(ScreenId::Report), self.is_on(ScreenId::Slides));
        match name {
            Some(name) if on_report => self.run_typed_report(name),
            Some(name) if on_slides => self.run_typed_slides(name),
            None if on_report => self.run(Cmd::Report(ReportCmd::Save)),
            None if on_slides => self.run(Cmd::Slides(SlidesCmd::Save)),
            _ => {
                self.front.messages.inform(NOTHING_TO_SAVE);
                Vec::new()
            }
        }
    }
}
