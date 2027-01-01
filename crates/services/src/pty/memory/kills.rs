//! Notices when the system ended a program in a group because its memory ran out.
//! Nothing else says so: whoever started that program only sees that it is gone, and
//! a compiler that was ended looks like code that doesn't compile.
//!
//! systemd removes the group as soon as nothing runs in it, and then nobody can read
//! any more what it counted. So this reads along while the program runs.

use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::fgetxattr;
use rustix::process::Pid;
use rustix::time::Timespec;
use tokio::sync::watch;
use tokio::time::sleep;

use crate::pty::stop::State;

/// How often to look whether the program is in its group by now.
const PAUSE: Duration = Duration::from_millis(5);
/// How often to look at the counts if the system says nothing.
const LONGEST_WAIT: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 200_000_000,
};

/// How often to look while the counts change, and for how long after a change. The system
/// holds back its news for some 10 ms if there were others just before. A group whose memory
/// runs out has news all the time, and it can be gone sooner than that.
const SHORT_PAUSE: Duration = Duration::from_millis(1);
const LOOKS_CLOSELY: Duration = Duration::from_millis(100);

/// What `systemd-oomd` writes on a group right before it ends everything in there, as a
/// number that counts up. Desktops use it to stay quick when programs wait for memory, and
/// the counts of the group say nothing about that. Its log would say it too, but a user
/// may not be allowed to read that. Older versions of systemd, such as
/// 249, leave no such mark.
const MARK_OF_OOMD: &str = "user.oomd_ooms";

/// Why the system ended a program of an agent, of a setup or of tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryFull {
    /// It took all that it may have.
    Own {
        /// In bytes.
        most: u64,
        /// Whether the settings can give it more.
        can_grow: bool,
    },
    /// It was all agents together, or the computer had nothing left.
    Shared,
    /// One of these two, and nobody can tell which.
    OwnOrShared {
        /// In bytes.
        most: u64,
        /// Whether the settings can give it more.
        can_grow: bool,
    },
}

/// The group of one program. No other one ever gets the same name, so what it counts
/// is about this program and its children alone.
#[derive(Clone, Debug)]
pub(in crate::pty) struct Counted {
    pub scope: String,
    pub most: u64,
    pub can_grow: bool,
    /// Where the system shows its groups.
    pub groups: PathBuf,
}

/// What the group has counted so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    /// How often it had reached its own limit. Mostly something can be freed then, such as
    /// files that were read.
    reached: u64,
    /// How often it had reached its own limit, and nothing could be freed.
    full: u64,
    /// How many of its programs were ended, for whichever limit.
    ended: u64,
}

impl Counts {
    fn of(text: &str) -> Option<Self> {
        let get = |name: &str| {
            let mut lines = text.lines().filter_map(|line| line.split_once(' '));
            lines.find(|(key, _)| *key == name)?.1.parse().ok()
        };
        Some(Self {
            reached: get("max")?,
            full: get("oom")?,
            ended: get("oom_kill")?,
        })
    }
}

