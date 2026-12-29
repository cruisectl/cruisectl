//! The list of what agents noticed outside of their stories.

use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::Engine;
use crate::domain::noticed::{NoticedPage, NoticedPutAway};
use crate::ports::LOOK_LIMIT;
use crate::store::Store;

pub(super) const NO_ANSWER: &str = "The disk of this computer didn't answer in time.";
const NOT_SORTED: &str = "What agents noticed could not be put together.";

impl Engine {
    /// All that the user has not put away. The error is for the user.
    pub(super) async fn noticed_page(&self) -> Result<NoticedPage, String> {
        let read = async {
            // Both at once, or a step that ends just now could be in only one of them.
            let both = |store: &mut Store| Ok((store.noticed()?, store.noticed_gaps()?));
            let both = self.book().call(both).await;
            let (noticed, gaps) = both.map_err(|why| why.to_string())?;
            let problems = [noticed.problems, gaps.problems].concat();
            let page = move || NoticedPage::new(noticed.items, &gaps.items, problems);
            let page = spawn_blocking(page).await;
            page.map_err(|_| NOT_SORTED.to_owned())
        };
        let read = timeout(LOOK_LIMIT, read).await;
        read.unwrap_or_else(|_| Err(NO_ANSWER.into()))
    }

    /// Counts once this returns. The error is for the user.
    pub(super) async fn put_noticed_away(&self, away: NoticedPutAway) -> Result<(), String> {
        let put = move |store: &mut Store| store.put_noticed_away(&away);
        let put = self.book().call(put).await;
        put.map_err(|why| why.to_string())
    }
}
