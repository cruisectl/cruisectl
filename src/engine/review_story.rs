//! Where a story goes once its pull request is with the team.

use std::slice;
use std::time::Duration;

use tokio::task::spawn_blocking;

use super::Engine;
use super::details::LOGIN_CHANGED;
use super::settings_file::too_slow;
use super::text::{REPORT, service_of};
use crate::blocking::within;
use crate::domain::review_column::{ReviewFacts, ReviewMove, review_move};
use crate::domain::{ReviewTrip, Status, StoryKey, ToReview};
use crate::ports::{PortError, StoryWays, Stuck};

/// How long the settings may take.
const LIMIT: Duration = Duration::from_secs(3);
const NOT_SHOWN: &str =
    "The board doesn't show the story, so it stays where it is. Move it in Jira.";

/// The board can be that of a Project while GitHub has only the issue itself, or the other way
/// round. Then a move would change something that the user doesn't see.
const OTHER_BOARD: &str = "The columns of your board come from somewhere else by now, so the \
                           story stays where it is. Sync to see them.";

impl Engine {
    /// Reads all of it anew each time: somebody can have moved the story, and the user can
    /// have corrected the settings. The error is for the user.
    pub(super) async fn story_to_review(
        &self,
        key: StoryKey,
        repo: String,
    ) -> Result<ToReview, String> {
        let (jira, login, account) = self.jira_of_now();
        let asked = key.clone();
        let ask = async move { jira.story_ways(&asked).await };
        let ways = self.read_jira(login, ask).await;
        let ways = ways.map_err(|why| why.to_string())?;
        let setting = match self.review_column(repo).await {
            Ok(setting) => setting,
            // Without it, the story could go somewhere else than the user has said.
            Err(why) => {
                let why = format!("{why} Until then, the story stays where it is.");
                return Ok(ToReview::Stays { key, why });
            }
        };
        let state = self.lock();
        // The columns could be those of another board.
        if *self.logins().borrow() != login {
            return Err(LOGIN_CHANGED.into());
        }
        let mut shown = state.board.stories.iter();
        let Some(shown) = shown.find(|story| story.key == key) else {
            let service = service_of(slice::from_ref(&key));
            let why = service.says(NOT_SHOWN);
            return Ok(ToReview::Stays { key, why });
        };
        if shown.status.id.is_on_project() != ways.now.id.is_on_project() {
            let why = OTHER_BOARD.into();
            return Ok(ToReview::Stays { key, why });
        }
        if ways.stuck == Some(Stuck::NoStatuses) {
            return Ok(ToReview::OnlyOpenOrClosed(key));
        }
        let columns = &state.board.columns;
        let facts = ReviewFacts {
            setting: setting.as_deref(),
            columns,
            statuses: ways.statuses.as_deref(),
            now: &ways.now,
            ways: ways.ways.as_deref(),
        };
        Ok(match (review_move(&facts), &ways.stuck) {
            (ReviewMove::Go { .. }, Some(Stuck::NotAllowed(why))) => {
                let why = why.clone();
                ToReview::Stays { key, why }
            }
            (ReviewMove::Go { to, column }, _) => ToReview::Goes(Box::new(ReviewTrip {
                key,
                account,
                from: named(&ways),
                to,
                column,
            })),
            (ReviewMove::There, _) => ToReview::There {
                key,
                status: named(&ways).name,
            },
            (ReviewMove::Stay(why), _) => ToReview::Stays {
                key,
                why: why.to_string(),
            },
        })
    }

    /// This can wait for the disk, so nobody may hold the state meanwhile.
    async fn review_column(&self, repo: String) -> Result<Option<String>, PortError> {
        let github = self.ports().github.clone();
        in_time(move || github.review_column(&repo)).await
    }
}

/// Reads something of the settings, and gives up if the disk is too slow.
pub(super) async fn in_time<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, PortError> + Send + 'static,
) -> Result<T, PortError> {
    let read = spawn_blocking(move || within(LIMIT, read)).await;
    read.map_or_else(
        |_| Err(PortError::Other(REPORT.into())),
        |read| read.unwrap_or_else(|slow| Err(too_slow(slow))),
    )
}

/// The status of the story. If Jira gave it without a name, the list can know that.
fn named(ways: &StoryWays) -> Status {
    let known = ways.statuses.iter().flatten();
    let mut known = known.filter(|status| status.id == ways.now.id);
    let now = Some(&ways.now).filter(|now| !now.name.is_empty());
    now.or_else(|| known.next()).unwrap_or(&ways.now).clone()
}
