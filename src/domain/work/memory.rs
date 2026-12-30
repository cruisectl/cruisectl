//! That the memory ran out while something of a work ran. It says nothing about the code.

use serde::{Deserialize, Serialize};

/// Why the system ended a program of an agent, of a setup or of tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutOfMemory {
    /// It took all that it may have.
    Own {
        most_mb: u64,
        /// Whether the settings can give it more on this computer.
        can_grow: bool,
    },
    /// Too much ran at the same time.
    Shared,
    /// One of these two, and nobody can tell which: the desktop ended the whole run, because
    /// programs had waited too long for memory.
    OwnOrShared {
        most_mb: u64,
        /// Whether the settings can give it more on this computer.
        can_grow: bool,
    },
}

impl OutOfMemory {
    /// What the limit was and what helps, in whole sentences but without the last full stop.
    /// `whose` is what may take so much.
    #[must_use]
    pub fn advice(self, whose: &str) -> String {
        match self {
            Self::Own {
                most_mb,
                can_grow: true,
            } => format!(
                "{whose} may take {} of memory. If your computer has more to give, raise \
                 \"memory_gb\" for this repo in your settings",
                in_gb(most_mb)
            ),
            Self::Own {
                most_mb,
                can_grow: false,
            } => format!(
                "{whose} may take {} of memory, and cruisectl never gives more on this computer. \
                 Doing less at the same time can help",
                in_gb(most_mb)
            ),
            Self::Shared => "Too much ran at the same time on this computer. Try again when less \
                             is running"
                .into(),
            Self::OwnOrShared { most_mb, can_grow } => {
                let more = if can_grow {
                    "raise \"memory_gb\" for this repo in your settings"
                } else {
                    "let it do less at the same time"
                };
                format!(
                    "{whose} needed more than the limit of {}, or too much ran at the same time \
                     on this computer. Try again when less is running. If that doesn't help, {more}",
                    in_gb(most_mb)
                )
            }
        }
    }

    /// Its own limit, if that was reached or can have been.
    #[must_use]
    pub fn limit(self) -> Option<String> {
        match self {
            Self::Own { most_mb, .. } | Self::OwnOrShared { most_mb, .. } => Some(in_gb(most_mb)),
            Self::Shared => None,
        }
    }
}

/// What an agent has to know about its memory before it starts anything. Its programs show it
/// all of the computer's, and they don't say why the system ended one of them.
#[must_use]
pub fn memory_rule(most_mb: u64) -> String {
    format!(
        "All that you start may take at most {} of memory together, and there is no swap. `free` \
         and other programs show the whole computer, so don't go by them. If a program is ended \
         with signal 9 (SIGKILL) or exit code 137, the memory most likely ran out: yours, or \
         that of the computer, which other work shares with you. That says nothing about the \
         code. Don't just repeat the same command: do less at once, for example with fewer jobs, \
         without debug information, or only a part of it. If that doesn't help, say so in your \
         answer instead of trying on.",
        in_gb(most_mb)
    )
}

/// What the next agent has to know if that happened to the last one that could run programs. The
/// user may have changed the limit since then.
pub const MEMORY_RAN_OUT: &str = "- `memory_ran_out`: while an agent worked on this story before \
    you, the system ended one of its programs because the memory ran out. `most` is how much all \
    of its programs could take together. If you may take more, or if it is null because too much \
    else ran on this computer, the same can work now. If not, don't start it in the same way \
    again.\n";

fn in_gb(mb: u64) -> String {
    match (mb / 1024, mb % 1024 * 10 / 1024) {
        (whole, 0) => format!("{whole} GB"),
        (whole, tenths) => format!("{whole}.{tenths} GB"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_names_the_limit() {
        let rule = memory_rule(20_480);
        for part in ["at most 20 GB of memory", "137", "`free`", "other work"] {
            assert!(rule.contains(part), "{part}: {rule}");
        }
    }

    #[test]
    fn the_advice_fits_to_what_the_settings_can_change() {
        let own = |most_mb, can_grow| OutOfMemory::Own { most_mb, can_grow }.advice("It");
        assert!(own(15_974, true).starts_with("It may take 15.5 GB of memory. "));
        assert!(own(16_384, true).starts_with("It may take 16 GB of memory. "));
        assert!(own(16_384, true).contains("\"memory_gb\""));
        let either = |can_grow| OutOfMemory::OwnOrShared {
            most_mb: 24_576,
            can_grow,
        };
        for advice in [
            own(24_576, false),
            OutOfMemory::Shared.advice("It"),
            either(false).advice("It"),
        ] {
            assert!(!advice.contains("memory_gb"), "{advice}");
        }
        assert!(own(24_576, false).contains("24 GB"));
        // Nobody can tell which it was, so it names both.
        for part in ["limit of 24 GB", "too much ran", "\"memory_gb\""] {
            assert!(either(true).advice("It").contains(part), "{part}");
        }
        assert_eq!(either(true).limit().as_deref(), Some("24 GB"));
        assert_eq!(OutOfMemory::Shared.limit(), None);
    }
}
