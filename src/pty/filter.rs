//! Closes ways out of the sandbox that `bwrap` leaves open, with a filter for
//! system calls in the form that the kernel wants.
//!
//! - The keyrings of the kernel: every child inherits the one of its session.
//! - Unix sockets: a read-only folder doesn't stop anybody from talking to a
//!   socket in it. So no program can make one, unless the kernel keeps those of
//!   others out of reach, see [`own_sockets`](super::own_sockets). Pairs stay, since
//!   many programs talk to their children that way, but not those for single
//!   messages: they can be pointed at other sockets.
//! - All other kinds of sockets that the network doesn't need, such as those for
//!   virtual machines, Bluetooth and the ciphers of the kernel.
//! - `io_uring`, which makes sockets without a system call.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// How the kernel names a processor, and its numbers for system calls.
#[derive(Clone, Copy)]
struct Processor {
    name: u32,
    /// `add_key`, `request_key` and `keyctl`.
    keys: [u32; 3],
    socket: u32,
    socketpair: u32,
}

#[cfg(any(target_arch = "x86_64", test))]
const X86_64: Processor = Processor {
    name: 0xc000_003e,
    keys: [248, 249, 250],
    socket: 41,
    socketpair: 53,
};
#[cfg(any(target_arch = "aarch64", test))]
const AARCH64: Processor = Processor {
    name: 0xc000_00b7,
    keys: [217, 218, 219],
    socket: 198,
    socketpair: 199,
};

#[cfg(target_arch = "x86_64")]
const PROCESSOR: Option<Processor> = Some(X86_64);
#[cfg(target_arch = "aarch64")]
const PROCESSOR: Option<Processor> = Some(AARCH64);
/// We don't know the numbers.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const PROCESSOR: Option<Processor> = None;

/// The same on both.
const IO_URING_SETUP: u32 = 425;
/// From here on, calls have a second number on `x86_64`.
const SECOND_NUMBERS: u32 = 0x4000_0000;
/// The kind of a Unix socket.
const UNIX: u32 = 1;
/// The kinds that can be made: IPv4, IPv6, and netlink, which says what networks
/// there are.
const NETWORK: [u32; 3] = [2, 10, 16];
/// The part of the second argument that names the type. The rest are flags.
const TYPE: u32 = 0xf;
/// Sockets for single messages. The kernel turns the second into the first.
const MESSAGES: [u32; 2] = [2, 3];

// Where the kernel puts what the filter looks at. Of the arguments, the calls
// only use the lower half, so the upper one may hold anything.
const NUMBER: u32 = 0;
const NAME: u32 = 4;
const FIRST: u32 = 16;
const SECOND: u32 = 24;

const LOAD: u16 = 0x20;
const AND: u16 = 0x54;
const IS_EQUAL: u16 = 0x15;
const IS_AT_LEAST: u16 = 0x35;
const RETURN: u16 = 0x06;

const ALLOW: u32 = 0x7fff_0000;
/// The answer of a kernel without this call, `ENOSYS`.
const MISSING: u32 = 0x0005_0026;
/// The answer of a kernel without this kind of socket, `EAFNOSUPPORT`.
const UNSUPPORTED: u32 = 0x0005_0061;

/// The filter, step by step.
const LENGTH: usize = 25;
/// Steps to jump to.
const SOCKET: usize = 11;
const PAIR: usize = 16;
const ALLOWS: usize = 22;
const MISSES: usize = 23;
const REFUSES: usize = 24;

/// One step: the code, how many steps to skip if it is true and if not, and the
/// value.
type Step = (u16, u8, u8, u32);

/// Whether programs can make Unix sockets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UnixSockets {
    /// Only if something else keeps those of others out of reach.
    Open,
    Closed,
}

/// They have no name on the disk, so nobody can change them and nothing is left.
static OPEN: Mutex<Option<File>> = Mutex::new(None);
static CLOSED: Mutex<Option<File>> = Mutex::new(None);

/// The filter for a sandbox in which nothing else keeps Unix sockets out of reach.
pub(crate) fn socket_filter() -> io::Result<Option<PathBuf>> {
    filter(UnixSockets::Closed)
}

/// The path of a file with the filter, for as long as this process lives.
/// `None` on an unknown processor.
pub(super) fn filter(sockets: UnixSockets) -> io::Result<Option<PathBuf>> {
    let Some(processor) = PROCESSOR else {
        return Ok(None);
    };
    let known = match sockets {
        UnixSockets::Open => &OPEN,
        UnixSockets::Closed => &CLOSED,
    };
    let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
    let file = match known.take() {
        Some(file) => file,
        None => write(processor, sockets)?,
    };
    let number = known.insert(file).as_raw_fd();
    let path = format!("/proc/{}/fd/{number}", std::process::id());
    Ok(Some(path.into()))
}

fn write(processor: Processor, sockets: UnixSockets) -> io::Result<File> {
    let mut file = tempfile::tempfile()?;
    for (code, yes, no, value) in steps(processor, sockets) {
        file.write_all(&code.to_ne_bytes())?;
        file.write_all(&[yes, no])?;
        file.write_all(&value.to_ne_bytes())?;
    }
    Ok(file)
}

