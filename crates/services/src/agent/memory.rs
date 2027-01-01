//! Whether the memory ran out while a program of an agent or of tests ran.

use crate::domain::work::OutOfMemory;
use crate::pty::{MemoryFull, Piped};

/// Waits for the end of the program.
pub(super) async fn out_of_memory(piped: &Piped) -> Option<OutOfMemory> {
    Some(match piped.memory_full().await? {
        MemoryFull::Own { most, can_grow } => OutOfMemory::Own {
            most_mb: most / 1024 / 1024,
            can_grow,
        },
        MemoryFull::Shared => OutOfMemory::Shared,
        MemoryFull::OwnOrShared { most, can_grow } => OutOfMemory::OwnOrShared {
            most_mb: most / 1024 / 1024,
            can_grow,
        },
    })
}
