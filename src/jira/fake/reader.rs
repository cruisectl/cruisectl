//! A client that reads and changes, for tests.

use std::time::Duration;

use serde_json::Value;
use tokio::time::advance;

use super::data::{Data, TestClock};
use super::{Fake, Reply, Seen};
use crate::domain::{IssueId, StoryKey};
use crate::jira::JiraCloud;
use crate::ports::{Ask, Fetched, Jira, JiraData, PortError};

pub const LISTS: &str = "/rest/software/1.0/board/7";

/// The pause of the engine while someone looks.
pub const PAUSE: Duration = Duration::from_secs(20);

pub struct Reader {
    pub fake: Fake,
    pub jira: JiraCloud,
    pub clock: TestClock,
}

impl Reader {
    /// Nothing is read yet.
    pub fn new(data: Data) -> Self {
        let clock = data.clock.clone();
        let (fake, jira) = crate::jira::fake::cloud(data);
        Self { fake, jira, clock }
    }

    /// Everything is read, and the next fetch has checked it.
    pub async fn with(data: Data) -> (Self, JiraData) {
        let (reader, data) = Self::once(data).await;
        reader.next().await;
        (reader, data)
    }

    /// Everything is read once.
    pub async fn once(data: Data) -> (Self, JiraData) {
        let reader = Self::new(data);
        let fetched = reader.jira.fetch(&Ask::everything()).await;
        let fetched = fetched.expect("should read");
        assert_eq!(fetched.problems, Vec::<String>::new());
        (reader, fetched.data.expect("data"))
    }

    pub async fn try_next(&self) -> Result<Fetched, PortError> {
        advance(PAUSE).await;
        self.jira.fetch(&Ask::default()).await
    }

    /// The next answer of a normal sync.
    pub async fn next(&self) -> Fetched {
        self.try_next().await.expect("should read")
    }

    /// The requests of a fetch, without those of the fetches before.
    pub async fn requests_of_next(&self) -> Vec<Seen> {
        let before = self.fake.seen().len();
        self.next().await;
        self.fake.seen().split_off(before)
    }

    pub fn break_list(&self, list: &str, reply: Reply) {
        let path = format!("{LISTS}/{list}");
        self.fake.edit(|data| {
            data.broken.insert(path, reply);
        });
    }
}

pub fn trouble() -> Reply {
    Reply::text(500, "")
}

impl Reader {
    /// Method and path of all requests from here on.
    pub fn requests_since(&self, start: usize) -> Vec<String> {
        let seen = self.fake.seen().split_off(start);
        let name = |x: &Seen| format!("{} {}", x.method, x.url.path());
        seen.iter().map(name).collect()
    }

    /// The bodies of all changes that Jira got.
    pub fn changes(&self) -> Vec<Value> {
        let seen = self.fake.seen().into_iter();
        let changes = seen.filter(|x| x.method != "GET" && !x.url.path().ends_with("bulkfetch"));
        changes
            .map(|x| serde_json::from_slice(&x.body).expect("JSON"))
            .collect()
    }

    /// The stories of a list as Jira really has them.
    pub fn really(&self, sprint: Option<u64>) -> Vec<String> {
        self.fake.edit(|data| {
            let issues = data.issues.iter().filter(|x| x.sprint == sprint);
            issues.map(|x| x.key.clone()).collect()
        })
    }

    pub fn status_of(&self, number: u64) -> String {
        self.fake.edit(|data| {
            let status = &data.issue(number).fields["status"]["id"];
            status.as_str().expect("a status").into()
        })
    }
}

pub fn key(number: u64) -> StoryKey {
    StoryKey(format!("PAY-{number}"))
}

pub fn id(number: u64) -> IssueId {
    IssueId((10_000 + number).to_string())
}
