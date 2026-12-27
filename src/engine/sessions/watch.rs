//! Follows what a program does, and looks for signs of life when it is silent.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use jiff::{SignedDuration, Timestamp};
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::Instant;

use super::news::{Found, fingerprint, look_for_news};
use super::status::{Patience, Status};
use crate::agent::live::heard;
use crate::domain::SessionState;
use crate::terminal::{Report, Screen};

pub struct Watch {
    status: Status,
    patience: Patience,
    /// Where an agent works. A shell has none, since it never stalls.
    folder: Option<PathBuf>,
    /// The last text, as a number.
    text: u64,
    /// Whether the program has written since the last look at the text.
    is_unread: bool,
    /// The last check, by the clock and by the time that the computer was awake.
    checked: (Timestamp, Instant),
    next_look: Instant,
    next_search: Instant,
    /// Looks for files that are newer than this.
    search: Option<(Timestamp, JoinHandle<Found>)>,
}

impl Watch {
    pub fn new(patience: Patience, folder: Option<PathBuf>) -> Self {
        let now = Instant::now();
        Self {
            status: Status::new(patience, Timestamp::now()),
            patience,
            folder,
            text: 0,
            is_unread: false,
            checked: (Timestamp::now(), now),
            next_look: now,
            next_search: now,
            search: None,
        }
    }

    pub fn state(&self) -> SessionState {
        self.status.state(Timestamp::now())
    }

    pub fn unwatched_since(&self) -> Option<Timestamp> {
        self.status.unwatched_since()
    }

    /// The clock goes on while the computer sleeps, and no program does.
    fn notice_sleep(&mut self) {
        let now = (Timestamp::now(), Instant::now());
        let (time, awake) = self.checked;
        let passed = now.0.duration_since(time);
        let awake = now.1.duration_since(awake);
        self.checked = now;
        let back = SignedDuration::try_from(awake).unwrap_or_default() - passed;
        self.status
            .clock_went_back(Duration::try_from(back).unwrap_or_default());
        if Duration::try_from(passed).unwrap_or_default() > awake + self.patience.stalled / 10 {
            self.status.slept(now.0);
        }
    }

    pub fn wrote(&mut self) {
        self.status.wrote(Timestamp::now());
        self.is_unread = true;
    }

    pub fn reported(&mut self, report: Report) {
        self.status.reported(report, Timestamp::now());
    }

    pub fn agent_news(&mut self, news: &str) {
        if let Some(news) = heard(news) {
            self.status.limit(news, Timestamp::now());
        }
    }

    pub fn typed(&mut self) {
        self.status.typed(Timestamp::now());
    }

    /// When to call [`Watch::check`] next, if only time passes.
    pub fn next_check(&self) -> Option<Instant> {
        let now = Timestamp::now();
        let after = |wait| Instant::now() + wait;
        let quiet = self.status.quiet_in(now).map(after);
        if self.folder.is_none() {
            return quiet;
        }
        // Now and then before that, since this clock stands still while the computer sleeps.
        let wait_end = self.status.wait_ends_in(now);
        let wait_end = wait_end.map(|left| after(left.min(self.patience.stalled)));
        let look = self.is_unread.then_some(self.next_look);
        let search = self.status.silent_in(now).map(after);
        let search = search.map(|at| at.max(self.next_search));
        let search = search.filter(|_| self.search.is_none());
        [quiet, wait_end, look, search].into_iter().flatten().min()
    }

    pub fn check(&mut self, screen: &mut Screen) {
        self.notice_sleep();
        let Some(folder) = &self.folder else {
            return;
        };
        let now = Instant::now();
        if self.is_unread && self.next_look <= now {
            self.is_unread = false;
            self.next_look = now + self.patience.stalled / 60;
            let text = fingerprint(&screen.view(), screen.history_len());
            if text != self.text {
                self.text = text;
                self.status.has_news(Timestamp::now());
            }
        }
        let silent = self.status.silent_since(Timestamp::now());
        if let Some(since) = silent
            && self.search.is_none()
            && self.next_search <= now
        {
            self.next_search = now + self.patience.stalled / 10;
            let folder = folder.clone();
            let most = self.patience.files;
            let search = spawn_blocking(move || look_for_news(&folder, system_time(since), most));
            self.search = Some((since, search));
        }
    }

