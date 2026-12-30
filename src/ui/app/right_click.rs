//! The list of what can be done with something, which a right click opens.

use std::path::PathBuf;

use jiff::Timestamp;
use ratatui::layout::Position;

use super::dialogs::Dialog;
use super::hints::Hint;
use super::menu::Menu;
use super::subject::Subject;
use super::{App, Effect};
use crate::ui::Cmd;
use crate::ui::forms::Wanted;
use crate::ui::forms::review::Wish;
use crate::ui::hits::{Spot, Target};
use crate::ui::text::clean;

const LINK: &str = "Link to a story (:link)";
pub(super) const CHANGED: &str = "This has changed, so nothing was done.";

impl App {
    /// On a selected story it is for the whole selection, and on another one
    /// only for that. Names and hints stand for no item, so they have no list.
    pub(super) fn on_right_click(&mut self, place: Position, now: Timestamp) -> Vec<Effect> {
        let is_name =
            |target: &Target| matches!(target, Target::Spot(Spot::Near(_) | Spot::Column(_)));
        if self.hits.at(place).is_none_or(|hit| is_name(&hit.target)) {
            return Vec::new();
        }
        let Some(hit) = self.take_hit(place, now) else {
            return Vec::new();
        };
        if self.prompt.is_some() && !hit.target.is_for_text() {
            self.leave_prompt();
        }
        if self.prompt.is_some() || self.dialog().is_some() {
            return Vec::new();
        }
        let is_there = match &hit.target {
            Target::Spot(spot) => {
                let is_there = self.select(spot);
                if is_there {
                    self.leave_selection();
                }
                is_there
            }
            Target::Row(row, _) => self.select_row(row),
            Target::Pane(_) => self.is_same_place(),
            _ => false,
        };
        if is_there {
            self.open_menu();
        }
        Vec::new()
    }

    /// Lists what the hints offer, also what has no room there.
    pub(super) fn open_menu(&mut self) {
        // The menu takes the keys from now on.
        if let Some(pane) = self.panes.open_mut() {
            pane.leave_typing();
        }
        self.panes.follow_typing();
        let subject = self.subject();
        let (mut optional, fixed) = self.hints_behind();
        if self.leads_to_screen() {
            // The way back is for no item, and it would move the numbers of the others.
            optional.retain(|hint| hint.target != Some(Target::Cmd(Cmd::Back)));
        }
        let is_move = |hint: &Hint| hint.target == Some(Target::Cmd(Cmd::Status));
        let has_move = optional.iter().any(is_move);
        let entry = |hint: Hint| {
            if is_move(&hint) {
                // Here is room to say where to.
                return self.column_entry();
            }
            let label = format!("{} ({})", hint.what, hint.keys);
            let target = hint.target.filter(|target| subject.is_meant_by(target));
            Some((label, target?))
        };
        let entries = optional.into_iter().filter_map(entry);
        let entries = entries.chain(self.undo_entry());
        let entries = entries.chain(self.column_entry().filter(|_| !has_move));
        let entries = entries.chain(self.link_entry());
        let entries = entries.chain(self.run_entries());
        let entries = entries.chain(self.pr_entries());
        let entries = entries.chain(fixed.into_iter().filter_map(entry));
        // Below the rest, because a small window shows only the first ones at once.
        let entries = entries
            .chain(self.improve_entry())
            .chain(self.advice_entries())
            .chain(self.parts_entry())
            .chain(self.answers_entry())
            .chain(self.ready_entries());
        let title = subject.name().unwrap_or_else(|| "What to do".into());
        let entries = entries.collect();
        let menu = Menu::new(title, entries, subject);
        self.front.dialogs.extend(menu.map(Dialog::Menu));
    }

    /// It has no key of its own, so the hints can't offer it.
    pub(super) fn link_entry(&self) -> Option<(String, Target)> {
        (!self.shows_no_item() && self.can_link()).then(|| (LINK.into(), Target::Cmd(Cmd::Link)))
    }

