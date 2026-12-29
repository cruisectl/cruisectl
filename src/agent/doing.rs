//! What an agent does right now, by the tools that it has begun.

use crate::domain::work::{Act, Deed};

/// Nobody uses more at once, and an agent could write lines like those of its program.
const MOST_OPEN: usize = 100;

#[derive(Default)]
pub(super) struct Doing {
    has_begun: bool,
    /// The tools that still run, by their ID, the newest last.
    open: Vec<(String, Deed)>,
}

impl Doing {
    /// The program has told something.
    pub fn goes_on(&mut self) {
        self.has_begun = true;
    }

    pub fn begin(&mut self, id: &str, tool: &str) {
        self.end(id);
        if self.open.len() < MOST_OPEN {
            self.open.push((id.into(), Deed::of_tool(tool)));
        }
    }

    pub fn end(&mut self, id: &str) {
        self.open.retain(|(open, _)| open != id);
    }

    /// The model goes on, so none of them runs any more.
    pub fn end_all(&mut self) {
        self.open.clear();
    }

    /// Nobody could read what the program told, so it may do anything now, until it tells the
    /// next thing.
    pub fn lose(&mut self) {
        *self = Self::default();
    }

    pub fn act(&self) -> Option<Act> {
        let newest = self.open.last().map(|(_, deed)| Act::Does(*deed));
        newest.or(self.has_begun.then_some(Act::Thinks))
    }
}
