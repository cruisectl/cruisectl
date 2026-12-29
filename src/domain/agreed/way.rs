//! The ways to check a criterion.

use serde::{Deserialize, Serialize};

use crate::domain::proof::{Fit, SeenWay, Target};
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

    /// The same check out of its texts, each as `hide` leaves it. A message from a window can
    /// have texts that nobody has cleaned or measured.
    pub fn anew(&self, hide: impl Fn(&str) -> String) -> Result<Self, NoWay> {
        // What hides a login has to see it as it will be read.
        let text = |said: &Said| words(said.as_str()).map(|said| hide(said.as_str()));
        match self {
            Self::Test { shows, path } => {
                let path = match path.as_ref().map(text) {
                    None | Some(Err(NoWay::NoWords)) => None,
                    Some(path) => Some(path?),
                };
                Self::test(&text(shows)?, path.as_deref())
            }
            Self::Run { name } => Self::run(&text(name)?),
            Self::Look { at } => Self::look(&text(at)?),
        }
    }

    /// Whether it is the same check, maybe in another spelling.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Test { shows, path },
                Self::Test {
                    shows: others,
                    path: at,
                },
            ) => {
                spelled(shows) == spelled(others)
                    && from_root(path.as_ref()) == from_root(at.as_ref())
            }
            (Self::Run { name: one }, Self::Run { name: other })
            | (Self::Look { at: one }, Self::Look { at: other }) => spelled(one) == spelled(other),
            _ => false,
        }
    }

    /// How this proof compares with the check.
    pub(super) fn fit(&self, proof: &Target) -> Fit {
        match (self, proof) {
            _ if !self.is_shown_by(proof) => Fit::OtherKind,
            (
                Self::Test {
                    path: Some(planned),
                    ..
                },
                Target::Test { path, .. },
            ) if from_root(Some(planned)) != from_root(Said::of(path).as_ref()) => Fit::OtherFile,
            (Self::Run { name: planned }, Target::Check { name })
                if Said::of(name).is_none_or(|name| spelled(&name) != spelled(planned)) =>
            {
                Fit::OtherRun
            }
            _ => Fit::Fits,
        }
    }

    pub(super) fn seen(&self) -> SeenWay {
        let text = |said: &Said| said.as_str().to_owned();
        match self {
            Self::Test { shows, path } => SeenWay::Test {
                shows: text(shows),
                path: path.as_ref().map(text),
            },
            Self::Run { name } => SeenWay::Run { name: text(name) },
            Self::Look { at } => SeenWay::Look { at: text(at) },
        }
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

/// The words without capital letters and without the signs around them that only belong to the
/// sentence. All others stay, since `< 5` isn't `> 5`.
fn spelled(text: &Said) -> Vec<String> {
    let around = |c: char| "\"'`´“”„‘’«»()*_".contains(c);
    let after = |c: char| around(c) || ".,;:!?…-–—".contains(c);
    let words = text.as_str().split_whitespace();
    let words = words.map(|word| word.trim_start_matches(around).trim_end_matches(after));
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

fn from_root(path: Option<&Said>) -> Option<&str> {
    let path = path?.as_str();
    Some(path.strip_prefix("./").unwrap_or(path))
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
