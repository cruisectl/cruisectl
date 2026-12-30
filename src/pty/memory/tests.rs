use std::path::Path;
use std::process::Command;

use rustix::process::Pid;
use tokio::sync::watch;
use uuid::Uuid;

use super::kills::MemoryFull;
use super::*;
use crate::pty::stop::State;
use crate::pty::tests::fake::{has_memory_limit, script, temp_dir};

const MB: u64 = 1024 * 1024;
const MOST: Most = Most {
    each: 64 * MB,
    free: 0,
    all: 96 * MB,
    wanted: None,
};

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

/// The real one of the user, with groups that are only for one test.
struct Real(Systemd);

impl Real {
    fn find() -> Option<Self> {
        let get = |name: &str| Some((name.to_string(), std::env::var(name).ok()?));
        let bus: Vec<_> = BUS.into_iter().filter_map(get).collect();
        let name = format!("cruisectltest{}", Uuid::new_v4().simple());
        let Some(systemd) = Systemd::find(&bus, &name) else {
            has_memory_limit(false);
            return None;
        };
        let real = Self(systemd);
        let works = find_with(&real.0, MOST, soon()).is_some();
        has_memory_limit(works).then_some(real)
    }

    fn command(&self, script: &str) -> Command {
        let group = find_with(&self.0, MOST, soon()).expect("it worked before");
        let mut command = Command::new(&group.program);
        command.args(&group.arguments);
        command.args(["/bin/sh", "-c", script]);
        command.env_clear().env("PATH", "/usr/bin:/bin");
        command.envs(group.variables);
        command
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        let slice = self.0.slice();
        for order in ["stop", "revert"] {
            let order = ["--user", order, &slice];
            self.0.ask(&self.0.control, order, soon());
        }
    }
}

fn played(folder: &Path, bus: &[(&str, &str)]) -> Systemd {
    let bus = bus.iter();
    Systemd {
        run: folder.join("systemd-run"),
        control: folder.join("systemctl"),
        bus: bus.map(|(a, b)| ((*a).into(), (*b).into())).collect(),
        name: "played".into(),
        groups: folder.into(),
    }
}

#[test]
fn only_a_limit_that_counts_is_used() {
    let folder = temp_dir();
    let systemd = played(folder.path(), &[("XDG_RUNTIME_DIR", "/made/up")]);
    script(&systemd.control, "#!/bin/sh\n:\n");
    let (each, all) = (MOST.each, MOST.all);
    let right = format!("echo '{each} {all} ${{PATH}}'");
    let begun = Instant::now();
    for (body, works) in [
        (right.clone(), true),
        (format!("echo 'max {all} ${{PATH}}'"), false),
        // It has changed the command.
        (format!("echo '{each} {all} /usr/bin'"), false),
        ("echo 'no systemd' >&2; exit 1".into(), false),
        ("exec sleep 1000".into(), false),
        // Older ones don't know everything.
        (
            format!("case \"$*\" in *--expand*) exit 1;; esac; {right}"),
            true,
        ),
        (
            format!("case \"$*\" in *OOMPolicy*) exit 1;; esac; {right}"),
            true,
        ),
    ] {
        script(&systemd.run, &format!("#!/bin/sh\n{body}\n"));
        let deadline = Instant::now() + Duration::from_secs(1);
        let group = find_with(&systemd, MOST, deadline);
        assert_eq!(group.is_some(), works, "{body}");
    }
    assert!(begun.elapsed() < Duration::from_secs(20));
    // Without the way to it, nobody even asks.
    script(&systemd.run, &format!("#!/bin/sh\n{right}\n"));
    assert!(find_with(&played(folder.path(), &[]), MOST, soon()).is_none());
    let missing = played(&folder.path().join("missing"), &[("XDG_RUNTIME_DIR", "/x")]);
    assert!(find_with(&missing, MOST, soon()).is_none());
}

/// One limit is better than none.
#[test]
fn each_has_a_limit_also_if_all_together_have_none() {
    let folder = temp_dir();
    let systemd = played(folder.path(), &[("XDG_RUNTIME_DIR", "/made/up")]);
    let is_together = || {
        let group = find_with(&systemd, MOST, soon()).expect("a group");
        group.arguments.contains(&"--slice=played.slice".into())
    };
    let run = |all: &str| {
        let line = format!("echo '{} {all} ${{PATH}}'", MOST.each);
        script(&systemd.run, &format!("#!/bin/sh\n{line}\n"));
    };
    let orders = folder.path().join("orders");
    let note = format!("#!/bin/sh\necho \"$2 $3\" >>'{}'\n", orders.display());
    script(&systemd.control, &note);
    run(&MOST.all.to_string());
    assert!(is_together());
    // It has also looked for empty groups.
    let orders = std::fs::read_to_string(orders).expect("orders");
    assert_eq!(orders, "show played-*.scope\n--runtime set-property\n");
    // It took the order, but nothing came of it.
    run("max");
    assert!(!is_together());
    run(&MOST.all.to_string());
    script(&systemd.control, "#!/bin/sh\nexit 1\n");
    assert!(!is_together());
}

