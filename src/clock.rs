//! Measures how long ago something was, also over a sleep of the computer.

use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};

/// Tells the time since some fixed moment.
pub(crate) type Clock = Box<dyn Fn() -> Duration + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Moment(Duration);

impl Moment {
    pub fn now(clock: &Clock) -> Self {
        Self(clock())
    }

    pub fn since(self, earlier: Self) -> Duration {
        self.0.saturating_sub(earlier.0)
    }
}

#[cfg(target_os = "linux")]
const SINCE_START: ClockId = ClockId::Boottime;
/// This one goes on in the sleep of a Mac, though not in that of a computer with Linux.
#[cfg(not(target_os = "linux"))]
const SINCE_START: ClockId = ClockId::Monotonic;

/// The time since the computer started. Nobody can set it back, and unlike the
/// clocks of Tokio and the standard library it goes on while the computer sleeps.
pub(crate) fn since_start() -> Duration {
    // Neither part is ever negative.
    Duration::try_from(clock_gettime(SINCE_START)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In seconds, as the system says it.
    #[cfg(target_os = "linux")]
    fn uptime() -> f64 {
        let up = std::fs::read_to_string("/proc/uptime").expect("the uptime");
        let up = up.split(' ').next().expect("a number");
        up.parse().expect("a number")
    }

    /// It tells when it started: `{ sec = 1767225600, usec = 0 } Thu Jan  1 00:00:00 2026`.
    #[cfg(target_os = "macos")]
    fn uptime() -> f64 {
        let mut command = std::process::Command::new("/usr/sbin/sysctl");
        let said = command.args(["-n", "kern.boottime"]).output();
        let said = String::from_utf8(said.expect("sysctl").stdout).expect("a text");
        let start = said.split([' ', ',']).nth(3).expect("a number");
        let start: f64 = start.parse().expect("a number");
        jiff::Timestamp::now().as_duration().as_secs_f64() - start
    }

    #[test]
    fn the_clock_counts_since_the_computer_started() {
        let up = uptime();

        let ours = since_start().as_secs_f64();

        assert!((ours - up).abs() < 5.0, "{ours} instead of {up}");
    }
}
