//! Limits the memory of an agent with all its children, where systemd can do
//! that for the user. A limit for each process would not help: some programs
//! reserve far more than they use, and an agent can start many.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::environment::Variables;
use super::systemd::Systemd;

pub(super) mod kills;

use kills::Counted;

/// What the names of our groups begin with.
const NAME: &str = "cruisectl";
/// The way to the systemd of the user.
const BUS: [&str; 2] = ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"];
/// What systemd adds itself.
const ADDED: [&str; 2] = ["INVOCATION_ID", "SYSTEMD_EXEC_PID"];
/// How long systemd may take to answer.
const MOST_TIME: Duration = Duration::from_secs(5);
/// Says which limits count for this process and for the group around its own, and
/// then its argument. On some computers systemd takes the order, but may not limit
/// anything.
const SHOW: &str = r#"IFS=: read -r _ _ path </proc/self/cgroup &&
read -r most <"/sys/fs/cgroup$path/memory.max" &&
read -r all <"/sys/fs/cgroup${path%/*}/memory.max" && echo "$most $all $1""#;
/// Newer versions put values in the place of variables, also in our scripts. This
/// has to arrive as it is.
const UNTOUCHED: &str = "${PATH}";

/// How to start something in a group with a limit.
pub(super) struct Group {
    pub program: PathBuf,
    /// The real program follows.
    pub arguments: Vec<OsString>,
    /// The way to systemd. The real program doesn't get it.
    pub variables: Variables,
    /// Tells whether the memory ran out.
    pub counted: Counted,
}

/// How much memory may be taken, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Most {
    /// By one agent with all its children, unless the user wants something else or it may use
    /// what is free.
    each: u64,
    /// By one that may use what is free. Half of a computer with 32 GB is too little for one
    /// large build.
    free: u64,
    /// By all agents together, also those of another engine.
    all: u64,
    /// What the user wants for one.
    wanted: Option<u64>,
}

/// How much memory one agent may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MostForOne {
    bytes: u64,
    /// Whether the user can get more for it.
    can_grow: bool,
}

impl Most {
    /// Half of the computer's memory for one, and three quarters for all, so that the user can
    /// still work. If more is free, up to five eighths for one: whatever runs beside it has to
    /// get along with the rest, and if that is too little, the system may end the small one.
    fn of(info: &str) -> Option<Self> {
        let kb = |name: &str| {
            let line = info.lines().find_map(|line| line.strip_prefix(name))?;
            line.trim().strip_suffix(" kB")?.parse::<u64>().ok()
        };
        let all = kb("MemTotal:")?;
        // An old system doesn't say it. Then the half has to do.
        let free = kb("MemAvailable:").unwrap_or_default();
        // In whole MB, since the system rounds to its pages.
        let part = |kb: u64| kb / 1024 * 1024 * 1024;
        Some(Self {
            each: part(all / 2),
            free: part(free.saturating_sub(all / 8).min(all / 8 * 5)),
            all: part(all / 4 * 3),
            wanted: None,
        })
    }

    /// `together` is whether something limits all of them. If not, more than the half for one
    /// would leave the user nothing as soon as two of them take it.
    fn for_one(self, together: bool) -> MostForOne {
        let top = if together { self.all } else { self.each };
        let usual = self.each.max(self.free);
        let bytes = self.wanted.unwrap_or(usual).min(top);
        MostForOne {
            bytes,
            can_grow: bytes < top,
        }
    }
}

/// The variables that lead to systemd.
pub(super) fn bus(env: &[(String, String)]) -> Variables {
    let is_part = |(name, _): &&(String, String)| BUS.contains(&name.as_str());
    env.iter().filter(is_part).cloned().collect()
}

/// How much something that starts now may take with all its children, in bytes: `wanted`, or
/// what [`Most`] gives, with what is free only if it `may_grow`. `None` if nothing limits it.
/// This asks systemd, so it takes a moment.
pub fn most_memory(env: &[(String, String)], wanted: Option<u64>, may_grow: bool) -> Option<u64> {
    if cfg!(target_os = "macos") {
        return most_on_macos(wanted).ok();
    }
    let mut most = most_now(wanted)?;
    if !may_grow {
        most.free = 0;
    }
    find(&bus(env), most).map(|group| group.counted.most)
}