#[test]
fn the_parts_of_the_memory_are_known() {
    let info = "MemFree: 1 kB\nMemTotal:       32000001 kB\n";
    let expected = Most {
        each: 15_625 * MB,
        free: 0,
        all: 23_437 * MB,
        wanted: None,
    };
    assert_eq!(Most::of(info), Some(expected));
    // An eighth of all stays free, and three eighths for whatever runs beside it.
    for (free, most) in [
        (20_000_000, 15_625),
        (24_000_000, 19_531),
        (31_000_000, 19_531),
    ] {
        let info = format!("{info}MemAvailable:   {free} kB\n");
        let free = Most {
            free: most * MB,
            ..expected
        };
        assert_eq!(Most::of(&info), Some(free));
    }
    assert_eq!(Most::of("MemFree: 1 kB"), None);
}

/// More for one never takes the part that is left for everything else. If nothing limits all
/// together, two of them at once could.
#[test]
fn the_user_can_give_one_more_or_less_but_not_everything() {
    for (wanted, together, bytes, can_grow) in [
        (None, true, 64, true),
        (Some(80), true, 80, true),
        (Some(10), true, 10, true),
        (Some(1000), true, 96, false),
        (None, false, 64, false),
        (Some(80), false, 64, false),
        (Some(10), false, 10, true),
    ] {
        let wanted = wanted.map(|most| most * MB);
        let expected = MostForOne {
            bytes: bytes * MB,
            can_grow,
        };
        let one = Most { wanted, ..MOST }.for_one(together);
        assert_eq!(one, expected, "{wanted:?} {together}");
    }
}

/// One large build needs more than the half. But what others have taken stays with them.
#[test]
fn one_gets_more_than_the_half_if_that_is_free() {
    for (free, wanted, together, bytes, can_grow) in [
        (80, None, true, 80, true),
        (200, None, true, 96, false),
        (20, None, true, 64, true),
        // Nothing limits all of them, so two could take everything.
        (80, None, false, 64, false),
        (80, Some(10), true, 10, true),
        (80, Some(90), true, 90, true),
    ] {
        let expected = MostForOne {
            bytes: bytes * MB,
            can_grow,
        };
        let most = Most {
            free: free * MB,
            wanted: wanted.map(|most: u64| most * MB),
            ..MOST
        };
        assert_eq!(
            most.for_one(together),
            expected,
            "{free} {wanted:?} {together}"
        );
    }
}

/// The program goes on afterwards, as one does that has started a compiler.
#[tokio::test]
async fn what_was_ended_for_its_memory_is_noticed() {
    let Some(real) = Real::find() else { return };
    let greedy = "(head -c 200000000 /dev/zero | tail -c 200000000 >/dev/null)";
    for (script, is_full) in [
        (format!("{greedy}; exit 1"), true),
        ("sleep 0.3; exit 1".into(), false),
    ] {
        let group = find_with(&real.0, MOST, soon()).expect("it worked before");
        let mut command = tokio::process::Command::new(&group.program);
        command
            .args(&group.arguments)
            .args(["/bin/sh", "-c", &script]);
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(group.variables);
        let mut child = command.spawn().expect("should start");
        let id = child.id().and_then(|id| Pid::from_raw(id.try_into().ok()?));
        let (says, state) = watch::channel(State::Runs);
        let following = tokio::spawn(group.counted.follow(id.expect("an ID"), state));
        child.wait().await.expect("should end");
        says.send_replace(State::Over);
        let full = following.await.expect("no panic");
        let own = MemoryFull::Own {
            most: 64 * MB,
            can_grow: true,
        };
        assert_eq!(full, is_full.then_some(own), "{script}");
    }
}

