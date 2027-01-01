//! Where a story goes in its list.

use super::PortError;
use crate::domain::{Spot, StoryKey};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Before(StoryKey),
    After(StoryKey),
}

impl Place {
    /// The place in this list, if its neighbor is still there. The end is behind the story
    /// that is last now, whichever was last before. `None` if there is no other.
    pub fn now(&self, list: &[StoryKey], key: &StoryKey) -> Result<Option<Self>, PortError> {
        let (Self::Before(other) | Self::After(other)) = self;
        if other == key {
            return Ok(None);
        }
        if list.contains(other) {
            return Ok(Some(self.clone()));
        }
        if let Self::Before(_) = self {
            let text = format!("{other} is in another list. Look at the board again.");
            return Err(PortError::Refused(text));
        }
        let last = list.iter().rfind(|story| *story != key);
        Ok(last.cloned().map(Self::After))
    }

    /// Whether the story of this spot is right beside the other one already.
    pub fn is_at(&self, spot: &Spot) -> bool {
        match self {
            Self::Before(other) => spot.next.as_ref() == Some(other),
            Self::After(other) => spot.previous.as_ref() == Some(other),
        }
    }
}
