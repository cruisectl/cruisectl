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
    /// Everything on the computer together took too much, so its desktop ended the whole run.
    Computer,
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
            Self::Computer => {
                "Your whole computer was short of memory, so the system ended this run. \
                 Close other programs, or let less run at the same time"
                    .into()
            }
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
         with signal 9 (SIGKILL) or exit code 137, it most likely hit this limit. That says \
         nothing about the code, and the same command would most likely be ended again. So don't \
         just repeat it: do less at once, for example with fewer jobs, without debug information, \
         or only a part of it. If that doesn't help, say so in your answer instead of trying on.",
        in_gb(most_mb)
    )
}

/// What the next agent has to know if that happened to the one before it.
pub const MEMORY_RAN_OUT: &str = "- `memory_ran_out`: while the last agent worked on this story, \
    the system ended a program because the memory ran out. If you need the same program, don't \
    start it in the same way again.\n";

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
        for part in ["at most 20 GB of memory", "SIGKILL", "137", "`free`"] {
            assert!(rule.contains(part), "{part}: {rule}");
        }
    }

    #[test]
    fn the_advice_fits_to_what_the_settings_can_change() {
        let own = |most_mb, can_grow| OutOfMemory::Own { most_mb, can_grow }.advice("It");
        assert!(own(15_974, true).starts_with("It may take 15.5 GB of memory. "));
        assert!(own(16_384, true).starts_with("It may take 16 GB of memory. "));
        assert!(own(16_384, true).contains("\"memory_gb\""));
        for advice in [
            own(24_576, false),
            OutOfMemory::Shared.advice("It"),
            OutOfMemory::Computer.advice("It"),
        ] {
            assert!(!advice.contains("memory_gb"), "{advice}");
        }
        assert!(own(24_576, false).contains("24 GB"));
        assert!(
            OutOfMemory::Computer
                .advice("It")
                .contains("whole computer")
        );
    }
}
