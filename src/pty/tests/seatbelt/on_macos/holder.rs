//! The program that ends all others in the sandbox of an agent.

use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rustix::process::Pid;

use super::super::super::super::holder::{Held, Hold};
use super::super::super::super::noted::{ToNote, may_run, wake_left};
use super::super::super::super::played_helper;
use super::*;

const PATIENCE: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(20);

struct Agent {
    site: Site,
    child: Child,
    held: Held,
    /// The number of the program that it has left behind.
    left: String,
    is_full: Option<Arc<AtomicBool>>,
}

impl Agent {
    /// Starts this script, and waits until it has left a program behind.
    fn new(site: Site, script: &str) -> Self {
        Self::with(None, site, script)
    }

    fn with(most: Option<u64>, site: Site, script: &str) -> Self {
        let mut hold = Hold::new(false, most, to_note(&site)).expect("a socket");
        let me = std::env::current_exe().expect("a path");
        let me = me.canonicalize().expect("a path");
        let mut command = site.command_of(&me, Access::Write, None);
        command.args(played_helper::holder(&me));
        command.args(["/bin/sh", "-c", &format!("{LEFT} && {script}")]);
        command.stdin(hold.socket().expect("the only one"));
        command.stdout(Stdio::null());
        let child = command.spawn().expect("should start");
        let is_full = hold.watched().map(|(_, is_full)| is_full);
        let deadline = Instant::now() + PATIENCE;
        let held = hold
            .begin(number_of(&child), deadline)
            .expect("should come");
        let left = site.path("work/left");
        while !left.exists() {
            assert!(Instant::now() < deadline, "nothing was started");
            std::thread::sleep(PAUSE);
        }
        Self {
            site,
            child,
            held,
            left: fs::read_to_string(left).expect("a number"),
            is_full,
        }
    }

    /// Ends all. Whether nobody is left for sure, and the code of the agent.
    fn end(&mut self) -> (bool, Option<i32>) {
        self.held.end();
        self.wait()
    }

    fn wait(&mut self) -> (bool, Option<i32>) {
        let begun = Instant::now();
        while !self.held.is_gone() {
            assert!(begun.elapsed() < PATIENCE, "the holder doesn't end");
            std::thread::sleep(PAUSE);
            self.held.look();
        }
        let status = self.child.wait().expect("should end");
        (self.held.nobody_is_left(), status.code())
    }
}

fn to_note(site: &Site) -> ToNote {
    ToNote::new(&site.path("temp"), &[&site.path("work")]).expect("real folders")
}

fn number_of(child: &Child) -> Pid {
    let id = i32::try_from(child.id()).expect("a number");
    Pid::from_raw(id).expect("a number")
}

/// Whether the notes say that something may still run in the work folder.
fn may_run_in(site: &Site) -> bool {
    let work = site.path("work");
    may_run(&site.path(""), |folder| folder == work).expect("should be read")
}

fn ends_soon(id: &str) -> bool {
    let begun = Instant::now();
    while is_there(id) && begun.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    !is_there(id)
}

#[test]
#[ignore = "tries to break out, see above"]
fn all_end_with_the_agent_and_its_result_stays() {
    let mut agent = Agent::new(Site::new(), "exit 3");
    assert_eq!(agent.wait(), (true, Some(3)));
    assert!(!is_there(&agent.left));
    assert!(!may_run_in(&agent.site));
}

#[test]
#[ignore = "tries to break out, see above"]
fn all_end_when_the_engine_says_so_or_is_gone() {
    let stubborn = "trap '' TERM HUP; sleep 100";
    let mut agent = Agent::new(Site::new(), stubborn);
    assert!(may_run_in(&agent.site));
    assert!(agent.end().0);
    assert!(!is_there(&agent.left));
    assert!(!may_run_in(&agent.site));

    let Agent {
        site,
        mut child,
        held,
        left,
        ..
    } = Agent::new(Site::new(), stubborn);
    drop(held);
    assert!(ends_soon(&left));
    child.wait().expect("should end");
    assert!(!may_run_in(&site));
}

