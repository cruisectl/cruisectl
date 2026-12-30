//! Which keys run which action.

use std::collections::BTreeMap;

use super::Cmd;
use super::actions::ACTIONS;
pub use super::actions::Action;
use super::key::{Key, display, parse_sequence};
use super::suggest::closest;

/// An action and the keys and sequences that run it.
#[derive(Debug, Clone)]
pub struct Binding {
    pub action: &'static Action,
    pub keys: Vec<Vec<Key>>,
    /// Whether they are from the user's settings.
    pub is_own: bool,
}

/// A mistake in the changed keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyProblem {
    /// The action whose keys to change, as it is written in the settings.
    pub action: String,
    pub message: String,
}

impl KeyProblem {
    fn new(action: &str, message: String) -> Self {
        Self {
            action: action.to_string(),
            message,
        }
    }
}

/// What a key press leads to.
#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    Run(Cmd),
    /// The start of a sequence: pass these keys with the next press.
    Wait(Vec<Key>),
    /// Nothing is bound; forget any waiting keys.
    Nothing,
}

/// The keys of all actions. No key or sequence starts another one, and an action can be
/// without any.
#[derive(Debug, Clone)]
pub struct KeyMap {
    bindings: Vec<Binding>,
}

impl Default for KeyMap {
    fn default() -> Self {
        Self {
            bindings: ACTIONS.iter().map(default_binding).collect(),
        }
    }
}

impl KeyMap {
    /// The default keys, with those of the named actions replaced. A key of the user is
    /// taken away from the action that has it by default, so that a new default key never
    /// keeps anybody out. Returns every problem found.
    pub fn with(overrides: &BTreeMap<String, Vec<String>>) -> Result<Self, Vec<KeyProblem>> {
        let mut problems = unknown_actions(overrides);
        let mut bindings = Vec::new();
        for action in ACTIONS {
            let Some(typed) = overrides.get(action.name) else {
                bindings.push(default_binding(action));
                continue;
            };
            let (binding, found) = custom_binding(action, typed);
            bindings.push(binding);
            problems.extend(found);
        }
        let (own, defaults): (Vec<_>, Vec<_>) = bindings
            .iter_mut()
            .partition(|binding| overrides.contains_key(binding.action.name));
        problems.extend(clashes(&own));
        for binding in defaults {
            problems.extend(give_way(binding, &own));
        }
        if problems.is_empty() {
            Ok(Self { bindings })
        } else {
            Err(problems)
        }
    }

    /// `pending` holds the keys of the last [`Press::Wait`], if any. `Ctrl+w Ctrl+v` is as
    /// good as `Ctrl+w v`, unless it has a meaning of its own.
    pub fn press(&self, pending: &[Key], key: Key) -> Press {
        let press = self.press_exactly(pending, key);
        let first = pending.first().filter(|_| press == Press::Nothing);
        let plain = first.and_then(|first| key.without_held_ctrl(*first));
        plain.map_or(press, |key| self.press_exactly(pending, key))
    }

    fn press_exactly(&self, pending: &[Key], key: Key) -> Press {
        let typed = [pending, &[key]].concat();
        let mut waiting = false;
        for binding in &self.bindings {
            for keys in &binding.keys {
                if *keys == typed {
                    return Press::Run(binding.action.cmd);
                }
                waiting |= keys.starts_with(&typed);
            }
        }
        if waiting {
            Press::Wait(typed)
        } else {
            Press::Nothing
        }
    }

    /// Every action with its current keys, for the hints and the help screen.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }
}

fn default_binding(action: &'static Action) -> Binding {
    let keys = action.defaults.iter();
    Binding {
        action,
        // A test compares these with the expected keys, so none gets lost here.
        keys: keys.filter_map(|text| parse_sequence(text).ok()).collect(),
        is_own: false,
    }
}

