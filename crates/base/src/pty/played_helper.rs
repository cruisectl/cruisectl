//! The part of cruisectl that starts in the sandbox before the agent. In a program with
//! tests, one of its tests plays it: each crate that starts a sandbox in its tests has the
//! module `sandbox_tests` in its `lib.rs`, with [`sandbox_players`](crate::sandbox_players).

use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{hold, open_network, own_sockets};

/// The words that start the one for the network.
pub(super) fn network() -> Vec<OsString> {
    let test = "sandbox_tests::plays_the_network_helper";
    // Nothing can be written there.
    let no_profile = "LLVM_PROFILE_FILE=/dev/null";
    let program = "/proc/self/fd/7";
    [
        "/usr/bin/env",
        no_profile,
        program,
        "--ignored",
        "--exact",
        test,
    ]
    .map(OsString::from)
    .into()
}

/// The words that start the one for sockets. A program with tests writes something of
/// its own first, which nobody may see.
pub(super) fn sockets() -> Vec<OsString> {
    let script = "exec 8>&1 >/dev/null
         LLVM_PROFILE_FILE=/dev/null exec /proc/self/fd/7 --ignored --exact \
         sandbox_tests::plays_the_sockets_helper -- /bin/bash -c \
         'unset LLVM_PROFILE_FILE; exec >&8 8>&-; exec \"$@\"' bash \"$@\"";
    ["/bin/bash", "-c", script, "bash"]
        .map(OsString::from)
        .into()
}

/// The words that start `me` as the one that holds an agent on macOS. What a program with tests
/// writes is kept away as above.
pub(super) fn holder(me: &Path) -> Vec<OsString> {
    let script = "exec 8>&1 >/dev/null
         exec \"$0\" --ignored --exact sandbox_tests::plays_the_holder -- /bin/bash -c \
         'exec >&8 8>&-; exec \"$@\"' bash \"$@\"";
    let mut words = ["/bin/bash", "-c", script].map(OsString::from).to_vec();
    words.push(me.into());
    words
}

static HAS_TESTS: AtomicBool = AtomicBool::new(cfg!(test));

/// Says that the running program is one with tests. The real one can be built with what
/// is for tests too, and then plays nothing.
pub fn is_needed_from_now_on() {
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

/// What the test `plays_the_holder` does.
pub fn play_holder() {
    let command = std::env::args_os().skip_while(|word| word != "--").skip(1);
    let command: Vec<OsString> = command.collect();
    if !command.is_empty() {
        std::process::exit(hold(&command).expect("should hold"));
    }
}

/// The tests that play it, which only the sandbox starts.
#[macro_export]
macro_rules! sandbox_players {
    () => {
        #[test]
        #[ignore = "only for the sandbox"]
        fn plays_the_network_helper() {
            $crate::pty::played_helper::play_network();
        }

        #[test]
        #[ignore = "only for the sandbox"]
        fn plays_the_sockets_helper() {
            $crate::pty::played_helper::play_sockets();
        }

        #[test]
        #[ignore = "only for the sandbox"]
        fn plays_the_holder() {
            $crate::pty::played_helper::play_holder();
        }
    };
}
