use std::io::Write;
use std::path::Path;

use rustix::fs::{XattrFlags, setxattr};
use tempfile::TempDir;
use tokio::time::timeout;

use super::*;
use crate::pty::tests::fake::{temp_dir, write};

const MOST: u64 = 5_000_000;
const NOTHING: &str = "low 0\nhigh 0\nmax 7\noom 0\noom_kill 0\noom_group_kill 0\n";
const OWN: &str = "low 0\nhigh 0\nmax 9\noom 1\noom_kill 2\noom_group_kill 0\n";
const SHARED: &str = "low 0\nhigh 0\nmax 0\noom 0\noom_kill 1\noom_group_kill 0\n";

/// This test itself, as if it ran in a group of ours.
struct Played {
    folder: TempDir,
    counted: Counted,
}

impl Played {
    /// `None` where the system shows no groups as systemd uses them.
    fn new() -> Option<Self> {
        let groups = fs::read_to_string("/proc/self/cgroup").expect("our groups");
        let own = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
        let folder = temp_dir();
        let counted = Counted {
            scope: own.rsplit('/').next()?.into(),
            most: MOST,
            can_grow: true,
            groups: folder.path().into(),
        };
        write(&folder.path().join(own).join("memory.events"), NOTHING);
        Some(Self { folder, counted })
    }

    fn file(&self) -> PathBuf {
        let groups = fs::read_to_string("/proc/self/cgroup").expect("our groups");
        let own = groups.lines().find_map(|line| line.strip_prefix("0::/"));
        self.folder
            .path()
            .join(own.expect("a group"))
            .join("memory.events")
    }
}

fn us() -> Pid {
    rustix::process::getpid()
}

fn change(file: &Path, text: &str) {
    // In place, since it is open already, and never empty in between.
    let mut file = File::options().write(true).open(file).expect("a file");
    file.write_all(text.as_bytes()).expect("should write");
    file.set_len(text.len() as u64).expect("should cut");
}

const OWN_END: MemoryFull = MemoryFull::Own {
    most: MOST,
    can_grow: true,
};

#[test]
fn whose_limit_it_was_is_known_from_the_counts() {
    let counted = Counted {
        scope: "ours".into(),
        most: MOST,
        can_grow: true,
        groups: "/".into(),
    };
    let meaning = |text| counted.meaning(Counts::of(text).expect("counts"));
    assert_eq!(meaning(NOTHING), None);
    assert_eq!(meaning(OWN), Some(OWN_END));
    assert_eq!(meaning(SHARED), Some(MemoryFull::Shared));
    assert_eq!(Counts::of("oom_kill 1\n"), None);
    assert_eq!(Counts::of("oom x\noom_kill 1\n"), None);
}

#[tokio::test]
async fn it_reads_along_until_the_end() {
    let Some(played) = Played::new() else { return };
    let file = played.file();
    for (last, expected) in [(NOTHING, None), (OWN, Some(OWN_END))] {
        change(&file, NOTHING);
        let (says, state) = watch::channel(State::Runs);
        let following = tokio::spawn(played.counted.clone().follow(us(), state));
        sleep(PAUSE * 12).await;
        assert!(!following.is_finished());
        // The very last news count as well.
        change(&file, last);
        says.send_replace(State::Over);
        let full = timeout(Duration::from_secs(20), following).await;
        assert_eq!(full.expect("it ends").expect("no panic"), expected);
    }
}

/// systemd removes the group right after the end.
#[tokio::test]
async fn what_was_read_before_the_group_went_still_counts() {
    let Some(played) = Played::new() else { return };
    let file = played.file();
    let (says, state) = watch::channel(State::Runs);
    let following = tokio::spawn(played.counted.clone().follow(us(), state));
    sleep(PAUSE * 12).await;
    change(&file, OWN);
    sleep(Duration::from_millis(600)).await;
    change(&file, "");
    says.send_replace(State::Over);
    let full = timeout(Duration::from_secs(20), following).await;
    assert_eq!(full.expect("it ends").expect("no panic"), Some(OWN_END));
}

/// The system holds back its news then, and says nothing any more once the group is gone. The
/// file here never has news at all.
#[tokio::test]
async fn a_group_that_goes_right_after_the_end_is_noticed() {
    let Some(played) = Played::new() else { return };
    let file = played.file();
    for _ in 0..4 {
        change(&file, NOTHING);
        let (says, state) = watch::channel(State::Runs);
        let following = tokio::spawn(played.counted.clone().follow(us(), state));
        for max in 0..30 {
            change(&file, &NOTHING.replace("max 7", &format!("max {max:02}")));
            sleep(Duration::from_millis(10)).await;
        }
        change(&file, OWN);
        sleep(Duration::from_millis(60)).await;
        change(&file, "");
        says.send_replace(State::Over);
        let full = timeout(Duration::from_secs(20), following).await;
        assert_eq!(full.expect("it ends").expect("no panic"), Some(OWN_END));
    }
}

/// The counts say nothing about it, not even afterwards.
#[tokio::test]
async fn a_group_that_the_desktop_ended_is_noticed() {
    let Some(played) = Played::new() else { return };
    let file = played.file();
    let group = file.parent().expect("a folder");
    let mark = |times: &str| {
        let flags = XattrFlags::empty();
        setxattr(group, MARK_OF_OOMD, times.as_bytes(), flags).is_ok()
    };
    if !mark("0") {
        // Older systems can't mark a folder for temporary files.
        return;
    }
    let shared = Some(MemoryFull::Shared);
    // Its programs can have waited for memory because of that.
    let either = Some(MemoryFull::OwnOrShared {
        most: MOST,
        can_grow: true,
    });
    let below = NOTHING.replace("max 7", "max 0");
    for (times, counts, expected) in [
        ("0", NOTHING, None),
        ("odd", NOTHING, None),
        ("1", &below, shared),
        ("2", NOTHING, either),
        ("3", OWN, either),
        // Nobody could read them.
        ("4", "", either),
    ] {
        change(&file, counts);
        let (says, state) = watch::channel(State::Runs);
        let following = tokio::spawn(played.counted.clone().follow(us(), state));
        sleep(PAUSE * 12).await;
        assert!(mark(times));
        says.send_replace(State::Over);
        let full = timeout(Duration::from_secs(20), following).await;
        assert_eq!(
            full.expect("it ends").expect("no panic"),
            expected,
            "{times}"
        );
    }
}

/// Another group can have the same place in the list for a moment: the one of whoever
/// started it.
#[tokio::test]
async fn the_counts_of_another_group_say_nothing() {
    let Some(mut played) = Played::new() else {
        return;
    };
    change(&played.file(), OWN);
    played.counted.scope = "cruisectl-other.scope".into();
    let (says, state) = watch::channel(State::Runs);
    let following = tokio::spawn(played.counted.clone().follow(us(), state));
    sleep(PAUSE * 12).await;
    assert!(!following.is_finished());
    says.send_replace(State::Over);
    let full = timeout(Duration::from_secs(20), following).await;
    assert_eq!(full.expect("it ends").expect("no panic"), None);
}
