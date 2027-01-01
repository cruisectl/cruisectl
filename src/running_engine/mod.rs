//! What others know about a running engine: who holds its database, where it listens, whose
//! connection one is, and the end of its log.

pub mod lock;
pub mod log;
mod peer;

use std::time::Duration;

pub use peer::is_mine;

/// A stop never takes longer than this, so whoever waits for it waits longer. The server
/// of the engine is built to keep it.
pub const LONGEST_STOP: Duration = Duration::from_secs(33);
