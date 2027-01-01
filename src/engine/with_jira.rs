//! The engine with the client of Jira, against a made-up Jira.

mod asked;
mod colleagues;
mod missing;
mod pairs;
mod together;
mod undone;

use std::time::Duration;

use serde_json::json;
use tokio::time::advance;

use crate::domain::{StatusId, StoryKey};
use crate::jira::JiraCloud;
use crate::jira::fake::data::{Data, Issue};
use crate::jira::fake::reader::{Reader, key, trouble};
use crate::jira::fake::writes::{Loss, Way, way};
use crate::jira::fake::{Fake, JiraReply, Reply, Seen};
