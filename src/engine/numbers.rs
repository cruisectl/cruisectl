//! How well agents get on with stories by themselves, from the records of their works.

use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::Engine;
use super::text::SILENT_DISK;
use crate::domain::numbers::{Filter, NumbersPage};
use crate::ports::LOOK_LIMIT;
use crate::store::Store;

const NOT_COUNTED: &str = "The numbers could not be put together.";

impl Engine {
    /// The error is for the user.
    pub(super) async fn numbers_page(&self, filter: Filter) -> Result<NumbersPage, String> {
        let read = async {
            let read = |store: &mut Store| store.work_records();
            let records = self.book().call(read).await;
            let records = records.map_err(|why| why.to_string())?;
            let page = move || NumbersPage::new(&records.items, &filter, records.problems);
            let page = spawn_blocking(page).await;
            page.map_err(|_| NOT_COUNTED.to_owned())
        };
        let read = timeout(LOOK_LIMIT, read).await;
        read.unwrap_or_else(|_| Err(SILENT_DISK.into()))
    }
}
