//! What the user wants to hear with a notification.

use std::path::PathBuf;

use crate::domain::Kind;

/// The three that can be told apart by ear. The later one is the more urgent one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tone {
    Finished,
    NeedsMe,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    Off,
    /// The one of cruisectl.
    Ours,
    File(PathBuf),
}

/// Nobody hears anything unless they ask for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sounds {
    pub needs_me: Sound,
    pub finished: Sound,
    pub failed: Sound,
}

/// A sound to make now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Play {
    pub tone: Tone,
    /// The file of the user. Without one, or if it can't be played, it's ours.
    pub own: Option<PathBuf>,
}

impl From<Kind> for Tone {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::NeedsMe | Kind::Review | Kind::Comment => Self::NeedsMe,
            Kind::Finished => Self::Finished,
            Kind::Failed | Kind::Pipeline => Self::Failed,
        }
    }
}

impl Sounds {
    pub fn ours() -> Self {
        Self {
            needs_me: Sound::Ours,
            finished: Sound::Ours,
            failed: Sound::Ours,
        }
    }

    /// Whether there is any. Then the ones that are off are meant to be silent.
    pub fn are_on(&self) -> bool {
        *self != Self::default()
    }

    pub fn of(&self, tone: Tone) -> &Sound {
        match tone {
            Tone::NeedsMe => &self.needs_me,
            Tone::Finished => &self.finished,
            Tone::Failed => &self.failed,
        }
    }

    /// One for all that is told at once: the most urgent one that the user wants.
    pub fn for_all(&self, kinds: &[Kind]) -> Option<Play> {
        let tones = kinds.iter().map(|kind| Tone::from(*kind));
        let wanted = tones.filter(|tone| *self.of(*tone) != Sound::Off);
        let tone = wanted.max()?;
        let own = match self.of(tone) {
            Sound::File(path) => Some(path.clone()),
            Sound::Ours | Sound::Off => None,
        };
        Some(Play { tone, own })
    }
}