/// This does what `systemd-oomd` does. The group is gone right afterwards.
#[tokio::test]
async fn what_the_desktop_has_ended_is_noticed() {
    let Some(real) = Real::find() else { return };
    let group = find_with(&real.0, MOST, soon()).expect("it worked before");
    let mut command = tokio::process::Command::new(&group.program);
    command.args(&group.arguments).args(["/bin/sleep", "1000"]);
    command.env_clear().envs(group.variables);
    let mut child = command.spawn().expect("should start");
    let id = child.id().and_then(|id| Pid::from_raw(id.try_into().ok()?));
    let id = id.expect("an ID");
    let place = format!("/proc/{}/cgroup", id.as_raw_nonzero());
    let begun = Instant::now();
    let folder = loop {
        let groups = std::fs::read_to_string(&place).expect("its groups");
        let own = groups.lines().find_map(|line| line.strip_prefix("0::/"));
        let own = own.expect("a group");
        if own.ends_with(&group.counted.scope) {
            break real.0.groups.join(own);
        }
        assert!(begun.elapsed() < Duration::from_secs(10), "{own}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let (says, state) = watch::channel(State::Runs);
    let following = tokio::spawn(group.counted.follow(id, state));
    tokio::time::sleep(Duration::from_millis(200)).await;

    let flags = rustix::fs::XattrFlags::empty();
    rustix::fs::setxattr(&folder, "user.oomd_ooms", b"1", flags).expect("a mark");
    std::fs::write(folder.join("cgroup.kill"), "1").expect("should end all");
    child.wait().await.expect("should end");
    let gone = Instant::now();
    while folder.exists() {
        assert!(gone.elapsed() < Duration::from_secs(10), "it stays");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    says.send_replace(State::Over);

    let full = following.await.expect("no panic");
    // It took nearly nothing.
    assert_eq!(full, Some(MemoryFull::Shared));
}

/// Otherwise the advice would be to raise what can't be raised.
#[test]
fn whoever_has_the_most_that_is_possible_can_not_get_more() {
    let folder = temp_dir();
    let systemd = played(folder.path(), &[("XDG_RUNTIME_DIR", "/made/up")]);
    for (wanted, together, each, can_grow) in [
        (None, true, 64 * MB, true),
        (Some(1000 * MB), true, 96 * MB, false),
        // The system refuses the limit for all.
        (None, false, 64 * MB, false),
        (Some(1000 * MB), false, 64 * MB, false),
        (Some(10 * MB), false, 10 * MB, true),
    ] {
        let (says, all) = if together {
            (0, MOST.all.to_string())
        } else {
            (1, "max".into())
        };
        script(&systemd.control, &format!("#!/bin/sh\nexit {says}\n"));
        let line = format!("echo '{each} {all} ${{PATH}}'");
        script(&systemd.run, &format!("#!/bin/sh\n{line}\n"));
        let most = Most { wanted, ..MOST };
        let group = find_with(&systemd, most, soon()).expect("a group");
        assert_eq!(
            (group.counted.most, group.counted.can_grow),
            (each, can_grow)
        );
        let limit = format!("MemoryMax={each}");
        assert!(group.arguments.contains(&limit.into()));
        // What it follows is the group that it starts.
        let unit = format!("--unit={}", group.counted.scope);
        assert!(group.arguments.contains(&unit.into()));
    }
}

/// It only takes a little more than its small limit.
#[test]
fn who_takes_too_much_is_ended() {
    let Some(real) = Real::find() else { return };
    let script = "env; echo \"${PATH}\"
         head -c 200000000 /dev/zero | tail -c 200000000 >/dev/null && echo survived";
    let output = real.command(script).output().expect("should run");
    let text = String::from_utf8(output.stdout).expect("text");
    // The system may also end the shell, so it can't tell how that ended.
    assert!(text.lines().any(|line| line == "/usr/bin:/bin"));
    assert!(!text.contains("survived"));
    for hidden in ["XDG_RUNTIME_DIR", "DBUS_", "INVOCATION_ID", "SYSTEMD_"] {
        assert!(!text.contains(hidden), "{hidden}");
    }
}

/// Each of them stays below its own limit.
#[test]
fn all_together_can_not_take_too_much() {
    let Some(real) = Real::find() else { return };
    // `tail` keeps this much, and shows it once its input ends.
    let script = "{ head -c 45000000 /dev/zero; sleep 3; } | tail -c 45000000 | wc -c";
    let one = real.command(script).output().expect("should run");
    assert_eq!(String::from_utf8_lossy(&one.stdout).trim(), "45000000");

    let start = |_| {
        let mut command = real.command(script);
        command.stdout(std::process::Stdio::piped());
        command.spawn().expect("should start")
    };
    let all = [0; 3].map(start);
    let texts = all.map(|child| child.wait_with_output().expect("it ends").stdout);
    let is_whole = |text: &Vec<u8>| text.trim_ascii() == b"45000000";
    assert!(!texts.iter().all(is_whole));
}