/// It could end the holder in the moment in which that starts the agent.
#[test]
#[ignore = "tries to break out, see above"]
fn no_agent_starts_for_an_engine_that_has_given_up() {
    let site = Site::new();
    let mut hold = Hold::new(false, None, to_note(&site)).expect("a socket");
    let me = std::env::current_exe().expect("a path");
    let me = me.canonicalize().expect("a path");
    let mut command = site.command_of(&me, Access::Write, None);
    command.args(played_helper::holder(&me));
    command.args(["/usr/bin/touch", "started"]);
    command.stdin(hold.socket().expect("the only one"));
    let mut child = command.spawn().expect("should start");

    // It has no time at all.
    assert!(hold.begin(number_of(&child), Instant::now()).is_err());

    let status = child.wait().expect("should end");
    assert!(!status.success());
    assert!(!site.path("work/started").exists());
    assert!(!may_run_in(&site));
}

/// The next engine does that, or else its holder would never end.
#[test]
#[ignore = "tries to break out, see above"]
fn a_holder_that_stands_still_goes_on_for_the_next_engine() {
    let Agent {
        site,
        mut child,
        held,
        left,
        ..
    } = Agent::new(Site::new(), "kill -STOP $PPID; echo >stopped; sleep 100");
    // Before that, it would still see that the engine is gone.
    let begun = Instant::now();
    while !site.path("work/stopped").exists() {
        assert!(begun.elapsed() < PATIENCE, "it is never stopped");
        std::thread::sleep(PAUSE);
    }
    drop(held);
    std::thread::sleep(Duration::from_secs(1));
    assert!(is_there(&left) && may_run_in(&site));

    wake_left(&site.path("")).expect("should be read");

    assert!(ends_soon(&left));
    child.wait().expect("should end");
    assert!(!may_run_in(&site));
}

/// Each one starts the next and is gone.
#[test]
#[ignore = "tries to break out, see above"]
fn who_always_starts_again_is_ended_too() {
    let site = Site::new();
    fs::write(site.path("work/again"), "echo $$ >now; /bin/sh again &\n").expect("write");
    let mut agent = Agent::new(site, "/bin/sh again & sleep 100");
    let now = agent.site.path("work/now");
    let now = || fs::read_to_string(&now).unwrap_or_default();
    let first = now();
    std::thread::sleep(Duration::from_millis(300));
    assert_ne!(now(), first, "it proves nothing");
    assert!(agent.end().0);
    let last = now();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(now(), last);
}

/// What is left stays in the sandbox, but the engine has to know.
#[test]
#[ignore = "tries to break out, see above"]
fn an_agent_that_ends_its_holder_is_noticed() {
    let mut agent = Agent::new(Site::new(), "kill -9 $PPID; sleep 100");
    assert_eq!(agent.wait(), (false, None));
    assert!(is_there(&agent.left));
    // Nobody could find all of them now, so this doesn't change.
    assert!(may_run_in(&agent.site));
    let _ = Command::new("/usr/bin/pkill")
        .args(["-9", "-g", &agent.left])
        .status();
}

#[test]
#[ignore = "tries to break out, see above"]
fn who_takes_too_much_memory_together_is_ended() {
    // The second limit is only too little for both together. One of them leaves its parents.
    // Growing a text can copy it without touching it, and macOS counts it only once it is read.
    let takes = "perl -e '$a .= qq(x) x 1_000_000 for 1..200; $a =~ tr/x//; sleep 100'";
    let script = format!("({takes} &); {takes}");
    for (most, is_too_much) in [(100, true), (300, true), (2_000, false)] {
        let mut agent = Agent::with(Some(most * 1_000_000), Site::new(), &script);
        std::thread::sleep(Duration::from_secs(5));
        let has_ended = agent.child.try_wait().expect("should be told").is_some();
        assert_eq!(has_ended, is_too_much, "{most}");
        assert!(agent.end().0, "{most}");
        let is_full = agent.is_full.expect("there is a limit");
        assert_eq!(is_full.load(Ordering::Acquire), is_too_much, "{most}");
    }
}
