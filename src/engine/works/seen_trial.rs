//! What somebody sees of the last trial of the app: on the page of the work, and in the pull
//! request.

use super::Works;
use crate::domain::work::WorkId;

impl Works {
    /// Where a picture of a trial is on this computer. An error is for the user.
    pub async fn picture(&self, work: WorkId, name: &str) -> Result<String, String> {
        let _ = self.hub.outside.pictures.path_of(work, name).await;
        Err(String::new())
    }
}
