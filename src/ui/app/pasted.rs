//! Texts on their way to a program. The engine asks about one if the program has
//! changed what it wants meanwhile, and then the user has to see the right one.

use std::collections::VecDeque;

use uuid::Uuid;

/// An answer that comes later than after so many more texts is rare enough to
/// let the user paste again.
const MOST: usize = 8;

pub(super) const STILL_LISTED: &str = "C lists your notes as given.";

/// A text that the user is asked about.
#[derive(Debug, Clone)]
pub(super) struct Texts {
    pub text: String,
    /// Who gets it. Nobody has an ID yet if the shell is still starting.
    pub sessions: Vec<Uuid>,
    /// If it was on its way already.
    pub number: Option<u64>,
    /// Notes on lines, which count as given since they were on their way.
    pub are_notes: bool,
}

impl Texts {
    pub fn new(text: &str, sessions: Vec<Uuid>) -> Self {
        Self {
            text: text.into(),
            sessions,
            number: None,
            are_notes: false,
        }
    }

    /// `why` it isn't there, and where the notes are, which have left the review by then.
    pub fn not_there(&self, why: &str) -> String {
        if self.are_notes {
            format!("{why} {STILL_LISTED}")
        } else {
            why.into()
        }
    }
}

#[derive(Debug)]
struct Sent {
    number: u64,
    text: String,
    /// Who got it and has not asked about it. Empty if the shell had no ID yet.
    sessions: Vec<Uuid>,
    are_notes: bool,
}

#[derive(Debug, Default)]
pub(super) struct Pasted {
    texts: VecDeque<Sent>,
    last: u64,
}

impl Pasted {
    /// Returns the number of the text.
    pub fn add(&mut self, text: &str, sessions: Vec<Uuid>) -> u64 {
        self.last += 1;
        self.texts.push_back(Sent {
            number: self.last,
            text: text.into(),
            sessions,
            are_notes: false,
        });
        if self.texts.len() > MOST {
            self.texts.pop_front();
        }
        self.last
    }

    /// The same for notes on lines.
    pub fn add_notes(&mut self, text: &str, session: Uuid) -> u64 {
        let number = self.add(text, vec![session]);
        if let Some(sent) = self.texts.back_mut() {
            sent.are_notes = true;
        }
        number
    }

    /// Several programs can ask about the same text, but each only once.
    pub fn take(&mut self, number: u64, session: Uuid) -> Option<Texts> {
        let place = self.texts.iter().position(|x| x.number == number)?;
        let sent = &mut self.texts[place];
        if !sent.sessions.is_empty() {
            let asks = sent.sessions.iter().position(|id| *id == session)?;
            sent.sessions.remove(asks);
        }
        let texts = Texts {
            text: sent.text.clone(),
            sessions: Vec::new(),
            number: Some(number),
            are_notes: sent.are_notes,
        };
        if sent.sessions.is_empty() {
            self.texts.remove(place);
        }
        Some(texts)
    }

    /// Whether this program refuses something that can be notes. It doesn't say which text it
    /// means, so this is said once for all of them.
    pub fn take_notes(&mut self, session: Uuid) -> bool {
        let is_it = |sent: &Sent| sent.are_notes && sent.sessions == [session];
        let count = self.texts.len();
        self.texts.retain(|sent| !is_it(sent));
        self.texts.len() < count
    }

    pub fn forget(&mut self) {
        self.texts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that refuses something doesn't say which text it means.
    #[test]
    fn only_notes_for_this_program_are_said_to_be_on_the_list() {
        let [one, other] = [1, 2].map(Uuid::from_u128);
        let mut pasted = Pasted::default();
        pasted.add("a text", vec![one]);
        pasted.add_notes("notes", other);
        assert!(!pasted.take_notes(one));
        assert!(pasted.take_notes(other));
        assert!(!pasted.take_notes(other));
        // The other text is still known.
        assert!(pasted.take(1, one).is_some_and(|texts| !texts.are_notes));
    }
}
