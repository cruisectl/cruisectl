//! Talks to GitHub, and reads what it delivers as text.
//!
//! The input is untrusted and can be huge or broken. The readers of texts do no
//! I/O and have limits, and their results hold no codes that a terminal would
//! obey. Strings in the answers of the [`Client`] are still as GitHub sent them.

mod about_rules;
mod activity;
mod answer;
mod budget;
mod changes;
mod client;
mod cloud;
mod comment;
mod deeds;
mod deployments;
mod error;
mod every_story;
mod failed_names;
mod failure;
mod file;
mod first_error;
mod gh;
mod graphql;
mod issues;
mod keys;
mod line;
mod log_text;
mod login;
mod logs;
mod memory;
mod mentions;
mod merge_plan;
mod named_issues;
mod now;
mod one;
mod owners;
mod pages;
mod patch;
mod pr_commits;
mod prs;
mod reader;
mod repos;
mod rules;
mod runs;
mod shape;
mod signal;
mod talk;
mod test_history;
mod texts;
mod workflow_file;
mod workflows;
mod writers;
mod writing;

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod fake;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod living;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod made_up;
#[cfg(test)]
mod random_tests;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod world;

pub use answer::{Denied, GitHubAnswer, Missing};
pub use budget::{Api, Pace};
pub use changes::RowRoom;
pub use client::{Answer, Client, Fresh};
pub use cloud::GitHubCloud;
pub use error::Failed;
pub use every_story::every_story_in;
pub use first_error::{Annotation, Level, failing_row, first_error};
pub use issues::Issues;
pub use log_text::log_lines;
pub use log_text::tidy_code;
pub use login::{
    Abilities, Connected, Connecting, Source, THEN_LOG_IN, Token, TokenKind, Wanted, connect,
};
pub use logs::LogPart;
pub use mentions::{Mention, Place, mentions};
pub use patch::{BadPatch, patch};
pub use reader::{Hands, Reader};
pub use repos::Watched;
pub use runs::{JobsDue, ReadRuns, RunRound, Runs, RunsDue};
pub use workflow_file::{BadWorkflow, inputs};
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub use {gh::Gh, login::connect_as, runs::made_up as made_up_runs};