    /// Returns once a search has ended. It may be given up.
    pub async fn searched(&mut self) {
        let Some((since, search)) = &mut self.search else {
            return std::future::pending().await;
        };
        // A search that broke off has proved nothing.
        let found = search.await.unwrap_or(Found::News);
        let since = *since;
        self.search = None;
        self.notice_sleep();
        let now = Timestamp::now();
        let is_silent = self.status.silent_since(now) == Some(since);
        match found {
            Found::News => self.status.has_news(now),
            Found::Nothing if is_silent => self.status.stalled(),
            Found::TooMuch if is_silent => {
                self.status.unwatched();
                // It takes long, and will hardly be another answer.
                self.next_search = Instant::now() + self.patience.stalled;
            }
            Found::Nothing | Found::TooMuch => {}
        }
    }
}

fn system_time(time: Timestamp) -> SystemTime {
    let passed = Duration::try_from(time.duration_since(Timestamp::UNIX_EPOCH));
    SystemTime::UNIX_EPOCH + passed.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::Size;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    /// An agent that was silent for an hour.
    fn silent(folder: &tempfile::TempDir) -> Watch {
        let mut watch = Watch::new(Patience::default(), Some(folder.path().into()));
        let past = Timestamp::now() - HOUR;
        watch.status = Status::new(Patience::default(), past);
        watch.checked.0 = past;
        watch
    }

    fn screen() -> Screen {
        let size = Size {
            columns: 10,
            rows: 2,
        };
        Screen::new(size, 0)
    }

    #[tokio::test(start_paused = true)]
    async fn while_the_computer_sleeps_no_agent_is_silent() {
        let folder = tempfile::tempdir().expect("temp dir");
        let mut watch = silent(&folder);

        // The clock went on, but nothing else did.
        watch.check(&mut screen());

        assert!(watch.search.is_none());
        let next = watch.next_check().expect("a next one") - Instant::now();
        assert!(next < HOUR, "it is looked at again: {next:?}");
        let silent_in = watch.status.silent_in(Timestamp::now());
        assert!(
            silent_in > Some(Duration::from_secs(9 * 60)),
            "{silent_in:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_hour_without_a_word_is_silent() {
        let folder = tempfile::tempdir().expect("temp dir");
        let mut watch = silent(&folder);
        tokio::time::advance(HOUR).await;

        watch.check(&mut screen());

        assert!(watch.search.is_some());
    }

    const LIMIT: &str = "limit-waits;eyJlcnJvciI6InJhdGVfbGltaXQiLCJsYXN0X2Fzc2lzdGFudF9tZXNzYWdlIjoiWW91J3ZlIGhpdCB5b3VyIHNlc3Npb24gbGltaXQgwrcgcmVzZXRzIDNwbSJ9";

    /// Whether it goes on by itself after its limit.
    fn goes_on(watch: &Watch) -> bool {
        match watch.state() {
            SessionState::Limited(limit) => limit.goes_on,
            other => panic!("{other:?}"),
        }
    }

    /// Here the clock stands still, as if it was set back all the time.
    #[tokio::test(start_paused = true)]
    async fn the_end_of_a_wait_is_noticed_without_any_news() {
        let folder = tempfile::tempdir().expect("temp dir");
        let mut watch = Watch::new(Patience::default(), Some(folder.path().into()));
        watch.agent_news(LIMIT);
        let start = Instant::now();
        while goes_on(&watch) {
            let next = watch.next_check().expect("a next one");
            // The time that the computer sleeps doesn't count for it.
            assert!(next - Instant::now() <= HOUR);
            tokio::time::sleep_until(next).await;
            watch.check(&mut screen());
            assert!(start.elapsed() < 26 * HOUR);
        }
        assert!(start.elapsed() > 24 * HOUR);
        assert_eq!(watch.next_check(), None);
    }

    /// The search began before the computer slept, and ends after that.
    #[tokio::test]
    async fn a_search_from_before_the_sleep_proves_nothing() {
        let folder = tempfile::tempdir().expect("temp dir");
        let mut watch = silent(&folder);
        let since = watch.status.silent_since(Timestamp::now()).expect("silent");
        watch.search = Some((since, spawn_blocking(|| Found::Nothing)));

        watch.searched().await;

        assert_ne!(watch.state(), SessionState::Stalled);
    }
}
