//! Finds the processes that run with the home folder of a test.

#[cfg(not(target_os = "linux"))]
use std::collections::HashSet;
#[cfg(target_os = "linux")]
use std::fs;
use std::path::Path;
#[cfg(not(target_os = "linux"))]
use std::process::Command;

use rustix::process::Pid;

/// Those that have ended and those of other users have no variables.
#[cfg(target_os = "linux")]
pub fn of_home(home: &Path) -> Vec<Pid> {
    let mine = format!("HOME={}\0", home.display());
    let entries = fs::read_dir("/proc").expect("should list processes");
    let all =
        entries.filter_map(|entry| Pid::from_raw(entry.ok()?.file_name().to_str()?.parse().ok()?));
    let is_mine = |pid: &Pid| {
        let variables = fs::read(format!("/proc/{}/environ", pid.as_raw_nonzero()));
        String::from_utf8_lossy(&variables.unwrap_or_default()).contains(&mine)
    };
    all.filter(is_mine).collect()
}

/// A Mac doesn't tell the variables of its own programs, such as the shell. So whatever one
/// of ours has started counts too.
#[cfg(not(target_os = "linux"))]
pub fn of_home(home: &Path) -> Vec<Pid> {
    let mine = format!("HOME={}", home.display());
    let said = Command::new("/bin/ps")
        .args(["-axwwE", "-o", "pid=,ppid=,stat=,command="])
        .output();
    let all = String::from_utf8_lossy(&said.expect("should run").stdout).into_owned();
    let all: Vec<(i32, i32, bool)> = all
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let mut number = || words.next()?.parse().ok();
            let (id, parent) = (number()?, number()?);
            // One that has ended and only waits to be asked about doesn't count.
            let runs = !words.next()?.starts_with('Z');
            runs.then(|| (id, parent, words.any(|word| word == mine)))
        })
        .collect();
    let known = all.iter().filter(|(.., is_mine)| *is_mine);
    let mut known: HashSet<i32> = known.map(|(id, ..)| *id).collect();
    // Each round finds one more generation.
    loop {
        let before = known.len();
        let children = all.iter().filter(|(_, parent, _)| known.contains(parent));
        let children: Vec<_> = children.map(|(id, ..)| *id).collect();
        known.extend(children);
        if known.len() == before {
            break;
        }
    }
    known.into_iter().filter_map(Pid::from_raw).collect()
}
