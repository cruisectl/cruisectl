//! How many tokens went through a model.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::agent) struct UsedTokens {
    /// Also those from a cache.
    pub all: u64,
    /// `None` if nobody has told, so that nobody takes them for new ones.
    pub cached: Option<u64>,
}

impl UsedTokens {
    /// Before anything went through a model.
    pub const NOTHING: Self = Self {
        all: 0,
        cached: Some(0),
    };

    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        let cached = self.cached.zip(other.cached);
        Self {
            all: self.all.saturating_add(other.all),
            cached: cached.map(|(one, other)| one.saturating_add(other)),
        }
    }

    /// What came after `before`. `None` if there is less now, since then one of both is wrong.
    pub fn since(self, before: Self) -> Option<Self> {
        let cached = self.cached.zip(before.cached);
        Some(Self {
            all: self.all.checked_sub(before.all)?,
            cached: cached.and_then(|(now, before)| now.checked_sub(before)),
        })
    }
}

/// `None` if both are.
pub(in crate::agent) fn sum(
    one: Option<UsedTokens>,
    other: Option<UsedTokens>,
) -> Option<UsedTokens> {
    one.into_iter().chain(other).reduce(UsedTokens::plus)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(all: u64, cached: Option<u64>) -> UsedTokens {
        UsedTokens { all, cached }
    }

    #[test]
    fn a_part_that_nobody_knows_leaves_the_cache_open() {
        let known = used(10, Some(8));
        assert_eq!(known.plus(known), used(20, Some(16)));
        assert_eq!(known.plus(used(5, None)), used(15, None));
        assert_eq!(sum(None, Some(known)), Some(known));
        assert_eq!(sum(None, None), None);
        assert_eq!(used(30, Some(9)).since(known), Some(used(20, Some(1))));
        assert_eq!(used(30, Some(7)).since(known), Some(used(20, None)));
        assert_eq!(used(30, Some(9)).since(used(5, None)), Some(used(25, None)));
        assert_eq!(used(9, Some(8)).since(known), None);
    }
}