fn custom_binding(action: &'static Action, typed: &[String]) -> (Binding, Vec<KeyProblem>) {
    let mut keys = Vec::new();
    let mut problems = Vec::new();
    // Each problem names the action, so the line in the settings can be found.
    let name = action.name;
    let mut report = |message| problems.push(KeyProblem::new(name, message));
    for text in typed {
        match parse_sequence(text) {
            Ok(sequence) if sequence.iter().any(|key| key.is_reserved()) => {
                let shown = display(&sequence);
                report(format!("{name}: \"{shown}\" is reserved for terminals."));
            }
            Ok(sequence) if !keys.contains(&sequence) => keys.push(sequence),
            Ok(_) => {}
            Err(problem) => report(format!("{name}: {problem}")),
        }
    }
    if typed.is_empty() && needs_key(action) {
        report(format!("{name} needs a key."));
    }
    let binding = Binding {
        action,
        keys,
        is_own: true,
    };
    (binding, problems)
}

fn unknown_actions(overrides: &BTreeMap<String, Vec<String>>) -> Vec<KeyProblem> {
    let names = || ACTIONS.iter().map(|action| action.name);
    overrides
        .keys()
        .filter(|typed| !names().any(|name| name == *typed))
        .map(|typed| {
            let meant = closest(typed, names());
            let message = format!("\"{typed}\" isn't an action. Did you mean \"{meant}\"?");
            KeyProblem::new(typed, message)
        })
        .collect()
}

/// Takes the keys from a default binding that the user has for something else.
fn give_way(binding: &mut Binding, own: &[&mut Binding]) -> Option<KeyProblem> {
    let mut taken = None;
    binding.keys.retain(|keys| {
        let mut others = own.iter();
        let other = others.find(|other| other.keys.iter().any(|own| hides(own, keys)));
        if let Some(other) = other {
            taken = Some((other.action.name, display(keys)));
        }
        other.is_none()
    });
    let (other, key) = taken?;
    if !binding.keys.is_empty() || !needs_key(binding.action) {
        return None;
    }
    let name = binding.action.name;
    let text = format!(
        "\"{key}\" is the only key of {name}. Set another key for {other}, or one for {name}."
    );
    Some(KeyProblem::new(other, text))
}

/// Without these two there is no way out of a screen or of the program.
fn needs_key(action: &Action) -> bool {
    matches!(action.cmd, Cmd::Back | Cmd::CommandPrompt)
}

/// Whether one of them can't be typed because of the other.
fn hides(one: &[Key], other: &[Key]) -> bool {
    one.starts_with(other) || other.starts_with(one)
}

/// Keys that the user has twice, and those that would hide a longer sequence of theirs.
fn clashes(own: &[&mut Binding]) -> Vec<KeyProblem> {
    let used: Vec<_> = own
        .iter()
        .flat_map(|binding| {
            let name = binding.action.name;
            binding.keys.iter().map(move |keys| (name, keys))
        })
        .collect();
    let mut problems = Vec::new();
    let mut starts: BTreeMap<(&str, String), usize> = BTreeMap::new();
    for (index, first) in used.iter().enumerate() {
        for second in &used[index + 1..] {
            let Some(text) = clash(*first, *second) else {
                continue;
            };
            let short = if first.1.len() < second.1.len() {
                first
            } else {
                second
            };
            if first.1.len() != second.1.len() {
                let count = starts.entry((short.0, display(short.1))).or_default();
                *count += 1;
                if *count > MOST_ALIKE {
                    continue;
                }
            }
            problems.push(KeyProblem::new(second.0, text));
        }
    }
    let many = starts.into_iter().filter(|(_, count)| *count > MOST_ALIKE);
    problems.extend(many.map(|((name, start), count)| {
        let more = count - MOST_ALIKE;
        let text = format!("\"{start}\" ({name}) is also the start of {more} other keys.");
        KeyProblem::new(name, text)
    }));
    problems
}

/// So often one key may be named as the start of others.
const MOST_ALIKE: usize = 3;

fn clash(first: (&str, &Vec<Key>), second: (&str, &Vec<Key>)) -> Option<String> {
    if !hides(first.1, second.1) {
        return None;
    }
    let (short, long) = if first.1.len() <= second.1.len() {
        (first, second)
    } else {
        (second, first)
    };
    let (start, whole) = (display(short.1), display(long.1));
    let (one, other) = (short.0, long.0);
    Some(if short.1 == long.1 {
        format!("\"{start}\" is used for both {one} and {other}.")
    } else {
        format!("\"{start}\" ({one}) is also the start of \"{whole}\" ({other}).")
    })
}

#[cfg(test)]
mod tests;
