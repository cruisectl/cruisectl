//! The part of cruisectl that starts in the sandbox before the agent. In a program with
//! tests, one of its tests plays it.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{open_network, own_sockets};

/// Each crate whose tests start a real sandbox has a test whose name ends like this.
pub(super) const NETWORK: [&str; 5] = [
    "/usr/bin/env",
    // Nothing can be written there.
    "LLVM_PROFILE_FILE=/dev/null",
    "/proc/self/fd/7",
    "--ignored",
    "plays_the_network_helper",
];
/// The same. It writes something of its own first, which nobody may see.
pub(super) const SOCKETS: [&str; 4] = [
    "/bin/bash",
    "-c",
    "exec 8>&1 >/dev/null
     LLVM_PROFILE_FILE=/dev/null exec /proc/self/fd/7 --ignored \
     plays_the_sockets_helper -- /bin/bash -c \
     'unset LLVM_PROFILE_FILE; exec >&8 8>&-; exec \"$@\"' bash \"$@\"",
    "bash",
];

static HAS_TESTS: AtomicBool = AtomicBool::new(cfg!(test));

/// Says that the running program is one with tests. The real one can be built with what
/// is for tests too, and then plays nothing.
pub(crate) fn is_needed_from_now_on() {
    HAS_TESTS.store(true, Ordering::Relaxed);
}

pub(super) fn is_needed() -> bool {
    HAS_TESTS.load(Ordering::Relaxed)
}

/// What the test `plays_the_network_helper` does.
pub fn play_network() {
    let ports = std::env::args().filter_map(|word| word.parse().ok());
    let ports: Vec<u16> = ports.collect();
    if !ports.is_empty() {
        open_network(&ports).expect("should open");
    }
}

/// What the test `plays_the_sockets_helper` does.
pub fn play_sockets() {
    let command = std::env::args_os().skip_while(|word| word != "--").skip(1);
    let command: Vec<OsString> = command.collect();
    let failure = (!command.is_empty()).then(|| own_sockets::with_own_sockets(&command));
    assert!(failure.is_none(), "{failure:?}");
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "only for the sandbox"]
    fn plays_the_network_helper() {
        super::play_network();
    }

    #[test]
    #[ignore = "only for the sandbox"]
    fn plays_the_sockets_helper() {
        super::play_sockets();
    }
}
