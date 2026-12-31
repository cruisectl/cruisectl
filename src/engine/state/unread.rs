//! What the board may lack, for those who have to know whether a story exists.

use super::{LastSync, State};
use crate::domain::listed;
use crate::ports::Part;

impl State {
    /// What the board lacks, or has only from an older answer, such as `the backlog
    /// couldn't be read`. Another cruisectl or a person may have changed it since.
    pub fn unread_lists(&self) -> Option<String> {
        self.unread_among(|_| true)
    }

    /// The same for one list only.
    pub fn unread_list(&self, sprint: Option<u64>) -> Option<String> {
        self.unread_among(|part| *part == Part::Stories(sprint))
    }

    fn unread_among(&self, is_wanted: impl Fn(&Part) -> bool) -> Option<String> {
        let is_new = self.last_sync == LastSync::Worked;
        let Some((_, missing)) = self.fetched.as_ref().filter(|_| is_new) else {
            return Some("the board couldn't be read".into());
        };
        let failed = self.lists_in(missing.iter().filter(|part| is_wanted(part)));
        let cut = self.lists_in(self.cut.iter().filter(|part| is_wanted(part)));
        if !failed.is_empty() {
            return Some(format!("{} couldn't be read", listed(&failed)));
        }
        let is = if cut.len() == 1 { "is" } else { "are" };
        (!cut.is_empty()).then(|| format!("{} {is} too long to be read in full", listed(&cut)))
    }

    /// Those that stories come from.
    fn lists_in<'a>(&self, parts: impl Iterator<Item = &'a Part>) -> Vec<String> {
        let names = parts.filter_map(|part| match part {
            Part::Stories(list) => Some(self.board.list_name(*list)),
            Part::Sprints => Some("the list of sprints".into()),
            Part::Columns => None,
        });
        names.collect()
    }
}
