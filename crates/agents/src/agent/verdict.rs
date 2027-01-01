//! What became of the login of a step, and what the user has to know of it.

/// What became of the login that a step has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// It is one that the step got.
    Ours,
    /// It is gone or empty, or nobody can read it now.
    Broken,
    /// The agent has put another one in its place. No program does that with a login that it
    /// can't renew, so it can be the one of somebody who wants to get all that the agent sends.
    /// That also holds for one that we can't read, because the program may be able to.
    Changed,
}

impl Verdict {
    /// What the user should know after a step.
    pub fn text(self) -> Option<&'static str> {
        match self {
            Self::Ours => None,
            Self::Broken => Some(
                "The agent left a login that can't be read. It was only a copy, so you don't \
                 have to log in again.",
            ),
            Self::Changed => Some(
                "The agent changed its login, which no agent has a reason for. Look closely at \
                 what it did. The login was only a copy and is thrown away, so you don't have to \
                 log in again.",
            ),
        }
    }

    /// Why the step had to end because of it, if it had to.
    pub fn failure(self) -> Option<&'static str> {
        (self == Self::Changed).then_some("The agent changed its login, so it was stopped")
    }

    /// Why the program can have had no login, if that isn't because of the user's.
    pub fn no_login(self) -> Option<&'static str> {
        (self == Self::Broken).then_some("The agent left a login that can't be read")
    }
}
