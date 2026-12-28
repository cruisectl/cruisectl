//! What the files of a folder really have in them.

use std::collections::BTreeSet;

use crate::domain::work::*;

/// Something that somebody wanted or made and that files can have in them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Order(OrderId),
    /// What the user changed, one number for each time.
    Change(usize),
}

pub fn mark(open: &Open) -> Option<Mark> {
    open.order().map(Mark::Order)
}

/// All files that there ever were, and what is in them.
#[derive(Default)]
pub struct Contents {
    known: Vec<(Tree, BTreeSet<Mark>)>,
}

impl Contents {
    pub fn of(&self, tree: &Tree) -> BTreeSet<Mark> {
        let found = self.known.iter().find(|(known, _)| known == tree);
        found.map(|(_, marks)| marks.clone()).unwrap_or_default()
    }

    pub fn has(&self, tree: &Tree, mark: &Mark) -> bool {
        self.of(tree).contains(mark)
    }

    pub fn add(&mut self, tree: &Tree, marks: BTreeSet<Mark>) {
        if !self.known.iter().any(|(known, _)| known == tree) {
            self.known.push((tree.clone(), marks));
        }
    }

    /// The work may still know files of an earlier world, so no new ones get their names.
    pub fn with_names_of(mut self, earlier: &Self) -> Self {
        for (tree, _) in &earlier.known {
            self.add(tree, BTreeSet::new());
        }
        self
    }

    /// Files that were never there before, with something more in them.
    pub fn change(&mut self, from: &Tree, more: impl IntoIterator<Item = Mark>) -> Tree {
        let tree = Tree(format!("files {}", self.known.len()));
        let marks = self.of(from).into_iter().chain(more).collect();
        self.add(&tree, marks);
        tree
    }
}
