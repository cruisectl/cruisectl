//! What is different for a work that nobody has asked for: one that tidies up.

use serde::{Deserialize, Serialize};

use super::{Hold, Wish, Work};
use crate::domain::OwnTaskKind;

/// What only such a work has to remember.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tidying {
    /// The user has answered, ordered or changed something, so nothing ends without them any
    /// more. A pause alone says nothing about the work.
    pub has_say: bool,
    /// The user knows that it is more than tidying up, and wants it all the same.
    pub is_wanted: bool,
    pub less: TakeLess,
    /// A push had begun, and then the branch had a commit that we don't know. Ours can be below
    /// it.
    pub may_be_on_github: bool,
    /// The question that any other work would have asked. This one was dropped instead.
    pub dropped_for: Option<Hold>,
}

/// Whether the agent had to take something back since the change was too large. It is asked only
/// once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TakeLess {
    #[default]
    NotAsked,
    /// The next build does nothing else.
    Due,
    Done,
}

impl Tidying {
    /// What is safe if nobody knows better.
    pub(super) fn unknown() -> Self {
        Self {
            has_say: true,
            ..Self::default()
        }
    }

    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Work {
    pub fn is_tidy_up(&self) -> bool {
        self.story.own_task() == Some(OwnTaskKind::TidyUp)
    }

    /// Whether it is dropped where any other work would ask the user. Nobody has asked for it,
    /// so nobody should wake up to its questions. That ends once the user has a say in it, or
    /// once a part of it can be on GitHub, where others see it.
    pub fn asks_nobody(&self) -> bool {
        let may_be_there = self.is_pushing() || self.tidying.may_be_on_github;
        let is_only_here = self.pushed.is_none() && !may_be_there;
        self.is_tidy_up() && is_only_here && !self.tidying.has_say
    }

    /// Whether it is dropped instead of this. A yes to the push is a wish of the user and no
    /// trouble, and all of the work is paid for by then. So it waits for that.
    pub(super) fn is_dropped_for(&self, hold: &Hold) -> bool {
        self.asks_nobody() && matches!(hold, Hold::Weakened(_) | Hold::Needs(_))
    }

    /// Remembers that the user has a say in it from now on, if they say something about it. Then
    /// no agent only takes something back: it could be theirs, or their order would be left out.
    pub(super) fn with_say(self, wish: &Wish) -> Self {
        let is_only_pause = match wish {
            Wish::Pause => true,
            Wish::Go => self.hold == Some(Hold::Paused),
            _ => false,
        };
        if !self.is_tidy_up() || is_only_pause {
            return self;
        }
        let tidying = Tidying {
            has_say: true,
            ..self.tidying
        };
        Self { tidying, ..self }.without_less()
    }

    /// Remembers that somebody else's commit is on the branch, if ours can be there too.
    pub(super) fn with_foreign_commit(self) -> Self {
        if !self.is_tidy_up() || !self.is_pushing() {
            return self;
        }
        let tidying = Tidying {
            may_be_on_github: true,
            ..self.tidying
        };
        Self { tidying, ..self }
    }

    /// Whether an agent should take something back if the change is too large. Not if a part of
    /// it can be what the user wants or has made.
    pub(super) fn takes_less(&self) -> bool {
        self.asks_nobody() && self.tidying.less == TakeLess::NotAsked
    }

    /// Without the order to take something back, once it is carried out or the user has a say.
    pub(super) fn without_less(self) -> Self {
        let less = match self.tidying.less {
            TakeLess::Due => TakeLess::Done,
            less => less,
        };
        let tidying = Tidying {
            less,
            ..self.tidying
        };
        Self { tidying, ..self }
    }
}
