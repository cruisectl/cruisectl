//! Links between stories.

use reqwest::Method;
use serde_json::{Value, json};

use super::details::path;
use super::wire::list;
use super::writer::Writer;
use crate::domain::{IssueId, StoryKey};
use crate::ports::PortError;

const LINK: &str = "/rest/api/3/issueLink";
const KINDS: &str = "/rest/api/3/issueLinkType";
/// How Jira calls a link that says nothing more, unless an administrator has changed that.
const NAME: &str = "Relates";
/// What people read in such a link, on both sides.
const WORDS: &str = "relates to";

impl Writer<'_> {
    /// Jira keeps the same link only once, and says nothing about it.
    pub async fn relate(&self, id: &IssueId, to: &StoryKey) -> Result<(), PortError> {
        // It checks the key.
        path(to)?;
        let kind = self.limit.prepare(self.kind_of_link()).await?;
        let body = json!({
            "type": {"id": kind},
            "inwardIssue": {"id": id.0},
            "outwardIssue": {"key": to.0},
        });
        let turn = self.client.turn(self.limit).await?;
        self.own.note(std::slice::from_ref(id), self.now());
        let request = (Method::POST, LINK, [].as_slice());
        let sent = self.client.change(turn, request, &body, self.limit);
        sent.await.map(drop).map_err(|failure| failure.error)
    }

    async fn kind_of_link(&self) -> Result<Value, PortError> {
        let mut found: Value = self.client.get(KINDS, &[]).await?;
        let kinds = list(&mut found, "/issueLinkTypes")?;
        let has = |kind: &Value, part: &str, text: &str| {
            let part = kind[part].as_str();
            part.is_some_and(|part| part.trim().eq_ignore_ascii_case(text))
        };
        let says_so = |kind: &&Value| has(kind, "inward", WORDS) && has(kind, "outward", WORDS);
        let by_name = kinds.iter().find(|kind| has(kind, "name", NAME));
        let kind = kinds.iter().find(says_so).or(by_name);
        let id = kind.map(|kind| kind["id"].clone());
        id.filter(Value::is_string).ok_or_else(|| {
            PortError::Refused(format!(
                "Jira has no kind of link that is called \"{WORDS}\". Link the stories in your \
                 browser."
            ))
        })
    }
}