    /// What can be done with runs. The hints don't offer it.
    pub(super) fn run_entries(&self) -> Vec<(String, Target)> {
        let entry = |(cmd, what): (Cmd, &str)| {
            let keys = match cmd {
                Cmd::StartRun => Some(":run".into()),
                cmd => self.keys_for(cmd),
            };
            let label = keys.map_or_else(|| what.into(), |keys| format!("{what} ({keys})"));
            (label, Target::Cmd(cmd))
        };
        // A run that waits for an approval is rejected, which ends it too.
        let waits = self.works_on_runs(Cmd::Approve);
        let stop = if waits {
            "Reject the deployment"
        } else {
            "Cancel this run"
        };
        let all = [
            (Cmd::Approve, "Approve the deployment"),
            (Cmd::Rerun, "Run again"),
            (Cmd::Stop, stop),
            (Cmd::StartRun, "Start a workflow"),
        ];
        let works = all.into_iter().filter(|(cmd, _)| self.works_on_runs(*cmd));
        works.map(entry).collect()
    }

    /// What can be done with the code of a pull request. The hints have room for little of
    /// it.
    pub(super) fn pr_entries(&self) -> Vec<(String, Target)> {
        let entry = |(cmd, keys): (Cmd, Option<&str>)| {
            if let Some(entry) = self.hint_entry(cmd) {
                return Some(entry);
            }
            let what = match self.wants_on_pr(cmd)? {
                Wanted::Review(id, Wish::Approve, _) if self.is_own_pr(&id) => {
                    "Comment on the code"
                }
                Wanted::Review(id, Wish::RequestChanges, _) if self.is_own_pr(&id) => return None,
                Wanted::Review(_, Wish::Approve, _) => "Approve the code",
                Wanted::Review(_, Wish::RequestChanges, _) => "Request changes",
                Wanted::Review(_, Wish::Note, seen) => match seen.and_then(|seen| seen.hint) {
                    Some(hint) if hint.is_for_text => "Put the hint into the review",
                    Some(_) => "Make the hint a note",
                    None => "Write a note on these lines",
                },
                // The hints have it already.
                Wanted::Review(_, Wish::SendToTeam, _) if self.offers_team() => return None,
                Wanted::Review(_, Wish::SendToTeam, _) => "Send to the team",
                Wanted::Merge(..) => "Merge",
                Wanted::Open(Some(_)) => "Open a pull request",
                _ => return None,
            };
            let keys = keys.map(Into::into).or_else(|| self.keys_for(cmd));
            let label = keys.map_or_else(|| what.into(), |keys| format!("{what} ({keys})"));
            Some((label, Target::Cmd(cmd)))
        };
        let all = [
            (Cmd::Comment, None),
            (Cmd::Approve, None),
            (Cmd::Stop, None),
            (Cmd::SendToTeam, None),
            (Cmd::Merge, Some(":merge")),
            (Cmd::OpenPr, Some(":pr")),
        ];
        all.into_iter().filter_map(entry).collect()
    }

    /// For a new shell.
    pub(super) fn ask_for_folder(&mut self) {
        let folders = self.panes.folders.iter();
        let entry = |folder: &PathBuf| {
            let label = clean(&folder.to_string_lossy());
            (label, Target::Folder(folder.clone()))
        };
        let home = (
            "Your home folder".into(),
            Target::Folder(self.panes.home.clone()),
        );
        let entries = folders.map(entry).chain([home]).collect();
        let menu = Menu::new("Open a shell in which folder?", entries, self.subject());
        self.front.dialogs.extend(menu.map(Dialog::Menu));
    }

    /// Runs what was chosen, unless it would be for something else by now.
    pub(super) fn on_chosen(&mut self, target: Target, subject: &Subject) -> Vec<Effect> {
        if !subject.is_same_for(&target, &self.subject()) {
            self.say_changed();
            return Vec::new();
        }
        self.act(target, true)
    }

    pub(super) fn say_changed(&mut self) {
        self.front.messages.inform(CHANGED);
    }
}
