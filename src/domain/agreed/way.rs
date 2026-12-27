//! The ways to check a criterion.

use serde::{Deserialize, Serialize};

use crate::domain::proof::Target;
use crate::domain::review::{LONGEST_WORDS, Said};

/// How to see that a criterion is met. The words come from an agent or the user. The path is
/// only there to be read, so never open it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    Test {
        /// What it shows.
        shows: Said,
        /// The file that it will be in. Only the user can leave it open.
        path: Option<Said>,
    },
    /// A run of a pipeline.
    Run { name: Said },
    /// Something to look at in the app. Only the user can say that it is as it should be.
    Look { at: Said },
}

/// Why this says nothing about how to check something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoWay {
    #[error("Say how to check it.")]
    NoWords,
    #[error("A check has at most 2,000 characters. Make it shorter.")]
    TooLong,
}

impl Way {
    pub fn test(shows: &str, path: Option<&str>) -> Result<Self, NoWay> {
        Ok(Self::Test {
            shows: words(shows)?,
            path: match path.map(words) {
                None | Some(Err(NoWay::NoWords)) => None,
                Some(path) => Some(path?),
            },
        })
    }

    pub fn run(name: &str) -> Result<Self, NoWay> {
        Ok(Self::Run { name: words(name)? })
    }

    pub fn look(at: &str) -> Result<Self, NoWay> {
        Ok(Self::Look { at: words(at)? })
    }

    /// Whether this kind of proof was agreed on. It says nothing about whether it is the same
    /// test or run, or whether it holds.
    pub fn is_shown_by(&self, proof: &Target) -> bool {
        match self {
            Self::Test { .. } => matches!(proof, Target::Test { .. }),
            Self::Run { .. } => matches!(proof, Target::Check { .. }),
            Self::Look { .. } => false,
        }
    }
}

/// A long text is refused, since nobody could tell what a cut one leaves out.
fn words(text: &str) -> Result<Said, NoWay> {
    let words = Said::of(text).ok_or(NoWay::NoWords)?;
    let is_cut = words.as_str().chars().count() > LONGEST_WORDS;
    if is_cut {
        Err(NoWay::TooLong)
    } else {
        Ok(words)
    }
}