/// Half of the memory of this computer, unless the user wants something else.
pub(super) fn most_on_macos(wanted: Option<u64>) -> io::Result<u64> {
    if let Some(wanted) = wanted {
        return Ok(wanted);
    }
    let said = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .env_clear()
        .output()?;
    let all = String::from_utf8_lossy(&said.stdout).trim().parse::<u64>();
    all.map(|all| all / 2).map_err(io::Error::other)
}

/// A group that may take only a part of the computer's memory, `wanted` in bytes or what
/// [`Most`] gives. `None` if that doesn't work here. This asks systemd, so it takes a moment.
pub(super) fn group(bus: &[(String, String)], wanted: Option<u64>) -> Option<Group> {
    find(bus, most_now(wanted)?)
}

fn most_now(wanted: Option<u64>) -> Option<Most> {
    let info = fs::read_to_string("/proc/meminfo").ok()?;
    let most = Most::of(&info)?;
    Some(Most { wanted, ..most })
}

fn find(bus: &[(String, String)], most: Most) -> Option<Group> {
    let systemd = Systemd::find(bus, NAME)?;
    find_with(&systemd, most, Instant::now() + MOST_TIME)
}

fn find_with(systemd: &Systemd, most: Most, deadline: Instant) -> Option<Group> {
    if systemd.bus.is_empty() {
        return None;
    }
    systemd.tidy(deadline);
    let has_limit = systemd.limit_all(most.all, deadline);
    let together = has_limit.then(|| choose(systemd, most, true, deadline));
    together.flatten().or_else(|| {
        let group = choose(systemd, most, false, deadline)?;
        tracing::warn!("nothing limits the memory of all agents together");
        Some(group)
    })
}

/// The first way that works.
fn choose(systemd: &Systemd, most: Most, together: bool, deadline: Instant) -> Option<Group> {
    let one = most.for_one(together);
    // Without the first, it would change our commands. Without the second, one
    // greedy test would surely end the agent as well. Older versions don't know
    // them.
    let others_go_on = ["-p", "OOMPolicy=continue"];
    let new = ["--expand-environment=no", others_go_on[0], others_go_on[1]];
    let mut choices = [&new[..], &others_go_on, &[]].into_iter();
    let more = choices.find(|more| {
        // It has a group of its own, since its name may be there for a moment.
        let mut order = arguments(systemd, &systemd.scope(), one, together, more);
        order.extend(["/bin/sh", "-c", SHOW, "sh", UNTOUCHED].map(Into::into));
        let said = systemd.ask(&systemd.run, order, deadline);
        said.is_some_and(|said| counts(&said, one, together.then_some(most.all)))
    })?;
    let scope = systemd.scope();
    Some(Group {
        program: systemd.run.clone(),
        arguments: arguments(systemd, &scope, one, together, more),
        variables: systemd.bus.clone(),
        counted: Counted {
            scope,
            most: one.bytes,
            can_grow: one.can_grow,
            groups: systemd.groups.clone(),
        },
    })
}

/// Whether both limits are there, and nothing has changed the command.
fn counts(said: &str, one: MostForOne, all: Option<u64>) -> bool {
    let mut words = said.split_whitespace();
    let is_one = words.next() == Some(&one.bytes.to_string());
    let of_all = words.next();
    let is_all = all.is_none_or(|all| of_all == Some(&all.to_string()));
    is_one && is_all && words.eq([UNTOUCHED])
}

fn arguments(
    systemd: &Systemd,
    scope: &str,
    one: MostForOne,
    together: bool,
    more: &[&str],
) -> Vec<OsString> {
    let unit = format!("--unit={scope}");
    let slice = format!("--slice={}", systemd.slice());
    let most = format!("MemoryMax={}", one.bytes);
    let mut all = vec!["--user", "--scope", "--quiet", "--collect", &unit];
    if together {
        all.push(&slice);
    }
    // Otherwise it would show the whole command.
    all.extend(["--description=cruisectl agent", "-p", &most]);
    all.extend(["-p", "MemorySwapMax=0"]);
    all.extend(more);
    all.extend(["--", "/usr/bin/env"]);
    for name in BUS.iter().chain(&ADDED) {
        all.extend(["-u", name]);
    }
    all.into_iter().map(OsString::from).collect()
}

#[cfg(test)]
mod tests;