/// `None` once the group is gone.
fn read(file: &mut File) -> Option<String> {
    let mut text = String::new();
    file.rewind().ok()?;
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

impl Counted {
    /// Reads along until the program has ended. `None` if nothing was ended for its
    /// memory, or if nobody could look.
    pub async fn follow(
        self,
        program: Pid,
        mut state: watch::Receiver<State>,
    ) -> Option<MemoryFull> {
        let Some(Opened {
            group,
            file,
            mut last_look,
        }) = self.open(program, &mut state).await
        else {
            tracing::warn!("nobody can tell whether the memory of a program ran out");
            return None;
        };
        let (tell, told) = watch::channel(None);
        let reader = thread::Builder::new().name("memory".into());
        if let Err(error) = reader.spawn(move || read_along(file, &tell)) {
            tracing::warn!("nobody reads along how much memory a program has: {error}");
        }
        let _ = state.wait_for(State::is_over).await;
        // The last news can still be on their way. But mostly the group is gone by now.
        let counts = read(&mut last_look).and_then(|text| Counts::of(&text));
        let counts = counts.or_else(|| *told.borrow());
        if was_ended_by_oomd(&group) {
            return Some(self.why_oomd(counts));
        }
        self.meaning(counts?)
    }

    /// `systemd-oomd` looks at how long programs wait for memory, and not at how much is free.
    /// They also wait if a group has reached its own limit.
    fn why_oomd(&self, counts: Option<Counts>) -> MemoryFull {
        if counts.is_some_and(|counts| counts.reached == 0) {
            return MemoryFull::Shared;
        }
        MemoryFull::OwnOrShared {
            most: self.most,
            can_grow: self.can_grow,
        }
    }

    fn meaning(&self, counts: Counts) -> Option<MemoryFull> {
        if counts.ended == 0 {
            None
        } else if counts.full == 0 {
            Some(MemoryFull::Shared)
        } else {
            Some(MemoryFull::Own {
                most: self.most,
                can_grow: self.can_grow,
            })
        }
    }

    /// The program enters its group a moment after it was started.
    async fn open(&self, program: Pid, state: &mut watch::Receiver<State>) -> Option<Opened> {
        loop {
            if let Some(opened) = self.group_of(program).and_then(|group| Opened::at(&group)) {
                return Some(opened);
            }
            tokio::select! {
                _ = state.wait_for(State::is_over) => return None,
                () = sleep(PAUSE) => {}
            }
        }
    }

    fn group_of(&self, program: Pid) -> Option<PathBuf> {
        let place = format!("/proc/{}/cgroup", program.as_raw_nonzero());
        let groups = fs::read_to_string(place).ok()?;
        let group = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
        let is_ours = group.rsplit('/').next() == Some(&self.scope);
        is_ours.then(|| self.groups.join(group))
    }
}

/// What is read of a group.
struct Opened {
    /// Its folder.
    group: File,
    /// Its counts, twice, since each of them has its own place in the file.
    file: File,
    last_look: File,
}

impl Opened {
    fn at(group: &Path) -> Option<Self> {
        let counts = group.join("memory.events");
        Some(Self {
            group: File::open(group).ok()?,
            file: File::open(&counts).ok()?,
            last_look: File::open(&counts).ok()?,
        })
    }
}

/// This works also if the group is gone by now, as long as its folder was opened before.
fn was_ended_by_oomd(group: &File) -> bool {
    let mut value = [0; 20];
    let Ok(length) = fgetxattr(group, MARK_OF_OOMD, &mut value) else {
        return false;
    };
    let text = value.get(..length).unwrap_or_default();
    let times = str::from_utf8(text)
        .ok()
        .and_then(|text| text.trim().parse().ok());
    times.is_some_and(|times: u64| times > 0)
}

/// Until the group is gone or nobody listens any more. The system wakes this when something
/// has changed, since the group can be gone some milliseconds after a program in it was
/// ended. Nothing async can wait for that without unsafe code, so this needs a thread of its
/// own.
fn read_along(mut file: File, tell: &watch::Sender<Option<Counts>>) {
    let mut last = String::new();
    let mut changed = Instant::now();
    while let Some(text) = read(&mut file) {
        let Some(counts) = Counts::of(&text) else {
            break;
        };
        tell.send_replace(Some(counts));
        if tell.is_closed() {
            break;
        }
        if text != last {
            last = text;
            changed = Instant::now();
        }
        if changed.elapsed() < LOOKS_CLOSELY {
            thread::sleep(SHORT_PAUSE);
            continue;
        }
        // An error is a signal in between, and then this looks once more than needed.
        let _ = poll(
            &mut [PollFd::new(&file, PollFlags::PRI)],
            Some(&LONGEST_WAIT),
        );
    }
}

// Only Linux has these groups.
#[cfg(all(test, target_os = "linux"))]
mod tests;
