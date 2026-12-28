//! What the user wants to hear of.

use super::Quiet;
use crate::domain::Kind;

/// One yes or no for each [`Kind`], and when they are all off.
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are answers that don't depend on each other"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notifications {
    pub needs_me: bool,
    pub finished: bool,
    pub failed: bool,
    pub reviews: bool,
    pub comments: bool,
    pub pipelines: bool,
    pub quiet: Option<Quiet>,
}

impl Default for Notifications {
    fn default() -> Self {
        Self::all(true)
    }
}

impl Notifications {
    pub fn all(is_wanted: bool) -> Self {
        Self {
            needs_me: is_wanted,
            finished: is_wanted,
            failed: is_wanted,
            reviews: is_wanted,
            comments: is_wanted,
            pipelines: is_wanted,
            quiet: None,
        }
    }

    pub fn wants(&self, kind: Kind) -> bool {
        match kind {
            Kind::NeedsMe => self.needs_me,
            Kind::Finished => self.finished,
            Kind::Failed => self.failed,
            Kind::Review => self.reviews,
            Kind::Comment => self.comments,
            Kind::Pipeline => self.pipelines,
        }
    }
}
