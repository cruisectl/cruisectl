//! What the user calls each session. If two have the same name, both get a number
//! that they keep for as long as they are there.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use super::panes::Panes;
use crate::domain::{Session, SessionState, Shell, Snapshot};
use crate::ui::text::{fit, plain};

/// The columns for a name with a number in a title.
const OWN_NAME: usize = 20;
/// It has no name before it is in a snapshot.
pub(super) const NEW_SHELL: &str = "the new shell";

#[derive(Debug)]
struct Named {
    name: String,
    state: SessionState,
    /// Only if the name alone isn't enough.
    number: Option<usize>,
}

impl Named {
    /// With the number. No two sessions have the same.
    fn whole(&self) -> String {
        match self.number {
            Some(number) => numbered(&self.name, number),
            None => self.name.clone(),
        }
    }
}

fn numbered(name: &str, number: usize) -> String {
    format!("{name} {number}")
}

#[derive(Debug, Default)]
pub(super) struct Names {
    named: BTreeMap<Uuid, Named>,
    /// The numbers of the last time, for sessions that haven't been seen yet.
    kept: BTreeMap<Uuid, usize>,
}

fn of_agent(agent: &Session, snapshot: &Snapshot) -> String {
    plain(&format!("{} on {}", agent.agent, snapshot.story_of(agent)))
}

fn of_shell(shell: &Shell) -> String {
    plain(&shell.name())
}

impl Names {
    /// The numbers from the last time.
    pub fn with(kept: BTreeMap<Uuid, usize>) -> Self {
        Self {
            named: BTreeMap::new(),
            kept,
        }
    }

    /// The number, if the name alone isn't enough.
    pub fn number(&self, session: Uuid) -> Option<usize> {
        self.named.get(&session)?.number
    }

    /// The whole name of a session in the last snapshot, and its state there.
    pub fn named(&self, session: Uuid) -> Option<(String, &SessionState)> {
        let named = self.named.get(&session)?;
        Some((named.whole(), &named.state))
    }

    /// All the numbers that can be seen.
    pub fn numbers(&self) -> BTreeMap<Uuid, usize> {
        let all = self.named.keys();
        all.filter_map(|id| Some((*id, self.number(*id)?)))
            .collect()
    }

    /// With each snapshot, the oldest sessions first.
    pub fn follow(&mut self, snapshot: &Snapshot) {
        let agents = snapshot.sessions.iter();
        let agents = agents.map(|x| (x.id, of_agent(x, snapshot), &x.state));
        let shells = snapshot.shells.iter();
        let shells = shells.map(|x| (x.id, of_shell(x), &x.state));
        let all: Vec<_> = agents.chain(shells).collect();

        let mut known = std::mem::take(&mut self.named);
        for (id, name, state) in &all {
            let same = known.remove(id).filter(|named| named.name == *name);
            let named = Named {
                name: name.clone(),
                state: (*state).clone(),
                number: same.and_then(|named| named.number),
            };
            self.named.insert(*id, named);
        }
        let mut taken = self.taken();
        self.take_kept(&all, &mut taken);
        self.number_new(&all, &mut taken);
    }

    /// The whole names of those with a number.
    fn taken(&self) -> BTreeSet<String> {
        let all = self.named.values();
        let numbered = all.filter(|named| named.number.is_some());
        numbered.map(Named::whole).collect()
    }

    /// Those with a number of the last time come first, so that nobody else takes
    /// it.
    fn take_kept(&mut self, all: &[(Uuid, String, &SessionState)], taken: &mut BTreeSet<String>) {
        let kept = std::mem::take(&mut self.kept);
        for (id, name, _) in all {
            let number = kept.get(id).copied().filter(|number| *number > 0);
            let free = number.filter(|number| taken.insert(numbered(name, *number)));
            if let Some(named) = self.named.get_mut(id).filter(|_| free.is_some()) {
                named.number = free;
            }
        }
    }

    /// Gives a number to those that could be mixed up with another one. It must
    /// not make the name of a third one, such as of a folder called "api 1".
    fn number_new(&mut self, all: &[(Uuid, String, &SessionState)], taken: &mut BTreeSet<String>) {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for (_, name, _) in all {
            *counts.entry(name).or_default() += 1;
        }
        let most = 2 * all.len() + 1;
        for (id, name, _) in all {
            let is_clear = counts[name.as_str()] == 1 && !taken.contains(name);
            let Some(named) = self.named.get_mut(id) else {
                continue;
            };
            if is_clear || named.number.is_some() {
                continue;
            }
            let is_free = |number: &usize| {
                let whole = numbered(name, *number);
                !counts.contains_key(whole.as_str()) && !taken.contains(&whole)
            };
            named.number = (1..=most).find(is_free);
            taken.insert(named.whole());
        }
    }
}

impl Panes {
    /// What the user calls it, and its state.
    pub fn session_name(&self, id: Uuid) -> Option<(String, &SessionState)> {
        self.names.named(id)
    }

    /// For a title, where a number at the end of a long name would be cut off.
    pub fn short_name(&self, id: Uuid) -> String {
        let own = self.own_name(id);
        match self.names.number(id) {
            Some(number) => format!("{} {number}", fit(&own, OWN_NAME)),
            None => own,
        }
    }

    /// The name without its number.
    pub fn own_name(&self, id: Uuid) -> String {
        let name = self.name_of(id);
        let number = self.names.number(id).map(|number| format!(" {number}"));
        let own = number.and_then(|number| name.strip_suffix(&number).map(String::from));
        own.unwrap_or(name)
    }

    /// The same, also for a new shell that the snapshot doesn't have yet.
    pub fn current_name(&self, id: Uuid) -> Option<String> {
        let named = self.session_name(id).map(|(name, _)| name);
        named.or_else(|| self.is_new(id).then(|| NEW_SHELL.into()))
    }

    /// The same, for any session.
    pub fn name_of(&self, id: Uuid) -> String {
        let named = self.current_name(id);
        named.unwrap_or_else(|| "a session".into())
    }
}

#[cfg(test)]
mod tests;
