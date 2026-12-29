//! The places of the fixes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use super::GitFolders;
use super::failure::question;
use super::since_main::RemoteWaits;
use crate::domain::Sha;
use crate::domain::work::{WorkId, WorkPlace};
use crate::engine::fixes::FixFolders;
use crate::engine::works::{Failure, Folders, Start};

/// In the data folder. In it, each fix has a folder that is named after its ID.
const FIXES: &str = "fixes";
/// What a program in one finds in place of the name of a story.
const NAME: &str = "cruisectl-fix";

impl GitFolders {
    fn at_fix(&self, id: &WorkId) -> Self {
        Self {
            linked: self.linked.apart(self.place_of(id), NAME),
            runner: Arc::clone(&self.runner),
            temps: self.temps.clone(),
            home: self.home.clone(),
            waits: RemoteWaits::default(),
            lost: Mutex::default(),
        }
    }

    fn fixes(&self) -> PathBuf {
        self.linked.data_dir().join(FIXES)
    }

    fn place_of(&self, WorkId(id): &WorkId) -> PathBuf {
        self.fixes().join(id.to_string())
    }
}

#[async_trait]
impl FixFolders for GitFolders {
    fn of_fix(&self, id: &WorkId) -> Arc<dyn Folders> {
        Arc::new(self.at_fix(id))
    }

    async fn begin_fix(&self, _: &WorkPlace, _: &Sha) -> Result<Start, Failure> {
        Err(question("todo"))
    }

    async fn drop_fix(&self, _: &WorkId) -> Result<(), Failure> {
        Err(question("todo"))
    }

    async fn keep_fixes(&self, _: &[WorkId]) {}
}
