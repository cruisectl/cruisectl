//! Why the writer has rejected comments, for those who read the pull request.

use std::time::Duration;

use tokio::time::timeout;

use super::Works;
use crate::domain::PrId;

/// Somebody waits for the comments, and can do without this.
const LONGEST: Duration = Duration::from_secs(5);

impl Works {
    /// What others may read of these reasons in this pull request, or `None` for each that has
    /// to stay here.
    pub async fn for_others(&self, pr: &PrId, reasons: &[String]) -> Vec<Option<String>> {
        let none = vec![None; reasons.len()];
        let states = self.states().into_iter().map(|state| state.saved);
        let mut works = states.filter(|saved| saved.work.pr.as_ref() == Some(pr));
        // Two can have read different stories, and one doesn't know what the other has to hide.
        let (Some(saved), None) = (works.next(), works.next()) else {
            return none;
        };
        let texts = self.hub.outside.script.for_others(&saved, reasons);
        timeout(LONGEST, texts).await.unwrap_or(none)
    }
}
