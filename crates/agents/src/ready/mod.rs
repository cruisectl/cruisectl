//! Checks whether an agent can start on a story: clear enough to build without
//! a question, and small enough for one pull request. Nothing here saves,
//! sends or reads a clock.
//!
//! For one story, with its [`StoryDetails`](crate::domain::StoryDetails) just
//! read:
//!
//! 1. Take the [`Fingerprint`](crate::domain::Fingerprint). It has to be the
//!    one of the text that is checked, so take it before anything else.
//! 2. If the saved [`ReadyRecord`](crate::domain::ReadyRecord) is the user's own
//!    word, about this fingerprint, and doesn't say `Unknown`, that is the
//!    answer.
//! 3. Ask [`readiness_without_ai`](crate::domain::readiness_without_ai), also if
//!    there is an older answer of it: it costs nothing, and a new version may
//!    know more. `Unknown` means that the comments could not be read, so read the
//!    story again later.
//! 4. If the saved record is an AI's, about this fingerprint, and doesn't say
//!    `Unknown`, that is the answer. Otherwise give the job from [`ready_job`] to [`ai::run`](crate::ai::run), and a
//!    checked answer to [`read_answer`]. Anything else, also
//!    [`Answer::Raw`](crate::ai::Answer::Raw), is the default answer: `Unknown`.
//! 5. Make a record of it, with [`left_out`] for the same story and guide, and
//!    keep what [`ReadyRecord::or_kept`](crate::domain::ReadyRecord::or_kept)
//!    says.

mod answer;
mod job;

#[cfg(test)]
mod tests;

pub use answer::{BadAnswer, read_answer};
pub use job::{left_out, ready_job};
