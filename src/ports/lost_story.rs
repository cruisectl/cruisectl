//! What is known of a story whose answer got lost.

use jiff::Timestamp;
use uuid::Uuid;

/// One of ours that may be there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostStory {
    /// The key of the project, or a repo such as `shop/pay`.
    pub project: String,
    /// One for each time that it was sent, the last one at the end.
    pub marks: Vec<Uuid>,
    /// As it was sent, like the text, for a service that keeps no marks.
    pub title: String,
    /// Markdown.
    pub text: String,
    /// When it was sent first.
    pub since: Timestamp,
}
