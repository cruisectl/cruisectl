//! What the clients of Jira and GitHub share.

pub mod address;
pub mod aside;
pub mod labels;
pub mod login;
pub mod outdated;
pub mod text;
pub mod turns;
pub mod wait;
pub mod web;

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod fake;
#[cfg(test)]
mod tests;
