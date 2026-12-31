//! With which words a process was started.

use rustix::process::Pid;

/// Each with a zero byte behind it. Empty if it has ended.
#[cfg(target_os = "linux")]
pub fn words(pid: Pid) -> String {
    let command = std::fs::read(format!("/proc/{}/cmdline", pid.as_raw_nonzero()));
    String::from_utf8_lossy(&command.unwrap_or_default()).into_owned()
}

/// Each with a zero byte behind it. Empty if it has ended.
#[cfg(not(target_os = "linux"))]
pub fn words(pid: Pid) -> String {
    let id = pid.as_raw_nonzero().to_string();
    let mut command = std::process::Command::new("/bin/ps");
    let said = command.args(["-ww", "-o", "command=", "-p", &id]).output();
    let said = said.expect("should run").stdout;
    let said = String::from_utf8_lossy(&said).into_owned();
    said.split_whitespace()
        .map(|word| format!("{word}\0"))
        .collect()
}