fn steps(processor: Processor, sockets: UnixSockets) -> [Step; LENGTH] {
    let [first, second, third] = processor.keys;
    let (alone, message) = match sockets {
        UnixSockets::Open => (ALLOWS, ALLOWS),
        UnixSockets::Closed => (REFUSES, REFUSES),
    };
    let steps = [
        // Programs for another processor, also the older 32-bit one, use other
        // numbers. They get nothing.
        (LOAD, 1, 1, NAME),
        (IS_EQUAL, 2, MISSES, processor.name),
        (LOAD, 3, 3, NUMBER),
        (IS_AT_LEAST, MISSES, 4, SECOND_NUMBERS),
        (IS_EQUAL, MISSES, 5, first),
        (IS_EQUAL, MISSES, 6, second),
        (IS_EQUAL, MISSES, 7, third),
        (IS_EQUAL, MISSES, 8, IO_URING_SETUP),
        (IS_EQUAL, SOCKET, 9, processor.socket),
        (IS_EQUAL, PAIR, 10, processor.socketpair),
        (RETURN, LENGTH, LENGTH, ALLOW),
        (LOAD, 12, 12, FIRST),
        (IS_EQUAL, ALLOWS, 13, NETWORK[0]),
        (IS_EQUAL, ALLOWS, 14, NETWORK[1]),
        (IS_EQUAL, ALLOWS, 15, NETWORK[2]),
        (IS_EQUAL, alone, REFUSES, UNIX),
        (LOAD, 17, 17, FIRST),
        (IS_EQUAL, 18, REFUSES, UNIX),
        (LOAD, 19, 19, SECOND),
        (AND, 20, 20, TYPE),
        (IS_EQUAL, message, 21, MESSAGES[0]),
        (IS_EQUAL, message, ALLOWS, MESSAGES[1]),
        (RETURN, LENGTH, LENGTH, ALLOW),
        (RETURN, LENGTH, LENGTH, MISSING),
        (RETURN, LENGTH, LENGTH, UNSUPPORTED),
    ];
    let mut place = 0;
    steps.map(|(code, yes, no, value)| {
        place += 1;
        let skip = |to: usize| match code {
            IS_EQUAL | IS_AT_LEAST => u8::try_from(to - place).unwrap_or(u8::MAX),
            _ => 0,
        };
        (code, skip(yes), skip(no), value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Does what the kernel does with the filter.
    fn answer(
        (processor, sockets): (Processor, UnixSockets),
        name: u32,
        number: u32,
        arguments: [u64; 2],
    ) -> u32 {
        let low = |value: u64| u32::try_from(value & 0xffff_ffff).expect("32 bits");
        let (steps, mut place, mut held) = (steps(processor, sockets), 0, 0);
        loop {
            let (code, yes, no, value) = steps[place];
            place += 1;
            let is_true = match code {
                LOAD => {
                    held = match value {
                        NUMBER => number,
                        NAME => name,
                        FIRST => low(arguments[0]),
                        SECOND => low(arguments[1]),
                        _ => panic!("nothing is there"),
                    };
                    continue;
                }
                AND => {
                    held &= value;
                    continue;
                }
                RETURN => return value,
                IS_EQUAL => held == value,
                IS_AT_LEAST => held >= value,
                _ => panic!("unknown code"),
            };
            place += usize::from(if is_true { yes } else { no });
        }
    }

    #[test]
    fn a_sandbox_that_keeps_no_sockets_apart_gets_the_closed_filter() {
        let filters = [UnixSockets::Closed, UnixSockets::Open].map(|it| filter(it).expect("write"));
        assert_eq!(socket_filter().expect("write"), filters[0]);
        assert!(filters[0].is_none() || filters[0] != filters[1]);
    }

    #[test]
    fn it_refuses_the_right_calls_on_each_processor() {
        const HIGH: u64 = 0xdead_beef_0000_0000;
        const FLAGS: u64 = 0o2_004_000;
        let all = [X86_64, AARCH64].into_iter();
        let all = all.flat_map(|one| [(one, UnixSockets::Open), (one, UnixSockets::Closed)]);
        for (one, sockets) in all {
            let ask = |number, arguments| answer((one, sockets), one.name, number, arguments);
            let unix = match sockets {
                UnixSockets::Open => ALLOW,
                UnixSockets::Closed => UNSUPPORTED,
            };
            for number in one.keys.into_iter().chain([IO_URING_SETUP]) {
                assert_eq!(ask(number, [2, 1]), MISSING);
            }
            for kind in [1, 1 | HIGH] {
                assert_eq!(ask(one.socket, [kind, 1]), unix);
            }
            // Unknown, packets, TIPC, Bluetooth, the kernel's ciphers, and virtual
            // machines.
            for kind in [0, 17, 30, 31, 38, 40, 200] {
                assert_eq!(ask(one.socket, [kind, 1]), UNSUPPORTED);
            }
            for kind in [2, 10, 16, 2 | HIGH] {
                assert_eq!(ask(one.socket, [kind, 1]), ALLOW);
            }
            for kind in [2, 3, 2 | FLAGS, 2 | HIGH] {
                assert_eq!(ask(one.socketpair, [1, kind]), unix);
            }
            for kind in [1, 5, 1 | FLAGS] {
                assert_eq!(ask(one.socketpair, [1, kind]), ALLOW);
            }
            for kind in [1, 2] {
                assert_eq!(ask(one.socketpair, [30, kind]), UNSUPPORTED);
            }
            assert_eq!(ask(0, [1, 2]), ALLOW);
            assert_eq!(ask(one.socket | SECOND_NUMBERS, [1, 1]), MISSING);
            // The names of the 32-bit processors, where 102 is `socketcall`.
            for name in [0x4000_0003, 0x4000_0028] {
                assert_eq!(answer((one, sockets), name, 102, [1, 1]), MISSING);
            }
        }
    }
}
